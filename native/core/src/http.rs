//! The HTTP half of a connection: where a pairing link points, trading its one-time code for a
//! session token, and minting the short-lived ticket a WebSocket connects with.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

pub const ORCHESTRATION_PROTOCOL: u64 = 2;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// What the app keeps (in the Keychain on iOS) to reconnect after a relaunch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credential {
    pub http_base_url: String,
    pub token: String,
    pub environment_id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PairingTarget {
    pub http_base_url: Url,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnvironmentInfo {
    pub environment_id: String,
    pub label: String,
    pub protocol: Option<u64>,
    pub thread_stop: bool,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum HttpError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Unreachable(String),
    /// The credential is unknown, used up, expired or revoked.
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    Incompatible(String),
    #[error("The server answered {0}.")]
    Status(u16),
}

/// Reads a pasted pairing link (`https://host/pair#token=CODE`, or the hosted form with
/// `?host=`), or a host and code typed separately. Mirrors `packages/shared/src/remote.ts`.
pub fn parse_pairing(link: &str, host: &str, code: &str) -> Result<PairingTarget, HttpError> {
    let link = link.trim();
    if !link.is_empty() {
        let url = Url::parse(link)
            .map_err(|_| HttpError::Invalid("That is not a pairing link.".into()))?;
        let token = fragment_param(&url, "token")
            .or_else(|| query_param(&url, "token"))
            .unwrap_or_default();
        if token.is_empty() {
            return Err(HttpError::Invalid(
                "The link has no pairing code in it.".into(),
            ));
        }
        let base = match query_param(&url, "host").filter(|host| !host.is_empty()) {
            Some(hosted) => normalize_host(&hosted)?,
            None => base_url(url)?,
        };
        return Ok(PairingTarget {
            http_base_url: base,
            code: token,
        });
    }
    let code = code.trim();
    if host.trim().is_empty() {
        return Err(HttpError::Invalid(
            "Enter the server address or paste a pairing link.".into(),
        ));
    }
    if code.is_empty() {
        return Err(HttpError::Invalid("Enter the pairing code.".into()));
    }
    Ok(PairingTarget {
        http_base_url: normalize_host(host)?,
        code: code.to_owned(),
    })
}

fn normalize_host(host: &str) -> Result<Url, HttpError> {
    let host = host.trim().trim_start_matches('/');
    let has_scheme = host
        .split_once("://")
        .is_some_and(|(scheme, _)| !scheme.is_empty() && scheme.chars().all(char::is_alphanumeric));
    let text = if has_scheme {
        host.to_owned()
    } else {
        format!("https://{host}")
    };
    let url =
        Url::parse(&text).map_err(|_| HttpError::Invalid("That address is not valid.".into()))?;
    base_url(url)
}

fn base_url(mut url: Url) -> Result<Url, HttpError> {
    let scheme = match url.scheme() {
        "http" | "ws" => "http",
        "https" | "wss" => "https",
        other => {
            return Err(HttpError::Invalid(format!(
                "Links starting with {other}: are not supported."
            )));
        }
    };
    url.set_scheme(scheme)
        .map_err(|_| HttpError::Invalid("That address is not valid.".into()))?;
    if url.host_str().is_none_or(str::is_empty) {
        return Err(HttpError::Invalid("That address has no host.".into()));
    }
    url.set_path("/");
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

fn fragment_param(url: &Url, key: &str) -> Option<String> {
    let fragment = url.fragment()?;
    url::form_urlencoded::parse(fragment.as_bytes())
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn query_param(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

pub fn socket_url(http_base_url: &str, ticket: &str) -> Result<Url, HttpError> {
    let mut url =
        Url::parse(http_base_url).map_err(|error| HttpError::Invalid(error.to_string()))?;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme)
        .map_err(|_| HttpError::Invalid("Bad server address.".into()))?;
    url.set_path("/ws");
    url.query_pairs_mut()
        .append_pair("orchestrationProtocol", &ORCHESTRATION_PROTOCOL.to_string())
        .append_pair("wsTicket", ticket);
    Ok(url)
}

pub fn client(tls: Arc<rustls::ClientConfig>) -> reqwest::Client {
    reqwest::Client::builder()
        .tls_backend_preconfigured((*tls).clone())
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(REQUEST_TIMEOUT)
        .build()
        .expect("the HTTP client always builds with a preconfigured TLS config")
}

fn endpoint(base: &str, path: &str) -> Result<Url, HttpError> {
    Url::parse(base)
        .and_then(|base| base.join(path))
        .map_err(|error| HttpError::Invalid(error.to_string()))
}

fn transport_error(error: reqwest::Error) -> HttpError {
    if error.is_timeout() {
        HttpError::Unreachable("The server did not answer in time.".into())
    } else if error.is_connect() {
        HttpError::Unreachable("Could not reach the server.".into())
    } else {
        HttpError::Unreachable(format!("The connection failed: {error}"))
    }
}

pub async fn fetch_environment(
    http: &reqwest::Client,
    base: &str,
) -> Result<EnvironmentInfo, HttpError> {
    let response = http
        .get(endpoint(base, "/.well-known/t3/environment")?)
        .send()
        .await
        .map_err(transport_error)?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(HttpError::Status(status));
    }
    let body: Value = response.json_value().await?;
    environment_info(&body)
        .ok_or_else(|| HttpError::Invalid("That is not a T3 Code server.".into()))
}

pub fn environment_info(body: &Value) -> Option<EnvironmentInfo> {
    Some(EnvironmentInfo {
        environment_id: body.get("environmentId")?.as_str()?.to_owned(),
        label: body
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("T3 Code")
            .to_owned(),
        protocol: body
            .get("orchestrationProtocolVersion")
            .and_then(Value::as_u64),
        thread_stop: body
            .pointer("/capabilities/threadStop")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// Spends the one-time pairing code for a bearer session token (30 days on current servers).
pub async fn exchange_code(
    http: &reqwest::Client,
    base: &str,
    code: &str,
    device_label: &str,
) -> Result<String, HttpError> {
    let mut form = vec![
        (
            "grant_type",
            "urn:ietf:params:oauth:grant-type:token-exchange",
        ),
        ("subject_token", code),
        (
            "subject_token_type",
            "urn:t3:params:oauth:token-type:environment-bootstrap",
        ),
        (
            "requested_token_type",
            "urn:ietf:params:oauth:token-type:access_token",
        ),
        ("client_device_type", "mobile"),
        ("client_os", "ios"),
    ];
    if !device_label.trim().is_empty() {
        form.push(("client_label", device_label.trim()));
    }
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form)
        .finish();
    let response = http
        .post(endpoint(base, "/oauth/token")?)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(transport_error)?;
    match response.status().as_u16() {
        200 => {}
        400 | 401 | 403 => {
            return Err(HttpError::Unauthorized(
                "The server did not accept that pairing code. It may be used up or expired; make a new one.".into(),
            ));
        }
        status => return Err(HttpError::Status(status)),
    }
    let body: Value = response.json_value().await?;
    if body.get("token_type").and_then(Value::as_str) != Some("Bearer") {
        return Err(HttpError::Invalid(
            "The server issued a kind of token this app cannot use.".into(),
        ));
    }
    body.get("access_token")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| HttpError::Invalid("The server sent no token.".into()))
}

/// A ticket for one WebSocket upgrade, so the long-lived token never appears in a URL.
pub async fn websocket_ticket(
    http: &reqwest::Client,
    credential: &Credential,
) -> Result<String, HttpError> {
    let mut path = "/api/auth/websocket-ticket/rpc";
    loop {
        let response = http
            .post(endpoint(&credential.http_base_url, path)?)
            .bearer_auth(&credential.token)
            .send()
            .await
            .map_err(transport_error)?;
        match response.status().as_u16() {
            200 => {
                let body: Value = response.json_value().await?;
                return body
                    .get("ticket")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| HttpError::Invalid("The server sent no ticket.".into()));
            }
            // Servers older than ticket audiences only have the bare path.
            404 if path.ends_with("/rpc") => path = "/api/auth/websocket-ticket",
            401 | 403 => {
                return Err(HttpError::Unauthorized(
                    "This device is no longer signed in to the server. Pair it again.".into(),
                ));
            }
            status => return Err(HttpError::Status(status)),
        }
    }
}

trait JsonValue {
    async fn json_value(self) -> Result<Value, HttpError>;
}

impl JsonValue for reqwest::Response {
    async fn json_value(self) -> Result<Value, HttpError> {
        let bytes = self.bytes().await.map_err(transport_error)?;
        serde_json::from_slice(&bytes).map_err(|_| {
            HttpError::Invalid("The server sent something this app cannot read.".into())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_pairing_form() {
        let direct = parse_pairing("http://100.1.2.3:3773/pair#token=ABC123", "", "").unwrap();
        assert_eq!(direct.http_base_url.as_str(), "http://100.1.2.3:3773/");
        assert_eq!(direct.code, "ABC123");

        let query = parse_pairing("https://box.tail.ts.net/pair?token=XYZ", "", "").unwrap();
        assert_eq!(query.http_base_url.as_str(), "https://box.tail.ts.net/");

        let hosted = parse_pairing(
            "https://app.t3.codes/pair?host=100.1.2.3:3773#token=Q1",
            "",
            "",
        )
        .unwrap();
        assert_eq!(hosted.http_base_url.as_str(), "https://100.1.2.3:3773/");
        assert_eq!(
            crate::pairing_link_host("https://app.t3.codes/pair?host=box.example#token=Q1".into()),
            Some("box.example".into())
        );

        let typed = parse_pairing("", "http://127.0.0.1:3791", " CODE ").unwrap();
        assert_eq!(typed.http_base_url.as_str(), "http://127.0.0.1:3791/");
        assert_eq!(typed.code, "CODE");

        let bare_host = parse_pairing("", "mac.tail.ts.net", "C").unwrap();
        assert_eq!(bare_host.http_base_url.as_str(), "https://mac.tail.ts.net/");
    }

    #[test]
    fn rejects_unusable_input() {
        assert!(parse_pairing("http://host/pair", "", "").is_err());
        assert!(parse_pairing("ftp://host/pair#token=A", "", "").is_err());
        assert!(parse_pairing("", "", "CODE").is_err());
        assert!(parse_pairing("", "host", "").is_err());
    }

    #[test]
    fn socket_url_follows_the_http_scheme() {
        let url = socket_url("https://box.example/", "t k").unwrap();
        assert_eq!(
            url.as_str(),
            "wss://box.example/ws?orchestrationProtocol=2&wsTicket=t+k"
        );
    }

    #[test]
    fn reads_a_real_environment_descriptor() {
        let body: Value =
            serde_json::from_str(include_str!("../tests/fixtures/environment.json")).unwrap();
        let info = environment_info(&body).unwrap();
        assert_eq!(info.label, "studio");
        assert_eq!(info.protocol, Some(ORCHESTRATION_PROTOCOL));
        assert!(info.thread_stop);
    }
}
