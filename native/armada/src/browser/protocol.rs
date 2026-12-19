use serde::Deserialize;

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub tab_id: String,
    pub nav_status: Navigation,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub viewport: Option<Viewport>,
    pub zoom_factor: Option<f32>,
    pub color_scheme: Option<String>,
    pub opener_tab_id: Option<String>,
    pub reveal: Option<bool>,
    pub reveal_request: Option<Reveal>,
}

#[derive(Deserialize, Clone)]
pub struct Reveal {
    pub id: String,
    pub force: bool,
}

#[derive(Deserialize, Clone)]
pub struct Navigation {
    #[serde(rename = "_tag")]
    pub status: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    pub description: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct Viewport {
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tabs {
    pub thread_id: String,
    pub available: bool,
    pub loaded: bool,
    pub allowed: bool,
    pub tabs: Vec<Tab>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dialog {
    #[serde(rename = "type")]
    pub kind: String,
    pub message: String,
    pub default_value: String,
    pub auth_challenge_id: Option<String>,
    pub dialog_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Control {
    pub can_operate: bool,
    pub controller: String,
    pub dialog: Option<Dialog>,
}

#[derive(Deserialize)]
pub struct Choice {
    pub label: String,
    pub disabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Menu {
    pub id: String,
    pub options: Vec<Choice>,
    pub selected_index: i32,
}

#[derive(Deserialize)]
pub struct Chooser {
    pub id: u64,
    pub multiple: bool,
    pub accept: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub download_id: u64,
    pub file_name: String,
    pub size_bytes: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub url: String,
    pub process_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Update {
    Opened {
        tab: Box<Tab>,
    },
    Closed {
        tab_id: String,
    },
    Updated,
    Inspection {
        request_id: u64,
        target: Option<Box<super::markup::Element>>,
    },
    Servers {
        servers: Vec<Server>,
    },
    Connected {
        connected: bool,
    },
    Viewport {
        width: u32,
        height: u32,
    },
    Control(Control),
    Popup {
        tab_id: String,
    },
    Pointer {
        x: f32,
        y: f32,
        phase: String,
    },
    Clipboard {
        text: String,
    },
    Select {
        menu: Option<Menu>,
    },
    Chooser {
        chooser: Option<Chooser>,
    },
    Download(Download),
    Uploaded,
    Saved {
        download_id: u64,
    },
    Error {
        message: String,
    },
    Setup {
        command: String,
    },
    Gone,
    Unauthorized,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    pub event: Update,
}

#[derive(Deserialize)]
pub struct Frame {
    pub id: u64,
    pub sequence: u64,
    pub data: String,
}
