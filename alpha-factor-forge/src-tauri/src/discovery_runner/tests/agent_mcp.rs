//! AGENT-API-7: the MCP adapter over a REAL file-based workspace — tools
//! are the catalog, every call is one `agent_cli::call`, number tokens and
//! request ids survive JSON-RPC, and refusals are tool results.
use super::agent_cli::{import_payload, params_strategy, workspace_with_dataset};
use super::*;
use crate::db::ownership::HolderKind;
use crate::runtime::mcp::Server;
use crate::runtime::open_workspace;

struct Session {
    server: Server,
    next: i64,
}

impl Session {
    fn new(dir: &std::path::Path) -> Self {
        let mut session = Self {
            server: Server::new(Some(dir.to_path_buf())),
            next: 0,
        };
        let init = session.send(
            "initialize",
            r#"{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}"#,
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(session
            .server
            .handle(
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                &mut Vec::new()
            )
            .is_none());
        session
    }

    fn send(&mut self, method: &str, params: &str) -> Value {
        self.next += 1;
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":{},"method":"{method}","params":{params}}}"#,
            self.next
        );
        let response = self
            .server
            .handle(&line, &mut Vec::new())
            .expect("a request gets a response");
        assert_eq!(response["id"], self.next, "{response}");
        response
    }

    /// `tools/call` with the arguments as raw JSON text; returns
    /// (isError, the CLI document).
    fn tool(&mut self, name: &str, arguments: &str) -> (bool, Value) {
        let response = self.send(
            "tools/call",
            &format!(r#"{{"name":"{name}","arguments":{arguments}}}"#),
        );
        let result = &response["result"];
        assert!(result.is_object(), "{name}: {response}");
        // Read the text with the rounded reader: the default parse can move
        // an ulp, and the structured content carries the exact numbers.
        let text: Value = crate::runtime::agent_cli::parse_stored_json(
            result["content"][0]["text"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(result["structuredContent"], text, "{name}");
        (result["isError"].as_bool().unwrap(), text)
    }

    fn ok(&mut self, name: &str, arguments: &str) -> Value {
        let (is_error, document) = self.tool(name, arguments);
        assert!(!is_error, "{name}: {document}");
        document
    }
}

#[test]
fn an_agent_runs_the_whole_flow_through_mcp_tools() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let mut mcp = Session::new(&dir);
    let tools = mcp.send("tools/list", "{}")["result"]["tools"].clone();
    assert_eq!(
        tools.as_array().unwrap().len(),
        crate::runtime::agent_cli::catalog().len()
    );

    let info = mcp.ok("system_info", "{}");
    assert_eq!(info["result"]["holderKind"], "service");
    let imported = mcp.ok(
        "dataset_import",
        &import_payload(&alternating_candles(240, 1_600_000_000_000)).to_string(),
    );
    let dataset_id = imported["result"]["datasetId"].as_i64().unwrap();

    // M5: a number token survives JSON-RPC exactly (AGENT-API-4's case).
    const LITERAL: &str = "0.00369444444444000169";
    let mut strategy = params_strategy();
    strategy["feePct"] = json!("__FEE__");
    let strategy_text = strategy.to_string().replace("\"__FEE__\"", LITERAL);
    let saved = mcp.ok(
        "strategy_save",
        &format!(r#"{{"name":"mcp token","strategy":{strategy_text}}}"#),
    );
    let inner = strategy_text.trim().strip_prefix('{').unwrap();
    let document = format!(
        r#"{{"definitionVersion":"manual-strategy-definition-v1","numericPolicy":"json-f64-roundtrip-v1",{inner}"#
    );
    assert_eq!(
        saved["result"]["strategyHash"],
        json!(crate::identity::strategy_hash_from_definition_json(&document).unwrap()),
        "the desktop identity of the caller's own text"
    );

    // Evaluate, replay by requestId, report.
    let plain = mcp.ok(
        "strategy_save",
        &json!({ "name": "mcp plain", "strategy": params_strategy() }).to_string(),
    );
    let strategy_id = plain["result"]["strategyId"].as_i64().unwrap();
    let arguments =
        json!({ "strategyId": strategy_id, "datasetId": dataset_id, "requestId": "mcp-eval" })
            .to_string();
    let evaluated = mcp.ok("evaluation_run", &arguments);
    assert_eq!(evaluated["requestId"], "mcp-eval");
    assert_eq!(evaluated["result"]["status"], "completed");
    let run_id = evaluated["result"]["runId"].clone();
    let replayed = mcp.ok("evaluation_run", &arguments);
    assert_eq!(
        replayed["result"]["runId"], run_id,
        "same requestId, same run"
    );
    assert_eq!(
        replayed["result"]["outcome"],
        evaluated["result"]["outcome"]
    );
    let attempt = mcp.ok(
        "research_attempt_list",
        &json!({ "discoveryRunId": run_id }).to_string(),
    )["result"]["attempts"][0]["id"]
        .clone();
    let report = mcp.ok(
        "report_build",
        &json!({ "attemptId": attempt, "segment": "validation", "format": "csv" }).to_string(),
    );
    assert!(report["result"]["text"]
        .as_str()
        .unwrap()
        .starts_with("entry_time,"));

    // A refused command is a tool result with isError, not a protocol error.
    let (is_error, refused) = mcp.tool(
        "evaluation_run",
        &json!({ "strategyId": strategy_id, "datasetId": dataset_id, "gateConfig": {} })
            .to_string(),
    );
    assert!(is_error);
    assert_eq!(refused["error"]["code"], "Validation");
    let (is_error, refused) = mcp.tool(
        "report_build",
        &json!({ "attemptId": attempt, "segment": "test" }).to_string(),
    );
    assert!(
        is_error && refused["error"]["message"].as_str().unwrap().contains("B1"),
        "{refused}"
    );

    // M2: the workspace is owned per call; another owner gets NotOwner.
    let holder = open_workspace(&dir.join(crate::db::DB_FILE_NAME), HolderKind::Service).unwrap();
    let (is_error, held) = mcp.tool("dataset_list", "{}");
    assert!(is_error);
    assert_eq!(
        (
            held["error"]["code"].as_str(),
            held["error"]["retryable"].as_bool()
        ),
        (Some("NotOwner"), Some(true))
    );
    drop(holder);
    assert!(!mcp.tool("dataset_list", "{}").0, "released again");
}
