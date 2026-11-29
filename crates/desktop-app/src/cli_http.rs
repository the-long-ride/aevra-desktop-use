//! Persistent loopback HTTP MCP client for CLI commands when `aevra-desktop serve`
//! or the GUI HTTP listener is active, preserving session leases and snapshot refs
//! across separate CLI invocations (`describe` -> `click --ref`).

use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::redirect::Policy;
use serde_json::{json, Value};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SESSION_HEADER: &str = "mcp-session-id";

#[derive(Debug, Clone)]
pub struct RemoteToolResult {
    pub text: String,
    pub image: Option<(String, String)>,
}

fn session_path(dir: &Path) -> PathBuf {
    dir.join("cli-session.json")
}

fn load_session_id(dir: &Path, port: u16) -> Option<String> {
    let raw = std::fs::read_to_string(session_path(dir)).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    (v.get("port").and_then(Value::as_u64) == Some(u64::from(port)))
        .then(|| {
            v.get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .flatten()
}

fn save_session_id(dir: &Path, port: u16, session_id: &str) {
    let _ = std::fs::create_dir_all(dir);
    let body = json!({ "port": port, "sessionId": session_id }).to_string();
    let _ = std::fs::write(session_path(dir), body);
}

pub fn probe_running(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
}

struct HttpResponse {
    status: u16,
    session_id: Option<String>,
    body: String,
}

/// One client per request: loopback only, so no system proxy, and no redirects so the
/// bearer token can never be forwarded to another address.
fn loopback_client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_millis(1000))
        // Above the longest tool deadline (`desktop_act_many` allows 60 s) plus margin.
        .timeout(Duration::from_secs(90))
        .redirect(Policy::none())
        .no_proxy()
        .pool_max_idle_per_host(0)
        .build()
        .map_err(|e| format!("http client failed: {e}"))
}

/// Sends one POST to `/mcp`. `token` is `None` for the unauthenticated identity probe.
fn send_request(
    port: u16,
    token: Option<&str>,
    session_id: Option<&str>,
    body: &str,
) -> Result<HttpResponse, String> {
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        "application/json".parse().map_err(header_err)?,
    );
    headers.insert(
        ACCEPT,
        "application/json, text/event-stream"
            .parse()
            .map_err(header_err)?,
    );
    if let Some(token) = token {
        let mut value = format!("Bearer {token}")
            .parse::<reqwest::header::HeaderValue>()
            .map_err(header_err)?;
        value.set_sensitive(true);
        headers.insert(AUTHORIZATION, value);
    }
    if let Some(sid) = session_id {
        headers.insert(SESSION_HEADER, sid.parse().map_err(header_err)?);
    }
    let res = loopback_client()?
        .post(format!("http://127.0.0.1:{port}/mcp"))
        .headers(headers)
        .body(body.to_string())
        .send()
        .map_err(|e| {
            if e.is_connect() {
                format!("connect failed: {e}")
            } else {
                format!("request failed: {e}")
            }
        })?;
    let status = res.status().as_u16();
    let session_id = res
        .headers()
        .get(SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim().to_string());
    // Chunked replies are decoded by reqwest on bytes; decode UTF-8 once at the end.
    let bytes = res.bytes().map_err(|e| format!("read failed: {e}"))?;
    Ok(HttpResponse {
        status,
        session_id,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn header_err(e: impl std::fmt::Display) -> String {
    format!("invalid request header: {e}")
}

fn post_mcp(
    port: u16,
    token: &str,
    session_id: Option<&str>,
    body: &str,
) -> Result<(u16, Option<String>, String), String> {
    let res = send_request(port, Some(token), session_id, body)?;
    Ok((res.status, res.session_id, res.body))
}

/// True when the listener on `port` is the Aevra Desktop MCP server. The bearer token is a
/// secret, so it is only sent after the server has answered an *unauthenticated* request
/// the way this server does: HTTP 401 with its own `{"error": ...}` message.
pub fn is_aevra_server(port: u16) -> bool {
    let Ok(res) = send_request(port, None, None, "{}") else {
        return false;
    };
    res.status == 401
        && serde_json::from_str::<Value>(&res.body)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
            .as_deref()
            == Some(desktop_mcp::UNAUTHORIZED_MESSAGE)
}

fn parse_rpc_body(raw: &str) -> Result<Value, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(json!({}));
    }
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Ok(v);
    }
    let mut last = None;
    for line in trimmed.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            let chunk = data.trim();
            if !chunk.is_empty() {
                if let Ok(v) = serde_json::from_str::<Value>(chunk) {
                    last = Some(v);
                }
            }
        }
    }
    last.ok_or_else(|| format!("unparseable MCP HTTP body: {trimmed}"))
}

fn initialize_session(dir: &Path, port: u16, token: &str) -> Result<String, String> {
    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": { "name": "aevra-desktop-cli", "version": env!("CARGO_PKG_VERSION") }
        }
    })
    .to_string();
    let (status, sid, body) = post_mcp(port, token, None, &init)?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP initialize failed ({status}): {body}"));
    }
    let sid = sid.ok_or_else(|| "server omitted Mcp-Session-Id header".to_string())?;
    let notif = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    })
    .to_string();
    let _ = post_mcp(port, token, Some(&sid), &notif)?;
    save_session_id(dir, port, &sid);
    Ok(sid)
}

fn call_once(
    port: u16,
    token: &str,
    sid: &str,
    tool: &str,
    args: &Value,
) -> Result<(u16, Value), String> {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": tool, "arguments": args }
    })
    .to_string();
    let (status, _, body) = post_mcp(port, token, Some(sid), &req)?;
    let parsed = if body.trim().is_empty() {
        json!({})
    } else {
        parse_rpc_body(&body)?
    };
    Ok((status, parsed))
}

fn extract_result(rpc: &Value) -> Result<RemoteToolResult, String> {
    if let Some(err) = rpc.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("MCP error");
        return Err(msg.to_string());
    }
    let result = rpc.get("result").unwrap_or(rpc);
    let content = result
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let text = content
        .iter()
        .find_map(|c| {
            (c.get("type").and_then(Value::as_str) == Some("text"))
                .then(|| c.get("text").and_then(Value::as_str).map(str::to_string))
                .flatten()
        })
        .unwrap_or_else(|| "{}".to_string());
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(text);
    }
    let image = content.iter().find_map(|c| {
        if c.get("type").and_then(Value::as_str) == Some("image") {
            let data = c.get("data").and_then(Value::as_str)?.to_string();
            let mime = c
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("image/png")
                .to_string();
            Some((data, mime))
        } else {
            None
        }
    });
    Ok(RemoteToolResult { text, image })
}

pub fn try_call(
    dir: &Path,
    port: u16,
    token: &str,
    tool: &str,
    args: &Value,
) -> Result<Option<RemoteToolResult>, String> {
    if token.is_empty() || !probe_running(port) {
        return Ok(None);
    }
    if !is_aevra_server(port) {
        eprintln!(
            "aevra-desktop: port {port} is answered by another service; not sending the token (running the command locally)"
        );
        return Ok(None);
    }
    let mut sid = match load_session_id(dir, port) {
        Some(s) => s,
        None => initialize_session(dir, port, token)?,
    };
    let (mut status, mut rpc) = call_once(port, token, &sid, tool, args)?;
    if status == 400 || status == 404 {
        sid = initialize_session(dir, port, token)?;
        (status, rpc) = call_once(port, token, &sid, tool, args)?;
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP tools/call failed ({status}): {rpc}"));
    }
    match extract_result(&rpc) {
        Ok(res) => Ok(Some(res)),
        Err(msg) if msg.contains("DESKTOP_NOT_CONNECTED") && tool != "desktop_connect" => {
            let (_, conn_rpc) = call_once(port, token, &sid, "desktop_connect", &json!({}))?;
            extract_result(&conn_rpc)?;
            let (retry_status, retry_rpc) = call_once(port, token, &sid, tool, args)?;
            if !(200..300).contains(&retry_status) {
                return Err(format!(
                    "HTTP tools/call failed ({retry_status}): {retry_rpc}"
                ));
            }
            extract_result(&retry_rpc).map(Some)
        }
        Err(msg) => Err(msg),
    }
}

#[cfg(test)]
mod tests {
    use super::{is_aevra_server, parse_rpc_body, try_call};
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};

    #[test]
    fn parses_sse_bodies() {
        let sse = "event: message
data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}

";
        let v = parse_rpc_body(sse).unwrap();
        assert_eq!(v["result"]["ok"], true);
    }

    struct FakeServer {
        port: u16,
        requests: Arc<Mutex<Vec<String>>>,
    }

    fn read_request(stream: &mut TcpStream) -> String {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let n = stream.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buf).into_owned();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let want = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length").then_some(v)
                    })
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if body.len() >= want {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn spawn_server(respond: impl Fn(&str) -> Vec<u8> + Send + 'static) -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let request = read_request(&mut stream);
                let reply = respond(&request);
                seen.lock().unwrap().push(request);
                let _ = stream.write_all(&reply);
            }
        });
        FakeServer { port, requests }
    }

    /// Header names are case-insensitive on the wire; the client lowercases them.
    fn has(request: &str, needle: &str) -> bool {
        request
            .to_ascii_lowercase()
            .contains(&needle.to_ascii_lowercase())
    }

    fn plain(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn foreign_service(_request: &str) -> Vec<u8> {
        plain("200 OK", "", b"{\"hello\":\"world\"}")
    }

    fn aevra_like(request: &str) -> Vec<u8> {
        if !has(request, "Authorization: Bearer secret-token") {
            let body = format!("{{\"error\":\"{}\"}}", desktop_mcp::UNAUTHORIZED_MESSAGE);
            return plain("401 Unauthorized", "", body.as_bytes());
        }
        if request.contains("\"method\":\"initialize\"") {
            return plain(
                "200 OK",
                "Mcp-Session-Id: sid-1\r\n",
                b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}",
            );
        }
        if request.contains("notifications/initialized") {
            return plain("202 Accepted", "", b"");
        }
        let body = "{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"h\u{e9}llo \u{20ac}\"}]}}".as_bytes();
        let split = body.iter().position(|b| *b == 0xE2).unwrap() + 1;
        let mut out =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
        for part in [&body[..split], &body[split..]] {
            out.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
            out.extend_from_slice(part);
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(b"0\r\n\r\n");
        out
    }

    #[test]
    fn token_is_never_sent_to_a_service_that_is_not_aevra() {
        let server = spawn_server(foreign_service);
        assert!(!is_aevra_server(server.port));
        let dir = tempfile::tempdir().unwrap();
        let res = try_call(
            dir.path(),
            server.port,
            "secret-token",
            "desktop_status",
            &json!({}),
        );
        assert!(matches!(res, Ok(None)), "{res:?}");
        let seen = server.requests.lock().unwrap();
        assert!(!seen.is_empty());
        assert!(
            seen.iter().all(|r| !r.contains("secret-token")),
            "token leaked: {seen:?}"
        );
    }

    #[test]
    fn token_is_sent_after_the_server_identifies_itself() {
        let server = spawn_server(aevra_like);
        assert!(is_aevra_server(server.port));
        let dir = tempfile::tempdir().unwrap();
        let res = try_call(
            dir.path(),
            server.port,
            "secret-token",
            "desktop_status",
            &json!({}),
        )
        .unwrap()
        .unwrap();
        assert_eq!(res.text, "h\u{e9}llo \u{20ac}");
        let seen = server.requests.lock().unwrap();
        assert!(
            !has(&seen[0], "Authorization"),
            "first request must be anonymous"
        );
        assert!(seen.iter().any(|r| has(r, "Bearer secret-token")));
    }

    fn redirect_to(port: u16) -> Vec<u8> {
        plain(
            "307 Temporary Redirect",
            &format!("Location: http://127.0.0.1:{port}/mcp\r\n"),
            b"",
        )
    }

    #[test]
    fn a_redirect_is_not_followed_and_the_token_is_not_forwarded() {
        let elsewhere = spawn_server(foreign_service);
        let target = elsewhere.port;
        // Identifies itself on the anonymous probe, then redirects authenticated calls.
        let server = spawn_server(move |request| {
            if has(request, "Authorization: Bearer") {
                redirect_to(target)
            } else {
                aevra_like(request)
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let res = try_call(
            dir.path(),
            server.port,
            "secret-token",
            "desktop_status",
            &json!({}),
        );
        let err = res.unwrap_err();
        assert!(err.contains("307"), "{err}");
        assert!(
            elsewhere.requests.lock().unwrap().is_empty(),
            "the redirect was followed"
        );
    }

    #[test]
    fn a_redirect_on_the_identity_probe_is_not_followed() {
        let elsewhere = spawn_server(aevra_like);
        let target = elsewhere.port;
        let server = spawn_server(move |_| redirect_to(target));
        assert!(!is_aevra_server(server.port));
        let dir = tempfile::tempdir().unwrap();
        let res = try_call(
            dir.path(),
            server.port,
            "secret-token",
            "desktop_status",
            &json!({}),
        );
        assert!(matches!(res, Ok(None)), "{res:?}");
        assert!(elsewhere.requests.lock().unwrap().is_empty());
    }
}
