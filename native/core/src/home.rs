//! The home screen: bots first, then every other thread grouped by project.

use std::collections::{HashMap, HashSet};

use crate::bots::{BotFile, group_id};
use crate::shell::{RowStatus, ShellState, ThreadShell};

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ThreadRow {
    pub id: String,
    pub title: String,
    pub project_title: String,
    pub status: RowStatus,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BotRow {
    pub id: String,
    pub name: String,
    pub project_id: String,
    pub thread_id: String,
    /// False when the chat thread is archived or deleted.
    pub chat_ready: bool,
    /// The chat's own status.
    pub status: RowStatus,
    pub updated_at_ms: i64,
    /// Newest first.
    pub work: Vec<ThreadRow>,
    pub working_count: u32,
    pub attention_count: u32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ProjectSection {
    pub id: String,
    pub title: String,
    pub threads: Vec<ThreadRow>,
}

/// Bot files keyed by the project that holds them.
pub type BotsByProject = HashMap<String, BotFile>;

pub fn row(shell: &ShellState, thread: &ThreadShell) -> ThreadRow {
    ThreadRow {
        id: thread.id.clone(),
        title: thread.title.clone(),
        project_title: shell
            .projects
            .get(&thread.project_id)
            .map(|project| project.title.clone())
            .unwrap_or_default(),
        status: thread.row_status(),
        updated_at_ms: thread.updated_ms(),
    }
}

pub fn bot_rows(shell: &ShellState, bots: &BotsByProject) -> Vec<BotRow> {
    let mut rows: Vec<BotRow> = bots
        .iter()
        .filter(|(project_id, _)| {
            shell
                .projects
                .get(*project_id)
                .is_some_and(|project| project.archived_at.is_none())
        })
        .map(|(project_id, bot)| bot_row(shell, project_id, bot))
        .collect();
    rows.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    rows
}

pub fn bot_row(shell: &ShellState, project_id: &str, bot: &BotFile) -> BotRow {
    let chat = shell
        .threads
        .get(&bot.thread_id)
        .filter(|thread| thread.is_listed());
    let mut work: Vec<ThreadRow> = work_threads(shell, bot)
        .map(|thread| row(shell, thread))
        .collect();
    work.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms).then(a.id.cmp(&b.id)));
    let count = |status| work.iter().filter(|row| row.status == status).count() as u32;
    let attention_count = count(RowStatus::Attention);
    let chat_status = chat.map(ThreadShell::row_status).unwrap_or(RowStatus::Idle);
    BotRow {
        id: bot.id.clone(),
        name: bot.name.clone(),
        project_id: project_id.to_owned(),
        thread_id: bot.thread_id.clone(),
        chat_ready: chat.is_some(),
        // A request waiting in any work thread is the one thing home must not hide.
        status: if attention_count > 0 {
            RowStatus::Attention
        } else {
            chat_status
        },
        updated_at_ms: chat.map(ThreadShell::updated_ms).unwrap_or(0),
        working_count: count(RowStatus::Working),
        attention_count,
        work,
    }
}

/// Listed threads in the bot's group other than its chat, on this server.
fn work_threads<'a>(
    shell: &'a ShellState,
    bot: &'a BotFile,
) -> impl Iterator<Item = &'a ThreadShell> {
    let group = group_id(&bot.id);
    shell.threads.values().filter(move |thread| {
        thread.is_listed()
            && thread.id != bot.thread_id
            && thread.group.as_ref().is_some_and(|g| g.id == group)
    })
}

/// Threads that are not a bot's chat or work, by project, most recently active project first.
pub fn project_sections(shell: &ShellState, bots: &BotsByProject) -> Vec<ProjectSection> {
    let bot_groups: HashSet<String> = bots.values().map(|bot| group_id(&bot.id)).collect();
    let bot_chats: HashSet<&str> = bots.values().map(|bot| bot.thread_id.as_str()).collect();
    let mut by_project: HashMap<&str, Vec<ThreadRow>> = HashMap::new();
    for thread in shell.threads.values() {
        let belongs_to_bot = bots.contains_key(&thread.project_id)
            || bot_chats.contains(thread.id.as_str())
            || thread
                .group
                .as_ref()
                .is_some_and(|group| bot_groups.contains(&group.id));
        if thread.is_listed() && !belongs_to_bot {
            by_project
                .entry(&thread.project_id)
                .or_default()
                .push(row(shell, thread));
        }
    }
    let mut sections: Vec<ProjectSection> = shell
        .listed_projects()
        .filter_map(|project| {
            let mut threads = by_project.remove(project.id.as_str())?;
            threads.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms).then(a.id.cmp(&b.id)));
            Some(ProjectSection {
                id: project.id.clone(),
                title: project.title.clone(),
                threads,
            })
        })
        .collect();
    sections.sort_by(|a, b| {
        let newest =
            |section: &ProjectSection| section.threads.first().map_or(0, |t| t.updated_at_ms);
        newest(b).cmp(&newest(a)).then(a.title.cmp(&b.title))
    });
    sections
}
