//! A project-bound, newline-delimited MCP server. Only responses go to stdout.
mod scope;
mod tools;

use anyhow::Result;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
};
use tools::Tools;

const PROTOCOLS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const MAX_FRAME: usize = 1024 * 1024;
// This limit counts UTF-8 bytes in the tool's text body before JSON-RPC escaping.
const MAX_RESULT_TEXT_BYTES: usize = 1024 * 1024;

pub fn serve(project: &Path) -> Result<()> {
    serve_io(project, None, io::stdin().lock(), io::stdout().lock())
}

pub fn serve_with_exports(project: &Path, output_root: &Path) -> Result<()> {
    serve_io(
        project,
        Some(output_root),
        io::stdin().lock(),
        io::stdout().lock(),
    )
}

fn error(id: &Value, code: i32, msg: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg}})
}
fn ok(id: &Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

#[derive(PartialEq)]
enum Phase {
    Fresh,
    Initialized,
    Ready,
}

struct Session {
    tools: Tools,
    phase: Phase,
}

impl Session {
    fn handle(&mut self, v: Value) -> Option<Value> {
        let id = v.get("id");
        if v.get("jsonrpc").and_then(Value::as_str) != Some("2.0") || !v.is_object() {
            return Some(error(&Value::Null, -32600, "Invalid JSON-RPC request"));
        }
        if id.is_some_and(|v| !v.is_string() && !v.is_i64() && !v.is_u64()) {
            return Some(error(&Value::Null, -32600, "Invalid request ID"));
        }
        let Some(method) = v.get("method").and_then(Value::as_str) else {
            if id.is_some() && (v.get("result").is_some() || v.get("error").is_some()) {
                return None;
            }
            return Some(error(
                id.unwrap_or(&Value::Null),
                -32600,
                "Method must be a string",
            ));
        };
        let Some(id) = id else {
            if method == "notifications/initialized" && self.phase == Phase::Initialized {
                self.phase = Phase::Ready;
            }
            return None;
        };
        let empty = json!({});
        let params = v.get("params").unwrap_or(&empty);
        if !params.is_object() {
            return Some(error(id, -32602, "Params must be an object"));
        }
        if method == "ping" {
            return Some(ok(id, json!({})));
        }
        if method == "initialize" {
            if self.phase != Phase::Fresh {
                return Some(error(id, -32600, "Session already initialized"));
            }
            let proposed = params.get("protocolVersion").and_then(Value::as_str);
            if proposed.is_none()
                || !params.get("capabilities").is_some_and(Value::is_object)
                || !params
                    .pointer("/clientInfo/name")
                    .is_some_and(Value::is_string)
                || !params
                    .pointer("/clientInfo/version")
                    .is_some_and(Value::is_string)
            {
                return Some(error(id, -32602, "Invalid initialization parameters"));
            }
            let protocol = proposed
                .filter(|p| PROTOCOLS.contains(p))
                .unwrap_or(PROTOCOLS[0]);
            self.phase = Phase::Initialized;
            return Some(ok(
                id,
                json!({"protocolVersion":protocol,"capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"numera-comic-builder","version":env!("CARGO_PKG_VERSION")}}),
            ));
        }
        if self.phase != Phase::Ready {
            return Some(error(id, -32002, "Session is not initialized"));
        }
        match method {
            "tools/list" => {
                if params.get("cursor").is_some() {
                    Some(error(id, -32602, "Unknown list cursor"))
                } else {
                    Some(ok(id, json!({"tools":self.tools.list()})))
                }
            }
            "tools/call" => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return Some(error(id, -32602, "Tool name is required"));
                };
                if !self.tools.known(name) {
                    return Some(error(id, -32602, "Unknown or disabled tool"));
                }
                let args = params.get("arguments").unwrap_or(&empty);
                if !args.is_object() {
                    return Some(error(id, -32602, "Tool arguments must be an object"));
                }
                let (body, is_error) = match self.tools.call(name, args.clone()) {
                    Ok(data) => (data.to_string(), false),
                    Err(reason) => (
                        builder_store::sanitize_diagnostic(&format!("{reason:#}"))
                            .chars()
                            .take(1024)
                            .collect(),
                        true,
                    ),
                };
                let result = if body.len() > MAX_RESULT_TEXT_BYTES {
                    json!({"isError":true,"content":[{"type":"text","text":"Result exceeds the MCP output limit; inspect the project locally."}]})
                } else {
                    json!({"isError":is_error,"content":[{"type":"text","text":body}]})
                };
                Some(ok(id, result))
            }
            _ => Some(error(id, -32601, "Method not found")),
        }
    }
}

/// An injectable transport with the same framing, path policy and tools used by stdio.
pub fn serve_io(
    project: &Path,
    output_root: Option<&Path>,
    mut input: impl BufRead,
    mut output: impl Write,
) -> Result<()> {
    let mut session = Session {
        tools: Tools::new(project, output_root)?,
        phase: Phase::Fresh,
    };
    let mut frame = Vec::new();
    loop {
        frame.clear();
        if input
            .by_ref()
            .take((MAX_FRAME + 1) as u64)
            .read_until(b'\n', &mut frame)?
            == 0
        {
            break;
        }
        let response = if frame.len() > MAX_FRAME {
            if frame.last() != Some(&b'\n') {
                input.skip_until(b'\n')?;
            }
            Some(error(
                &Value::Null,
                -32600,
                "Message exceeds the MCP input limit",
            ))
        } else if frame.iter().all(u8::is_ascii_whitespace) {
            None
        } else {
            match serde_json::from_slice(&frame) {
                Ok(v) => session.handle(v),
                Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
            }
        };
        if let Some(message) = response {
            serde_json::to_writer(&mut output, &message)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}
