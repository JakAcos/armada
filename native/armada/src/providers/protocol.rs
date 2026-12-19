use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
pub struct Driver {
    pub id: String,
    pub label: String,
}
#[derive(Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}
#[derive(Deserialize)]
pub struct Field {
    pub key: String,
    pub control: String,
    pub label: String,
    pub description: Option<String>,
    pub placeholder: Option<String>,
    pub options: Option<Vec<Choice>>,
    pub secret: bool,
    pub configured: bool,
    pub locked: bool,
    pub value: Option<Value>,
}
impl Field {
    pub fn text(&self) -> &str {
        self.value
            .as_ref()
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
    pub fn summary(&self) -> &str {
        if self.secret {
            return if self.configured { "Saved" } else { "Not set" };
        }
        match self.value.as_ref() {
            Some(Value::Bool(true)) => "On",
            Some(Value::Bool(false)) => "Off",
            _ => self
                .options
                .iter()
                .flatten()
                .find(|c| c.value == self.text())
                .map_or_else(
                    || {
                        if self.text().is_empty() {
                            "Default"
                        } else {
                            self.text()
                        }
                    },
                    |c| c.label.as_str(),
                ),
        }
    }
}

#[derive(Deserialize)]
pub struct Variable {
    pub key: String,
    pub secret: bool,
    pub locked: bool,
    pub value: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub driver: String,
    pub name: String,
    pub label: Option<String>,
    pub color: Option<String>,
    pub driver_name: String,
    pub editable: bool,
    pub is_default: bool,
    pub changed: bool,
    pub usage: Option<String>,
    pub enabled: bool,
    pub allowed: bool,
    pub whole_environment: bool,
    pub fields: Vec<Field>,
    pub variables: Vec<Variable>,
    pub installed: bool,
    pub version: Option<String>,
    pub status: String,
    pub message: Option<String>,
    pub account: Option<String>,
    pub auth: Option<String>,
    pub can_logout: bool,
    pub can_auth: bool,
    pub can_install: bool,
    pub can_update: bool,
    pub latest: Option<String>,
    pub updating: bool,
    pub update_message: Option<String>,
    pub model_count: usize,
}
impl Entry {
    pub fn status(&self) -> &str {
        if !self.allowed {
            return "Managed";
        }
        if !self.enabled {
            return "Disabled";
        }
        if self.updating {
            return "Updating";
        }
        if !self.installed {
            return "Not installed";
        }
        match self.status.as_str() {
            "ready" => "Ready",
            "disabled" => "Disabled",
            "warning" => "Needs attention",
            _ => "Unavailable",
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub writable: bool,
    pub project_access: bool,
    pub refresh: bool,
    pub organization: Option<String>,
    pub drivers: Vec<Driver>,
    pub entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Method {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub account_email: Option<String>,
    #[serde(default)]
    pub can_remove: bool,
}
#[derive(Deserialize, PartialEq, Eq)]
pub struct Credential {
    pub name: String,
    pub label: String,
    pub secret: bool,
}
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Interaction {
    Browser {
        id: String,
        url: String,
        requires_consent: bool,
        origin: Option<String>,
        #[serde(default)]
        accepts_callback: bool,
        callback_kind: Option<String>,
    },
    DeviceCode {
        id: String,
        url: String,
        user_code: String,
    },
    Terminal {
        id: String,
        output: String,
        output_offset: Option<usize>,
    },
    Credentials {
        id: String,
        fields: Vec<Credential>,
    },
}
impl Interaction {
    pub fn id(&self) -> &str {
        match self {
            Self::Browser { id, .. }
            | Self::DeviceCode { id, .. }
            | Self::Terminal { id, .. }
            | Self::Credentials { id, .. } => id,
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Auth {
    pub instance_id: String,
    pub phase: String,
    pub flow_id: Option<String>,
    pub authorization_url: Option<String>,
    pub message: Option<String>,
    #[serde(default)]
    pub methods: Vec<Method>,
    pub interaction: Option<Interaction>,
}
impl Auth {
    pub fn active(&self) -> bool {
        matches!(self.phase.as_str(), "starting" | "waiting" | "verifying")
    }
    pub fn same_form(&self, next: &Self) -> bool {
        if self.step() != next.step() {
            return false;
        }
        match (&self.interaction, &next.interaction) {
            (
                Some(Interaction::Credentials { fields: a, .. }),
                Some(Interaction::Credentials { fields: b, .. }),
            ) => a == b,
            (Some(a), Some(b)) => std::mem::discriminant(a) == std::mem::discriminant(b),
            (None, None) => true,
            _ => false,
        }
    }
    fn step(&self) -> (Option<&str>, Option<&str>) {
        (
            self.flow_id.as_deref(),
            self.interaction.as_ref().map(Interaction::id),
        )
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Install {
    pub phase: String,
    pub operation_id: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub installed_version: Option<String>,
    pub source: Option<String>,
    pub can_remove: bool,
    pub message: Option<String>,
}
#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    pub data: Option<Snapshot>,
    pub auth: Option<Auth>,
    pub install: Option<Install>,
    pub created: Option<String>,
    pub error: Option<String>,
}
