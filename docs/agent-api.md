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
alpha-factor-forge-service call <command> --data-dir <workspace> [--payload '<json>' | --payload-file <file>] [--request-id <id>] [--record-out <file>]
```

- `--data-dir` is the workspace directory (created on first use; defaults to `AFF_DATA_DIR`, then the desktop's data directory). Every workspace of one user shares the trial registry at `<local data dir>/com.alphafactorforge.trial-ledger` (Linux: `~/.local/share/…`), outside any workspace; keep it for durable trial counts.
- Each `call` owns the workspace for that one command and releases it. It is refused (exit 2) while the desktop or a service owns the same workspace.
- Stdout is exactly one JSON document: `{"result": …}` or `{"error": {"code", "message", "retryable"}}`. Each command declares its `idempotency`: `requestId` commands return `requestId`, and repeating a call with the same `--request-id` replays the first outcome instead of acting twice; `content` commands (`dataset.import`) return the same result for the same content.
- Long-running commands wait in the foreground until the run is paused, completed, failed or cancelled and its coordinator has exited, print progress lines to stderr, and add the final snapshot as `finalRun`. An interrupted run is paused on the next open and can be continued with `discovery.resume`.
- Exit codes: 0 success; 1 refused (see `error.code`); 2 workspace owned by another host (`error.code` `NotOwner`, retryable once it is released); 3 workspace schema newer than this build; 64 usage. Every exit prints the JSON document.
- `--record-out <file>` (only `evaluation.run`) writes `result.record` as pretty JSON with LF line endings, creating parent directories; it is a client-side write, and no command takes a path. Commit records as `research-runs/agent/<first 12 hex of datasetHash>/<first 12 hex of evaluatedStrategyHash>-<rootSeed>.json`; never commit the workspace database or raw candles.

## MCP (stdio)

```bash
alpha-factor-forge-service mcp --data-dir ./workspace
```

The same catalog served as MCP tools (JSON-RPC 2.0, one message per line; design: [`docs/plans/agent-api-mcp-v1.md`](plans/agent-api-mcp-v1.md)). Tool names replace `.` with `_` (`dataset.import` is `dataset_import`). Commands with `requestId` idempotency take an optional `requestId` argument. A refused command is a tool result with `isError: true` carrying the same JSON document `call` prints; each tool call owns the workspace only for that call. There is no `--record-out`: `evaluation_run` returns the record in its result, and the agent writes it under `research-runs/agent/` itself. Claude Code configuration (`.mcp.json`, after building the binary; never name the server `memory`):

```json
{
  "mcpServers": {
    "alphafactorforge": {
      "command": "alpha-factor-forge/src-tauri/target/debug/alpha-factor-forge-service",
      "args": ["mcp", "--data-dir", "./workspace"]
    }
  }
}
```

## Evaluate a strategy

1. `dataset.import` the candles (or reuse a `dataset.list` entry), 2. `strategy.validate` then `strategy.save` a params strategy, 3. `evaluation.run` with the two ids. The evaluation is a single-candidate discovery run under the frozen agent profile; contract: [`docs/plans/agent-api-evaluation-v1.md`](plans/agent-api-evaluation-v1.md). Its `outcome` is read from the validation record that this run itself wrote, so a replay by `--request-id` always answers with that run. The record's `outcomeDigest` is `sha256` of the canonical encoding of `record.outcome`: rerunning the same `inputs` on the same data in any workspace must give the same digest. Report `trials.datasetTrialCount` with every score: the score's data-mining penalty counts only one run, so it does not grow as one dataset is evaluated again and again.

### Search cost (non-authoritative)

A completed, gate-passing evaluation also returns `search` (`agent-search-cost-v1`; design: [`docs/plans/score-agent-001-v1.md`](plans/score-agent-001-v1.md)): `scoreAtSearch` is the same score-v1 score with its data-mining N raised to `max(N, K)`, K being the dataset's current `datasetTrialCount`, so the more you have tried a dataset the more each score there is discounted. Weight and cap come from the record's own score breakdown. `search` is computed when read: it is never stored in the record, never part of `outcomeDigest`, and never used to rank, gate or promote. To compare earlier evaluations at today's count, call `evaluation.searchCost` on their validation records instead of re-running them. A low `scoreAtSearch` does not mean a strategy failed and a high one passes no test: the multiple-testing correction that counts is confirmation's (P13).

## Boundary rules

- **B1**: results never include Test or full-range evidence: `evaluation.run` returns Train/Validation metrics only, `result.list` filters the `test` and `full` segments out in the database query, `result.get` refuses them, and research history (attempt outcomes and result documents) is read through fixed allowlists that refuse a row whole rather than filter it.
- **B2**: candles are readable only before the earliest bar that can ever be Test (`agentVisibleBars`, the Test start at embargo 0). Split plans expose bar ranges, never Test results.
- **B4**: every evaluation registers its trial in the trial registry, and `trials.datasetTrialCount` counts the effective trials on that dataset (a replay by request id adds none).
- **B5**: a discovery or campaign start must carry the frozen default `gateConfig`/`scoreConfig`; `evaluation.run` accepts only `strategyId`, `datasetId`, `rootSeed` and `holdingAllowanceBars`. Agents cannot tune the gate.
- **B6**: agents save only params strategies, as `source` `ai` and `lifecycle` `candidate`; code, blocks and DSL library saves are refused, an identical existing strategy is never renamed or relabelled, and `evaluation.run` evaluates params strategies only. DSL bases in `discovery.start`/`campaign.start` configs should be `strategy-dsl-v2` (three-valued logic; docs/strategy-dsl-contract.md): a new run refuses a `strategy-dsl-v1` document that uses `NOT`, whose warm-up bars would otherwise fire signals (DSL-WARMUP-NOT-001). `strategy.validate`, `strategy.save` and every new run also refuse a number the runner's storage would change, naming its field: write numbers with at most 15 significant digits, and when an axis computes such a value (`min + i * step`), change that axis's `min` or `step` (NUMERIC-JSON-002b).
- **B7**: `validation.get` and `research.attempt.get` return a validation record, and `evaluation.searchCost` reads one, only if every top-level key of its document is on the Train/Validation allowlist; otherwise the whole answer is refused.
- **B8**: `evaluation.run` returns an `agent-evaluation-record-v1` reproducibility record without workspace serials, run ids, paths or times, and `report.build` text (`agent-report-v1` JSON or trades CSV) carries none either, so the same evaluation gives byte-identical reports in any workspace. Numbers read from stored documents (records, result artifacts) are parsed with correctly rounded binary64 arithmetic, so they equal what the engine stored.
- Not offered: shell, SQL, file paths inside the API, live trading, API keys, Test-segment results.

## Commands

| Command | Kind | Summary |
| --- | --- | --- |
| `commands.list` | read | This catalog: every command with its kind, JSON Schemas, errors and boundary rules. Needs no workspace. |
| `system.info` | read | Identity of the opened workspace and the protocol versions this build speaks. |
| `dataset.list` | read | Every dataset in the workspace with its content hash and the agent-visible prefix (B2). |
| `dataset.import` | mutating | Import candles as an immutable dataset; the content hash is computed here and the existing quality checks apply. `interval` must be a supported one and match the most common distance between the bars, because annualised metrics depend on it. Idempotent by content. |
| `dataset.splitPlan` | read | The v1 Train/Validation/Test bar ranges of a dataset for an embargo (ranges only, never Test results). |
| `dataset.candles` | read | A page of a dataset's candles by bar index, only inside the agent-visible prefix before any possible Test bar (B2). |
| `strategy.validate` | read | Check a params strategy or a DSL candidate envelope with the engine's own rules; for params, also the identity the library would give it. |
| `strategy.save` | mutating | Save a valid params strategy to the library as an agent candidate (source ai, lifecycle candidate). Idempotent by content; an existing identical strategy is returned unchanged. |
| `strategy.list` | read | Every library strategy's id, name, type, source, lifecycle and identity (no definitions). |
| `strategy.get` | read | One library strategy with its verified definition. |
| `evaluation.run` | long-running | Evaluate one library params strategy on one dataset under the frozen agent profile (single-candidate discovery, default Gate/Score, 200 Random Entry runs); waits in the foreground and returns Train/Validation evidence, the trial count and a reproducibility record. |
| `validation.list` | read | Validation records (append-only Train/Validation assessments), newest first, without their documents. |
| `validation.get` | read | One validation record with its document; refused whole if the document carries any key outside the Train/Validation allowlist (B7). |
| `evaluation.searchCost` | read | Re-measure one validation record's score against its dataset's CURRENT trial count (agent-search-cost-v1, non-authoritative): the score-v1 data-mining penalty with N raised to that count, nothing else changed; refused whole like validation.get (B7). |
| `result.list` | read | Latest backtest summaries for the train and validation segments only; test and full rows are never returned. |
| `result.get` | read | One train or validation summary with its trades; a test or full summary is refused (B1). |
| `research.attempt.list` | read | Research attempts (one per candidate a run evaluated), newest first, with their outcome summary. |
| `research.attempt.get` | read | One attempt with its hypothesis and immutable result document (Train/Validation summaries, trades and record); refused whole if the document carries anything outside the allowlist. |
| `research.hypothesis.list` | read | The registered hypotheses (mechanism, applicability, failure modes, strategy identity), newest first. |
| `report.build` | read | A train or validation report of one completed attempt, built from its immutable result document: JSON (agent-report-v1) or a trades CSV. Deterministic, with no export time or workspace serials; returned as text, nothing is written. |
| `campaign.list` | read | Every stored research campaign with its validated declaration and the runs started for it. |
| `campaign.preview` | read | Validate a campaign declaration without storing it: the campaign id campaign.freeze would give and, per instrument, whether its declared snapshot resolves. |
| `campaign.admission` | read | A campaign-bound run's admission decision and report, or null for a run that is not campaign-bound. |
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

This catalog: every command with its kind, JSON Schemas, errors and boundary rules. Needs no workspace. Kind: read. Idempotency: none. Errors: Validation.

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

Identity of the opened workspace and the protocol versions this build speaks. Kind: read. Idempotency: none. Errors: Validation.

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

### `dataset.list`

Every dataset in the workspace with its content hash and the agent-visible prefix (B2). Kind: read. Idempotency: none. Errors: Busy. Boundary: B2.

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
    "datasets": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "agentVisibleBars": {
            "type": "integer"
          },
          "candleCount": {
            "type": "integer"
          },
          "datasetHash": {
            "type": "string"
          },
          "datasetId": {
            "type": "integer"
          },
          "endTime": {
            "type": "integer"
          },
          "exchange": {
            "type": "string"
          },
          "interval": {
            "type": "string"
          },
          "source": {
            "type": "string"
          },
          "startTime": {
            "type": "integer"
          },
          "symbol": {
            "type": "string"
          }
        },
        "required": [
          "datasetId",
          "exchange",
          "symbol",
          "interval",
          "source",
          "startTime",
          "endTime",
          "candleCount",
          "datasetHash",
          "agentVisibleBars"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "datasets"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call dataset.list --data-dir ./workspace --payload '{}'
```

### `dataset.import`

Import candles as an immutable dataset; the content hash is computed here and the existing quality checks apply. `interval` must be a supported one and match the most common distance between the bars, because annualised metrics depend on it. Idempotent by content. Kind: mutating. Idempotency: content. Errors: Validation, Busy. Boundary: B2.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "candles": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "close": {
            "type": "number"
          },
          "high": {
            "type": "number"
          },
          "low": {
            "type": "number"
          },
          "open": {
            "type": "number"
          },
          "timestamp": {
            "type": "integer"
          },
          "volume": {
            "type": "number"
          }
        },
        "required": [
          "timestamp",
          "open",
          "high",
          "low",
          "close",
          "volume"
        ],
        "type": "object"
      },
      "minItems": 1,
      "type": "array"
    },
    "dataset": {
      "additionalProperties": false,
      "properties": {
        "exchange": {
          "minLength": 1,
          "type": "string"
        },
        "interval": {
          "enum": [
            "1m",
            "3m",
            "5m",
            "15m",
            "1h",
            "4h",
            "1d"
          ]
        },
        "source": {
          "type": "string"
        },
        "symbol": {
          "minLength": 1,
          "type": "string"
        }
      },
      "required": [
        "exchange",
        "symbol",
        "interval",
        "source"
      ],
      "type": "object"
    }
  },
  "required": [
    "dataset",
    "candles"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "agentVisibleBars": {
      "type": "integer"
    },
    "candleCount": {
      "type": "integer"
    },
    "datasetHash": {
      "type": "string"
    },
    "datasetId": {
      "type": "integer"
    },
    "endTime": {
      "type": "integer"
    },
    "exchange": {
      "type": "string"
    },
    "interval": {
      "type": "string"
    },
    "source": {
      "type": "string"
    },
    "startTime": {
      "type": "integer"
    },
    "symbol": {
      "type": "string"
    }
  },
  "required": [
    "datasetId",
    "exchange",
    "symbol",
    "interval",
    "source",
    "startTime",
    "endTime",
    "candleCount",
    "datasetHash",
    "agentVisibleBars"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call dataset.import --data-dir ./workspace --payload '{"candles":[{"close":1.0,"high":1.0,"low":1.0,"open":1.0,"timestamp":1704067200000,"volume":1.0}],"dataset":{"exchange":"binance","interval":"1h","source":"agent-file","symbol":"BTCUSDT"}}'
```

### `dataset.splitPlan`

The v1 Train/Validation/Test bar ranges of a dataset for an embargo (ranges only, never Test results). Kind: read. Idempotency: none. Errors: Validation, NotFound, Busy. Boundary: B2.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "datasetId": {
      "minimum": 1,
      "type": "integer"
    },
    "embargoBars": {
      "default": 0,
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "datasetId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "agentVisibleBars": {
      "type": "integer"
    },
    "plan": {
      "type": "object"
    }
  },
  "required": [
    "plan",
    "agentVisibleBars"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call dataset.splitPlan --data-dir ./workspace --payload '{"datasetId":1,"embargoBars":0}'
```

### `dataset.candles`

A page of a dataset's candles by bar index, only inside the agent-visible prefix before any possible Test bar (B2). Kind: read. Idempotency: none. Errors: Validation, NotFound, Busy. Boundary: B2.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "datasetId": {
      "minimum": 1,
      "type": "integer"
    },
    "from": {
      "default": 0,
      "minimum": 0,
      "type": "integer"
    },
    "limit": {
      "default": 5000,
      "maximum": 5000,
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "datasetId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "agentVisibleBars": {
      "type": "integer"
    },
    "candles": {
      "type": "array"
    },
    "from": {
      "type": "integer"
    },
    "nextFrom": {
      "type": [
        "integer",
        "null"
      ]
    },
    "totalBars": {
      "type": "integer"
    }
  },
  "required": [
    "candles",
    "from",
    "nextFrom",
    "agentVisibleBars",
    "totalBars"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call dataset.candles --data-dir ./workspace --payload '{"datasetId":1,"from":0,"limit":500}'
```

### `strategy.validate`

Check a params strategy or a DSL candidate envelope with the engine's own rules; for params, also the identity the library would give it. Kind: read. Idempotency: none. Errors: Validation. Boundary: B6.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "strategy": {
      "description": "A params strategy (docs/strategy-dsl-contract.md for DSL envelopes)",
      "type": "object"
    }
  },
  "required": [
    "strategy"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "errors": {
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "mode": {
      "type": [
        "string",
        "null"
      ]
    },
    "strategyHash": {
      "type": [
        "string",
        "null"
      ]
    },
    "valid": {
      "type": "boolean"
    }
  },
  "required": [
    "valid",
    "mode",
    "errors",
    "strategyHash"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call strategy.validate --data-dir ./workspace --payload '{"strategy":{"...":"the 25 params-strategy keys","mode":"params"}}'
```

### `strategy.save`

Save a valid params strategy to the library as an agent candidate (source ai, lifecycle candidate). Idempotent by content; an existing identical strategy is returned unchanged. Kind: mutating. Idempotency: content. Errors: Validation, Busy. Boundary: B6.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "name": {
      "maxLength": 200,
      "minLength": 1,
      "type": "string"
    },
    "strategy": {
      "description": "A params strategy (mode params); code, blocks and DSL are refused (B6)",
      "type": "object"
    }
  },
  "required": [
    "name",
    "strategy"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "created": {
      "type": "boolean"
    },
    "strategyHash": {
      "type": "string"
    },
    "strategyId": {
      "type": "integer"
    }
  },
  "required": [
    "strategyId",
    "strategyHash",
    "created"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call strategy.save --data-dir ./workspace --payload '{"name":"agent candidate 1","strategy":{"...":"the 25 params-strategy keys","mode":"params"}}'
```

### `strategy.list`

Every library strategy's id, name, type, source, lifecycle and identity (no definitions). Kind: read. Idempotency: none. Errors: Busy.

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
    "strategies": {
      "type": "array"
    }
  },
  "required": [
    "strategies"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call strategy.list --data-dir ./workspace --payload '{}'
```

### `strategy.get`

One library strategy with its verified definition. Kind: read. Idempotency: none. Errors: Validation, NotFound, Busy.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "strategyId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "strategyId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "definition": {
      "type": "object"
    },
    "lifecycle": {
      "type": "string"
    },
    "name": {
      "type": "string"
    },
    "parentStrategyId": {
      "type": [
        "integer",
        "null"
      ]
    },
    "source": {
      "type": "string"
    },
    "strategyHash": {
      "type": "string"
    },
    "strategyId": {
      "type": "integer"
    },
    "type": {
      "type": "string"
    }
  },
  "required": [
    "strategyId",
    "name",
    "type",
    "source",
    "lifecycle",
    "strategyHash",
    "parentStrategyId",
    "definition"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call strategy.get --data-dir ./workspace --payload '{"strategyId":1}'
```

### `evaluation.run`

Evaluate one library params strategy on one dataset under the frozen agent profile (single-candidate discovery, default Gate/Score, 200 Random Entry runs); waits in the foreground and returns Train/Validation evidence, the trial count and a reproducibility record. Kind: long-running. Idempotency: requestId. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner. Boundary: B1, B4, B5, B6, B8.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "datasetId": {
      "minimum": 1,
      "type": "integer"
    },
    "holdingAllowanceBars": {
      "default": 0,
      "minimum": 0,
      "type": "integer"
    },
    "rootSeed": {
      "description": "Default: derived from the strategy and dataset identities (agent-evaluation-seed-v1).",
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "strategyId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "strategyId",
    "datasetId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "dataset": {
      "type": "object"
    },
    "evaluatedStrategy": {
      "type": "object"
    },
    "outcome": {
      "description": "gatePassed, score (null when the gate fails), validationRecordId, train, validation; null unless completed. Never Test or full-range values.",
      "type": [
        "object",
        "null"
      ]
    },
    "record": {
      "description": "agent-evaluation-record-v1 (docs/plans/agent-api-evaluation-v1.md §3); null unless completed.",
      "type": [
        "object",
        "null"
      ]
    },
    "runId": {
      "type": "integer"
    },
    "search": {
      "description": "agent-search-cost-v1, NON-AUTHORITATIVE and computed at read time (docs/plans/score-agent-001-v1.md): version, datasetTrialCount K (current), runTestedCombinations N, dataMiningWeight, runPenalty, searchPenalty and scoreAtSearch, the score-v1 score with its data-mining N raised to max(N, K). Never stored in the record or its digest, never used to rank or gate; null when the gate fails or the run did not complete.",
      "type": [
        "object",
        "null"
      ]
    },
    "sourceStrategy": {
      "type": "object"
    },
    "status": {
      "enum": [
        "completed",
        "failed",
        "cancelled",
        "paused"
      ],
      "type": "string"
    },
    "trials": {
      "description": "datasetTrialCount (effective trials on this dataset in the bound registry, this one included) and this run's eventIds.",
      "type": "object"
    }
  },
  "required": [
    "runId",
    "status",
    "dataset",
    "sourceStrategy",
    "evaluatedStrategy",
    "outcome",
    "trials",
    "search",
    "record"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call evaluation.run --data-dir ./workspace --payload '{"datasetId":1,"strategyId":1}'
```

### `validation.list`

Validation records (append-only Train/Validation assessments), newest first, without their documents. Kind: read. Idempotency: none. Errors: Validation, Busy. Boundary: B1.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "datasetId": {
      "minimum": 1,
      "type": "integer"
    },
    "limit": {
      "default": 50,
      "maximum": 200,
      "minimum": 1,
      "type": "integer"
    },
    "strategyId": {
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
    "records": {
      "type": "array"
    }
  },
  "required": [
    "records"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call validation.list --data-dir ./workspace --payload '{"limit":20,"strategyId":2}'
```

### `validation.get`

One validation record with its document; refused whole if the document carries any key outside the Train/Validation allowlist (B7). Kind: read. Idempotency: none. Errors: Validation, NotFound, Busy. Boundary: B1, B7.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "validationRecordId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "validationRecordId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "createdAt": {
      "type": "string"
    },
    "datasetId": {
      "type": "integer"
    },
    "gatePassed": {
      "type": "boolean"
    },
    "record": {
      "type": "object"
    },
    "score": {
      "type": [
        "number",
        "null"
      ]
    },
    "strategyId": {
      "type": "integer"
    },
    "validationRecordId": {
      "type": "integer"
    }
  },
  "required": [
    "validationRecordId",
    "strategyId",
    "datasetId",
    "gatePassed",
    "score",
    "createdAt",
    "record"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call validation.get --data-dir ./workspace --payload '{"validationRecordId":1}'
```

### `evaluation.searchCost`

Re-measure one validation record's score against its dataset's CURRENT trial count (agent-search-cost-v1, non-authoritative): the score-v1 data-mining penalty with N raised to that count, nothing else changed; refused whole like validation.get (B7). Kind: read. Idempotency: none. Errors: Validation, NotFound, Busy. Boundary: B1, B7.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "validationRecordId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "validationRecordId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "datasetId": {
      "type": "integer"
    },
    "gatePassed": {
      "type": "boolean"
    },
    "score": {
      "type": [
        "number",
        "null"
      ]
    },
    "search": {
      "description": "agent-search-cost-v1, NON-AUTHORITATIVE and computed at read time (docs/plans/score-agent-001-v1.md): version, datasetTrialCount K (current), runTestedCombinations N, dataMiningWeight, runPenalty, searchPenalty and scoreAtSearch, the score-v1 score with its data-mining N raised to max(N, K). Never stored in the record or its digest, never used to rank or gate; null when the gate fails or the run did not complete.",
      "type": [
        "object",
        "null"
      ]
    },
    "validationRecordId": {
      "type": "integer"
    }
  },
  "required": [
    "validationRecordId",
    "datasetId",
    "gatePassed",
    "score",
    "search"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call evaluation.searchCost --data-dir ./workspace --payload '{"validationRecordId":1}'
```

### `result.list`

Latest backtest summaries for the train and validation segments only; test and full rows are never returned. Kind: read. Idempotency: none. Errors: Validation, Busy. Boundary: B1.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "datasetId": {
      "minimum": 1,
      "type": "integer"
    },
    "limit": {
      "default": 50,
      "maximum": 200,
      "minimum": 1,
      "type": "integer"
    },
    "strategyId": {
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
    "summaries": {
      "type": "array"
    }
  },
  "required": [
    "summaries"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call result.list --data-dir ./workspace --payload '{"datasetId":1,"strategyId":2}'
```

### `result.get`

One train or validation summary with its trades; a test or full summary is refused (B1). Kind: read. Idempotency: none. Errors: Validation, NotFound, Busy. Boundary: B1.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "summaryId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "summaryId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "summary": {
      "type": "object"
    },
    "trades": {
      "type": "array"
    }
  },
  "required": [
    "summary",
    "trades"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call result.get --data-dir ./workspace --payload '{"summaryId":1}'
```

### `research.attempt.list`

Research attempts (one per candidate a run evaluated), newest first, with their outcome summary. Kind: read. Idempotency: none. Errors: Validation, Busy. Boundary: B1.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "datasetId": {
      "minimum": 1,
      "type": "integer"
    },
    "discoveryRunId": {
      "minimum": 1,
      "type": "integer"
    },
    "hypothesisId": {
      "minimum": 1,
      "type": "integer"
    },
    "limit": {
      "default": 100,
      "maximum": 500,
      "minimum": 1,
      "type": "integer"
    },
    "strategyId": {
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
    "attempts": {
      "type": "array"
    }
  },
  "required": [
    "attempts"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call research.attempt.list --data-dir ./workspace --payload '{"discoveryRunId":1}'
```

### `research.attempt.get`

One attempt with its hypothesis and immutable result document (Train/Validation summaries, trades and record); refused whole if the document carries anything outside the allowlist. Kind: read. Idempotency: none. Errors: Validation, NotFound, Busy. Boundary: B1, B7.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "attemptId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "attemptId"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "attempt": {
      "type": "object"
    },
    "hypothesis": {
      "type": [
        "object",
        "null"
      ]
    },
    "result": {
      "description": "candidate-result-v1/v2, or null without an artifact.",
      "type": [
        "object",
        "null"
      ]
    },
    "resultError": {
      "description": "Why a stored artifact cannot be read (missing or altered file).",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "attempt",
    "hypothesis",
    "result",
    "resultError"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call research.attempt.get --data-dir ./workspace --payload '{"attemptId":1}'
```

### `research.hypothesis.list`

The registered hypotheses (mechanism, applicability, failure modes, strategy identity), newest first. Kind: read. Idempotency: none. Errors: Validation, Busy.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "limit": {
      "default": 100,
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
    "hypotheses": {
      "type": "array"
    }
  },
  "required": [
    "hypotheses"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call research.hypothesis.list --data-dir ./workspace --payload '{"limit":20}'
```

### `report.build`

A train or validation report of one completed attempt, built from its immutable result document: JSON (agent-report-v1) or a trades CSV. Deterministic, with no export time or workspace serials; returned as text, nothing is written. Kind: read. Idempotency: none. Errors: Validation, NotFound, Busy. Boundary: B1, B7, B8.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "attemptId": {
      "minimum": 1,
      "type": "integer"
    },
    "format": {
      "default": "json",
      "enum": [
        "json",
        "csv"
      ],
      "type": "string"
    },
    "segment": {
      "enum": [
        "train",
        "validation"
      ],
      "type": "string"
    }
  },
  "required": [
    "attemptId",
    "segment"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "attemptId": {
      "type": "integer"
    },
    "format": {
      "type": "string"
    },
    "reportVersion": {
      "const": "agent-report-v1"
    },
    "segment": {
      "type": "string"
    },
    "text": {
      "description": "The report: pretty JSON or CSV, LF line endings, trailing newline.",
      "type": "string"
    }
  },
  "required": [
    "attemptId",
    "segment",
    "format",
    "reportVersion",
    "text"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call report.build --data-dir ./workspace --payload '{"attemptId":1,"format":"csv","segment":"validation"}'
```

### `campaign.list`

Every stored research campaign with its validated declaration and the runs started for it. Kind: read. Idempotency: none. Errors: Busy.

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
    "campaigns": {
      "type": "array"
    }
  },
  "required": [
    "campaigns"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call campaign.list --data-dir ./workspace --payload '{}'
```

### `campaign.preview`

Validate a campaign declaration without storing it: the campaign id campaign.freeze would give and, per instrument, whether its declared snapshot resolves. Kind: read. Idempotency: none. Errors: Validation, Busy.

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
    },
    "instruments": {
      "type": "array"
    }
  },
  "required": [
    "campaignId",
    "instruments"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call campaign.preview --data-dir ./workspace --payload '{"declaration":{"...":"see docs/research-campaign-declaration-v1.md"}}'
```

### `campaign.admission`

A campaign-bound run's admission decision and report, or null for a run that is not campaign-bound. Kind: read. Idempotency: none. Errors: Validation, Busy.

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
    "admission": {
      "type": [
        "object",
        "null"
      ]
    }
  },
  "required": [
    "admission"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call campaign.admission --data-dir ./workspace --payload '{"runId":1}'
```

### `ownership.read`

The workspace ownership row (epoch, holder, heartbeat) and workspace id. Kind: read. Idempotency: none. Errors: Validation, Busy.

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

One page of the committed research event ledger after a cursor (research-event-v1). Kind: read. Idempotency: none. Errors: Validation, Busy.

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

The active discovery run's progress snapshot, or null when none is active. Kind: read. Idempotency: none. Errors: Busy.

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

One run's progress snapshot by id. Kind: read. Idempotency: none. Errors: Validation, NotFound, Busy.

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

Start a discovery run from a discovery config; waits in the foreground until the run stops. Kind: long-running. Idempotency: requestId. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner. Boundary: B5.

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

Pause a run at its next checkpoint. Kind: mutating. Idempotency: requestId. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner.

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

Resume a paused run; waits in the foreground until it stops again. Kind: long-running. Idempotency: requestId. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner.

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

Cancel a run; completed results are kept. Kind: mutating. Idempotency: requestId. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner.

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

Validate and store a research campaign declaration; returns its content id. Kind: mutating. Idempotency: requestId. Errors: Validation, DuplicateRequest, Busy, NotOwner, StaleOwner.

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

Start discovery for one instrument of a frozen campaign; waits in the foreground until the run stops. Kind: long-running. Idempotency: requestId. Errors: Validation, NotFound, DuplicateRequest, Busy, NotOwner, StaleOwner. Boundary: B5.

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
