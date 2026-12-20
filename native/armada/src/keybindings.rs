use crate::files::Mode;
use crate::state::{Panel, State, Tool};
use rune::{Chord, Key, KeyEvent, KeyPlatform, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Palette,
    Sidebar,
    Terminal,
    TerminalNew,
    TerminalClose,
    TerminalSplit,
    TerminalSplitDown,
    TerminalPrevious,
    TerminalNext,
    Review,
    Files,
    Search,
    Tools,
    Maximize,
    NewThread,
    Find,
    Models,
    Branches,
    Preview,
    Reload,
    Address,
    Popout,
    CopyLink,
    Usage,
}

/// The shared commands Armada runs, in the order the shortcuts panel lists them.
pub const COMMANDS: [(Command, &str, &str); 24] = [
    (Command::Palette, "commandPalette.toggle", "Command palette"),
    (Command::NewThread, "chat.new", "New thread"),
    (Command::Sidebar, "sidebar.toggle", "Toggle sidebar"),
    (Command::Usage, "usage.open", "Usage"),
    (Command::Find, "chat.find", "Find in conversation"),
    (
        Command::CopyLink,
        "thread.copyReference",
        "Copy thread link",
    ),
    (
        Command::Popout,
        "thread.popout",
        "Open thread in a new window",
    ),
    (Command::Models, "modelPicker.toggle", "Choose model"),
    (
        Command::Branches,
        "composer.branch",
        "Switch or create branch",
    ),
    (Command::Review, "diff.toggle", "Review changes"),
    (Command::Files, "filePicker.toggle", "Find file"),
    (Command::Search, "projectSearch.toggle", "Search in files"),
    (Command::Tools, "rightPanel.toggle", "Toggle side panel"),
    (
        Command::Maximize,
        "rightPanel.toggleMaximized",
        "Maximize side panel",
    ),
    (Command::Preview, "preview.toggle", "Browser preview"),
    (Command::Reload, "preview.refresh", "Reload page"),
    (Command::Address, "preview.focusUrl", "Focus address bar"),
    (Command::Terminal, "terminal.toggle", "Toggle terminal"),
    (Command::TerminalNew, "terminal.new", "New terminal"),
    (Command::TerminalSplit, "terminal.split", "Split terminal"),
    (
        Command::TerminalSplitDown,
        "terminal.splitVertical",
        "Split terminal down",
    ),
    (
        Command::TerminalPrevious,
        "terminal.previous",
        "Previous terminal",
    ),
    (Command::TerminalNext, "terminal.next", "Next terminal"),
    (Command::TerminalClose, "terminal.close", "Close terminal"),
];

// Used while the config has no rule for a command: the web leaves pop out unbound, and the
// palette has to open before the bridge has sent anything, or when it never starts.
const NATIVE_DEFAULTS: [(Command, &str); 2] = [
    (Command::Popout, "mod+shift+n"),
    (Command::Palette, "mod+k"),
];

impl Command {
    fn from_id(id: &str) -> Option<Self> {
        COMMANDS.iter().find(|c| c.1 == id).map(|c| c.0)
    }

    fn entry(self) -> &'static (Command, &'static str, &'static str) {
        COMMANDS
            .iter()
            .find(|c| c.0 == self)
            .expect("listed command")
    }

    pub fn id(self) -> &'static str {
        self.entry().1
    }

    pub fn title(self) -> &'static str {
        self.entry().2
    }

    /// Commands about the open thread, which a popped-out thread's own window runs.
    fn thread_scoped(self) -> bool {
        !matches!(
            self,
            Self::Palette
                | Self::Sidebar
                | Self::NewThread
                | Self::Popout
                | Self::CopyLink
                | Self::Usage
        )
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum When {
    Identifier { name: String },
    Not { node: Box<When> },
    And { left: Box<When>, right: Box<When> },
    Or { left: Box<When>, right: Box<When> },
}

/// What a `when` clause can ask about this window. Names Armada cannot know read as false,
/// as an unset context key does on the web.
#[derive(Default)]
pub struct Context {
    pub terminal_focus: bool,
    pub terminal_open: bool,
    pub preview_focus: bool,
    pub preview_open: bool,
    pub right_panel_open: bool,
    pub model_picker_open: bool,
    pub editable_focus: bool,
    pub composer_focus: bool,
}

impl Context {
    fn get(&self, name: &str) -> bool {
        match name {
            "terminalFocus" => self.terminal_focus,
            "terminalOpen" => self.terminal_open,
            "previewFocus" => self.preview_focus,
            "previewOpen" => self.preview_open,
            "rightPanelOpen" => self.right_panel_open,
            "modelPickerOpen" => self.model_picker_open,
            "editableFocus" => self.editable_focus,
            "composerFocus" => self.composer_focus,
            _ => false,
        }
    }
}

/// `None` when the answer depends on focus or panels and no context was given.
fn eval(node: &When, context: Option<&Context>) -> Option<bool> {
    match node {
        When::Identifier { name } => match name.as_str() {
            "true" | "isDesktop" => Some(true),
            "false" | "isWeb" => Some(false),
            "isMac" => Some(cfg!(target_os = "macos")),
            _ => context.map(|c| c.get(name)),
        },
        When::Not { node } => eval(node, context).map(|value| !value),
        When::And { left, right } => match (eval(left, context), eval(right, context)) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        },
        When::Or { left, right } => match (eval(left, context), eval(right, context)) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        },
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Binding {
    pub key: String,
    pub when: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub command: String,
    pub key: String,
    pub when: String,
    when_ast: Option<When>,
    pub custom: bool,
    pub default: Option<Binding>,
    #[serde(skip)]
    chord: Option<Chord>,
    #[serde(skip)]
    native: Option<Command>,
}

impl Rule {
    pub fn unassigned(&self) -> bool {
        self.when == "false"
    }

    /// Whether the rule can apply on this platform, so the panel and labels show it.
    pub fn shown(&self) -> bool {
        self.unassigned() || self.when_ast.as_ref().and_then(|w| eval(w, None)) != Some(false)
    }

    pub fn native(&self) -> Option<Command> {
        self.native
    }

    pub fn label(&self) -> Option<String> {
        self.chord.map(|chord| chord.label())
    }

    pub fn binding(&self) -> Binding {
        Binding {
            key: self.key.clone(),
            when: self.when.clone(),
        }
    }
}

#[derive(Deserialize)]
pub struct Observed {
    writable: bool,
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    rules: Option<Vec<Rule>>,
    error: Option<String>,
}

pub struct Edit {
    pub command: Command,
    pub replace: Option<Binding>,
    pub when: String,
    pub draft: Option<String>,
}

pub struct Keybindings {
    pub rules: Vec<Rule>,
    pub writable: bool,
    pub edit: Option<Edit>,
    pub saving: Option<u64>,
    pub error: Option<String>,
}

impl Default for Keybindings {
    fn default() -> Self {
        let mut keys = Self {
            rules: Vec::new(),
            writable: false,
            edit: None,
            saving: None,
            error: None,
        };
        keys.set(Vec::new());
        keys
    }
}

fn title_case(id: &str) -> String {
    id.split('.')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect::<String>()
            })
        })
        .collect::<Vec<_>>()
        .join(": ")
}

fn overlaps(left: &str, right: &str) -> bool {
    if left == "false" || right == "false" {
        return false;
    }
    let always = |when: &str| when.is_empty() || when == "true";
    always(left) || always(right) || left == right
}

/// The shortcut as the shared config spells it, from a key press: `mod` is Cmd on macOS and
/// Ctrl elsewhere, and a character is the one its key types without modifiers.
pub fn spec(key: &KeyEvent, base: Option<char>) -> Option<String> {
    let character = |c: char| {
        let c = base.unwrap_or(c).to_lowercase().next()?;
        Some(if c == ' ' {
            "space".to_owned()
        } else {
            c.to_string()
        })
    };
    let token = match &key.key {
        Key::Command(c) => character(*c)?,
        Key::Text(text) => {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => character(c)?,
                _ => return None,
            }
        }
        Key::Function(n) => format!("f{n}"),
        named => match named {
            Key::Enter => "enter",
            Key::Tab => "tab",
            Key::Escape => "esc",
            Key::Backspace => "backspace",
            Key::Delete => "delete",
            Key::Insert => "insert",
            Key::Home => "home",
            Key::End => "end",
            Key::PageUp => "pageup",
            Key::PageDown => "pagedown",
            Key::Up => "arrowup",
            Key::Down => "arrowdown",
            Key::Left => "arrowleft",
            Key::Right => "arrowright",
            _ => return None,
        }
        .to_owned(),
    };
    let m = key.mods;
    let mac = cfg!(target_os = "macos");
    let (primary, other) = if mac {
        (m.cmd || m.logo, m.ctrl)
    } else {
        (m.cmd || m.ctrl, m.logo)
    };
    let mut parts = Vec::new();
    if primary {
        parts.push("mod");
    }
    if other {
        parts.push(if mac { "ctrl" } else { "meta" });
    }
    if m.alt {
        parts.push("alt");
    }
    if m.shift {
        parts.push("shift");
    }
    parts.push(&token);
    Some(parts.join("+"))
}

impl Keybindings {
    fn set(&mut self, mut rules: Vec<Rule>) {
        for rule in &mut rules {
            rule.chord = rule.key.parse().ok();
            rule.native = Command::from_id(&rule.command);
        }
        for (command, key) in NATIVE_DEFAULTS {
            if !rules.iter().any(|rule| rule.native == Some(command)) {
                rules.push(Rule {
                    command: command.id().into(),
                    key: key.into(),
                    when: String::new(),
                    when_ast: None,
                    custom: false,
                    default: None,
                    chord: key.parse().ok(),
                    native: Some(command),
                });
            }
        }
        self.rules = rules;
    }

    /// The last rule bound to this key that applies here wins, as on the web.
    pub fn command(&self, key: &KeyEvent, tx: &Tx, context: &Context) -> Option<Command> {
        self.rules.iter().rev().find_map(|rule| {
            let command = rule.native?;
            let applies = rule
                .when_ast
                .as_ref()
                .is_none_or(|when| eval(when, Some(context)) == Some(true));
            (applies && rule.chord?.matches_tx(key, tx)).then_some(command)
        })
    }

    pub fn rule(&self, command: Command) -> Option<&Rule> {
        self.rules
            .iter()
            .rev()
            .find(|rule| rule.native == Some(command) && !rule.unassigned() && rule.shown())
    }

    pub fn label(&self, command: Command) -> Option<String> {
        self.rule(command)?.label()
    }

    /// The other commands this key would also run where both rules apply. `skip` is the rule of
    /// `command` being edited.
    pub fn conflicts(
        &self,
        command: Command,
        key: &str,
        when: &str,
        skip: Option<&Binding>,
    ) -> Vec<String> {
        let Ok(chord) = key.parse::<Chord>() else {
            return Vec::new();
        };
        let mut names: Vec<String> = self
            .rules
            .iter()
            .filter(|rule| rule.native != Some(command) || skip != Some(&rule.binding()))
            .filter(|rule| overlaps(when, &rule.when))
            .filter(|rule| {
                rule.chord
                    .is_some_and(|other| chord.same_keys(&other, KeyPlatform::current()))
            })
            .map(|rule| {
                rule.native
                    .map_or_else(|| title_case(&rule.command), |c| c.title().into())
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

fn request(command: Command, binding: &Binding, replace: Option<&Binding>) -> Value {
    let rule = |b: &Binding| {
        let mut value = json!({"command": command.id(), "key": b.key});
        if !b.when.is_empty() {
            value["when"] = json!(b.when);
        }
        value
    };
    let mut value = rule(binding);
    if let Some(replace) = replace {
        value["replace"] = rule(replace);
    }
    json!({"action": "keybindings", "request": value})
}

impl State {
    pub fn key_context(&self, tx: &Tx) -> Context {
        let focused = tx.focused().unwrap_or_default();
        let browser = self.tools.active == Some(Tool::Browser);
        Context {
            terminal_focus: focused.starts_with("terminal-screen-"),
            terminal_open: self.terminal.pane().is_some(),
            preview_focus: browser && tx.focus_within("browser"),
            preview_open: browser,
            right_panel_open: self.tools.active.is_some(),
            model_picker_open: self.panel == Panel::Models,
            editable_focus: tx.text_focused(),
            composer_focus: focused == "composer",
        }
    }

    pub fn bound_command(&self, key: &KeyEvent, tx: &Tx) -> Option<Command> {
        self.keybindings.command(key, tx, &self.key_context(tx))
    }

    /// Runs a shared command, in the window that owns it. False when it does not apply here.
    pub fn run_command(&mut self, command: Command, tx: &mut Tx) -> bool {
        let forward = if command.thread_scoped() {
            self.windows
                .child(&self.target)
                .filter(|_| self.panel == Panel::Closed)
        } else if matches!(
            command,
            Command::Palette | Command::Sidebar | Command::Usage
        ) {
            self.windows.main()
        } else {
            None
        };
        if let Some(window) = forward {
            window.open();
            window.focus();
            window.update(move |s, tx| {
                s.run_command(command, tx);
            });
            return true;
        }
        let project = self.project().is_some();
        let thread = self.thread().is_some();
        let browser = self.panel == Panel::Closed && self.tools.active == Some(Tool::Browser);
        match command {
            Command::Palette => {
                self.toggle(Panel::Palette);
                tx.focus("panel-field", false);
            }
            Command::Sidebar => self.toggle_sidebar(tx),
            Command::Terminal => self.toggle_terminal(tx),
            Command::TerminalNew => self.new_terminal(tx),
            Command::TerminalClose => self.close_terminal(tx),
            Command::TerminalSplit => self.split_terminal(false, tx),
            Command::TerminalSplitDown => self.split_terminal(true, tx),
            Command::TerminalPrevious => self.cycle_terminal(false, tx),
            Command::TerminalNext => self.cycle_terminal(true, tx),
            Command::Review if project => self.toggle_review(tx),
            Command::Files if project => self.show_files(Mode::Find, tx),
            Command::Search if project => self.show_files(Mode::Search, tx),
            Command::Tools if project => {
                if self.tools.active.is_some() {
                    self.hide_tools(tx);
                } else {
                    self.toggle_files(tx);
                }
            }
            Command::Maximize if self.tools.active.is_some() => {
                self.tools.maximized = !self.tools.maximized;
            }
            Command::NewThread => self.new_thread(self.target.project.clone(), tx),
            Command::Find => self.show_find(tx),
            Command::Models if project => {
                self.toggle(Panel::Models);
                tx.focus("panel-field", false);
            }
            Command::Branches if project => self.show_review(crate::review::Page::Branches, tx),
            Command::Preview if thread => self.toggle_browser(tx),
            Command::Reload if browser => {
                self.browser_input(json!({"type":"reload","ignoreCache":false}));
            }
            Command::Address if browser => {
                self.browser_sheet(crate::browser::Sheet::None);
                self.focus_address(tx);
            }
            Command::Popout if self.target.thread.is_some() => self.open_thread_window(tx),
            Command::CopyLink if thread => self.copy_thread_link(),
            Command::Usage => self.show_usage(),
            _ => return false,
        }
        true
    }

    /// A tooltip naming the shortcut that runs `command` here, when one does.
    pub fn hint(&self, title: &str, command: Command) -> String {
        match self.keybindings.label(command) {
            Some(chord) => format!("{title} ({chord})"),
            None => title.to_owned(),
        }
    }

    pub fn show_keybindings(&mut self) {
        self.close_panel();
        self.panel = Panel::Keybindings;
    }

    pub fn record_keybinding(&mut self, command: Command, rule: Option<Binding>, tx: &mut Tx) {
        if !self.keybindings.writable || self.keybindings.saving.is_some() {
            return;
        }
        // Giving an unassigned shortcut a key brings back its default condition, as on the web.
        let default = self
            .keybindings
            .rules
            .iter()
            .find(|r| r.native == Some(command) && Some(r.binding()) == rule)
            .and_then(|r| r.default.clone());
        let when = match &rule {
            Some(rule) if rule.when == "false" => default.map(|d| d.when).unwrap_or_default(),
            Some(rule) => rule.when.clone(),
            None => String::new(),
        };
        self.keybindings.error = None;
        self.keybindings.edit = Some(Edit {
            command,
            replace: rule,
            when,
            draft: None,
        });
        tx.focus("keybinding-recorder", false);
    }

    pub fn cancel_keybinding(&mut self) {
        if self.keybindings.saving.is_none() {
            self.keybindings.edit = None;
        }
    }

    /// Records the next press as the shortcut being edited; Escape alone cancels.
    pub fn keybinding_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(edit) = &mut self.keybindings.edit else {
            return false;
        };
        if self.keybindings.saving.is_some() {
            return true;
        }
        if key.mods.is_empty() && key.key == Key::Escape {
            self.keybindings.edit = None;
        } else if key.mods.is_empty() && key.key == Key::Enter && edit.draft.is_some() {
            self.save_keybinding();
        } else if let Some(spec) = spec(key, tx.key_base()) {
            edit.draft = Some(spec);
        }
        true
    }

    fn send_keybinding(&mut self, request: Value) {
        self.keybindings.error = None;
        self.keybindings.saving = self.command(request);
        if self.keybindings.saving.is_none() {
            self.keybindings.error = self.error.take();
        }
    }

    pub fn save_keybinding(&mut self) {
        let Some(edit) = &self.keybindings.edit else {
            return;
        };
        let Some(key) = edit.draft.clone() else {
            return;
        };
        let binding = Binding {
            key,
            when: edit.when.clone(),
        };
        let request = request(edit.command, &binding, edit.replace.as_ref());
        self.send_keybinding(request);
    }

    pub fn reset_keybinding(&mut self, command: Command, rule: Binding) {
        if !self.keybindings.writable || self.keybindings.saving.is_some() {
            return;
        }
        let Some(default) = self
            .keybindings
            .rules
            .iter()
            .find(|r| r.native == Some(command) && r.binding() == rule)
            .and_then(|r| r.default.clone())
        else {
            return;
        };
        self.send_keybinding(request(command, &default, Some(&rule)));
    }

    pub fn keybindings_observed(&mut self, observed: Observed) {
        let keys = &mut self.keybindings;
        keys.writable = observed.writable;
        keys.set(observed.rules);
        if !keys.writable && keys.saving.is_none() {
            keys.edit = None;
        }
        self.refresh_menu();
    }

    pub fn keybinding_reply(&mut self, reply: Reply) {
        let keys = &mut self.keybindings;
        if keys.saving != Some(reply.id) {
            return;
        }
        keys.saving = None;
        keys.error = reply.error;
        if let Some(rules) = reply.rules {
            keys.set(rules);
            keys.edit = None;
            self.refresh_menu();
        }
    }

    fn refresh_menu(&self) {
        if let Some(transport) = &self.transport {
            let _ = transport.app.set_menu(crate::shell::items(
                self.windows.detached(),
                &self.keybindings,
            ));
        }
    }
}
