mod common;

use common::*;
use serde_json::json;
use std::time::Duration;

fn enabled() -> Harness {
    let h = harness(
        vec![window("hidden-title", NOTEPAD, 42, vec![])],
        vec![allow("app_allowed", "Allowed", NOTEPAD)],
    );
    let mut policy = (*h.server.config()).clone();
    policy.code_mode_enabled = true;
    h.server.set_config(policy);
    h
}

async fn run(h: &Harness, source: &str) -> desktop_mcp::CallToolResult {
    call(h, "code_mode", json!({"code": source})).await
}

#[tokio::test]
async fn code_mode_uses_real_control_flow_and_returns_only_the_computed_value() {
    let h = enabled();
    let source = r#"
        const caps = await tools.desktop_capabilities({});
        if (!caps.windowCountSupported) return {checked: false};
        const {count} = await tools.desktop_window_count({});
        const squares = [count, count + 1].map(x => x * x);
        return {checked: true, sum: squares.reduce((x, y) => x + y, 0)};
    "#;
    assert_eq!(text_json(&run(&h, source).await), json!({"checked": false}));
    assert!(calls(&h).is_empty());
    connect(&h).await;
    assert_eq!(
        text_json(&run(&h, source).await),
        json!({"checked": true, "sum": 5})
    );
    assert_eq!(calls(&h), ["connect", "windows", "targetIdentity"]);
    assert!(!activity_lines(&h).join("").contains("squares"));
}

#[tokio::test]
async fn code_mode_status_and_count_capability_are_scoped_to_the_connecting_client() {
    let h = enabled();
    connect(&h).await;
    let source = r#"
        const s = await tools.desktop_status({});
        const c = await tools.desktop_capabilities({});
        return [s.connected, c.windowCountSupported];
    "#;
    let other = h
        .server
        .call("other", "code_mode", json!({"code": source}))
        .await;
    assert_eq!(text_json(&other), json!([false, false]));
    assert_eq!(text_json(&run(&h, source).await), json!([true, true]));
    assert_eq!(calls(&h), ["connect"]);
}

#[tokio::test]
async fn code_mode_rejects_invalid_requests_and_hides_guest_errors() {
    let h = enabled();
    for source in [
        "return await tools.desktop_capture({});",
        "return await tools.desktop_status({unexpected: 1});",
        "return await tools.desktop_connect({});",
        "throw new Error('failure-marker');",
        "return 'x'.repeat(8193);",
        "for (let i=0; i<9; i++) await tools.desktop_status({}); return 0;",
    ] {
        let result = run(&h, source).await;
        assert!(is_error(&result), "{source}");
        assert!(!text_json(&result).to_string().contains("failure-marker"));
    }
    assert!(is_error(&run(&h, &"é".repeat(1025)).await));
    assert!(calls(&h).is_empty());
    assert!(!activity_lines(&h).join("").contains("failure-marker"));
}

#[tokio::test]
async fn code_mode_guest_is_fresh_and_bounded() {
    let h = enabled();
    assert_eq!(
        text_json(&run(&h, "globalThis.marker = 'first'; return 42;").await),
        json!(42)
    );
    let result = run(
        &h,
        "return [typeof marker,typeof process,typeof fetch,typeof require];",
    )
    .await;
    assert_eq!(
        text_json(&result),
        json!(["undefined", "undefined", "undefined", "undefined"])
    );
    let limited = tokio::time::timeout(Duration::from_secs(8), run(&h, "while (true) {}"))
        .await
        .expect("the runner must terminate");
    assert!(is_error(&limited));
    assert_eq!(text_json(&run(&h, "return 1+2;").await), json!(3));
    assert!(calls(&h).is_empty());
}

#[tokio::test]
async fn code_mode_search_is_scoped_bounded_and_side_effect_free() {
    let h = enabled();
    let find = |q| call(&h, "code_mode_search", json!({"query": q}));
    let signatures = text_json(&find("").await);
    assert_eq!(signatures.as_array().unwrap().len(), 3);
    let filtered = text_json(&find("WINDOW_COUNT").await);
    assert_eq!(
        filtered,
        json!(["tools.desktop_window_count({}): Promise<{count: number}>"])
    );
    assert_eq!(text_json(&find("desktop_capture").await), json!([]));
    let too_long = "x".repeat(81);
    assert!(is_error(&find(&too_long).await));
    assert!(calls(&h).is_empty());
    let mut policy = (*h.server.config()).clone();
    policy.code_mode_enabled = false;
    h.server.set_config(policy);
    assert!(is_error(&find("").await));
    assert!(!activity_lines(&h).join("").contains("WINDOW_COUNT"));
}

#[tokio::test]
async fn code_mode_stops_when_policy_or_session_changes_during_a_scan() {
    for invalidate_session in [false, true] {
        let h = enabled();
        connect(&h).await;
        let (release, wait) = std::sync::mpsc::channel();
        h.state.lock().unwrap().identity_gate = Some(wait);
        let invalidate = async {
            // Pause the fake native backend after a scan begins, before it can
            // give the host its first confirmed identity.
            tokio::time::timeout(Duration::from_secs(5), async {
                while !calls(&h).contains(&"targetIdentity".to_owned()) {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .unwrap();
            let concurrent = run(&h, "return true;").await;
            assert!(is_error(&concurrent));
            if invalidate_session {
                h.server.session.disconnect();
            } else {
                let mut policy = (*h.server.config()).clone();
                policy.code_mode_enabled = false;
                h.server.set_config(policy.clone());
                policy.code_mode_enabled = true;
                h.server.set_config(policy);
            }
            release.send(()).unwrap();
        };
        let (result, _) = tokio::join!(
            run(&h, "try { return (await tools.desktop_window_count({})).count; } catch (_) { return 99; }"),
            invalidate
        );
        assert!(is_error(&result));
        assert!(!text_json(&result).to_string().contains("hidden-title"));
        assert_eq!(calls(&h), ["connect", "windows", "targetIdentity"]);
    }
}
