//! AGENT-API-7 (= P16) — the MCP stdio adapter
//! (docs/plans/agent-api-mcp-v1.md).
//!
//! `alpha-factor-forge-service mcp --data-dir <ws>` speaks JSON-RPC 2.0 over
//! stdio, one message per line. Its tools are generated from the agent
//! catalog (`command-catalog-v1`), and every `tools/call` is exactly one
//! `agent_cli::call`: it owns the workspace, runs one command through the
//! shared dispatcher and releases it, so the same boundary rules (B1–B8)
//! hold and nothing new can be reached. Stdout carries protocol messages
//! only; progress and diagnostics go to stderr.

// Called by the service binary only; the desktop compiles this module unused.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{json, value::RawValue, Value};

use super::agent_cli::{self, Kind};
use super::agent_market;

/// Protocol versions this server speaks, newest first (M8).
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// `serverInfo.name` (M9). Never `memory`.
pub const SERVER_NAME: &str = "alpha-factor-forge";
/// The optional argument that carries a request id (M4).
pub const REQUEST_ID_ARGUMENT: &str = "requestId";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// M3: the tool name of a catalog command (`dataset.import` → `dataset_import`).
pub fn tool_name(command: &str) -> String {
    command.replace('.', "_")
}

/// The catalog command a tool name stands for.
pub fn command_of(tool: &str) -> Option<agent_cli::Entry> {
    agent_cli::catalog()
        .into_iter()
        .find(|entry| tool_name(entry.name) == tool)
}

fn takes_request_id(entry: &agent_cli::Entry) -> bool {
    agent_cli::idempotency(entry) == "requestId"
}

/// MCP `idempotentHint`: repeating identical arguments has no further effect.
fn idempotent_by_arguments(entry: &agent_cli::Entry) -> bool {
    entry.kind == Kind::Read || agent_cli::idempotency(entry) == "content"
}

/// One tool per catalog command (M3, M4, M10).
pub fn tools() -> Vec<Value> {
    agent_cli::catalog()
        .iter()
        .map(|entry| {
            let mut schema = entry.input_schema.clone();
            if takes_request_id(entry) {
                // A named-contract schema (a discovery config) has no
                // property list; the id is added to one either way.
                if let Some(object) = schema.as_object_mut() {
                    let properties = object
                        .entry("properties")
                        .or_insert_with(|| json!({}));
                    if let Some(properties) = properties.as_object_mut() {
                        properties.insert(
                            REQUEST_ID_ARGUMENT.into(),
                            json!({
                                "type": "string",
                                "minLength": 1,
                                "maxLength": 128,
                                "description": "Repeat a call with the same id to replay its first outcome instead of acting twice.",
                            }),
                        );
                    }
                }
            }
            let mut description = format!(
                "{} Kind: {}. Idempotency: {}.",
                entry.summary,
                entry.kind.as_str(),
                agent_cli::idempotency(entry)
            );
            if !entry.boundary.is_empty() {
                description.push_str(&format!(
                    " Boundary: {} (docs/agent-api.md).",
                    entry.boundary.join(", ")
                ));
            }
            json!({
                "name": tool_name(entry.name),
                "title": entry.name,
                "description": description,
                "inputSchema": schema,
                "annotations": {
                    "readOnlyHint": entry.kind == Kind::Read,
                    // MCP: identical arguments repeat with no further effect.
                    // True for reads and content-idempotent writes; a
                    // `requestId` command repeats only with the same, optional,
                    // id, so identical arguments without one act again.
                    "idempotentHint": idempotent_by_arguments(entry),
                    "destructiveHint": false,
                    "openWorldHint": entry.name == agent_market::FETCH,
                },
            })
        })
        .collect()
}

/// A JSON-RPC message as received: `params` kept as raw text so a tool's
/// argument numbers reach the command in the caller's own tokens (M5).
#[derive(Deserialize)]
struct Incoming {
    jsonrpc: Option<String>,
    id: Option<Box<RawValue>>,
    method: Option<String>,
    params: Option<Box<RawValue>>,
}

#[derive(Deserialize)]
struct CallParams {
    name: String,
    arguments: Option<Box<RawValue>>,
}

/// The server: one workspace, the negotiated protocol version.
pub struct Server {
    data_dir: Option<PathBuf>,
    protocol: &'static str,
}

impl Server {
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        Self {
            data_dir,
            protocol: PROTOCOL_VERSIONS[0],
        }
    }

    /// Serve until `input` ends. Every response is one line on `output`.
    pub fn serve(
        &mut self,
        input: impl BufRead,
        output: &mut dyn Write,
        log: &mut dyn Write,
    ) -> std::io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(response) = self.handle(&line, log) {
                writeln!(output, "{response}")?;
                output.flush()?;
            }
        }
        Ok(())
    }

    /// One message in, at most one response out (notifications get none).
    pub fn handle(&mut self, line: &str, log: &mut dyn Write) -> Option<Value> {
        if line.trim_start().starts_with('[') {
            return Some(error(
                Value::Null,
                INVALID_REQUEST,
                "batches are not supported",
            ));
        }
        let incoming: Incoming = match serde_json::from_str(line) {
            Ok(incoming) => incoming,
            Err(parse) => {
                return Some(error(
                    Value::Null,
                    PARSE_ERROR,
                    &format!("parse error: {parse}"),
                ))
            }
        };
        let id = incoming
            .id
            .as_ref()
            .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok());
        let Some(id) = id else {
            // A notification (`notifications/initialized` and others): no reply.
            return None;
        };
        if incoming.jsonrpc.as_deref() != Some("2.0") {
            return Some(error(id, INVALID_REQUEST, "jsonrpc must be \"2.0\""));
        }
        let params = incoming.params.as_deref().map(RawValue::get);
        match incoming.method.as_deref() {
            Some("initialize") => Some(success(id, self.initialize(params))),
            Some("ping") => Some(success(id, json!({}))),
            Some("tools/list") => Some(success(id, json!({ "tools": tools() }))),
            Some("tools/call") => Some(match self.call_tool(params, log) {
                Ok(result) => success(id, result),
                Err(message) => error(id, INVALID_PARAMS, &message),
            }),
            Some(method) => Some(error(
                id,
                METHOD_NOT_FOUND,
                &format!("method not found: {method}"),
            )),
            None => Some(error(id, INVALID_REQUEST, "method is required")),
        }
    }

    fn initialize(&mut self, params: Option<&str>) -> Value {
        let requested = params
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .and_then(|params| params["protocolVersion"].as_str().map(str::to_owned));
        self.protocol = PROTOCOL_VERSIONS
            .iter()
            .copied()
            .find(|version| Some(*version) == requested.as_deref())
            .unwrap_or(PROTOCOL_VERSIONS[0]);
        json!({
            "protocolVersion": self.protocol,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
            "instructions": "AlphaFactorForge research commands (docs/agent-api.md). Results never include Test-segment evidence; each call owns the workspace only for that call.",
        })
    }

    /// `tools/call`: an unknown tool or malformed params is a protocol
    /// error; a refused command is a tool result with `isError` (M6, M7).
    fn call_tool(&self, params: Option<&str>, log: &mut dyn Write) -> Result<Value, String> {
        let params: CallParams = serde_json::from_str(params.unwrap_or("null"))
            .map_err(|error| format!("invalid tools/call params: {error}"))?;
        let entry =
            command_of(&params.name).ok_or_else(|| format!("unknown tool: {}", params.name))?;
        let (payload, request_id) = split_arguments(params.arguments.as_deref(), &entry)?;
        let document = self.run(&entry, &payload, request_id, log);
        let is_error = document.get("error").is_some();
        let mut result = json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&document).unwrap_or_default(),
            }],
            "isError": is_error,
        });
        if self.protocol >= "2025-06-18" {
            result["structuredContent"] = document;
        }
        Ok(result)
    }

    /// The CLI document of one command, exactly as `call` prints it.
    fn run(
        &self,
        entry: &agent_cli::Entry,
        payload: &str,
        request_id: Option<String>,
        log: &mut dyn Write,
    ) -> Value {
        let refused = |code: &str, message: String, retryable: bool| json!({ "error": { "code": code, "message": message, "retryable": retryable } });
        let dir =
            if entry.scope == agent_cli::Scope::Catalog {
                PathBuf::new()
            } else {
                match agent_cli::resolve(self.data_dir.clone()) {
                    Some(dir) => dir,
                    None => return refused(
                        "Validation",
                        "cannot resolve the workspace directory; start the server with --data-dir"
                            .into(),
                        false,
                    ),
                }
            };
        if entry.scope != agent_cli::Scope::Catalog {
            if let Err(error) = std::fs::create_dir_all(&dir) {
                return refused(
                    "Validation",
                    format!("cannot create {}: {error}", dir.display()),
                    false,
                );
            }
        }
        match agent_cli::call(&dir, entry.name, payload, request_id, log) {
            Ok(output) => output.document,
            Err(crate::error::AppError::NotOwner(message)) => refused("NotOwner", message, true),
            Err(other) => refused("Validation", other.to_string(), false),
        }
    }
}

/// M4/M5: the payload text (every member in the caller's own JSON text) and
/// the request id, taken out of the arguments for `requestId` commands.
fn split_arguments(
    arguments: Option<&RawValue>,
    entry: &agent_cli::Entry,
) -> Result<(String, Option<String>), String> {
    let Some(arguments) = arguments else {
        return Ok(("{}".into(), None));
    };
    let mut members: BTreeMap<String, Box<RawValue>> = serde_json::from_str(arguments.get())
        .map_err(|error| format!("tool arguments must be a JSON object: {error}"))?;
    let request_id = if takes_request_id(entry) {
        match members.remove(REQUEST_ID_ARGUMENT) {
            None => None,
            Some(raw) => Some(
                serde_json::from_str::<String>(raw.get())
                    .map_err(|_| format!("{REQUEST_ID_ARGUMENT} must be a string"))?,
            ),
        }
    } else {
        None
    };
    let text = members
        .iter()
        .map(|(key, value)| {
            format!(
                "{}:{}",
                serde_json::to_string(key).unwrap_or_default(),
                value.get()
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    Ok((format!("{{{text}}}"), request_id))
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Serve on this process's stdio (the `mcp` subcommand).
pub fn serve_stdio(data_dir: Option<PathBuf>) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut stderr = std::io::stderr();
    Server::new(data_dir).serve(stdin.lock(), &mut stdout, &mut stderr)
}

/// The workspace `mcp` would use: the same resolution as `call`.
pub fn workspace(data_dir: Option<PathBuf>) -> Option<PathBuf> {
    agent_cli::resolve(data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn every_catalog_command_is_one_valid_uniquely_named_tool() {
        let tools = tools();
        let catalog = agent_cli::catalog();
        assert_eq!(tools.len(), catalog.len());
        let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        for name in &names {
            assert!(
                !name.is_empty()
                    && name.len() <= 64
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "{name}"
            );
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), catalog.len(), "unique names");
        for (tool, entry) in tools.iter().zip(&catalog) {
            assert_eq!(
                command_of(tool["name"].as_str().unwrap()).unwrap().name,
                entry.name
            );
            assert_eq!(tool["title"], entry.name);
            assert_eq!(
                tool["annotations"]["readOnlyHint"],
                entry.kind == Kind::Read
            );
            assert_eq!(tool["annotations"]["destructiveHint"], false);
            assert_eq!(
                tool["annotations"]["openWorldHint"],
                entry.name == "market.fetch"
            );
            // A `requestId` command without its optional id acts again on
            // identical arguments, so it must not claim idempotency.
            assert_eq!(
                tool["annotations"]["idempotentHint"],
                entry.kind == Kind::Read || agent_cli::idempotency(entry) == "content",
                "{}",
                entry.name
            );
            // M4: the catalog never uses the key the adapter adds.
            assert!(entry.input_schema["properties"]
                .get(REQUEST_ID_ARGUMENT)
                .is_none());
            let has = tool["inputSchema"]["properties"]
                .get(REQUEST_ID_ARGUMENT)
                .is_some();
            assert_eq!(has, takes_request_id(entry), "{}", entry.name);
        }
        assert!(
            command_of("dataset.import").is_none(),
            "only tool names resolve"
        );
        let hint = |name: &str| {
            tools.iter().find(|t| t["name"] == name).unwrap()["annotations"]["idempotentHint"]
                .clone()
        };
        assert_eq!(hint("evaluation_run"), false);
        assert_eq!(hint("discovery_cancel"), false);
        assert_eq!(hint("dataset_import"), true);
        assert_eq!(hint("strategy_save"), true);
        assert_eq!(hint("result_list"), true);
    }

    #[test]
    fn arguments_keep_every_member_token_and_lift_the_request_id() {
        let entry = agent_cli::find("evaluation.run").unwrap();
        let raw: Box<RawValue> = serde_json::from_str(
            r#"{"strategyId":1,"x":0.0036944444444444438,"requestId":"r-1","s":"a\"b"}"#,
        )
        .unwrap();
        let (payload, id) = split_arguments(Some(&raw), &entry).unwrap();
        assert_eq!(id.as_deref(), Some("r-1"));
        assert_eq!(
            payload,
            r#"{"s":"a\"b","strategyId":1,"x":0.0036944444444444438}"#
        );
        // A read command keeps `requestId` as an ordinary (refused) key.
        let read = agent_cli::find("dataset.list").unwrap();
        let (payload, id) = split_arguments(Some(&raw), &read).unwrap();
        assert!(id.is_none() && payload.contains("\"requestId\":\"r-1\""));
        assert_eq!(split_arguments(None, &read).unwrap().0, "{}");
        let bad: Box<RawValue> = serde_json::from_str("[1]").unwrap();
        assert!(split_arguments(Some(&bad), &read).is_err());
        let bad_id: Box<RawValue> = serde_json::from_str(r#"{"requestId":7}"#).unwrap();
        assert!(split_arguments(Some(&bad_id), &entry).is_err());
    }

    #[test]
    fn the_protocol_layer_answers_with_json_rpc_codes() {
        let mut server = Server::new(Some(Path::new("unused").to_path_buf()));
        let mut log = Vec::new();
        let mut ask = |line: &str| server.handle(line, &mut log);
        let init = ask(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], SERVER_NAME);
        assert_ne!(init["result"]["serverInfo"]["name"], "memory");
        assert!(init["result"]["capabilities"]["tools"].is_object());
        let newest = ask(r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2099-01-01"}}"#).unwrap();
        assert_eq!(newest["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        assert!(ask(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        assert_eq!(
            ask(r#"{"jsonrpc":"2.0","id":"p","method":"ping"}"#).unwrap()["result"],
            json!({})
        );
        let codes = [
            ("{not json", PARSE_ERROR),
            (
                r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#,
                INVALID_REQUEST,
            ),
            (
                r#"{"jsonrpc":"1.0","id":3,"method":"ping"}"#,
                INVALID_REQUEST,
            ),
            (r#"{"jsonrpc":"2.0","id":4}"#, INVALID_REQUEST),
            (
                r#"{"jsonrpc":"2.0","id":5,"method":"resources/list"}"#,
                METHOD_NOT_FOUND,
            ),
            (
                r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"nope"}}"#,
                INVALID_PARAMS,
            ),
            (
                r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"arguments":{}}}"#,
                INVALID_PARAMS,
            ),
            (
                r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"dataset_list","arguments":[]}}"#,
                INVALID_PARAMS,
            ),
        ];
        for (line, code) in codes {
            let response = ask(line).unwrap_or_else(|| panic!("{line}: no response"));
            assert_eq!(response["error"]["code"], code, "{line}: {response}");
            assert_eq!(response["jsonrpc"], "2.0");
        }
        let listed = ask(r#"{"jsonrpc":"2.0","id":9,"method":"tools/list"}"#).unwrap();
        assert_eq!(
            listed["result"]["tools"].as_array().unwrap().len(),
            agent_cli::catalog().len()
        );
        // A catalog tool needs no workspace. Under 2025-06-18 the document is
        // also structured content.
        let call = r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"commands_list","arguments":{}}}"#;
        let catalog = ask(call).unwrap();
        assert_eq!(catalog["result"]["isError"], false);
        let text = catalog["result"]["content"][0]["text"].as_str().unwrap();
        let document: Value = serde_json::from_str(text).unwrap();
        assert_eq!(
            document["result"]["catalogVersion"],
            agent_cli::CATALOG_VERSION
        );
        assert_eq!(catalog["result"]["structuredContent"], document);
        ask(
            r#"{"jsonrpc":"2.0","id":11,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        );
        let older = ask(call).unwrap();
        assert!(
            older["result"].get("structuredContent").is_none(),
            "2024-11-05 has no structuredContent"
        );
        assert_eq!(older["result"]["content"], catalog["result"]["content"]);
    }
}
