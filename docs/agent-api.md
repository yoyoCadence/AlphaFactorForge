<!-- Generated from runtime/agent_cli.rs (command-catalog-v1). Do not edit by hand:
     AFF_WRITE_AGENT_API_DOC=1 cargo test agent_api_doc_matches_the_catalog -->
# AlphaFactorForge agent API (`command-catalog-v1`)

Agents call research functions through one command line instead of driving the UI or reading the source. Everything runs in the agent's own environment: no desktop, long-running service or network endpoint is needed. Plan and decisions: [`docs/plans/agent-api-plan-v1.md`](plans/agent-api-plan-v1.md).

## Build (no GUI packages needed)

```bash
cd alpha-factor-forge/src-tauri
cargo build --locked --no-default-features --bin alpha-factor-forge-service
```

The binary is `target/debug/alpha-factor-forge-service` (`.exe` on Windows).

## Use

```bash
alpha-factor-forge-service commands --json
alpha-factor-forge-service call <command> --data-dir <workspace> [--payload '<json>' | --payload-file <file>] [--request-id <id>]
```

- `--data-dir` is the workspace directory (created on first use; defaults to `AFF_DATA_DIR`, then the desktop's data directory). Every workspace of one user shares the trial registry at `<local data dir>/com.alphafactorforge.trial-ledger` (Linux: `~/.local/share/…`), outside any workspace; keep it for durable trial counts.
- Each `call` owns the workspace for that one command and releases it. It is refused (exit 2) while the desktop or a service owns the same workspace.
- Stdout is exactly one JSON document: `{"result": …}` or `{"error": {"code", "message", "retryable"}}`. Mutating commands also return `requestId`; repeating a call with the same `--request-id` replays the first outcome instead of acting twice.
- Long-running commands wait in the foreground until the run is paused, completed, failed or cancelled and its coordinator has exited, print progress lines to stderr, and add the final snapshot as `finalRun`. An interrupted run is paused on the next open and can be continued with `discovery.resume`.
- Exit codes: 0 success; 1 refused (see `error.code`); 2 workspace owned by another host (`error.code` `NotOwner`, retryable once it is released); 3 workspace schema newer than this build; 64 usage. Every exit prints the JSON document.

## Boundary rules

- **B5**: a discovery or campaign start must carry the frozen default `gateConfig`/`scoreConfig`. Agents cannot tune the gate.
- Not offered: shell, SQL, file paths inside the API, live trading, API keys, Test-segment results.

## Commands

| Command | Kind | Summary |
| --- | --- | --- |
| `commands.list` | read | This catalog: every command with its kind, JSON Schemas, errors and boundary rules. Needs no workspace. |
| `system.info` | read | Identity of the opened workspace and the protocol versions this build speaks. |
| `ownership.read` | read | The workspace ownership row (epoch, holder, heartbeat) and workspace id. |
| `events.read` | read | One page of the committed research event ledger after a cursor (research-event-v1). |
| `discovery.active` | read | The active discovery run's progress snapshot, or null when none is active. |
| `discovery.progress` | read | One run's progress snapshot by id. |
| `discovery.start` | long-running | Start a discovery run from a discovery config; waits in the foreground until the run stops. |
| `discovery.pause` | mutating | Pause a run at its next checkpoint. |
| `discovery.resume` | long-running | Resume a paused run; waits in the foreground until it stops again. |
| `discovery.cancel` | mutating | Cancel a run; completed results are kept. |
| `campaign.freeze` | mutating | Validate and store a research campaign declaration; returns its content id. |
| `campaign.start` | long-running | Start discovery for one instrument of a frozen campaign; waits in the foreground until the run stops. |

### `commands.list`

This catalog: every command with its kind, JSON Schemas, errors and boundary rules. Needs no workspace. Kind: read. Errors: Validation.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "catalogVersion": {
      "const": "command-catalog-v1"
    },
    "commands": {
      "type": "array"
    }
  },
  "required": [
    "catalogVersion",
    "commands"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call commands.list --data-dir ./workspace --payload '{}'
```

### `system.info`

Identity of the opened workspace and the protocol versions this build speaks. Kind: read. Errors: Validation.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "catalogVersion": {
      "const": "command-catalog-v1"
    },
    "commandProtocolVersion": {
      "const": "research-command-v1"
    },
    "dataDir": {
      "type": "string"
    },
    "epoch": {
      "type": "integer"
    },
    "eventProtocolVersion": {
      "const": "research-event-v1"
    },
    "holderKind": {
      "type": "string"
    },
    "serviceVersion": {
      "type": "string"
    },
    "workspaceId": {
      "type": "string"
    }
  },
  "required": [
    "workspaceId",
    "epoch",
    "holderKind",
    "dataDir",
    "catalogVersion",
    "commandProtocolVersion",
    "eventProtocolVersion",
    "serviceVersion"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call system.info --data-dir ./workspace --payload '{}'
```

### `ownership.read`

The workspace ownership row (epoch, holder, heartbeat) and workspace id. Kind: read. Errors: Validation, Busy.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "ownership": {
      "type": [
        "object",
        "null"
      ]
    },
    "workspaceId": {
      "type": "string"
    }
  },
  "required": [
    "ownership",
    "workspaceId"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call ownership.read --data-dir ./workspace --payload '{}'
```

### `events.read`

One page of the committed research event ledger after a cursor (research-event-v1). Kind: read. Errors: Validation, Busy.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "afterEventId": {
      "default": 0,
      "minimum": 0,
      "type": "integer"
    },
    "limit": {
      "default": 500,
      "maximum": 500,
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "events": {
      "type": "array"
    },
    "lastEventId": {
      "type": "integer"
    },
    "ledgerDegraded": {
      "type": "boolean"
    },
    "ledgerGap": {},
    "stateVersion": {
      "type": "integer"
    }
  },
  "required": [
    "events",
    "lastEventId",
    "stateVersion",
    "ledgerGap",
    "ledgerDegraded"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call events.read --data-dir ./workspace --payload '{"afterEventId":0,"limit":50}'
```

### `discovery.active`

The active discovery run's progress snapshot, or null when none is active. Kind: read. Errors: Busy.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "run": {
      "description": "Run progress snapshot (status, counts, best strategy), or null.",
      "type": [
        "object",
        "null"
      ]
    },
    "stateVersion": {
      "type": "integer"
    }
  },
  "required": [
    "run",
    "stateVersion"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call discovery.active --data-dir ./workspace --payload '{}'
```

### `discovery.progress`

One run's progress snapshot by id. Kind: read. Errors: Validation, NotFound, Busy.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "runId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "runId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "run": {
      "description": "Run progress snapshot (status, counts, best strategy), or null.",
      "type": [
        "object",
        "null"
      ]
    },
    "stateVersion": {
      "type": "integer"
    }
  },
  "required": [
    "run",
    "stateVersion"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call discovery.progress --data-dir ./workspace --payload '{"runId":1}'
```

### `discovery.start`

Start a discovery run from a discovery config; waits in the foreground until the run stops. Kind: long-running. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner. Boundary: B5.

Input schema:

```json
{
  "description": "A discovery-config-v1/v2/v3 envelope (docs/discovery-config-contract.md). Agent profile: gateConfig and scoreConfig must equal the frozen defaults.",
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "runId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "runId"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call discovery.start --data-dir ./workspace --payload '{"...":"see docs/discovery-config-contract.md","envelopeVersion":"discovery-config-v1"}'
```

### `discovery.pause`

Pause a run at its next checkpoint. Kind: mutating. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "runId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "runId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "runId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "runId"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call discovery.pause --data-dir ./workspace --payload '{"runId":1}'
```

### `discovery.resume`

Resume a paused run; waits in the foreground until it stops again. Kind: long-running. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "runId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "runId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "runId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "runId"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call discovery.resume --data-dir ./workspace --payload '{"runId":1}'
```

### `discovery.cancel`

Cancel a run; completed results are kept. Kind: mutating. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "runId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "runId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "runId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "runId"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call discovery.cancel --data-dir ./workspace --payload '{"runId":1}'
```

### `campaign.freeze`

Validate and store a research campaign declaration; returns its content id. Kind: mutating. Errors: Validation, DuplicateRequest, Busy, NotOwner, StaleOwner.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "declaration": {
      "description": "docs/research-campaign-declaration-v1.md",
      "type": "object"
    }
  },
  "required": [
    "declaration"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "campaignId": {
      "type": "string"
    }
  },
  "required": [
    "campaignId"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call campaign.freeze --data-dir ./workspace --payload '{"declaration":{"...":"see docs/research-campaign-declaration-v1.md"}}'
```

### `campaign.start`

Start discovery for one instrument of a frozen campaign; waits in the foreground until the run stops. Kind: long-running. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner. Boundary: B5.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "campaignId": {
      "type": "string"
    },
    "config": {
      "description": "A discovery-config-v1/v2/v3 envelope (docs/discovery-config-contract.md). Agent profile: gateConfig and scoreConfig must equal the frozen defaults.",
      "type": "object"
    },
    "instrumentId": {
      "type": "string"
    }
  },
  "required": [
    "config",
    "campaignId",
    "instrumentId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "runId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "runId"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call campaign.start --data-dir ./workspace --payload '{"campaignId":"<64 hex>","config":{"...":"discovery config"},"instrumentId":"crypto:binance:BTCUSDT"}'
```
