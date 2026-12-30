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
- Stdout is exactly one JSON document: `{"result": …}` or `{"error": {"code", "message", "retryable"}}`. Each command declares its `idempotency`: `requestId` commands return `requestId`, and repeating a call with the same `--request-id` replays the first outcome instead of acting twice; `content` commands (`dataset.import`, `strategy.save`, `market.fetch`) do not act twice on the same content.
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

```bash
alpha-factor-forge-service call dataset.import --data-dir ./workspace --payload-file candles.json     # result.datasetId
alpha-factor-forge-service call strategy.save --data-dir ./workspace --payload-file strategy.json    # result.strategyId
alpha-factor-forge-service call evaluation.run --data-dir ./workspace --payload '{"strategyId":1,"datasetId":1}'
```

Start both files from the example of their command below. Every example there runs as written: only the values marked `<…>` have to be filled in, from the command that the mark names, and the ids are those of a workspace whose first dataset is your own. `strategy.validate` checks a strategy without saving it, and `dataset.list` shows what is already there.

No candles yet? `market.fetch` downloads them from Binance as a dataset. A year of 1h bars is enough for a first look: `--payload '{"instrumentId":"crypto:binance:BTCUSDT","interval":"1h","from":"2025-01-01","to":"2025-12-31"}'`. It needs `data.binance.vision` to be reachable, and `api.binance.com` for about the last two days. Without them, ask the person for the access or for a file; invented candles say nothing about a strategy. Set `feePct` 0.1 and `slipPct` 0.02 for it: the maintainer confirmed these costs (docs/research-costs-v1.md), and a result with lower ones says too much.

The evaluation is a single-candidate discovery run under the frozen agent profile; contract: [`docs/plans/agent-api-evaluation-v1.md`](plans/agent-api-evaluation-v1.md). Its `outcome` is read from the validation record that this run itself wrote, so a replay by `--request-id` always answers with that run. The record's `outcomeDigest` is `sha256` of the canonical encoding of `record.outcome`: rerunning the same `inputs` on the same data in any workspace must give the same digest. Report `trials.datasetTrialCount` with every score: the score's data-mining penalty counts only one run, so it does not grow as one dataset is evaluated again and again.

A strategy that closes no Validation trades is rejected: the last Gate criterion says so and the record's `benchmark.randomEntry` is null. A record whose `contracts.gate` is `gate-v1` compared the strategy with random long trades that use all the capital. For a strategy that goes short or both ways, or uses part of the capital, evaluate it again instead of quoting that Gate.

### Search cost (non-authoritative)

A completed, gate-passing evaluation also returns `search` (`agent-search-cost-v1`; design: [`docs/plans/score-agent-001-v1.md`](plans/score-agent-001-v1.md)): `scoreAtSearch` is the same score-v1 score with its data-mining N raised to `max(N, K)`, K being the dataset's current `datasetTrialCount`, so the more you have tried a dataset the more each score there is discounted. Weight and cap come from the record's own score breakdown. `search` is computed when read: it is never stored in the record, never part of `outcomeDigest`, and never used to rank, gate or promote. To compare earlier evaluations at today's count, call `evaluation.searchCost` on their validation records instead of re-running them. A low `scoreAtSearch` does not mean a strategy failed and a high one passes no test: the multiple-testing correction that counts is confirmation's (P13).

## Run a campaign

A campaign states the data, the sample lengths and the statistics before any result is seen. Data from `market.fetch` serves one; imported candles do not.

1. `market.fetch`, for example the year above. Keep `result.snapshotId` and `result.dataset`.
2. Fill the example of `campaign.freeze`: `snapshotId`, `datasetHash`, `fromMs` and `toMs` (the dataset's `startTime` and `endTime`), `listedAtMs` (from `market.instrument.list`), and your own reason in `rationale`. `campaign.preview` takes the same declaration, stores nothing and says what does not fit.
3. `campaign.freeze`. Its `campaignId` stands for exactly this declaration.
4. `campaign.start` with your strategies, that `campaignId` and the dataset's `id` and hash. B5 sets the lowest costs. It waits until the run ends.
5. `campaign.admission` says whether the sample and the number of trials were enough (`ELIGIBLE`), and `validation.list` which candidates passed the Gate. Neither confirms a strategy: that is P13's work and not offered here.

Then repeat the passing strategies with twice the slippage (`slipPct` 0.04). One that only works with low costs is not a finding.

## Boundary rules

- **B1**: results never include Test or full-range evidence: `evaluation.run` returns Train/Validation metrics only, `result.list` filters the `test` and `full` segments out in the database query, `result.get` refuses them, and research history (attempt outcomes and result documents) is read through fixed allowlists that refuse a row whole rather than filter it.
- **B2**: candles are readable only before the earliest bar that can ever be Test (`agentVisibleBars`, the Test start at embargo 0). Split plans expose bar ranges, never Test results.
- **B4**: every evaluation registers its trial in the trial registry, and `trials.datasetTrialCount` counts the effective trials on that dataset (a replay by request id adds none).
- **B5**: a discovery or campaign start must carry the frozen default `gateConfig`/`scoreConfig` and pin the current Gate (`gate-v2` with `random-entry-v2`); `evaluation.run` accepts only `strategyId`, `datasetId`, `rootSeed` and `holdingAllowanceBars`. Agents cannot tune the gate. A campaign on Binance data must also assume at least the costs that the maintainer confirmed: `feePct` 0.1 and `slipPct` 0.02 (docs/research-costs-v1.md).
- **B6**: agents save only params strategies, as `source` `ai` and `lifecycle` `candidate`; code, blocks and DSL library saves are refused, an identical existing strategy is never renamed or relabelled, a strategy that a person saved cannot be hidden, and `evaluation.run` evaluates params strategies only. DSL bases in `discovery.start`/`campaign.start` configs should be `strategy-dsl-v2` (three-valued logic; docs/strategy-dsl-contract.md): a new run refuses a `strategy-dsl-v1` document that uses `NOT`, whose warm-up bars would otherwise fire signals (DSL-WARMUP-NOT-001). `strategy.validate`, `strategy.save` and every new run also refuse a number the runner's storage would change, naming its field: write numbers with at most 15 significant digits, and when an axis computes such a value (`min + i * step`), change that axis's `min` or `step` (NUMERIC-JSON-002b). A new run also refuses a dataset whose price changes by a factor of 1.6 or more between two bars before the Test part: a split, a redenominated token, or another coin under the same symbol (docs/market-data-quality-contract.md §8). Import prices adjusted for it, or only the bars on one side.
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
| `market.instrument.list` | read | The instruments market.fetch can download and those this workspace has registered. |
| `market.fetch` | mutating | Download candles from Binance as a dataset, checked against the published checksums. Needs data.binance.vision, and api.binance.com for about the last two days. Files that arrived are kept, so a repeated or interrupted download continues from them. |
| `market.snapshot.list` | read | Market snapshots, newest first: which dataset is a complete series of which instrument, and as of when. |
| `strategy.validate` | read | Check a params strategy or a DSL candidate envelope with the engine's own rules; for params, also the identity the library would give it. |
| `strategy.save` | mutating | Save a valid params strategy to the library as an agent candidate (source ai, lifecycle candidate). Idempotent by content; an existing identical strategy is returned unchanged. |
| `strategy.list` | read | Every library strategy's id, name, type, source, lifecycle, identity and whether it is hidden from the app's list (no definitions). |
| `strategy.get` | read | One library strategy with its verified definition. |
| `strategy.setHidden` | mutating | Hide a strategy from the app's library list, or list it again. Nothing is deleted: its results, runs and research history stay. Refused for a strategy that a person saved. |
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
            "description": "The bar's start, Unix milliseconds, UTC.",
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
alpha-factor-forge-service call dataset.import --data-dir ./workspace --payload '{"candles":[{"close":42475.23,"high":42554.57,"low":42261.02,"open":42283.58,"timestamp":1704067200000,"volume":1271.68},{"close":42613.56,"high":42775.0,"low":42431.65,"open":42475.23,"timestamp":1704070800000,"volume":1196.37}],"dataset":{"exchange":"binance","interval":"1h","source":"agent-file","symbol":"BTCUSDT"}}'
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

### `market.instrument.list`

The instruments market.fetch can download and those this workspace has registered. Kind: read. Idempotency: none. Errors: Busy.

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
    "instruments": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "downloadable": {
            "type": "boolean"
          },
          "instrumentId": {
            "type": "string"
          },
          "registration": {
            "additionalProperties": false,
            "description": "The newest registered revision; null until the first download registers it. A null listing date, lot size or price step was never confirmed.",
            "properties": {
              "assetType": {
                "type": "string"
              },
              "delistedAtMs": {
                "type": [
                  "integer",
                  "null"
                ]
              },
              "listedAtMs": {
                "type": [
                  "integer",
                  "null"
                ]
              },
              "lotSize": {
                "type": [
                  "number",
                  "null"
                ]
              },
              "minNotional": {
                "type": [
                  "number",
                  "null"
                ]
              },
              "priceStep": {
                "type": [
                  "number",
                  "null"
                ]
              },
              "revision": {
                "type": "integer"
              }
            },
            "required": [
              "revision",
              "assetType",
              "listedAtMs",
              "delistedAtMs",
              "lotSize",
              "priceStep",
              "minNotional"
            ],
            "type": [
              "object",
              "null"
            ]
          }
        },
        "required": [
          "instrumentId",
          "downloadable",
          "registration"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "instruments"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call market.instrument.list --data-dir ./workspace --payload '{}'
```

### `market.fetch`

Download candles from Binance as a dataset, checked against the published checksums. Needs data.binance.vision, and api.binance.com for about the last two days. Files that arrived are kept, so a repeated or interrupted download continues from them. Kind: mutating. Idempotency: content. Errors: Validation, NotFound, Busy. Boundary: B2.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "from": {
      "description": "The first UTC day.",
      "pattern": "^\\d{4}-\\d{2}-\\d{2}$",
      "type": "string"
    },
    "instrumentId": {
      "description": "A downloadable one from market.instrument.list.",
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
    "to": {
      "description": "The last UTC day, included. Bars that have not closed yet are left out.",
      "pattern": "^\\d{4}-\\d{2}-\\d{2}$",
      "type": "string"
    }
  },
  "required": [
    "instrumentId",
    "interval",
    "from",
    "to"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "conflict": {
      "description": "Two files give different values for one bar, so nothing was imported.",
      "type": "boolean"
    },
    "dataset": {
      "anyOf": [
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
        },
        {
          "type": "null"
        }
      ],
      "description": "Null when nothing was imported."
    },
    "missing": {
      "description": "Bars of the range that Binance does not have. Bars before the listing do not count.",
      "items": {
        "additionalProperties": false,
        "properties": {
          "bars": {
            "type": "integer"
          },
          "firstMs": {
            "description": "Unix milliseconds, UTC.",
            "type": "integer"
          },
          "lastMs": {
            "description": "Unix milliseconds, UTC.",
            "type": "integer"
          }
        },
        "required": [
          "firstMs",
          "lastMs",
          "bars"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "refused": {
      "description": "Files whose checksum or content was wrong. They are not used.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "snapshotId": {
      "description": "What a campaign names. Null when the dataset has a gap, or a daily bar of the listing day (2017-08-17), which is not a full day: start one day later.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "dataset",
    "snapshotId",
    "missing",
    "refused",
    "conflict"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call market.fetch --data-dir ./workspace --payload '{"from":"2024-07-15","instrumentId":"crypto:binance:BTCUSDT","interval":"1h","to":"2024-07-15"}'
```

### `market.snapshot.list`

Market snapshots, newest first: which dataset is a complete series of which instrument, and as of when. Kind: read. Idempotency: none. Errors: Validation, Busy.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "limit": {
      "default": 50,
      "maximum": 200,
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
    "snapshots": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "asOfMs": {
            "description": "Unix milliseconds, UTC.",
            "type": "integer"
          },
          "campaignEligible": {
            "description": "Whether a campaign may use it. One from market.fetch is; one from the app's own download form is not, because nobody confirmed a cost model there. market.fetch for the same days adds one that is.",
            "type": "boolean"
          },
          "datasetHash": {
            "type": "string"
          },
          "datasetId": {
            "type": "integer"
          },
          "instrumentId": {
            "type": "string"
          },
          "interval": {
            "type": "string"
          },
          "snapshotId": {
            "type": "string"
          },
          "status": {
            "description": "`degraded`: something was not confirmed, for example the cost model.",
            "type": "string"
          }
        },
        "required": [
          "snapshotId",
          "instrumentId",
          "interval",
          "datasetId",
          "datasetHash",
          "asOfMs",
          "status",
          "campaignEligible"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "snapshots"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call market.snapshot.list --data-dir ./workspace --payload '{"limit":20}'
```

### `strategy.validate`

Check a params strategy or a DSL candidate envelope with the engine's own rules; for params, also the identity the library would give it. Kind: read. Idempotency: none. Errors: Validation. Boundary: B6.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "strategy": {
      "description": "The strategy strategy.save takes, or a DSL candidate (`mode` `dsl`, docs/strategy-dsl-contract.md).",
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
alpha-factor-forge-service call strategy.validate --data-dir ./workspace --payload '{"strategy":{"bbMult":2,"bbPeriod":20,"direction":"long","emaPeriod":50,"entryCode":"","entryRules":[],"entrySig":"maCrossUp","exitCode":"","exitRules":[],"exitSig":"maCrossDown","fastMA":10,"feePct":0.1,"fillMode":"nextOpen","macdFast":12,"macdSignal":9,"macdSlow":26,"mode":"params","rsiBuy":30,"rsiPeriod":14,"rsiSell":70,"sizePct":100,"slPct":0,"slipPct":0.02,"slowMA":30,"tpPct":0}}'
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
      "additionalProperties": false,
      "description": "A params strategy: exactly these 25 fields. Fields its two signals do not use must still be present and valid. With `direction` `both`, `entrySig` opens or turns to a long position and `exitSig` to a short one.",
      "properties": {
        "bbMult": {
          "exclusiveMinimum": 0,
          "type": "number"
        },
        "bbPeriod": {
          "maximum": 9007199254740991,
          "minimum": 1,
          "type": "integer"
        },
        "direction": {
          "enum": [
            "long",
            "short",
            "both"
          ]
        },
        "emaPeriod": {
          "maximum": 9007199254740991,
          "minimum": 1,
          "type": "integer"
        },
        "entryCode": {
          "description": "Unused in params mode: \"\".",
          "type": "string"
        },
        "entryRules": {
          "description": "Unused in params mode: [].",
          "type": "array"
        },
        "entrySig": {
          "description": "maCrossUp: SMA(fastMA) crosses above SMA(slowMA); maCrossDown: SMA(fastMA) crosses below SMA(slowMA); emaCrossUp: close crosses above EMA(emaPeriod); emaCrossDown: close crosses below EMA(emaPeriod); priceAboveSlow: close is above SMA(slowMA); priceBelowSlow: close is below SMA(slowMA); rsiOversold: RSI(rsiPeriod) crosses back above rsiBuy; rsiOverbought: RSI(rsiPeriod) crosses back below rsiSell; macdCrossUp: the MACD line crosses above its signal line; macdCrossDown: the MACD line crosses below its signal line; bbLowerTouch: close is below the lower Bollinger band; bbUpperTouch: close is above the upper Bollinger band",
          "enum": [
            "maCrossUp",
            "maCrossDown",
            "emaCrossUp",
            "emaCrossDown",
            "priceAboveSlow",
            "priceBelowSlow",
            "rsiOversold",
            "rsiOverbought",
            "macdCrossUp",
            "macdCrossDown",
            "bbLowerTouch",
            "bbUpperTouch"
          ]
        },
        "exitCode": {
          "description": "Unused in params mode: \"\".",
          "type": "string"
        },
        "exitRules": {
          "description": "Unused in params mode: [].",
          "type": "array"
        },
        "exitSig": {
          "description": "The same signals as `entrySig`.",
          "enum": [
            "maCrossUp",
            "maCrossDown",
            "emaCrossUp",
            "emaCrossDown",
            "priceAboveSlow",
            "priceBelowSlow",
            "rsiOversold",
            "rsiOverbought",
            "macdCrossUp",
            "macdCrossDown",
            "bbLowerTouch",
            "bbUpperTouch"
          ]
        },
        "fastMA": {
          "maximum": 9007199254740991,
          "minimum": 1,
          "type": "integer"
        },
        "feePct": {
          "description": "Fee per side in percent: 0.05 is 0.05%.",
          "maximum": 100,
          "minimum": 0,
          "type": "number"
        },
        "fillMode": {
          "description": "nextOpen: a signal is filled at the next bar's open. close: at the signal bar's own close, the price that produced it, which is optimistic.",
          "enum": [
            "close",
            "nextOpen"
          ]
        },
        "macdFast": {
          "maximum": 9007199254740991,
          "minimum": 1,
          "type": "integer"
        },
        "macdSignal": {
          "maximum": 9007199254740991,
          "minimum": 1,
          "type": "integer"
        },
        "macdSlow": {
          "maximum": 9007199254740991,
          "minimum": 1,
          "type": "integer"
        },
        "mode": {
          "const": "params"
        },
        "rsiBuy": {
          "maximum": 100,
          "minimum": 0,
          "type": "number"
        },
        "rsiPeriod": {
          "maximum": 9007199254740991,
          "minimum": 1,
          "type": "integer"
        },
        "rsiSell": {
          "maximum": 100,
          "minimum": 0,
          "type": "number"
        },
        "sizePct": {
          "description": "Percent of equity in each position.",
          "exclusiveMinimum": 0,
          "maximum": 100,
          "type": "number"
        },
        "slPct": {
          "description": "Stop loss, percent from the entry price; 0 is off.",
          "maximum": 100,
          "minimum": 0,
          "type": "number"
        },
        "slipPct": {
          "description": "Slippage per side in percent.",
          "maximum": 100,
          "minimum": 0,
          "type": "number"
        },
        "slowMA": {
          "maximum": 9007199254740991,
          "minimum": 1,
          "type": "integer"
        },
        "tpPct": {
          "description": "Take profit, percent from the entry price; 0 is off.",
          "maximum": 100,
          "minimum": 0,
          "type": "number"
        }
      },
      "required": [
        "mode",
        "fastMA",
        "slowMA",
        "emaPeriod",
        "rsiPeriod",
        "rsiBuy",
        "rsiSell",
        "macdFast",
        "macdSlow",
        "macdSignal",
        "bbPeriod",
        "bbMult",
        "entrySig",
        "exitSig",
        "entryRules",
        "exitRules",
        "entryCode",
        "exitCode",
        "slPct",
        "tpPct",
        "feePct",
        "slipPct",
        "sizePct",
        "fillMode",
        "direction"
      ],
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
alpha-factor-forge-service call strategy.save --data-dir ./workspace --payload '{"name":"agent candidate 1","strategy":{"bbMult":2,"bbPeriod":20,"direction":"long","emaPeriod":50,"entryCode":"","entryRules":[],"entrySig":"maCrossUp","exitCode":"","exitRules":[],"exitSig":"maCrossDown","fastMA":10,"feePct":0.1,"fillMode":"nextOpen","macdFast":12,"macdSignal":9,"macdSlow":26,"mode":"params","rsiBuy":30,"rsiPeriod":14,"rsiSell":70,"sizePct":100,"slPct":0,"slipPct":0.02,"slowMA":30,"tpPct":0}}'
```

### `strategy.list`

Every library strategy's id, name, type, source, lifecycle, identity and whether it is hidden from the app's list (no definitions). Kind: read. Idempotency: none. Errors: Busy.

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

### `strategy.setHidden`

Hide a strategy from the app's library list, or list it again. Nothing is deleted: its results, runs and research history stay. Refused for a strategy that a person saved. Kind: mutating. Idempotency: content. Errors: Validation, NotFound, Busy. Boundary: B6.

Input schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "hidden": {
      "type": "boolean"
    },
    "strategyId": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "strategyId",
    "hidden"
  ],
  "type": "object"
}
```

Output (`result`) schema:

```json
{
  "additionalProperties": false,
  "properties": {
    "hidden": {
      "type": "boolean"
    },
    "strategyId": {
      "type": "integer"
    }
  },
  "required": [
    "strategyId",
    "hidden"
  ],
  "type": "object"
}
```

Example:

```bash
alpha-factor-forge-service call strategy.setHidden --data-dir ./workspace --payload '{"hidden":true,"strategyId":1}'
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
      "description": "The declaration campaign.freeze takes.",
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
alpha-factor-forge-service call campaign.preview --data-dir ./workspace --payload '{"declaration":{"contractVersion":"research-campaign-declaration-v1","contracts":{"datasetIdentity":"dataset-content-v2","execution":"backtest-execution-v1","marketSnapshot":"market-snapshot-v1","metrics":"metrics-v2","precision":"research-precision-v1","split":"validation-split-v1","trialLedger":"trial-ledger-v1","walkForward":"research-walk-forward-v1","walkForwardEvidence":"walk-forward-evidence-v1"},"instruments":[{"datasetHash":"<datasetHash from dataset.list>","delistedAtMs":null,"fromMs":1735689600000,"instrumentId":"crypto:binance:BTCUSDT","interval":"1h","listedAtMs":1502942400000,"samplePolicy":{"foldCount":3,"foldValidationBars":500,"minimumTotalBars":8760,"minimumTrainBars":1000,"rationale":"Why these lengths were chosen, written before any result is seen."},"snapshotId":"<snapshotId from market.snapshot.list>","toMs":1767222000000}],"sampling":{"alphaPpm":50000,"bootstrapSamples":100000,"maxBootstrapSamples":200000,"maxRelativeStandardErrorPpm":200000}}}'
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
  "additionalProperties": false,
  "description": "A discovery config; every rule is in docs/discovery-config-contract.md. `benchmarkCosts` must equal every base's costs. `walkForward` belongs to v3 only, which requires it. Agent profile (B5): gateConfig and scoreConfig must equal the frozen defaults, and `contracts` must pin gate-v2 with random-entry-v2.",
  "properties": {
    "bases": {
      "description": "Each base is one strategy, swept over the product of its axes.",
      "items": {
        "additionalProperties": false,
        "properties": {
          "axes": {
            "description": "Values min + i*step up to max, at most 64 per axis. Empty tests the strategy as it is.",
            "items": {
              "additionalProperties": false,
              "properties": {
                "key": {
                  "enum": [
                    "fastMA",
                    "slowMA",
                    "emaPeriod",
                    "rsiPeriod",
                    "rsiBuy",
                    "rsiSell",
                    "macdFast",
                    "macdSlow",
                    "macdSignal",
                    "bbPeriod",
                    "bbMult",
                    "slPct",
                    "tpPct"
                  ]
                },
                "max": {
                  "type": "number"
                },
                "min": {
                  "type": "number"
                },
                "step": {
                  "exclusiveMinimum": 0,
                  "type": "number"
                }
              },
              "required": [
                "key",
                "min",
                "max",
                "step"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "id": {
            "pattern": "^[a-z0-9][a-z0-9-]*$",
            "type": "string"
          },
          "presetVersion": {
            "description": "The second for a DSL base, whose axes must be empty.",
            "enum": [
              "discovery-preset-v1",
              "discovery-dsl-preset-v1"
            ]
          },
          "strategy": {
            "description": "The strategy object strategy.save takes, or a DSL candidate.",
            "type": "object"
          }
        },
        "required": [
          "id",
          "presetVersion",
          "strategy",
          "axes"
        ],
        "type": "object"
      },
      "minItems": 1,
      "type": "array"
    },
    "benchmarkCosts": {
      "additionalProperties": false,
      "properties": {
        "feePct": {
          "description": "Percent of the traded value. The maintainer confirmed 0.1 for research on Binance spot data; campaign.start takes no less for it (B5).",
          "type": "number"
        },
        "slipPct": {
          "description": "The same rule, with 0.02.",
          "type": "number"
        }
      },
      "required": [
        "feePct",
        "slipPct"
      ],
      "type": "object"
    },
    "caps": {
      "additionalProperties": false,
      "properties": {
        "candidates": {
          "minimum": 1,
          "type": "integer"
        }
      },
      "required": [
        "candidates"
      ],
      "type": "object"
    },
    "contracts": {
      "description": "Exact version pins of this envelope version. Copy them from an example: discovery.start shows v1, campaign.start v3.",
      "type": "object"
    },
    "dataset": {
      "additionalProperties": false,
      "properties": {
        "contentHash": {
          "description": "That dataset's datasetHash.",
          "type": "string"
        },
        "id": {
          "minimum": 1,
          "type": "integer"
        }
      },
      "required": [
        "id",
        "contentHash"
      ],
      "type": "object"
    },
    "embargo": {
      "additionalProperties": false,
      "properties": {
        "holdingAllowanceBars": {
          "minimum": 0,
          "type": "integer"
        }
      },
      "required": [
        "holdingAllowanceBars"
      ],
      "type": "object"
    },
    "envelopeVersion": {
      "description": "v1: params bases. v2: params and DSL bases. v3: v2 with `walkForward`; required by campaign.start.",
      "enum": [
        "discovery-config-v1",
        "discovery-config-v2",
        "discovery-config-v3"
      ]
    },
    "execution": {
      "additionalProperties": false,
      "properties": {
        "startEquity": {
          "exclusiveMinimum": 0,
          "type": "number"
        }
      },
      "required": [
        "startEquity"
      ],
      "type": "object"
    },
    "gateConfig": {
      "description": "The frozen defaults, exactly as in the example (B5).",
      "type": "object"
    },
    "maxConcurrency": {
      "description": "null: chosen from the processor count.",
      "type": [
        "integer",
        "null"
      ]
    },
    "randomEntry": {
      "additionalProperties": false,
      "properties": {
        "runs": {
          "minimum": 1,
          "type": "integer"
        }
      },
      "required": [
        "runs"
      ],
      "type": "object"
    },
    "rootSeed": {
      "maximum": 4294967295,
      "minimum": 0,
      "type": "integer"
    },
    "scoreConfig": {
      "description": "The frozen defaults, exactly as in the example (B5).",
      "type": "object"
    },
    "walkForward": {
      "additionalProperties": false,
      "properties": {
        "foldCount": {
          "minimum": 2,
          "type": "integer"
        },
        "foldValidationBars": {
          "minimum": 1,
          "type": "integer"
        },
        "minimumTrainBars": {
          "minimum": 1,
          "type": "integer"
        }
      },
      "required": [
        "minimumTrainBars",
        "foldValidationBars",
        "foldCount"
      ],
      "type": "object"
    }
  },
  "required": [
    "envelopeVersion",
    "contracts",
    "dataset",
    "bases",
    "embargo",
    "execution",
    "benchmarkCosts",
    "randomEntry",
    "gateConfig",
    "scoreConfig",
    "rootSeed",
    "caps",
    "maxConcurrency"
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
alpha-factor-forge-service call discovery.start --data-dir ./workspace --payload '{"bases":[{"axes":[{"key":"fastMA","max":20,"min":5,"step":5}],"id":"ma-cross","presetVersion":"discovery-preset-v1","strategy":{"bbMult":2,"bbPeriod":20,"direction":"long","emaPeriod":50,"entryCode":"","entryRules":[],"entrySig":"maCrossUp","exitCode":"","exitRules":[],"exitSig":"maCrossDown","fastMA":10,"feePct":0.1,"fillMode":"nextOpen","macdFast":12,"macdSignal":9,"macdSlow":26,"mode":"params","rsiBuy":30,"rsiPeriod":14,"rsiSell":70,"sizePct":100,"slPct":0,"slipPct":0.02,"slowMA":30,"tpPct":0}}],"benchmarkCosts":{"feePct":0.1,"slipPct":0.02},"caps":{"candidates":256},"contracts":{"backtest":"backtest-execution-v1","benchmarks":"benchmark-suite-v1","datasetHash":"dataset-content-v2","embargo":"embargo-derivation-v1","enumeration":"discovery-enumeration-v1","gate":"gate-v2","metrics":"metrics-v2","randomEntry":"random-entry-v2","score":"score-v1","seed":"seed-v1","split":"validation-split-v1","strategyHash":"strategy-v2"},"dataset":{"contentHash":"<datasetHash from dataset.list>","id":1},"embargo":{"holdingAllowanceBars":0},"envelopeVersion":"discovery-config-v1","execution":{"startEquity":10000},"gateConfig":{"maxDrawdown":0.35,"maxMonthlyContribution":0.4,"maxSingleTradeContribution":0.25,"minAvgTradeReturn":0.0,"minRandomEntryPercentile":95.0,"minRollingPositiveRatio":0.55,"minTrades":30,"rollingWindowBars":30},"maxConcurrency":null,"randomEntry":{"runs":200},"rootSeed":1,"scoreConfig":{"caps":{"cagr":1.0,"calmar":5.0,"complexityUnits":40.0,"consistencySigmaScale":10.0,"dataMiningLog10":4.0,"profitFactor":3.0,"sortino":5.0,"turnover":0.1},"weights":{"cagr":1.0,"calmar":1.0,"complexity":0.5,"consistency":1.0,"dataMining":1.0,"profitFactor":1.0,"regime":0.0,"sortino":1.0,"turnover":0.5}}}'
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
      "additionalProperties": false,
      "description": "Every rule is in docs/research-campaign-declaration-v1.md. `fromMs` and `toMs` are the first and last bar's start.",
      "properties": {
        "contractVersion": {
          "const": "research-campaign-declaration-v1"
        },
        "contracts": {
          "description": "Exact version pins; copy them from the example.",
          "type": "object"
        },
        "instruments": {
          "items": {
            "additionalProperties": false,
            "properties": {
              "datasetHash": {
                "type": "string"
              },
              "delistedAtMs": {
                "type": [
                  "integer",
                  "null"
                ]
              },
              "fromMs": {
                "description": "Unix milliseconds, UTC.",
                "minimum": 0,
                "type": "integer"
              },
              "instrumentId": {
                "description": "<market>:<venue>:<symbol>",
                "type": "string"
              },
              "interval": {
                "type": "string"
              },
              "listedAtMs": {
                "description": "As market.instrument.list shows it after the download.",
                "minimum": 0,
                "type": "integer"
              },
              "samplePolicy": {
                "additionalProperties": false,
                "properties": {
                  "foldCount": {
                    "minimum": 2,
                    "type": "integer"
                  },
                  "foldValidationBars": {
                    "minimum": 1,
                    "type": "integer"
                  },
                  "minimumTotalBars": {
                    "minimum": 1,
                    "type": "integer"
                  },
                  "minimumTrainBars": {
                    "minimum": 1,
                    "type": "integer"
                  },
                  "rationale": {
                    "minLength": 1,
                    "type": "string"
                  }
                },
                "required": [
                  "minimumTotalBars",
                  "minimumTrainBars",
                  "foldValidationBars",
                  "foldCount",
                  "rationale"
                ],
                "type": "object"
              },
              "snapshotId": {
                "type": "string"
              },
              "toMs": {
                "description": "Unix milliseconds, UTC.",
                "minimum": 0,
                "type": "integer"
              }
            },
            "required": [
              "instrumentId",
              "listedAtMs",
              "delistedAtMs",
              "snapshotId",
              "datasetHash",
              "interval",
              "fromMs",
              "toMs",
              "samplePolicy"
            ],
            "type": "object"
          },
          "maxItems": 128,
          "minItems": 1,
          "type": "array"
        },
        "sampling": {
          "additionalProperties": false,
          "properties": {
            "alphaPpm": {
              "minimum": 1,
              "type": "integer"
            },
            "bootstrapSamples": {
              "minimum": 1,
              "type": "integer"
            },
            "maxBootstrapSamples": {
              "minimum": 1,
              "type": "integer"
            },
            "maxRelativeStandardErrorPpm": {
              "minimum": 1,
              "type": "integer"
            }
          },
          "required": [
            "alphaPpm",
            "maxRelativeStandardErrorPpm",
            "bootstrapSamples",
            "maxBootstrapSamples"
          ],
          "type": "object"
        }
      },
      "required": [
        "contractVersion",
        "contracts",
        "sampling",
        "instruments"
      ],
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
alpha-factor-forge-service call campaign.freeze --data-dir ./workspace --payload '{"declaration":{"contractVersion":"research-campaign-declaration-v1","contracts":{"datasetIdentity":"dataset-content-v2","execution":"backtest-execution-v1","marketSnapshot":"market-snapshot-v1","metrics":"metrics-v2","precision":"research-precision-v1","split":"validation-split-v1","trialLedger":"trial-ledger-v1","walkForward":"research-walk-forward-v1","walkForwardEvidence":"walk-forward-evidence-v1"},"instruments":[{"datasetHash":"<datasetHash from dataset.list>","delistedAtMs":null,"fromMs":1735689600000,"instrumentId":"crypto:binance:BTCUSDT","interval":"1h","listedAtMs":1502942400000,"samplePolicy":{"foldCount":3,"foldValidationBars":500,"minimumTotalBars":8760,"minimumTrainBars":1000,"rationale":"Why these lengths were chosen, written before any result is seen."},"snapshotId":"<snapshotId from market.snapshot.list>","toMs":1767222000000}],"sampling":{"alphaPpm":50000,"bootstrapSamples":100000,"maxBootstrapSamples":200000,"maxRelativeStandardErrorPpm":200000}}}'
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
      "description": "The config discovery.start takes, as `discovery-config-v3` with `walkForward`. B5 applies.",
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
alpha-factor-forge-service call campaign.start --data-dir ./workspace --payload '{"campaignId":"<campaignId from campaign.freeze>","config":{"bases":[{"axes":[{"key":"fastMA","max":20,"min":5,"step":5}],"id":"ma-cross","presetVersion":"discovery-preset-v1","strategy":{"bbMult":2,"bbPeriod":20,"direction":"long","emaPeriod":50,"entryCode":"","entryRules":[],"entrySig":"maCrossUp","exitCode":"","exitRules":[],"exitSig":"maCrossDown","fastMA":10,"feePct":0.1,"fillMode":"nextOpen","macdFast":12,"macdSignal":9,"macdSlow":26,"mode":"params","rsiBuy":30,"rsiPeriod":14,"rsiSell":70,"sizePct":100,"slPct":0,"slipPct":0.02,"slowMA":30,"tpPct":0}}],"benchmarkCosts":{"feePct":0.1,"slipPct":0.02},"caps":{"candidates":256},"contracts":{"backtest":"backtest-execution-v1","benchmarks":"benchmark-suite-v1","datasetHash":"dataset-content-v2","embargo":"embargo-derivation-v1","enumeration":"discovery-enumeration-v2","gate":"gate-v2","metrics":"metrics-v2","randomEntry":"random-entry-v2","score":"score-v1","seed":"seed-v1","split":"validation-split-v1","strategyDsl":"strategy-dsl-v1","strategyHash":"strategy-v2","walkForward":"research-walk-forward-v1","walkForwardEvidence":"walk-forward-evidence-v1"},"dataset":{"contentHash":"<datasetHash from dataset.list>","id":1},"embargo":{"holdingAllowanceBars":0},"envelopeVersion":"discovery-config-v3","execution":{"startEquity":10000},"gateConfig":{"maxDrawdown":0.35,"maxMonthlyContribution":0.4,"maxSingleTradeContribution":0.25,"minAvgTradeReturn":0.0,"minRandomEntryPercentile":95.0,"minRollingPositiveRatio":0.55,"minTrades":30,"rollingWindowBars":30},"maxConcurrency":null,"randomEntry":{"runs":200},"rootSeed":1,"scoreConfig":{"caps":{"cagr":1.0,"calmar":5.0,"complexityUnits":40.0,"consistencySigmaScale":10.0,"dataMiningLog10":4.0,"profitFactor":3.0,"sortino":5.0,"turnover":0.1},"weights":{"cagr":1.0,"calmar":1.0,"complexity":0.5,"consistency":1.0,"dataMining":1.0,"profitFactor":1.0,"regime":0.0,"sortino":1.0,"turnover":0.5}},"walkForward":{"foldCount":3,"foldValidationBars":500,"minimumTrainBars":1000}},"instrumentId":"crypto:binance:BTCUSDT"}'
```
