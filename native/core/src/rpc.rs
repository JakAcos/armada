//! Effect RPC framing as T3 Code servers speak it over `/ws`: one JSON message per WebSocket text
//! frame. Streams send `Chunk`s that each need an `Ack` before the server sends more.

use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq)]
pub enum ServerFrame {
    Chunk {
        request_id: String,
        values: Vec<Value>,
    },
    Exit {
        request_id: String,
        exit: Exit,
    },
    /// The server failed every open request, or the ones listed.
    ProtocolError {
        request_ids: Option<Vec<String>>,
        message: String,
    },
    Defect {
        message: String,
    },
    Pong,
    Ping,
    /// A frame kind this client does not use. Still proof the socket is alive.
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Exit {
    Success(Value),
    Failure(String),
}

pub fn decode_server_frame(text: &str) -> Result<ServerFrame, serde_json::Error> {
    let frame: Value = serde_json::from_str(text)?;
    let request_id = || id_text(frame.get("requestId"));
    Ok(match frame.get("_tag").and_then(Value::as_str) {
        Some("Chunk") => ServerFrame::Chunk {
            request_id: request_id(),
            values: match frame.get("values") {
                Some(Value::Array(values)) => values.clone(),
                _ => Vec::new(),
            },
        },
        Some("Exit") => ServerFrame::Exit {
            request_id: request_id(),
            exit: decode_exit(frame.get("exit").unwrap_or(&Value::Null)),
        },
        Some("ClientProtocolError") => ServerFrame::ProtocolError {
            request_ids: frame
                .get("requestIds")
                .and_then(Value::as_array)
                .map(|ids| ids.iter().map(|id| id_text(Some(id))).collect()),
            message: describe(frame.get("error").unwrap_or(&Value::Null)),
        },
        Some("Defect") => ServerFrame::Defect {
            message: describe(frame.get("defect").unwrap_or(&Value::Null)),
        },
        Some("Pong") => ServerFrame::Pong,
        Some("Ping") => ServerFrame::Ping,
        _ => ServerFrame::Other,
    })
}

fn id_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn decode_exit(exit: &Value) -> Exit {
    if exit.get("_tag").and_then(Value::as_str) == Some("Success") {
        return Exit::Success(exit.get("value").cloned().unwrap_or(Value::Null));
    }
    let causes = exit.get("cause").and_then(Value::as_array);
    let message = causes
        .into_iter()
        .flatten()
        .find_map(|cause| match cause.get("_tag").and_then(Value::as_str) {
            Some("Fail") => Some(describe(cause.get("error").unwrap_or(&Value::Null))),
            Some("Die") => Some(describe(cause.get("defect").unwrap_or(&Value::Null))),
            Some("Interrupt") => Some("The request was interrupted.".to_owned()),
            _ => None,
        })
        .unwrap_or_else(|| "The request failed.".to_owned());
    Exit::Failure(message)
}

/// A readable line from an error value: its `message`, else its tag, else its JSON.
pub fn describe(error: &Value) -> String {
    if let Some(text) = error.as_str() {
        return text.to_owned();
    }
    for key in ["message", "detail", "reason"] {
        if let Some(text) = error.get(key).and_then(Value::as_str)
            && !text.trim().is_empty()
        {
            return text.to_owned();
        }
    }
    if let Some(tag) = error.get("_tag").and_then(Value::as_str) {
        return tag.to_owned();
    }
    error.to_string()
}

pub fn request(id: &str, tag: &str, payload: &Value) -> String {
    json!({ "_tag": "Request", "id": id, "tag": tag, "payload": payload, "headers": [] })
        .to_string()
}

pub fn ack(request_id: &str) -> String {
    json!({ "_tag": "Ack", "requestId": request_id }).to_string()
}

pub fn interrupt(request_id: &str) -> String {
    json!({ "_tag": "Interrupt", "requestId": request_id, "interruptors": [] }).to_string()
}

pub fn ping() -> String {
    json!({ "_tag": "Ping" }).to_string()
}

pub fn pong() -> String {
    json!({ "_tag": "Pong" }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_exit_failures_to_their_message() {
        let frame = r#"{"_tag":"Exit","requestId":"7","exit":{"_tag":"Failure","cause":[{"_tag":"Fail","error":{"_tag":"OrchestrationV2DispatchCommandError","message":"Thread is archived."}}]}}"#;
        assert_eq!(
            decode_server_frame(frame).unwrap(),
            ServerFrame::Exit {
                request_id: "7".into(),
                exit: Exit::Failure("Thread is archived.".into())
            }
        );
    }

    #[test]
    fn numeric_request_ids_match_string_ones() {
        let frame = r#"{"_tag":"Chunk","requestId":3,"values":[{"kind":"synchronized"}]}"#;
        let ServerFrame::Chunk { request_id, values } = decode_server_frame(frame).unwrap() else {
            panic!("not a chunk");
        };
        assert_eq!(request_id, "3");
        assert_eq!(values.len(), 1);
    }
}
