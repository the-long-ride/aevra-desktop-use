mod common;

use common::*;
use desktop_mcp::{serve_http, HttpError};
use desktop_policy::HttpConfig;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::ServiceExt;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

const TOKEN: &str = "test-token-0123456789-test-token-0123456789x";

fn client_config() -> ClientConfig {
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("transport-test", "0.0.0"),
    )
}

fn shared_server() -> (Arc<desktop_mcp::Server>, Harness) {
    let mut h = harness(
        vec![window("1", NOTEPAD, 100, vec![node("button", "Save")])],
        vec![allow("app_notepad", "Notepad", NOTEPAD)],
    );
    // Move the server out; the harness keeps the state and temp dir alive.
    let server = std::mem::replace(&mut h.server, harness(vec![], vec![]).server);
    (Arc::new(server), h)
}

async fn start_http(server: Arc<desktop_mcp::Server>) -> (SocketAddr, CancellationToken) {
    let shutdown = CancellationToken::new();
    let addr = serve_http(
        server,
        HttpConfig {
            enabled: true,
            port: 0,
            token: TOKEN.to_string(),
        },
        shutdown.clone(),
    )
    .await
    .expect("http server starts");
    (addr, shutdown)
}

#[tokio::test]
async fn stdio_style_transport_lists_all_seventeen_tools() {
    let (server, _h) = shared_server();
    let (client_io, server_io) = tokio::io::duplex(1 << 16);
    let connection = desktop_mcp::Connection::new(Arc::clone(&server));
    let server_task = tokio::spawn(async move {
        let running = connection.serve(server_io).await.expect("server handshake");
        let _ = running.waiting().await;
    });

    let client = client_config()
        .serve(client_io)
        .await
        .expect("client handshake");
    let info = client.peer_info().expect("server info");
    assert_eq!(
        info.server_info.as_ref().expect("server identity").name,
        "aevra-desktop"
    );
    assert!(info.capabilities.tools.is_some());

    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 17);
    assert!(tools.iter().any(|t| t.name == "desktop_act_many"));
    assert!(!tools.iter().any(|t| t.name == "desktop_request_access"));
    assert!(!tools.iter().any(|t| t.name == "code_mode"));

    let status = client
        .call_tool(CallToolRequestParams::new("desktop_status"))
        .await
        .unwrap();
    assert_ne!(status.is_error, Some(true));

    let request = |source: &str| {
        CallToolRequestParams::new("code_mode").with_arguments(
            serde_json::json!({ "code": source })
                .as_object()
                .cloned()
                .unwrap(),
        )
    };
    let source = "const s = await tools.desktop_status({}); return s;";
    let disabled = client.call_tool(request(source)).await.unwrap();
    assert!(is_error(&disabled));

    let mut config = (*server.config()).clone();
    config.code_mode_enabled = true;
    server.set_config(config.clone());
    let enabled_tools = client.list_all_tools().await.unwrap();
    assert_eq!(enabled_tools.len(), tools.len() + 2);
    assert!(enabled_tools
        .iter()
        .zip(&tools)
        .all(|(a, b)| a.name == b.name));
    assert_eq!(enabled_tools[tools.len()].name, "code_mode_search");
    assert_eq!(enabled_tools[tools.len() + 1].name, "code_mode");
    let result = client.call_tool(request(source)).await.unwrap();
    assert!(!is_error(&result));
    assert_eq!(
        text_json(&result),
        serde_json::json!({ "connected": false })
    );
    let connected = client
        .call_tool(CallToolRequestParams::new("desktop_connect"))
        .await
        .unwrap();
    assert!(!is_error(&connected));
    let counted = client
        .call_tool(request(
            "const w = await tools.desktop_window_count({}); return w;",
        ))
        .await
        .unwrap();
    assert!(!is_error(&counted));
    assert_eq!(text_json(&counted), serde_json::json!({ "count": 1 }));

    let refused = client
        .call_tool(request(
            "const s = await tools.desktop_capture({}); return s;",
        ))
        .await
        .unwrap();
    assert!(is_error(&refused));

    config.code_mode_enabled = false;
    server.set_config(config);
    let restored_tools = client.list_all_tools().await.unwrap();
    assert_eq!(restored_tools.len(), tools.len());
    assert!(restored_tools
        .iter()
        .zip(&tools)
        .all(|(a, b)| a.name == b.name));
    let disabled_again = client.call_tool(request(source)).await.unwrap();
    assert!(is_error(&disabled_again));

    client.cancel().await.ok();
    let _ = server_task.await;
}

#[tokio::test]
async fn code_mode_counts_only_verified_allowed_windows_for_the_connected_client() {
    let mut denied_identity = window("unverified", NOTEPAD, 44, vec![]);
    denied_identity.instance.window_id = "different".into();
    let h = harness(
        vec![
            window("allowed", NOTEPAD, 42, vec![]),
            window("not-listed", OTHER, 43, vec![]),
            window("self", NOTEPAD, SELF_PID, vec![]),
            denied_identity,
        ],
        vec![allow("app_allowed", "Allowed", NOTEPAD)],
    );
    let mut config = (*h.server.config()).clone();
    config.code_mode_enabled = true;
    config.allow_all_apps = true;
    h.server.set_config(config);
    let args = serde_json::json!({
        "code": "const a = await tools.desktop_window_count({}); const b = await tools.desktop_window_count({}); return [a, b];"
    });

    let denied = h.server.call("one", "code_mode", args.clone()).await;
    assert!(is_error(&denied));
    assert!(calls(&h).is_empty());
    let connected = h
        .server
        .call("one", "desktop_connect", serde_json::json!({}))
        .await;
    assert!(!is_error(&connected));
    let denied = h.server.call("two", "code_mode", args.clone()).await;
    assert!(is_error(&denied));
    assert_eq!(calls(&h), ["connect"]);

    let result = h.server.call("one", "code_mode", args.clone()).await;
    assert!(!is_error(&result));
    assert_eq!(
        text_json(&result),
        serde_json::json!([{ "count": 1 }, { "count": 1 }])
    );
    let trace = calls(&h);
    assert_eq!(
        trace
            .iter()
            .filter(|call| call.as_str() == "windows")
            .count(),
        1
    );
    assert!(trace
        .iter()
        .all(|call| ["connect", "windows", "targetIdentity"].contains(&call.as_str())));

    let mut config = (*h.server.config()).clone();
    config.allowed_apps.clear();
    h.server.set_config(config);
    let result = h.server.call("one", "code_mode", args.clone()).await;
    assert!(!is_error(&result));
    assert_eq!(
        text_json(&result),
        serde_json::json!([{ "count": 0 }, { "count": 0 }])
    );
    assert_eq!(calls(&h), trace);

    h.server
        .call("one", "desktop_disconnect", serde_json::json!({}))
        .await;
    let denied = h.server.call("one", "code_mode", args).await;
    assert!(is_error(&denied));
    assert_eq!(calls(&h), trace);
}

#[tokio::test]
async fn code_mode_window_count_refuses_unattributed_backends() {
    let h = harness(
        vec![window("allowed", NOTEPAD, 42, vec![])],
        vec![allow("app_allowed", "Allowed", NOTEPAD)],
    );
    h.state.lock().unwrap().capabilities = Some(desktop_core::Capabilities {
        capture: false,
        tree: false,
        attribution: false,
        input: false,
        background_actions: None,
    });
    let mut config = (*h.server.config()).clone();
    config.code_mode_enabled = true;
    h.server.set_config(config);
    connect(&h).await;
    let result = call(
        &h,
        "code_mode",
        serde_json::json!({
            "code": "const w = await tools.desktop_window_count({}); return w;"
        }),
    )
    .await;
    assert_eq!(error_code(&result), "DESKTOP_CODE_MODE_UNAVAILABLE");
    assert_eq!(calls(&h), ["connect"]);
}

#[tokio::test]
async fn each_connection_owns_its_own_leases() {
    let (server, h) = shared_server();
    let mut clients = Vec::new();
    for _ in 0..2 {
        let (client_io, server_io) = tokio::io::duplex(1 << 16);
        let connection = desktop_mcp::Connection::new(Arc::clone(&server));
        tokio::spawn(async move {
            if let Ok(running) = connection.serve(server_io).await {
                let _ = running.waiting().await;
            }
        });
        clients.push(client_config().serve(client_io).await.unwrap());
    }
    let call = |c: &rmcp::service::RunningService<rmcp::RoleClient, ClientConfig>,
                name: &'static str,
                args: serde_json::Value| {
        let params = CallToolRequestParams::new(name)
            .with_arguments(args.as_object().cloned().unwrap_or_default());
        let peer = c.peer().clone();
        async move { peer.call_tool(params).await.unwrap() }
    };
    call(&clients[0], "desktop_connect", serde_json::json!({})).await;
    let first = call(
        &clients[0],
        "desktop_describe",
        serde_json::json!({"windowId": "1", "mode": "background"}),
    )
    .await;
    assert_ne!(first.is_error, Some(true));
    let second = call(
        &clients[1],
        "desktop_describe",
        serde_json::json!({"windowId": "1", "mode": "background"}),
    )
    .await;
    assert_eq!(second.is_error, Some(true));
    assert!(second
        .content
        .iter()
        .filter_map(|c| c.as_text())
        .any(|t| t.text.contains("DESKTOP_WINDOW_BUSY")));

    // Closing the first connection hands its lease and snapshot back.
    clients.remove(0).cancel().await.ok();
    for _ in 0..50 {
        if !h.state.lock().unwrap().released_snapshots.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(h.state.lock().unwrap().released_snapshots.len(), 1);
    assert!(!server.session.leases.is_window_leased("1"));
}

fn url(addr: SocketAddr, path: &str) -> String {
    format!("http://{addr}{path}")
}

fn initialize_body() -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "t", "version": "0"}
        }
    })
}

fn mcp_post(client: &reqwest::Client, addr: SocketAddr) -> reqwest::RequestBuilder {
    client
        .post(url(addr, "/mcp"))
        .header("Accept", "application/json, text/event-stream")
        .json(&initialize_body())
}

#[tokio::test]
async fn http_rejects_missing_wrong_and_unsafe_requests() {
    let (server, _h) = shared_server();
    let (addr, shutdown) = start_http(server).await;
    let client = reqwest::Client::new();

    let none = mcp_post(&client, addr).send().await.unwrap();
    assert_eq!(none.status(), 401);

    // Same length as the real token, one character different.
    let mut wrong = TOKEN.to_string();
    wrong.pop();
    wrong.push('y');
    assert_eq!(wrong.len(), TOKEN.len());
    let wrong = mcp_post(&client, addr)
        .bearer_auth(wrong)
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), 401);

    let not_bearer = mcp_post(&client, addr)
        .header("Authorization", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(not_bearer.status(), 401);

    let evil_origin = mcp_post(&client, addr)
        .bearer_auth(TOKEN)
        .header("Origin", "https://evil.test")
        .send()
        .await
        .unwrap();
    assert_eq!(evil_origin.status(), 403);

    let lookalike_origin = mcp_post(&client, addr)
        .bearer_auth(TOKEN)
        .header("Origin", "http://127.0.0.1.evil.test")
        .send()
        .await
        .unwrap();
    assert_eq!(lookalike_origin.status(), 403);

    let evil_host = mcp_post(&client, addr)
        .bearer_auth(TOKEN)
        .header("Host", "evil.test")
        .send()
        .await
        .unwrap();
    assert_eq!(evil_host.status(), 403);

    let wrong_port = mcp_post(&client, addr)
        .bearer_auth(TOKEN)
        .header("Host", format!("127.0.0.1:{}", addr.port().wrapping_add(1)))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_port.status(), 403);

    // Loopback origins and no origin at all are fine.
    let ok = mcp_post(&client, addr)
        .bearer_auth(TOKEN)
        .header("Origin", format!("http://localhost:{}", addr.port()))
        .send()
        .await
        .unwrap();
    assert!(ok.status().is_success(), "{}", ok.status());
    shutdown.cancel();
}

#[tokio::test]
async fn http_healthz_needs_no_token_but_still_checks_the_host() {
    let (server, _h) = shared_server();
    let (addr, shutdown) = start_http(server).await;
    let client = reqwest::Client::new();
    let ok = client.get(url(addr, "/healthz")).send().await.unwrap();
    assert_eq!(ok.status(), 200);
    assert_eq!(
        ok.json::<serde_json::Value>().await.unwrap(),
        serde_json::json!({"ok": true})
    );
    let evil = client
        .get(url(addr, "/healthz"))
        .header("Host", "evil.test")
        .send()
        .await
        .unwrap();
    assert_eq!(evil.status(), 403);
    shutdown.cancel();
}

#[tokio::test]
async fn http_code_mode_is_opt_in_and_requires_the_existing_token() {
    let (server, _h) = shared_server();
    let (addr, shutdown) = start_http(Arc::clone(&server)).await;
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(url(addr, "/mcp")).auth_header(TOKEN),
    );
    let client = client_config()
        .serve(transport)
        .await
        .expect("handshake over http");
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 17);
    assert!(!tools.iter().any(|tool| tool.name == "code_mode"));
    let mut config = (*server.config()).clone();
    config.code_mode_enabled = true;
    server.set_config(config);
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 19);
    assert!(tools.iter().any(|tool| tool.name == "code_mode_search"));
    assert!(tools.iter().any(|tool| tool.name == "code_mode"));
    let summary = client.call_tool(
        CallToolRequestParams::new("code_mode").with_arguments(
            serde_json::json!({"code":"return (await tools.desktop_status({})).connected ? 1 : 0;"}).as_object().cloned().unwrap()
        )
    ).await.unwrap();
    assert_eq!(text_json(&summary), serde_json::json!(0));
    let denied = reqwest::Client::new()
        .post(url(addr, "/mcp"))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 401);
    client.cancel().await.ok();
    shutdown.cancel();
}

#[tokio::test]
async fn http_refuses_to_start_without_a_token() {
    let (server, _h) = shared_server();
    let err = serve_http(
        server,
        HttpConfig {
            enabled: true,
            port: 0,
            token: String::new(),
        },
        CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, HttpError::MissingToken));
}

#[tokio::test]
async fn a_port_that_is_taken_reports_http_port_in_use() {
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let (server, _h) = shared_server();
    let err = serve_http(
        server,
        HttpConfig {
            enabled: true,
            port,
            token: TOKEN.to_string(),
        },
        CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, HttpError::PortInUse(p) if p == port));
    assert_eq!(err.to_string(), format!("HTTP_PORT_IN_USE: {port}"));
}

#[tokio::test]
async fn the_http_listener_binds_loopback_only() {
    let (server, _h) = shared_server();
    let (addr, shutdown) = start_http(server).await;
    assert!(addr.ip().is_loopback());
    assert_eq!(addr.ip().to_string(), "127.0.0.1");
    shutdown.cancel();
}
