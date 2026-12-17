//! One isolated, single-use execution. Treat the child as untrusted: no general
//! dispatcher, protocol streaming beyond fixed budgets, or verbatim guest errors.
use super::{broker::Broker, invalid_program, unavailable, MAX_CALLS, METHODS};
use desktop_core::DesktopError;
use serde::Deserialize;
use serde_json::{json, Value};
use std::process::Stdio;
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};
use tokio::process::Command;

const MAX_RESULT: usize = 8 * 1024;
const MAX_FRAME: usize = MAX_RESULT + 256;
pub(crate) const CHILD_ARG: &str = "--aevra-code-mode-runner-v1";

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields, rename_all = "lowercase")]
enum Frame {
    Call {
        v: u8,
        id: usize,
        method: String,
        args: Value,
    },
    Result {
        v: u8,
        ok: bool,
        value: Value,
    },
}

async fn read_frame(r: &mut (impl AsyncBufRead + Unpin)) -> Result<Frame, DesktopError> {
    let mut bytes = Vec::new();
    r.take((MAX_FRAME + 1) as u64)
        .read_until(b'\n', &mut bytes)
        .await
        .map_err(|_| unavailable())?;
    if bytes.pop() != Some(b'\n') {
        return Err(invalid_program());
    }
    serde_json::from_slice(&bytes).map_err(|_| invalid_program())
}

async fn write_frame(w: &mut (impl AsyncWrite + Unpin), value: Value) -> Result<(), DesktopError> {
    let mut bytes = serde_json::to_vec(&value).map_err(|_| unavailable())?;
    bytes.push(b'\n');
    w.write_all(&bytes).await.map_err(|_| unavailable())?;
    w.flush().await.map_err(|_| unavailable())
}

async fn exchange(
    broker: &mut Broker<'_>,
    source: &str,
    mut input: impl AsyncWrite + Unpin,
    mut output: impl AsyncBufRead + Unpin,
) -> Result<Value, DesktopError> {
    let methods = METHODS.map(|(name, _)| name);
    write_frame(
        &mut input,
        json!({"v":1,"type":"run","methods":methods,"code":source}),
    )
    .await?;
    for seq in 1..=MAX_CALLS + 1 {
        match read_frame(&mut output).await? {
            Frame::Call {
                v: 1,
                id,
                method,
                args,
            } if id == seq && id <= MAX_CALLS => {
                let value = broker.observe(&method, args).await?;
                write_frame(
                    &mut input,
                    json!({"v":1,"type":"reply","id":id,"ok":true,"value":value}),
                )
                .await?;
            }
            Frame::Result {
                v: 1,
                ok: true,
                value,
            } => {
                if value.to_string().len() > MAX_RESULT {
                    return Err(invalid_program());
                }
                drop(input);
                let mut trailing = [0];
                if output
                    .read(&mut trailing)
                    .await
                    .map_err(|_| unavailable())?
                    != 0
                {
                    return Err(invalid_program());
                }
                return Ok(value);
            }
            _ => return Err(invalid_program()),
        }
    }
    Err(invalid_program())
}

pub(super) async fn execute(broker: &mut Broker<'_>, source: &str) -> Result<Value, DesktopError> {
    let exe = broker
        .runner()
        .filter(|p| p.is_absolute())
        .ok_or_else(unavailable)?;
    let mut command = Command::new(exe);
    command
        .arg(CHILD_ARG)
        .kill_on_drop(true)
        .env_clear()
        .current_dir(exe.parent().ok_or_else(unavailable)?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let mut child = command.spawn().map_err(|_| unavailable())?;
    let stdin = child.stdin.take().ok_or_else(unavailable)?;
    let stdout = child.stdout.take().ok_or_else(unavailable)?;
    let value = exchange(broker, source, stdin, BufReader::new(stdout)).await?;
    if !child.wait().await.map_err(|_| unavailable())?.success() {
        return Err(unavailable());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frame_reader_rejects_truncation_oversize_and_unexpected_fields() {
        for frame in [
            r#"{"type":"result","v":1,"ok":true,"value":0}"#.to_string(),
            format!("{}\n", " ".repeat(MAX_FRAME + 1)),
            "{\"type\":\"result\",\"v\":1,\"ok\":true,\"value\":1,\"tail\":null}\n".into(),
            "{\"type\":\"result\",\"v\":1,\"ok\":true,\"value\":1,\"v\":1}\n".into(),
        ] {
            assert!(read_frame(&mut frame.as_bytes()).await.is_err());
        }
    }
}
