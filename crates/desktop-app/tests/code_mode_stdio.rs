//! Both shipped entry points must be able to re-execute as the bundled guest.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn both_binaries_launch_the_bundled_runner_over_stdio() {
    for binary in [
        env!("CARGO_BIN_EXE_aevra-desktop"),
        env!("CARGO_BIN_EXE_aevra-desktop-cli"),
    ] {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("config.json"),
            br#"{"version":1,"codeModeEnabled":true}"#,
        )
        .unwrap();
        let mut process = Process(
            Command::new(binary)
                .arg("mcp")
                .env("AEVRA_DESKTOP_HOME", home.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut input = process.0.stdin.take().unwrap();
        let output = process.0.stdout.take().unwrap();
        let (send, receive) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut exchange = |message: Value| -> Value {
            writeln!(input, "{message}").unwrap();
            input.flush().unwrap();
            let Some(id) = message.get("id") else {
                return Value::Null;
            };
            let line = receive
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|error| panic!("{binary} did not answer request {id}: {error}"))
                .unwrap();
            let response: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(&response["id"], id, "{binary}: {response}");
            assert!(response.get("error").is_none(), "{binary}: {response}");
            response["result"].clone()
        };
        exchange(json!({
            "jsonrpc":"2.0","id":1,"method":"initialize",
            "params":{"protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"package-smoke","version":"1.0.0"}}
        }));
        exchange(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        let result = exchange(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"code_mode","arguments":{
                "code":"const s = await tools.desktop_status({}); return s.connected ? 0 : 6*7;"
            }}
        }));
        assert_ne!(result["isError"], true, "{binary}: {result}");
        assert_eq!(result["content"][0]["text"], "42", "{binary}: {result}");
        drop(input);
        drop(process);
        reader.join().unwrap();
    }
}
