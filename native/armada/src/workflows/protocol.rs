use serde::Deserialize;

#[derive(Deserialize, Default)]
pub struct Access {
    pub enabled: bool,
    pub kept: u32,
    pub configure: bool,
    pub answer: bool,
    pub resume: bool,
    pub cancel: bool,
    pub save: bool,
    pub remove: bool,
}

#[derive(Deserialize)]
pub struct List {
    pub runs: Vec<Row>,
    pub questions: Vec<Waiting>,
    pub skipped: usize,
    pub unlisted: Option<Unlisted>,
    pub definitions: Vec<Definition>,
    pub problem: Option<String>,
}

#[derive(Deserialize)]
pub struct Unlisted {
    pub runs: usize,
    pub questions: usize,
}

#[derive(Deserialize)]
pub struct Definition {
    pub name: String,
    pub version: u64,
    pub triggers: Vec<String>,
}

#[derive(Deserialize)]
pub struct Row {
    #[serde(flatten)]
    pub heading: Heading,
    pub word: String,
    pub tone: String,
    pub now: String,
    pub ask: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub key: String,
    pub run_id: String,
    pub title: String,
    pub context: String,
    pub kind: String,
    pub workflow: String,
    pub tags: Vec<String>,
    pub asked_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heading {
    pub run_id: String,
    pub title: String,
    pub workflow: String,
    pub status: String,
    pub updated_at: String,
    pub tags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    #[serde(flatten)]
    pub heading: Heading,
    pub parent: Option<String>,
    pub retired: bool,
    pub ended: bool,
    pub detail: Option<String>,
    pub started_at: String,
    pub resumes_at: Option<String>,
    pub lines: Vec<String>,
    pub children: Vec<Heading>,
    pub questions: Vec<Question>,
    pub steps: Vec<Step>,
    pub references: Vec<Reference>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub key: String,
    pub name: String,
    pub title: String,
    pub body: Option<String>,
    pub kind: Option<String>,
    pub asked_at: String,
    pub thread: Option<ThreadRef>,
    pub links: Vec<Link>,
    pub choices: Vec<Choice>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub value: String,
    pub description: Option<String>,
    pub require_reason: bool,
}

#[derive(Deserialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ThreadRef {
    pub thread_id: String,
    pub url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub label: String,
    pub kind: String,
    pub title: String,
    pub url: Option<String>,
    pub thread_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub name: String,
    pub kind: String,
    pub status: String,
    pub detail: Option<String>,
    pub attempts: u32,
    pub ahead: Option<u32>,
    pub thread: Option<ThreadRef>,
    pub parallel: bool,
    pub child: Option<Heading>,
    pub lines: Vec<String>,
    pub said: Option<String>,
    pub started_at: String,
}

#[derive(Deserialize)]
pub struct Files {
    pub directory: String,
    pub single: bool,
    pub files: Vec<File>,
    pub problems: Vec<Problem>,
}

#[derive(Deserialize)]
pub struct File {
    pub name: String,
    pub source: Option<String>,
    pub workflows: Vec<String>,
    pub problems: Vec<Problem>,
}

#[derive(Deserialize)]
pub struct Problem {
    pub message: String,
    pub file: Option<String>,
    pub line: Option<usize>,
}

impl Problem {
    pub fn describe(&self) -> String {
        let location = self.file.as_deref().unwrap_or("Workflow");
        match self.line {
            Some(line) => format!("{location} · line {line}  {}", self.message),
            None => format!("{location}  {}", self.message),
        }
    }
}

#[derive(Deserialize)]
pub struct Write {
    pub changed: bool,
    pub problems: Vec<Problem>,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    pub access: Option<Access>,
    pub list: Option<List>,
    pub detail: Option<Run>,
    pub files: Option<Files>,
    pub write: Option<Write>,
    pub ok: Option<bool>,
    pub error: Option<String>,
}
