//! Minimal Model Context Protocol server over stdio (`tidylocal --mcp`).
//!
//! Only JSON-RPC 2.0 + `initialize` / `tools/list` / `tools/call` are needed,
//! so this uses the serde_json already in the binary instead of an MCP SDK.
//! Every tool is dry-run by default; moving files requires `confirm: true`
//! and every path must stay inside the folder the caller explicitly named.

use std::io::{self, BufRead, BufWriter, Write};

use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    commands::{analyze::analyze_files, files::apply_changes_with, scan::scan_files_with_progress},
    db,
    error::TidyError,
    models::{AnalysisOptions, AnalysisRule, ApplyChange, ScanOptions},
    util,
};

const PROTOCOL_VERSION: &str = "2024-11-05";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RpcRequest {
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreviewArgs {
    path: String,
    #[serde(default = "yes")]
    extract_content: bool,
    #[serde(default)]
    recursive: bool,
    #[serde(default = "rules_mode")]
    mode: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    ollama_endpoint: Option<String>,
    #[serde(default)]
    cloud_endpoint: Option<String>,
    #[serde(default)]
    custom_rules: Vec<AnalysisRule>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OrganizeArgs {
    path: String,
    changes: Vec<ApplyChange>,
    #[serde(default)]
    confirm: bool,
    #[serde(default = "rules_mode")]
    mode: String,
    #[serde(default)]
    model: Option<String>,
}

fn yes() -> bool {
    true
}

fn rules_mode() -> String {
    "rules".to_string()
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn tool_text(text: String) -> Value {
    json!({ "content": [{ "type": "text", "text": text }] })
}

fn tool_failure(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

/// Advertised MCP tools. Kept as a function so it can be unit-tested without
/// starting a process or opening pipes.
pub fn tools_list() -> Value {
    json!({
        "tools": [
            {
                "name": "scan_and_preview_folder",
                "description": "Scan a local folder and return TidyLocal's dry-run suggestions (name, destination folder, confidence, reason). Never moves or deletes files.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Absolute folder to scan" },
                        "recursive": { "type": "boolean", "default": false },
                        "extractContent": { "type": "boolean", "default": true },
                        "mode": { "type": "string", "enum": ["rules", "ollama", "cloud"], "default": "rules" },
                        "model": { "type": "string" },
                        "ollamaEndpoint": { "type": "string" },
                        "cloudEndpoint": { "type": "string" },
                        "customRules": {
                            "type": "array",
                            "items": { "type": "object" }
                        }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "organize_folder",
                "description": "Apply chosen suggestions by moving files into organized folders. Requires confirm=true; records every move in SQLite so the desktop app can undo it.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Absolute source folder; all moves must stay inside it" },
                        "changes": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "originalPath": { "type": "string" },
                                    "suggestedName": { "type": "string" },
                                    "targetFolder": { "type": "string" }
                                },
                                "required": ["originalPath", "suggestedName", "targetFolder"]
                            }
                        },
                        "confirm": { "type": "boolean", "description": "Must be true to actually move files" },
                        "mode": { "type": "string", "enum": ["rules", "ollama", "cloud"], "default": "rules" },
                        "model": { "type": "string", "description": "Model label recorded in undo history" }
                    },
                    "required": ["path", "changes", "confirm"]
                }
            }
        ]
    })
}

fn analysis_options(args: &PreviewArgs) -> AnalysisOptions {
    let mode = args.mode.clone();
    AnalysisOptions {
        model: args.model.clone().unwrap_or_else(|| {
            if mode == "cloud" {
                "gpt-4o-mini"
            } else {
                "llama3.2"
            }
            .to_string()
        }),
        ollama_endpoint: args
            .ollama_endpoint
            .clone()
            .unwrap_or_else(|| "http://127.0.0.1:11434".to_string()),
        cloud_endpoint: args
            .cloud_endpoint
            .clone()
            .unwrap_or_else(|| "https://api.openai.com/v1".to_string()),
        cloud_model: args
            .model
            .clone()
            .unwrap_or_else(|| "gpt-4o-mini".to_string()),
        custom_rules: args.custom_rules.clone(),
        mode,
        rename_in_place: false,
        ocr_enabled: false,
        ocr_model: String::new(),
    }
}

async fn preview_folder(arguments: &Value) -> Result<String, TidyError> {
    let args: PreviewArgs = serde_json::from_value(arguments.clone()).map_err(|error| {
        TidyError::Mcp(format!(
            "Invalid scan_and_preview_folder arguments: {error}"
        ))
    })?;
    if args.path.trim().is_empty() {
        return Err(TidyError::Mcp(
            "path must be a non-empty absolute folder".to_string(),
        ));
    }

    let options = ScanOptions {
        recursive: Some(args.recursive),
        extract_content: Some(args.extract_content),
        include_thumbnails: Some(false),
    };
    let files = scan_files_with_progress(&args.path, options, None::<fn(u32, &str)>)?;
    let suggestions = analyze_files(files, analysis_options(&args)).await?;

    serde_json::to_string_pretty(&json!({
        "folder": args.path,
        "count": suggestions.len(),
        "suggestions": suggestions
    }))
    .map_err(|error| TidyError::Mcp(format!("Could not serialize preview: {error}")))
}

async fn organize_folder(arguments: &Value) -> Result<String, TidyError> {
    let args: OrganizeArgs = serde_json::from_value(arguments.clone())
        .map_err(|error| TidyError::Mcp(format!("Invalid organize_folder arguments: {error}")))?;
    if !args.confirm {
        return Err(TidyError::Mcp(
            "Confirmation required: set confirm=true after reviewing the preview.".to_string(),
        ));
    }
    if args.changes.is_empty() {
        return Err(TidyError::Mcp("No changes were supplied.".to_string()));
    }
    for change in &args.changes {
        if !util::path_within(&args.path, &change.original_path) {
            return Err(TidyError::Mcp(format!(
                "Refusing move outside {}: {}",
                args.path, change.original_path
            )));
        }
    }

    let model = args
        .model
        .clone()
        .unwrap_or_else(|| format!("mcp:{}", args.mode));
    let uuid_prefix: String = Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(8)
        .collect();
    let batch_id = format!("mcp-{}-{}", chrono::Utc::now().timestamp(), uuid_prefix);
    let database = db::database_path_standalone()?;
    let result = apply_changes_with(
        Some(&database),
        std::path::Path::new(&args.path),
        batch_id.clone(),
        args.changes,
        model,
    )?;

    serde_json::to_string_pretty(&json!({
        "batchId": batch_id,
        "filesChanged": result.files_changed,
        "skipped": result.skipped,
        "undo": "Open History & Undo in TidyLocal and undo this batch id."
    }))
    .map_err(|error| TidyError::Mcp(format!("Could not serialize result: {error}")))
}

/// Handle one JSON-RPC message. Returns `None` for notifications, which must
/// not produce a response on stdio.
pub async fn handle_request(request: Value) -> Option<Value> {
    let request: RpcRequest = match serde_json::from_value(request) {
        Ok(request) => request,
        Err(_) => return Some(rpc_error(Value::Null, -32600, "Invalid Request")),
    };

    // JSON-RPC notifications have no id; never answer them.
    let id = request.id?;

    let result = match request.method.as_str() {
        "initialize" => rpc_ok(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "tidylocal", "version": APP_VERSION }
            }),
        ),
        "ping" => rpc_ok(id, json!({})),
        "tools/list" => rpc_ok(id, tools_list()),
        "tools/call" => {
            let params = request.params.unwrap_or(Value::Null);
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let arguments = params
                .get("arguments")
                .or_else(|| params.get("params"))
                .cloned()
                .unwrap_or_else(|| json!({}));

            let outcome = match name.as_str() {
                "scan_and_preview_folder" => preview_folder(&arguments).await,
                "organize_folder" => organize_folder(&arguments).await,
                _ => Err(TidyError::Mcp(format!("Unknown tool: {name}"))),
            };
            match outcome {
                Ok(text) => rpc_ok(id, tool_text(text)),
                Err(error) => rpc_ok(id, tool_failure(&error.to_string())),
            }
        }
        _ => rpc_error(id, -32601, "Method not found"),
    };

    Some(result)
}

/// Newline-delimited JSON-RPC over stdin/stdout, as used by Claude Desktop and
/// Cursor. All log output stays on stderr so the protocol stream stays clean.
pub fn run_stdio() {
    crate::init_tracing();
    crate::indexer::register_vec_extension();
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!("TidyLocal MCP: could not start runtime: {error}");
            return;
        }
    };

    runtime.block_on(async {
        let stdin = io::stdin();
        let stdout = io::stdout();
        let mut writer = BufWriter::new(stdout.lock());

        for line in stdin.lock().lines() {
            let line = match line {
                Ok(line) => line,
                Err(_) => break,
            };
            if line.trim().is_empty() {
                continue;
            }
            let request: Value = match serde_json::from_str(&line) {
                Ok(value) => value,
                Err(_) => {
                    let _ = writeln!(writer, "{}", rpc_error(Value::Null, -32700, "Parse error"));
                    let _ = writer.flush();
                    continue;
                }
            };
            if let Some(response) = handle_request(request).await {
                if writeln!(writer, "{response}").is_err() {
                    break;
                }
                let _ = writer.flush();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_list_exposes_both_tools_with_confirmation() {
        let list = tools_list();
        let tools = list["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0]["name"], "scan_and_preview_folder");
        assert_eq!(tools[1]["name"], "organize_folder");
        let required = tools[1]["inputSchema"]["required"]
            .as_array()
            .expect("required");
        assert!(required.iter().any(|value| value == "confirm"));
    }

    #[test]
    fn errors_follow_json_rpc_shape() {
        let error = rpc_error(json!(7), -32601, "Method not found");
        assert_eq!(error["jsonrpc"], "2.0");
        assert_eq!(error["id"], 7);
        assert_eq!(error["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn initialize_advertises_tool_support() {
        let response = handle_request(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        }))
        .await
        .expect("response");
        assert_eq!(response["result"]["serverInfo"]["name"], "tidylocal");
        assert_eq!(response["result"]["serverInfo"]["version"], APP_VERSION);
        assert!(response["result"]["capabilities"]["tools"].is_object());
    }

    #[tokio::test]
    async fn notifications_are_not_answered() {
        let response = handle_request(json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .await;
        assert!(response.is_none());
    }

    #[tokio::test]
    async fn unknown_method_returns_method_not_found() {
        let response = handle_request(json!({
            "jsonrpc": "2.0",
            "id": "abc",
            "method": "does/not/exist"
        }))
        .await
        .expect("response");
        assert_eq!(response["error"]["code"], -32601);
        assert_eq!(response["id"], "abc");
    }

    #[test]
    fn tool_schema_never_requests_a_cloud_api_key() {
        let rendered = tools_list().to_string();
        assert!(!rendered.contains("cloudApiKey"));
        assert!(!rendered.contains("cloud_api_key"));
    }

    #[tokio::test]
    async fn organize_tool_rejects_parent_traversal_original_paths() {
        let response = handle_request(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "organize_folder",
                "arguments": {
                    "path": "C:/Downloads",
                    "changes": [{
                        "originalPath": "C:/Downloads/../Documents/secret.pdf",
                        "suggestedName": "secret.pdf",
                        "targetFolder": "Documents"
                    }],
                    "confirm": true
                }
            }
        }))
        .await
        .expect("response");
        assert_eq!(response["result"]["isError"], true);
        assert!(response["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .contains("Refusing move outside"));
    }

    #[tokio::test]
    async fn organize_tool_refuses_moves_without_confirmation() {
        let response = handle_request(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "organize_folder",
                "arguments": {
                    "path": "C:/Downloads",
                    "changes": [{
                        "originalPath": "C:/Downloads/a.pdf",
                        "suggestedName": "2026-01-01 A.pdf",
                        "targetFolder": "Documents/Invoices"
                    }],
                    "confirm": false
                }
            }
        }))
        .await
        .expect("response");
        assert_eq!(response["result"]["isError"], true);
        assert!(response["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .contains("confirm"));
    }
}
