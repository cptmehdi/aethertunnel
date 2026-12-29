//! Firefox VPN engine bridge for Android.
//!
//! Firefox mode runs Arman VPN's Go core in-process through the gomobile
//! library (`mobile.Mobile`, wrapped by `Bridge.java`) and talks to its private
//! loopback dashboard API. The Java VPN service carries the phone's traffic to
//! the core's tun2socks listener with hev-socks5-tunnel.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};

use crate::settings::Settings;

pub const API_TOKEN_FILE: &str = "local-api.token";

/// A location entry of the core's server list (`GET /api/locations`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FxLocation {
    pub code: String,
    pub name: String,
}

/// One Firefox Account stored by the core (`GET /api/accounts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInfo {
    pub email: String,
    pub status: String,
    pub enabled: bool,
    pub active: bool,
}

impl AccountInfo {
    pub fn needs_sign_in(&self) -> bool {
        self.status == "reauth_required"
    }
}

/// One Firefox Account sign-in session (`/api/signin`). `step` is `working`
/// while the core talks to Mozilla, `need_*` while it waits for an answer
/// (a code, a CAPTCHA or the emailed link) and `done`, `failed` or
/// `cancelled` at the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInView {
    pub id: String,
    pub email: String,
    pub step: String,
    pub message: String,
    pub error: String,
    pub error_code: String,
    pub captcha: String,
    pub account_id: String,
}

impl SignInView {
    pub fn from_value(value: &Value) -> SignInView {
        let text = |key: &str| value[key].as_str().unwrap_or("").to_string();
        SignInView {
            id: text("id"),
            email: text("email"),
            step: text("step"),
            message: text("message"),
            error: text("error"),
            error_code: text("error_code"),
            captcha: text("captcha"),
            account_id: text("account_id"),
        }
    }

    /// True once the sign-in ended, well or badly.
    pub fn finished(&self) -> bool {
        matches!(self.step.as_str(), "done" | "failed" | "cancelled")
    }

    /// True while the core waits for an answer from the person.
    pub fn needs_input(&self) -> bool {
        self.step.starts_with("need_")
    }
}

/// Messages from background Firefox helpers (the location list fetch and
/// the sign-in requests).
#[derive(Clone, Debug)]
pub enum FxEvent {
    Locations(Result<Vec<FxLocation>, String>),
    SignIn {
        seq: u64,
        result: Result<SignInView, String>,
    },
}

/// The local API token written by the core when it starts.
pub fn read_token(data_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(data_dir.join(API_TOKEN_FILE)).ok()?;
    let token = text.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

fn ensure_object<'a>(
    root: &'a mut serde_json::Map<String, Value>,
    key: &str,
) -> &'a mut serde_json::Map<String, Value> {
    let entry = root.entry(key).or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    entry.as_object_mut().expect("object")
}

/// Applies the app's Firefox settings to a full core config (`GET
/// /api/settings` -> `config`) before sending it back with `PUT /api/settings`.
/// Location, transport, IP version, the direct-bypass region and the WARP
/// engine settings live here; everything else in the core's config (accounts,
/// DNS, ...) stays.
pub fn apply_to_config(
    config: &mut Value,
    settings: &Settings,
    warp_available: bool,
) -> Result<(), String> {
    if !config.is_object() {
        return Err("The Firefox engine returned an unexpected settings file.".into());
    }
    let root = config.as_object_mut().expect("object");

    let proxy = ensure_object(root, "proxy");
    let country = settings.firefox_country.trim();
    let country = if country.is_empty() || country.eq_ignore_ascii_case("fastest") {
        country.to_ascii_lowercase()
    } else {
        country.to_ascii_uppercase()
    };
    proxy.insert("country".into(), json!(country));
    proxy.insert("server".into(), json!(""));
    proxy.insert("transport".into(), json!(settings.firefox_transport.arg()));
    proxy.insert("ip_version".into(), json!(settings.firefox_ip.arg()));

    // Mozilla's proxy carries TCP only on 80, 443, 8080 and 8443, and UDP
    // only on 80, 443, 3478, 8080, 8443 and 49152-65534. Online games use
    // their own ports (27015, 7777, 19132, ...); the port router sends those
    // ports direct, never through WARP, because WARP is blocked or unstable
    // on the networks Firefox mode is built for. Mozilla is reached directly
    // first, like the standalone Arman VPN app: WARP is only used as the
    // core's automatic fallback when the direct route fails, never forced
    // from the start, so networks that block WARP still connect.
    let network = ensure_object(root, "network");
    network.insert("warp_enabled".into(), json!(warp_available));
    network.insert("warp_always".into(), json!(false));
    network.insert("warp_only".into(), json!(false));

    let routing = ensure_object(root, "routing");
    routing.insert("enabled".into(), json!(settings.firefox_bypass.enabled()));
    routing.insert("region".into(), json!(settings.firefox_bypass.code()));
    // Game ports (games, calls) must not ride the core's WARP tunnel.
    routing.insert("warp_other_ports".into(), json!(false));
    Ok(())
}

fn parse_response(raw: &[u8]) -> Result<(u16, String), String> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "Malformed reply from the Firefox engine.".to_string())?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    if status == 0 {
        return Err("Unexpected reply from the Firefox engine.".into());
    }
    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            if name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
            if name == "content-length" {
                content_length = value.parse().ok();
            }
        }
    }
    let body = &raw[split + 4..];
    let body = if chunked {
        decode_chunked(body)?
    } else if let Some(length) = content_length {
        if body.len() < length {
            return Err("The Firefox engine's reply was cut short.".into());
        }
        String::from_utf8_lossy(&body[..length]).into_owned()
    } else {
        String::from_utf8_lossy(body).into_owned()
    };
    Ok((status, body))
}

fn decode_chunked(mut data: &[u8]) -> Result<String, String> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = data.windows(2).position(|window| window == b"\r\n") else {
            return Err("Malformed reply from the Firefox engine.".into());
        };
        let line = String::from_utf8_lossy(&data[..pos]);
        let size_text = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| "Malformed reply from the Firefox engine.".to_string())?;
        data = &data[pos + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            return Err("The Firefox engine's reply was cut short.".into());
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if let Some(rest) = data.strip_prefix(b"\r\n") {
            data = rest;
        } else if let Some(rest) = data.strip_prefix(b"\n") {
            data = rest;
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// One HTTP request to the loopback dashboard API.
pub fn api_request(
    port: u16,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<(u16, String), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let connect_timeout = timeout.min(Duration::from_millis(700));
    let mut stream = TcpStream::connect_timeout(&addr, connect_timeout)
        .map_err(|_| "The Firefox engine is not answering.".to_string())?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout.min(Duration::from_secs(2))));

    let payload = body.map(Value::to_string).unwrap_or_default();
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Local-Token: {token}\r\nConnection: close\r\nAccept: application/json\r\n"
    );
    if body.is_some() {
        request.push_str("Content-Type: application/json\r\n");
        request.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    request.push_str("\r\n");
    request.push_str(&payload);
    stream
        .write_all(request.as_bytes())
        .map_err(|_| "The Firefox engine closed the connection.".to_string())?;

    let mut raw = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                raw.extend_from_slice(&buffer[..count]);
                if raw.len() > 16 * 1024 * 1024 {
                    return Err("The Firefox engine's reply is too large.".into());
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => {
                if raw.is_empty() {
                    return Err("The Firefox engine did not answer.".into());
                }
                break;
            }
        }
    }
    parse_response(&raw)
}

fn api_error(status: u16, body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(message) = value["error"].as_str() {
            if !message.is_empty() {
                return message.to_string();
            }
        }
    }
    format!("The Firefox engine refused the request (HTTP {status}).")
}

/// A connected client of the embedded core's dashboard API.
#[derive(Clone, Debug)]
pub struct FxApi {
    pub port: u16,
    pub token: String,
}

impl FxApi {
    pub fn connect(data_dir: &Path) -> Option<FxApi> {
        let token = read_token(data_dir)?;
        let port = crate::bridge::firefox_api_port()?;
        Some(FxApi { port, token })
    }

    fn json(method: &str, path: &str, body: Option<&Value>, timeout: Duration, port: u16, token: &str) -> Result<Value, String> {
        let (status, text) = api_request(port, token, method, path, body, timeout)?;
        if !(200..300).contains(&status) {
            return Err(api_error(status, &text));
        }
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text)
            .map_err(|_| "The Firefox engine returned an unexpected reply.".to_string())
    }

    pub fn get(&self, path: &str, timeout: Duration) -> Result<Value, String> {
        Self::json("GET", path, None, timeout, self.port, &self.token)
    }

    pub fn post(&self, path: &str, body: &Value, timeout: Duration) -> Result<Value, String> {
        Self::json("POST", path, Some(body), timeout, self.port, &self.token)
    }

    pub fn status(&self) -> Result<Value, String> {
        self.get("/api/status", Duration::from_secs(2))
    }

    pub fn accounts(&self) -> Result<Vec<AccountInfo>, String> {
        let value = self.get("/api/accounts", Duration::from_secs(2))?;
        let mut accounts = Vec::new();
        if let Some(items) = value["accounts"].as_array() {
            for item in items {
                let email = item["email"]
                    .as_str()
                    .or_else(|| item["name"].as_str())
                    .unwrap_or("")
                    .to_string();
                accounts.push(AccountInfo {
                    email,
                    status: item["status"].as_str().unwrap_or("").to_string(),
                    enabled: item["enabled"].as_bool().unwrap_or(false),
                    active: item["active"].as_bool().unwrap_or(false),
                });
            }
        }
        Ok(accounts)
    }

    pub fn power(&self, on: bool) -> Result<(), String> {
        self.post("/api/power", &json!({ "on": on }), Duration::from_secs(3))
            .map(|_| ())
    }

    pub fn retry(&self) -> Result<(), String> {
        self.post("/api/retry", &json!({}), Duration::from_secs(2))
            .map(|_| ())
    }

    pub fn exit_core(&self) -> Result<(), String> {
        self.post("/api/app/exit", &json!({}), Duration::from_secs(2))
            .map(|_| ())
    }

    /// Saves our Firefox settings into the core's config (validated by the core).
    pub fn apply_settings(&self, settings: &Settings) -> Result<(), String> {
        let view = self.get("/api/settings", Duration::from_secs(3))?;
        let mut config = view
            .get("config")
            .cloned()
            .ok_or_else(|| "The Firefox engine returned an unexpected settings file.".to_string())?;
        apply_to_config(&mut config, settings, crate::bridge::firefox_warp_available())?;
        Self::json(
            "PUT",
            "/api/settings",
            Some(&json!({ "config": config })),
            Duration::from_secs(6),
            self.port,
            &self.token,
        )
        .map(|_| ())
    }

    /// The countries of Mozilla's server list (a slow network call on a new
    /// core: the list is fetched from Mozilla's Remote Settings).
    pub fn locations(&self) -> Result<Vec<FxLocation>, String> {
        let value = self.get("/api/locations", Duration::from_secs(60))?;
        let mut out = Vec::new();
        if let Some(items) = value["locations"].as_array() {
            for item in items {
                let code = item["code"].as_str().unwrap_or("").trim().to_string();
                if code.is_empty() || code.eq_ignore_ascii_case("REC") {
                    continue;
                }
                if item["recommended"].as_bool().unwrap_or(false) {
                    continue;
                }
                let name = item["name"]
                    .as_str()
                    .filter(|name| !name.is_empty())
                    .unwrap_or(code.as_str())
                    .to_string();
                out.push(FxLocation { code, name });
            }
        }
        Ok(out)
    }

    /// Starts a sign-in with the Firefox Account email and password.
    pub fn signin_start(&self, email: &str, password: &str) -> Result<SignInView, String> {
        let value = Self::json(
            "POST",
            "/api/signin",
            Some(&json!({ "email": email, "password": password })),
            Duration::from_secs(10),
            self.port,
            &self.token,
        )?;
        Ok(SignInView::from_value(&value))
    }

    /// Reads the current state of a sign-in session.
    pub fn signin_status(&self, id: &str) -> Result<SignInView, String> {
        let value = Self::json(
            "GET",
            &format!("/api/signin/{id}"),
            None,
            Duration::from_secs(3),
            self.port,
            &self.token,
        )?;
        Ok(SignInView::from_value(&value))
    }

    /// Answers the step the sign-in waits for (a code, the CAPTCHA text or
    /// `continue` for the emailed link).
    pub fn signin_answer(&self, id: &str, answer: &str) -> Result<SignInView, String> {
        let value = Self::json(
            "POST",
            &format!("/api/signin/{id}"),
            Some(&json!({ "value": answer })),
            Duration::from_secs(10),
            self.port,
            &self.token,
        )?;
        Ok(SignInView::from_value(&value))
    }

    /// Stops a sign-in session that is still running.
    pub fn signin_cancel(&self, id: &str) -> Result<(), String> {
        Self::json(
            "DELETE",
            &format!("/api/signin/{id}"),
            None,
            Duration::from_secs(3),
            self.port,
            &self.token,
        )
        .map(|_| ())
    }
}

/// Shortcuts for callers that only hold the loopback port and token.
pub fn api_status(port: u16, token: &str) -> Result<Value, String> {
    FxApi {
        port,
        token: token.to_string(),
    }
    .status()
}

pub fn fetch_accounts(port: u16, token: &str) -> Result<Vec<AccountInfo>, String> {
    FxApi {
        port,
        token: token.to_string(),
    }
    .accounts()
}

pub fn push_settings(port: u16, token: &str, settings: &Settings) -> Result<(), String> {
    FxApi {
        port,
        token: token.to_string(),
    }
    .apply_settings(settings)
}

pub fn fetch_locations(port: u16, token: &str) -> Result<Vec<FxLocation>, String> {
    FxApi {
        port,
        token: token.to_string(),
    }
    .locations()
}

pub fn signin_start(
    port: u16,
    token: &str,
    email: &str,
    password: &str,
) -> Result<SignInView, String> {
    FxApi {
        port,
        token: token.to_string(),
    }
    .signin_start(email, password)
}

pub fn signin_status(port: u16, token: &str, id: &str) -> Result<SignInView, String> {
    FxApi {
        port,
        token: token.to_string(),
    }
    .signin_status(id)
}

pub fn signin_answer(port: u16, token: &str, id: &str, answer: &str) -> Result<SignInView, String> {
    FxApi {
        port,
        token: token.to_string(),
    }
    .signin_answer(id, answer)
}

pub fn signin_cancel(port: u16, token: &str, id: &str) -> Result<(), String> {
    FxApi {
        port,
        token: token.to_string(),
    }
    .signin_cancel(id)
}

/// Friendly text for a connection failure code of the Firefox core
/// (`core/doc/DASHBOARD.md`, "Failure codes").
pub fn failure_message(code: &str, detail: &str) -> String {
    let message = match code {
        "no_network" => "No internet connection.",
        "unreachable" => "Mozilla's servers are blocked on this network.",
        "warp" => "Cloudflare WARP could not carry the connection.",
        "warp_only" => "Cloudflare WARP could not carry the connection.",
        "inside_vpn" => "Another VPN is already active. Turn it off and retry.",
        "upstream_proxy" => "The upstream proxy could not reach Mozilla.",
        "refused" => "Mozilla refused the tunnel. Try another location.",
        "location_refused" => "Mozilla does not allow this location for the account.",
        "sign_in" => "Firefox account needs to sign in again.",
        "quota" => "Firefox account monthly quota is used up.",
        "not_entitled" => "This Firefox account cannot use the VPN.",
        "region" => "Mozilla refuses connections from this region.",
        "server" => "Mozilla's service answered with an error. Try again.",
        "no_account" => "Sign in to a Firefox account first.",
        "test_site" => "The tunnel opened, but the test site failed.",
        _ => "",
    };
    if !message.is_empty() {
        return message.to_string();
    }
    let detail = detail.trim();
    if detail.is_empty() {
        "Firefox VPN could not connect.".to_string()
    } else if detail.len() > 140 {
        let mut cut = detail.chars().take(139).collect::<String>();
        cut.push('…');
        cut
    } else {
        detail.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{BypassRegion, FirefoxIp, FirefoxTransport, VpnMode};

    #[test]
    fn applies_the_firefox_settings_to_a_core_config() {
        let mut config = json!({
            "proxy": {"listen": "127.0.0.1:10819", "country": "", "server": "", "transport": "h2", "ip_version": "auto", "idle_sleep": "15m0s"},
            "routing": {"enabled": false, "region": "ir", "direct": ["geosite:ir"], "block": [], "warp_other_ports": false},
            "network": {"warp_enabled": false, "warp_always": false, "warp_only": true, "hello_split": "sni"}
        });
        let mut settings = Settings::default();
        settings.mode = VpnMode::Firefox;
        settings.firefox_country = "de".into();
        settings.firefox_transport = FirefoxTransport::H3;
        settings.firefox_ip = FirefoxIp::Ipv6First;
        settings.firefox_bypass = BypassRegion::Iran;
        apply_to_config(&mut config, &settings, true).unwrap();
        assert_eq!(config["proxy"]["country"], "DE");
        assert_eq!(config["proxy"]["server"], "");
        assert_eq!(config["proxy"]["transport"], "h3");
        assert_eq!(config["proxy"]["ip_version"], "ipv6_first");
        assert_eq!(config["proxy"]["idle_sleep"], "15m0s");
        assert_eq!(config["routing"]["enabled"], true);
        assert_eq!(config["routing"]["region"], "ir");
        // game ports never ride WARP's tunnel
        assert_eq!(config["routing"]["warp_other_ports"], false);
        assert_eq!(config["network"]["warp_enabled"], true);
        assert_eq!(config["network"]["warp_always"], false);
        assert_eq!(config["network"]["warp_only"], false);
        assert_eq!(config["network"]["hello_split"], "sni");

        apply_to_config(&mut config, &settings, false).unwrap();
        assert_eq!(config["routing"]["warp_other_ports"], false);
        assert_eq!(config["network"]["warp_enabled"], false);
        assert_eq!(config["network"]["warp_always"], false);
    }

    #[test]
    fn parses_content_length_and_chunked_replies() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 15\r\n\r\n{\"accounts\":[]}";
        let (status, body) = parse_response(plain).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, "{\"accounts\":[]}");

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n7\r\n{\"on\":t\r\n2\r\nru\r\n1\r\ne\r\n1\r\n}\r\n0\r\n\r\n";
        let (status, body) = parse_response(chunked).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, "{\"on\":true}");
    }

    #[test]
    fn maps_failure_codes_to_friendly_text() {
        assert_eq!(failure_message("no_network", ""), "No internet connection.");
        assert!(failure_message("unreachable", "").contains("blocked"));
        assert!(failure_message("quota", "").contains("quota"));
        assert_eq!(failure_message("other", "something broke"), "something broke");
        assert!(!failure_message("other", "").is_empty());
    }

    #[test]
    fn parses_sign_in_views() {
        let view = SignInView::from_value(&json!({
            "id": "abc123",
            "email": "user@example.com",
            "step": "need_email_code",
            "message": "Enter the verification code sent to user@example.com.",
            "error": "Wrong or expired code.",
            "error_code": "wrong_code"
        }));
        assert_eq!(view.id, "abc123");
        assert_eq!(view.email, "user@example.com");
        assert_eq!(view.step, "need_email_code");
        assert_eq!(view.error_code, "wrong_code");
        assert_eq!(view.captcha, "");
        assert!(view.needs_input());
        assert!(!view.finished());

        let done = SignInView::from_value(&json!({
            "id": "abc123",
            "email": "user@example.com",
            "step": "done",
            "message": "Account added",
            "account_id": "acc-1"
        }));
        assert_eq!(done.account_id, "acc-1");
        assert!(done.finished());
        assert!(!done.needs_input());
    }
}
