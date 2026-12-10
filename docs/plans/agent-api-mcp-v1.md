# Agent MCP adapter v1（AGENT-API-7，＝P16）

> 撰寫日期：2026-12-10。基準：AGENT-API-6b 之後的 `main`。
> 性質：AGENT-API-7 的設計，與實作放在同一個 PR。風險屬中等（協定），計畫已定下骨架：
> [agent API 計畫](agent-api-plan-v1.md) §2.3 寫明「MCP stdio 之後以同一份目錄產生 tools，同樣在程序內執行；
> 伺服器名稱不得用 `memory`」。本文件只補上協定層的決定。

---

## 0. 目的

讓 Claude Code、Codex 等 MCP client 直接把 AlphaFactorForge 的研究功能當成 tools 呼叫，
不必自己組命令列。MCP 只是 `call` 的另一個入口：同一份目錄（`command-catalog-v1`）、
同一個 dispatcher、同樣的邊界規則（B1–B8），不新增任何研究能力，也不放寬任何邊界。

---

## 1. 決定

| # | 決定 | 理由 |
| --- | --- | --- |
| M1 | 子命令：`alpha-factor-forge-service mcp [--data-dir <dir>]`。stdio、JSON-RPC 2.0、一行一則訊息；stdout 只寫協定訊息，進度與診斷寫 stderr。 | MCP stdio transport 的規定。呼叫路徑上沒有任何寫 stdout 的程式。 |
| M2 | 一個 server 程序綁一個工作區（啟動時決定的 data dir）。**每個 `tools/call` 都和 `call` 一樣，取得擁有權、執行一個命令、釋放擁有權**；呼叫之間不持有工作區。 | 沿用 `call` 的擁有權語意：桌面版或其他 host 可以在呼叫之間開啟同一個工作區；被占用時回傳 `NotOwner`，不會卡住。 |
| M3 | Tool 名稱 = 目錄名稱把 `.` 換成 `_`（例如 `dataset.import` → `dataset_import`）。測試保證唯一，並符合 `^[a-zA-Z0-9_-]{1,64}$`。 | Claude API 的 tool 名稱不允許 `.`。 |
| M4 | Tool `inputSchema` = 目錄的 input schema。idempotency 為 `requestId` 的命令，另外在頂層加一個選填的 `requestId` 字串；adapter 呼叫前會把它移掉。測試保證沒有任何目錄 input 用到 `requestId` 這個 key。 | 與 CLI 的 `--request-id` 相同：重送同一個 id 會回放第一次的結果。 |
| M5 | **數字 token 原樣保留**：adapter 以 `RawValue` 讀取 `params.arguments`，逐個成員保留呼叫端的原始 JSON 文字再組回 payload 文字。 | AGENT-API-4 的教訓：若經過一次預設的 serde 解析再序列化，策略數字可能偏一個 ulp，identity 就會不同。 |
| M6 | 結果：`content: [{type: "text", text: <與 CLI stdout 相同的 JSON 文件>}]`。命令被拒絕時 `isError: true`；協定版本 ≥ `2025-06-18` 時另外附上 `structuredContent`（同一份文件）。不宣告 `outputSchema`。 | Tool 執行錯誤依 MCP 慣例放在 result，不是 JSON-RPC error；`outputSchema` 一旦宣告，structuredContent 就必須符合，而目錄的 output schema 只描述 `result`。 |
| M7 | JSON-RPC error 只用於協定層：`-32700` 解析失敗、`-32600` 無效請求（包含 batch 陣列）、`-32601` 方法不存在、`-32602` 未知的 tool 或參數格式錯誤。通知（沒有 `id` 的訊息）不回應。 | JSON-RPC 2.0；`2025-06-18` 已移除 batching。 |
| M8 | 方法：`initialize`、`notifications/initialized`、`ping`、`tools/list`、`tools/call`。支援的協定版本為 `2025-06-18`、`2025-03-26`、`2024-11-05`：client 要求的版本有支援就照用，否則回應最新的支援版本。只宣告 `tools` 能力。 | 版本協商依 MCP 規範。 |
| M9 | `serverInfo.name` = `alpha-factor-forge`；建議的 client 設定名稱 `alphafactorforge`。**不是** `memory`。 | 計畫 §2.3。 |
| M10 | Tool `annotations`：`readOnlyHint`（read 類命令）、`idempotentHint`（read 類命令與 `content` 冪等的命令；**`requestId` 命令為 `false`**）、`destructiveHint: false`、`openWorldHint: false`。 | 讓 client 決定是否需要確認。沒有任何命令會刪除資料或連網。MCP 的 `idempotentHint` 指「以相同參數重複呼叫不會有額外效果」。`requestId` 是選填的，相同參數但沒帶 id 時會再執行一次（2026-12-10 修正，見 #256 的 review）。 |
| M11 | 不提供檔案路徑：`evaluation_run` 的紀錄放在結果裡，由 agent 自己寫入 `research-runs/agent/`。`--record-out` 沒有 MCP 對應。 | B8／「API 內不收檔案路徑」。 |
| M12 | 進度：long-running 命令的進度行寫 stderr，不送 `notifications/progress`（v1）。 | 最小可用；要送進度通知需要另外約定。 |
| M13 | 不提交 `.mcp.json`：`docs/agent-api.md` 提供設定範例，因為 binary 要先建置才存在。 | 若提交了，在 binary 還沒建好的工作階段，每次啟動都會出現一個啟動失敗的 server。 |

---

## 2. 驗收

1. **Tool 清單**：`tools/list` 與目錄一一對應（數量、名稱對應、schema、annotations）；所有名稱都合法且唯一。
2. **In-process 協定測試**：
   - initialize（版本協商）、initialized 通知不回應、ping。
   - 以 tools 走完一次流程：system_info、dataset_import、strategy_save、evaluation_run、report_build。
   - `strategy_save` 以 `0.0036944444444444438` 證明數字 token 經過 MCP 後不變：identity 與 CLI 相同。
   - 用同一個 `requestId` 重送 `evaluation_run`，回放同一個 run。
   - 命令被拒絕時 `isError: true`，文件中帶有錯誤代碼。
   - 未知的 tool → `-32602`；未知的方法 → `-32601`；壞掉的 JSON → `-32700`；batch → `-32600`。
3. **真實 binary smoke**：啟動 `mcp --data-dir`，透過 stdin／stdout 完成 initialize、tools/list、一個 tools/call；關閉 stdin 後程序以 0 結束。
4. **不變的部分**：既有 Rust 測試、兩個 source pin controls、`Cargo.lock`。`docs/agent-api.md` 由程式產生，並加上 MCP 一節。
