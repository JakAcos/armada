use crate::state::{Panel, State, Target};
use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub environment_id: String,
    pub project_id: String,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Project {
    pub title: String,
    pub repository: Option<String>,
    pub places: Vec<Place>,
}

impl Project {
    /// The same repository on any machine, or a folder they share when there is no repository.
    pub fn same(&self, other: &Project) -> bool {
        match (&self.repository, &other.repository) {
            (Some(a), Some(b)) => a == b,
            _ => self.places.iter().any(|p| other.places.contains(p)),
        }
    }
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub environment_id: String,
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub environment_id: String,
    pub environment: String,
    pub project_id: String,
    pub project: String,
    pub thread_id: String,
    pub title: String,
    pub working: bool,
    pub attention: bool,
    pub unread: bool,
    pub failed: bool,
    pub settled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub environment_id: String,
    pub environment: String,
    pub project_id: String,
    pub thread_id: String,
    pub chat: String,
    pub writable: bool,
    pub working: bool,
    pub attention: bool,
    pub unread: bool,
    pub failed: bool,
    pub projects: Vec<Project>,
    pub machines: Vec<Machine>,
    pub work: Vec<Work>,
}

impl Bot {
    pub fn missing(&self) -> bool {
        self.chat == "missing"
    }
    pub fn attention(&self) -> bool {
        self.attention || self.work.iter().any(|w| w.attention)
    }
    pub fn working(&self) -> bool {
        self.working || self.work.iter().any(|w| w.working)
    }
}

#[derive(Deserialize)]
pub struct Observed {
    ready: bool,
    bots: Vec<Bot>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub environment_id: String,
    pub name: String,
    pub access: String,
    pub cpus: Option<f64>,
    pub memory_gb: Option<f64>,
}

#[derive(Deserialize)]
pub struct Options {
    /// Empty when no connected machine may keep a bot.
    pub home: String,
    pub homes: Vec<Machine>,
    pub machines: Vec<Candidate>,
    pub projects: Vec<Project>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    environment_id: String,
    project_id: String,
    thread_id: String,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    options: Option<Options>,
    saved: Option<Saved>,
    warning: Option<String>,
    #[serde(default)]
    removed: bool,
    error: Option<String>,
    created: Option<Value>,
}

pub struct Form {
    /// The bot being changed; None while creating one.
    pub bot: Option<String>,
    pub name: TextEdit,
    pub instructions: TextEdit,
    pub projects: Vec<Project>,
    pub machines: Vec<Machine>,
    /// Creating follows the suggested machines until the user picks or orders them.
    pub arranged: bool,
    pub access: Option<&'static str>,
    pub options: Option<Options>,
    pub choosing_home: bool,
    pub watch: Option<u64>,
    pub pending: Option<u64>,
    pub removing: bool,
    pub error: Option<String>,
    /// What a failed create already made, so the retry finishes it instead of starting over.
    pub created: Option<Value>,
}

impl Form {
    pub fn creating(&self) -> bool {
        self.bot.is_none()
    }

    pub fn home(&self) -> Option<&str> {
        self.options.as_ref().map(|o| o.home.as_str())
    }

    pub fn chosen(&self, project: &Project) -> bool {
        self.projects.iter().any(|p| p.same(project))
    }

    fn suggest(&mut self) {
        let Some(options) = &self.options else {
            return;
        };
        if self.arranged {
            for machine in &mut self.machines {
                if let Some(fresh) = options
                    .machines
                    .iter()
                    .find(|m| m.environment_id == machine.environment_id)
                {
                    machine.name.clone_from(&fresh.name);
                }
            }
            return;
        }
        self.machines = options
            .machines
            .iter()
            .filter(|m| {
                m.access == "home"
                    || (m.access == "linked"
                        && self.projects.iter().any(|p| {
                            p.places
                                .iter()
                                .any(|place| place.environment_id == m.environment_id)
                        }))
            })
            .map(|m| Machine {
                environment_id: m.environment_id.clone(),
                name: m.name.clone(),
            })
            .collect();
    }
}

#[derive(Default)]
pub struct Bots {
    pub ready: bool,
    pub list: Vec<Bot>,
    pub expanded: HashSet<String>,
    pub form: Option<Form>,
    restarting: Option<u64>,
    started: bool,
    /// The first screen was a fallback draft, so the first bot may still take its place.
    landing: bool,
}

impl Bots {
    pub fn failed(&mut self, id: u64, message: &str) {
        if self.restarting.take_if(|r| *r == id).is_some() {
            return;
        }
        let Some(form) = &mut self.form else {
            return;
        };
        if form.watch == Some(id) {
            form.watch = None;
        } else if form.pending.take_if(|p| *p == id).is_none() {
            return;
        }
        form.error = Some(message.into());
    }

    /// The bridge is gone with every request and watch it held; the next one sends the list again.
    pub fn server_gone(&mut self, message: &str) {
        self.restarting = None;
        if let Some(form) = &mut self.form {
            if form.watch.take().is_some() || form.pending.take().is_some() {
                form.error = Some(message.into());
            }
            form.pending = None;
        }
    }

    pub fn restarting(&self) -> bool {
        self.restarting.is_some()
    }
}

impl State {
    /// `environment` as a target names it: None is the primary environment.
    fn environment_target(&self, environment: &str) -> Option<Option<String>> {
        let host = self.connections.find(environment)?;
        Some((!host.primary).then(|| host.id.clone()))
    }

    pub fn on_environment(&self, environment: &str) -> bool {
        self.selected_environment_id() == Some(environment)
    }

    pub fn viewing(&self, environment: &str, thread: &str) -> bool {
        self.target.thread.as_deref() == Some(thread) && self.on_environment(environment)
    }

    /// The bot whose own folder this project is, on the environment in view.
    pub fn bot_folder(&self, project: &str) -> Option<&Bot> {
        self.bots
            .list
            .iter()
            .find(|b| b.project_id == project && self.on_environment(&b.environment_id))
    }

    /// The bot this thread is the chat of, or does work for.
    pub fn current_bot(&self) -> Option<(&Bot, bool)> {
        let thread = self.target.thread.as_deref()?;
        let group = self.thread().and_then(|t| t.group.as_ref());
        self.bots.list.iter().find_map(|b| {
            if self.viewing(&b.environment_id, &b.thread_id) {
                Some((b, true))
            } else if b
                .work
                .iter()
                .any(|w| w.thread_id == thread && self.on_environment(&w.environment_id))
                || group.is_some_and(|g| g.id == format!("bot-{}", b.id))
            {
                Some((b, false))
            } else {
                None
            }
        })
    }

    pub fn open_thread_on(
        &mut self,
        environment: &str,
        project: String,
        thread: String,
        tx: &mut Tx,
    ) {
        let Some(environment) = self.environment_target(environment) else {
            self.error = Some("That machine is not connected.".into());
            return;
        };
        if self.target.environment == environment && self.lookup_thread(&thread).is_some() {
            self.select_thread(thread, tx);
            return;
        }
        self.reveal_target(
            Target {
                environment,
                project,
                thread: Some(thread),
            },
            tx,
        );
    }

    pub fn open_bot(&mut self, id: &str, tx: &mut Tx) {
        let Some(bot) = self.bots.list.iter().find(|b| b.id == id) else {
            return;
        };
        if bot.missing() && !bot.writable {
            self.error = Some(format!(
                "{}'s chat was archived. This connection cannot restart it.",
                bot.name
            ));
            return;
        }
        if bot.missing() {
            let request = json!({"type":"restart","id":bot.id,"environmentId":bot.environment_id});
            if self.bots.restarting.is_none() {
                self.bots.restarting = self.command(json!({"action":"bots","request":request}));
            }
            return;
        }
        let (environment, project, thread) = (
            bot.environment_id.clone(),
            bot.project_id.clone(),
            bot.thread_id.clone(),
        );
        self.open_thread_on(&environment, project, thread, tx);
    }

    /// Opens the first bot's chat in place of a draft nobody asked for.
    pub fn land(&mut self, fallback: bool, tx: &mut Tx) {
        if self.windows.detached() || std::mem::replace(&mut self.bots.started, true) {
            return;
        }
        match self.bots.list.first().filter(|b| !b.missing()) {
            Some(bot) if fallback => {
                let id = bot.id.clone();
                self.open_bot(&id, tx);
            }
            _ => self.bots.landing = fallback,
        }
    }

    pub fn left_landing(&mut self) {
        self.bots.landing = false;
    }

    pub fn bots_observed(&mut self, observed: Observed, tx: &mut Tx) {
        self.bots.ready = observed.ready;
        self.bots.list = observed.bots;
        if let Some(form) = &self.bots.form
            && let Some(id) = &form.bot
            && form.pending.is_none()
            && !self.bots.list.iter().any(|b| &b.id == id)
            && self.panel == Panel::Bot
        {
            self.close_panel();
        }
        if self.bots.landing
            && self.target.thread.is_none()
            && self.draft.input.text.is_empty()
            && self.panel == Panel::Closed
            && let Some(bot) = self.bots.list.first().filter(|b| !b.missing())
        {
            self.bots.landing = false;
            let id = bot.id.clone();
            self.open_bot(&id, tx);
        }
    }

    pub fn new_bot(&mut self, tx: &mut Tx) {
        self.show_bot(None, tx);
    }

    pub fn show_bot(&mut self, id: Option<String>, tx: &mut Tx) {
        if self.windows.detached() {
            return;
        }
        let bot = id
            .as_ref()
            .and_then(|id| self.bots.list.iter().find(|b| &b.id == id));
        if id.is_some() && bot.is_none() {
            return;
        }
        let form = Form {
            bot: bot.map(|b| b.id.clone()),
            name: TextEdit::new(bot.map_or("", |b| b.name.as_str())),
            instructions: TextEdit::new(bot.map_or("", |b| b.instructions.as_str())),
            projects: bot.map(|b| b.projects.clone()).unwrap_or_default(),
            machines: bot.map(|b| b.machines.clone()).unwrap_or_default(),
            arranged: bot.is_some(),
            access: None,
            options: None,
            choosing_home: false,
            watch: None,
            pending: None,
            removing: false,
            error: None,
            created: None,
        };
        let home = bot.map(|b| b.environment_id.clone());
        self.close_panel();
        self.bots.form = Some(form);
        self.panel = Panel::Bot;
        self.watch_bot_options(home);
        tx.focus("bot-name", false);
    }

    fn watch_bot_options(&mut self, home: Option<String>) {
        let Some(old) = self.bots.form.as_mut().map(|f| f.watch.take()) else {
            return;
        };
        self.release(old);
        let mut request = json!({"type":"options"});
        if let Some(home) = home {
            request["environmentId"] = json!(home);
        }
        let watch = self.command(json!({"action":"bots","request":request}));
        let error = watch.is_none().then(|| self.error.take()).flatten();
        if let Some(form) = &mut self.bots.form {
            form.watch = watch;
            form.options = None;
            if error.is_some() {
                form.error = error;
            }
        }
    }

    pub fn choose_bot_home(&mut self, home: String) {
        let Some(form) = self.bots.form.as_mut().filter(|f| f.creating()) else {
            return;
        };
        form.choosing_home = false;
        if form.home() == Some(home.as_str()) {
            return;
        }
        form.created = None;
        self.watch_bot_options(Some(home));
    }

    pub fn toggle_bot_project(&mut self, index: usize) {
        let Some(form) = &mut self.bots.form else {
            return;
        };
        let Some(project) = form.options.as_ref().and_then(|o| o.projects.get(index)) else {
            return;
        };
        if form.chosen(project) {
            let project = project.clone();
            form.projects.retain(|p| !p.same(&project));
        } else {
            form.projects.push(project.clone());
        }
        form.suggest();
    }

    pub fn drop_bot_project(&mut self, index: usize) {
        if let Some(form) = &mut self.bots.form
            && index < form.projects.len()
        {
            form.projects.remove(index);
            form.suggest();
        }
    }

    pub fn toggle_bot_machine(&mut self, environment: String) {
        let Some(form) = &mut self.bots.form else {
            return;
        };
        form.arranged = true;
        if let Some(at) = form
            .machines
            .iter()
            .position(|m| m.environment_id == environment)
        {
            form.machines.remove(at);
            return;
        }
        let Some(machine) = form.options.as_ref().and_then(|o| {
            o.machines
                .iter()
                .find(|m| m.environment_id == environment && m.access != "unlinked")
        }) else {
            return;
        };
        form.machines.push(Machine {
            environment_id: machine.environment_id.clone(),
            name: machine.name.clone(),
        });
    }

    pub fn move_bot_machine(&mut self, index: usize, up: bool) {
        let Some(form) = &mut self.bots.form else {
            return;
        };
        let other = if up {
            index.checked_sub(1)
        } else {
            Some(index + 1)
        };
        if let Some(other) = other.filter(|o| *o < form.machines.len())
            && index < form.machines.len()
        {
            form.machines.swap(index, other);
            form.arranged = true;
        }
    }

    /// This connection may not change the bot's files on its home machine.
    pub fn bot_locked(&self) -> bool {
        let Some(id) = self.bots.form.as_ref().and_then(|f| f.bot.as_ref()) else {
            return false;
        };
        self.bots.list.iter().any(|b| &b.id == id && !b.writable)
    }

    pub fn save_bot(&mut self) {
        if self.bot_locked() {
            return;
        }
        let Some(form) = &mut self.bots.form else {
            return;
        };
        if form.pending.is_some() {
            return;
        }
        let name = form.name.text.trim();
        let Some(options) = form.options.as_ref().filter(|o| !o.home.is_empty()) else {
            return;
        };
        if name.is_empty() {
            form.error = Some("Give the bot a name.".into());
            return;
        }
        let projects: Vec<_> = form
            .projects
            .iter()
            .map(|p| {
                options
                    .projects
                    .iter()
                    .find(|fresh| fresh.same(p))
                    .unwrap_or(p)
            })
            .collect();
        let mut request = json!({"type":"save","environmentId":options.home,"name":name,
            "instructions":form.instructions.text.trim(),"projects":projects,"machines":form.machines});
        if let Some(id) = &form.bot {
            request["id"] = json!(id);
        } else {
            if let Some(mode) = form.access {
                request["runtimeMode"] = json!(mode);
            }
            if let Some(created) = &form.created {
                request["created"] = created.clone();
            }
        }
        form.error = None;
        form.removing = false;
        self.send_bot(request);
    }

    pub fn remove_bot(&mut self) {
        if self.bot_locked() {
            return;
        }
        let Some(form) = &mut self.bots.form else {
            return;
        };
        let (Some(id), Some(home)) = (form.bot.clone(), form.home().map(str::to_owned)) else {
            return;
        };
        if form.pending.is_some() {
            return;
        }
        if !form.removing {
            form.removing = true;
            return;
        }
        form.error = None;
        self.send_bot(json!({"type":"remove","id":id,"environmentId":home}));
    }

    fn send_bot(&mut self, request: Value) {
        let pending = self.command(json!({"action":"bots","request":request}));
        let error = pending.is_none().then(|| self.error.take()).flatten();
        if let Some(form) = &mut self.bots.form {
            form.pending = pending;
            if error.is_some() {
                form.error = error;
            }
        }
    }

    pub fn close_bot_form(&mut self) {
        if let Some(form) = self.bots.form.take() {
            self.release(form.watch);
        }
    }

    pub fn bot_reply(&mut self, reply: Reply, tx: &mut Tx) {
        if self.bots.restarting.take_if(|r| *r == reply.id).is_some() {
            if let Some(saved) = reply.saved {
                self.open_thread_on(&saved.environment_id, saved.project_id, saved.thread_id, tx);
            }
            if let Some(message) = reply.error.or(reply.warning) {
                self.error = Some(message);
            }
            return;
        }
        let Some(form) = &mut self.bots.form else {
            return;
        };
        if form.watch == Some(reply.id) {
            if let Some(error) = reply.error {
                form.error = Some(error);
            }
            if let Some(options) = reply.options {
                form.options = Some(options);
                form.suggest();
            }
            return;
        }
        if form.pending.take_if(|p| *p == reply.id).is_none() {
            return;
        }
        if let Some(error) = reply.error {
            form.error = Some(error);
            if reply.created.is_some() {
                form.created = reply.created;
            }
            return;
        }
        if reply.removed {
            self.close_panel();
            return;
        }
        if let Some(saved) = reply.saved {
            self.close_panel();
            self.open_thread_on(&saved.environment_id, saved.project_id, saved.thread_id, tx);
            if reply.warning.is_some() {
                self.error = reply.warning;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Event;
    use crate::transport::Transport;
    use rune::{Env, Runtime};

    fn event(value: Value) -> Event {
        serde_json::from_value(value).unwrap()
    }

    fn shell(project: &str, thread: &str) -> Event {
        event(
            json!({"type":"shell","status":"live","data":{"operate":true,
            "projects":[{"id":project,"title":project,"workspaceRoot":"/work","pinned":false,"archived":false}],
            "threads":[{"id":thread,"title":thread,"projectId":project,
                "modelSelection":{"instanceId":"test","model":"test"},"runtimeMode":"approval-required",
                "interactionMode":"default","status":"completed","updatedAt":50,
                "archived":false,"pinned":false,"settled":false,"attention":false}]}}),
        )
    }

    fn bots() -> Event {
        let work = json!({"environmentId":"local","environment":"This computer","projectId":"app",
            "project":"app","threadId":"fix","title":"Fix login","working":true,"attention":false,
            "unread":false,"failed":false,"settled":false,"updatedAt":40});
        event(
            json!({"type":"bots","ready":true,"bots":[{"id":"atlas","name":"Atlas",
            "instructions":"","environmentId":"build","environment":"build","projectId":"home",
            "workspaceRoot":"/bots/atlas","threadId":"chat","chat":"ready","writable":true,
            "working":false,"attention":false,"unread":false,"failed":false,"updatedAt":null,
            "projects":[],"machines":[],"work":[work]}]}),
        )
    }

    fn sent(receive: &impl Fn() -> Option<Value>) -> Vec<Value> {
        std::iter::from_fn(receive).collect()
    }

    #[test]
    fn a_bot_on_another_machine_opens_after_the_switch_and_its_work_leads_back() {
        let mut rt = Runtime::new(
            State::default(),
            crate::ui::view,
            (1200., 800.),
            Env::default(),
        );
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        rt.update(|s, tx| {
            let host = |id: &str, primary: bool| json!({"id":id,"label":id,"primary":primary,"enabled":true,"pinned":false});
            s.receive(event(json!({"type":"environments","environments":[host("local", true), host("build", false)]})), tx);
            s.receive(shell("app", "fix"), tx);
            assert!(s.target.thread.is_none(), "nothing to resume, so a draft");
            sent(&receive);

            s.receive(bots(), tx);
            let switch = sent(&receive)
                .into_iter()
                .find(|w| w["command"]["action"] == "connections")
                .expect("the first bot's machine is entered");
            assert_eq!(switch["command"]["request"], json!({"type":"switch","environmentId":"build"}));

            s.receive(event(json!({"type":"environmentChanged","id":switch["id"],
                "environmentId":"build","primary":false})), tx);
            assert_eq!(s.bots.list.len(), 1, "bots span machines");
            s.receive(shell("home", "chat"), tx);
            assert_eq!(s.target.environment.as_deref(), Some("build"));
            assert_eq!(s.target.thread.as_deref(), Some("chat"));
            assert!(s.current_bot().is_some_and(|(bot, chat)| bot.id == "atlas" && chat));
            assert!(s.bot_folder("home").is_some());
            sent(&receive);

            s.open_thread_on("local", "app".into(), "fix".into(), tx);
            let switch = sent(&receive)
                .into_iter()
                .find(|w| w["command"]["action"] == "connections")
                .unwrap();
            s.receive(event(json!({"type":"environmentChanged","id":switch["id"],
                "environmentId":"local","primary":true})), tx);
            s.receive(shell("app", "fix"), tx);
            assert_eq!(s.target.environment, None);
            assert_eq!(s.target.thread.as_deref(), Some("fix"));
            assert!(s.current_bot().is_some_and(|(bot, chat)| bot.id == "atlas" && !chat));
        });
    }

    #[test]
    fn a_new_bot_suggests_its_machines_and_a_failed_create_is_finished_on_retry() {
        let mut rt = Runtime::new(
            State::default(),
            crate::ui::view,
            (1200., 800.),
            Env::default(),
        );
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        rt.update(|s, tx| {
            s.new_bot(tx);
            let watch = receive().unwrap();
            assert_eq!(watch["command"]["request"], json!({"type":"options"}));
            let place = |e: &str| json!([{"environmentId":e,"projectId":format!("{e}-p")}]);
            let machine = |id: &str, access: &str| json!({"environmentId":id,"name":id,
                "access":access,"cpus":8,"memoryGb":16});
            let options = json!({"type":"bot","id":watch["id"],"options":{"home":"local",
                "homes":[{"environmentId":"local","name":"local"}],
                "machines":[machine("big","linked"),machine("local","home"),machine("far","unlinked"),machine("idle","linked")],
                "projects":[{"title":"api","repository":"git/api","places":place("big")},
                    {"title":"web","repository":null,"places":place("local")}],"notes":[]}});
            s.receive(event(options), tx);
            let chosen = |s: &State| -> Vec<String> {
                s.bots.form.as_ref().unwrap().machines.iter().map(|m| m.environment_id.clone()).collect()
            };
            assert_eq!(chosen(s), ["local"]);
            s.toggle_bot_project(0);
            assert_eq!(chosen(s), ["big", "local"], "strongest first, linked ones with a chosen project");
            s.toggle_bot_machine("far".into());
            assert_eq!(chosen(s), ["big", "local"], "an unlinked machine cannot be used");
            s.move_bot_machine(1, true);
            s.toggle_bot_project(1);
            assert_eq!(chosen(s), ["local", "big"], "the user's order stays");

            s.bots.form.as_mut().unwrap().name.insert("Atlas");
            s.save_bot();
            let save = receive().unwrap();
            let request = &save["command"]["request"];
            assert_eq!(request["machines"][0]["environmentId"], "local");
            assert!(request.get("created").is_none() && request.get("id").is_none());
            let created = json!({"projectId":"made","workspaceRoot":"/bots/atlas"});
            s.receive(event(json!({"type":"bot","id":save["id"],"error":"Could not write AGENTS.md","created":created})), tx);
            let form = s.bots.form.as_ref().unwrap();
            assert_eq!(form.error.as_deref(), Some("Could not write AGENTS.md"));
            assert!(s.panel == Panel::Bot);

            s.save_bot();
            let retry = receive().unwrap();
            assert_eq!(retry["command"]["request"]["created"], created);
            s.receive(event(json!({"type":"bot","id":retry["id"],"saved":{"id":"atlas",
                "environmentId":"local","projectId":"made","threadId":"chat"}})), tx);
            assert!(s.panel == Panel::Closed);
            assert!(s.bots.form.is_none());
            let rest = sent(&receive);
            assert!(rest.iter().any(|w| w["command"] == json!({"action":"release","watchId":watch["id"]})));
        });
    }
}
