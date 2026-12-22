//! A bot is an ordinary project whose folder holds `.armada/bot.json` (see
//! `apps/desktop/src/rune/botFile.ts`). Nothing on the server knows bots, so this module only reads
//! that file and checks it the way the desktop's schema does.

use serde_json::Value;

pub const BOT_FILE: &str = ".armada/bot.json";

#[derive(Debug, Clone, PartialEq)]
pub struct BotFile {
    pub id: String,
    pub name: String,
    pub thread_id: String,
    pub instructions: String,
}

/// The group the bot's chat is in. Work threads the bot launches join it.
pub fn group_id(bot_id: &str) -> String {
    format!("bot-{bot_id}")
}

/// `None` unless the text is a version 1 bot that the desktop app would also accept.
pub fn decode_bot(contents: &str) -> Option<BotFile> {
    let value: Value = serde_json::from_str(contents).ok()?;
    if value.get("version")?.as_u64()? != 1 {
        return None;
    }
    let id = trimmed(value.get("id")?)?;
    let valid_id = id.len() <= 60
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    let name = trimmed(value.get("name")?)?;
    let thread_id = trimmed(value.get("threadId")?)?;
    let instructions = value.get("instructions")?.as_str()?.to_owned();
    if !valid_id || name.chars().count() > 80 {
        return None;
    }
    for project in value.get("projects")?.as_array()? {
        trimmed(project.get("title")?)?;
        let repository = project.get("repository")?;
        if !repository.is_null() {
            trimmed(repository)?;
        }
        for place in project.get("places")?.as_array()? {
            trimmed(place.get("environmentId")?)?;
            trimmed(place.get("projectId")?)?;
        }
    }
    for machine in value.get("machines")?.as_array()? {
        trimmed(machine.get("environmentId")?)?;
        machine.get("name")?.as_str()?;
    }
    Some(BotFile {
        id,
        name,
        thread_id,
        instructions,
    })
}

fn trimmed(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOT: &str = r#"{"version":1,"id":"atlas","name":"Atlas","threadId":"thread:1","instructions":"","projects":[{"title":"Website","repository":null,"places":[]}],"machines":[{"environmentId":"env-1","name":"home"}]}"#;

    #[test]
    fn accepts_a_bot_file() {
        let bot = decode_bot(BOT).unwrap();
        assert_eq!(bot.id, "atlas");
        assert_eq!(group_id(&bot.id), "bot-atlas");
    }

    #[test]
    fn rejects_what_the_desktop_schema_rejects() {
        for broken in [
            BOT.replace(r#""version":1"#, r#""version":2"#),
            BOT.replace(r#""id":"atlas""#, r#""id":"at las""#),
            BOT.replace(r#""name":"Atlas""#, r#""name":"  ""#),
            BOT.replace(
                r#""machines":[{"environmentId":"env-1","name":"home"}]"#,
                r#""machines":{}"#,
            ),
            BOT.replace(r#""repository":null"#, r#""repository":"""#),
            "not json".to_owned(),
        ] {
            assert_eq!(decode_bot(&broken), None, "{broken}");
        }
    }
}
