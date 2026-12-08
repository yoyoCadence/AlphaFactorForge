# Agent API 計畫 v1（`agent-api-v1`，提案，待維護者裁決）

> 撰寫日期：2026-12-08。基準：`main` @ `b446a8b`（#245）。
> 性質：**Mode A 規劃文件**（AGENTS.md §1）。本文件不改任何程式、schema 或執行行為；第 6 節的裁決完成前不開始實作。
> 與既有計畫的關係：擴充 [`active-plan.md`](active-plan.md) 的 **P16 VS Code MCP adapter**（依賴 P04／P05／P12 皆已 Done）。
> P16 的既有驗收「不能揭露 Test、不能改閘門」原封保留，並在本文件第 2.4 節具體化。

---

## 0. 目標與一句話結論

**目標**：之後的 agent 讀這個 repo，就能直接呼叫研究功能（列資料、驗證策略、儲存策略、評估、查結果、跑 discovery），
不必模擬 UI 操作，也不必讀完整原始碼。

**結論**：不要「把所有函式都開成 API」。要開的是**研究動作（use-case）**，並且全部走**一個**已存在的執行者：
擴充 Rust service 的 `research-command-v1` dispatcher 白名單，再加兩個薄 adapter（CLI `call` 子命令、MCP stdio）。
不新增第二套引擎，也不新增 Node 執行路徑。

---

## 1. 現況盤點（2026-12-08）

### 1.1 功能目前在哪裡

| 能力 | 目前位置 | agent 今天能直接呼叫嗎 |
| --- | --- | --- |
| discovery 啟動／暫停／恢復／取消／進度／active、`events.read`、`ownership.read`、`campaign.freeze`、`campaign.start`（共 10 個命令） | Rust `runtime/commands.rs` dispatcher → service loopback HTTP（`runtime/control_api.rs`） | **勉強可以**：要自己讀 manifest＋token、組 envelope、處理錯誤碼；沒有命令目錄、沒有 schema |
| 資料集列表／K 線讀取／匯入、策略儲存／列表／讀取、回測結果存取、驗證紀錄存取、研究歷史、市場 instrument／snapshot、campaign 預覽／列表／admission、報告存檔 | Tauri `#[tauri::command]`（`src-tauri/src/commands/*`，`main.rs` `generate_handler!`） | **不能**：只有桌面 WebView 能 `invoke` |
| 市場資料下載（Binance／Tiingo／TW ETF）、crypto listing 註冊 | service CLI 子命令（`runtime/service.rs` `USAGE`：`fetch`、`fetch-tiingo`、`fetch-tw-etf`、`register-crypto-listing`） | 可以跑 CLI，但不在命令白名單內，也沒有結構化目錄 |
| 互動回測、參數掃描、benchmarks、random entry、gate、score、驗證 bundle 組裝、報告匯出 | 純 TS（`src/core/*`、`src/services/*`），在前端 Web Worker 執行 | **不能**：只在 UI 流程中被組裝呼叫 |
| 回測、params／DSL 訊號、DSL 驗證、metrics、split、embargo、gate、score、benchmarks、random entry | 純 Rust `discovery_core`（與 TS 有 parity 測試，見 `docs/rs-core-parity.md`），已被 runner 的 per-candidate pipeline 使用（`discovery_runner/execution.rs` 產生完整 validation record，plan 不含 test） | 只能透過 `discovery.start` 間接使用 |

### 1.2 盲點（設計前必須正視）

- **F1　「全部函式」是錯的單位。** 很多 Tauri 命令是 UI 編排的中間步驟，例如 `save_backtest_result` 要呼叫端先自己算好 summary 與 trades。
  原樣開放＝要 agent 重做 UI 的編排，還能寫入未經引擎驗證的結果。API 的單位應是研究動作，不是函式。
- **F2　Test 隱藏目前只是前端過濾。** `src/services/resultsExplorer.ts` 的 `hideTestSegments` 在 UI 濾掉 `test`；
  Rust `get_backtest_results`（`db/repositories.rs`）回傳所有 segment。原樣搬上 API 就是洩漏 Test。
  而且 UI 保留的 `full` segment **包含最後 20% 的 Test 區間**：對人類手動研究是已接受的取捨，
  對每分鐘能迭代上百次的 agent 而言，等同 Test 洩漏。
- **F3　沒有計數的迭代＝隱形的多重檢定。** agent 若能無限次評估而不進入 trial 計數，score 的 data-mining penalty 就失真，
  agent 的搜尋就是沒有紀錄的 p-hacking，正是本專案要阻止的事。
- **F4　只有 service 發佈控制端點。** desktop-embedded 持有 lease 時沒有端點，agent 連不上；
  使用 agent 時必須讓桌面處於 connect／背景模式，或只跑 service。
- **F5　API 不是隔離牆。** 有 shell 的 agent 可以直接讀 SQLite 檔。API 能做的是讓**誠實路徑最省力**、並全程留稽核紀錄；
  文件不得宣稱 API 提供不可繞過的隔離。
- **F6　Linux 建置摩擦。** service binary 本身不使用 `tauri`，但同一 Cargo package 會建置 `tauri` 依賴，
  在 Linux 需要 webkit2gtk 系統套件。agent 在乾淨 Linux 容器內無法直接建出 service；
  主要使用情境（使用者 Windows 機器上已安裝的 app）不受影響。是否讓 `tauri` 對 service 變成 optional feature，另案決定。

---

## 2. 架構決策（建議值）

### 2.1 單一執行者

所有 agent 命令都經 `Dispatcher::dispatch`（`research-command-v1`），由持有 lease 的 service 執行。
沿用既有規則：exact `protocolVersion`、`workspaceId` 比對、白名單、mutating 命令以 `requestId` 冪等（P03b 的 reserve-then-complete）、
結構化錯誤 `{code, message, retryable}`、事件只在 commit 後進帳本。

### 2.2 命令目錄（`command-catalog-v1`）為單一事實來源

每個命令在 Rust 端登記一筆中繼資料：

| 欄位 | 說明 |
| --- | --- |
| `name` | `<domain>.<verb>`，與 dispatcher 白名單同一字串 |
| `summary` | 一句話用途（給 agent 選工具用） |
| `kind` | `read`／`mutating`／`long-running`（long-running 一律 mutating） |
| `inputSchema`／`outputSchema` | JSON Schema（draft 2020-12），`additionalProperties: false` |
| `errors` | 可能的錯誤碼與何時發生 |
| `boundary` | 此命令適用的資訊邊界規則（2.4 節編號） |
| `example` | 一組可直接執行的 payload 與回應 |

`commands.list` 回傳整份目錄；`docs/agent-api.md` 由同一份資料產生，並有測試比對（不一致即失敗），避免文件漂移。

### 2.3 兩個薄 adapter（都不含業務邏輯）

1. **CLI**（先做）：
   - `alpha-factor-forge-service commands [--json]`：印出目錄。
   - `alpha-factor-forge-service call <command> [--payload <json> | --payload-file <path>] [--request-id <id>] [--data-dir <dir>]`：
     自動讀 manifest／token（`control-endpoint.json`、`control-token`）、以 `/v1/info` 核對 `instanceId`、組 envelope、送 `POST /v1/commands`；
     stdout 只印**一個** JSON 物件（成功 `{"result":…}`／失敗 `{"error":…}`），exit code 依錯誤碼固定對應。
     mutating 命令未給 `--request-id` 時自動產生，並在輸出附上，讓 agent 能以同一 id 安全重送。
     （`--payload-file` 只是客戶端讀自己的輸入檔，不是 API 端點；契約禁止的「任意檔案路徑端點」不受影響。）
2. **MCP stdio**（＝P16）：`alpha-factor-forge-service mcp`，目錄中每個命令對應一個 tool，schema 直接取自目錄；
   之後可在 repo 的 `.mcp.json` 登記（伺服器名稱不得用 `memory`，避免與 Claude Code 記憶伺服器同名衝突）。

### 2.4 Agent 資訊邊界（server-side 強制，不靠前端）

| 編號 | 規則 |
| --- | --- |
| B1 | 結果查詢只回 `train`、`validation` segment；`test` **與 `full`** 一律不回（`full` 含 Test 區間）。 |
| B2 | K 線讀取只到「永不屬於 Test」的前綴：以 embargo＝0 計算 `planValidationSplit` 得到最大的 Test 區間，回傳 `[0, test.from)`。（`allocateUsableBars` 的 Test 張數隨可用 bar 數單調不減，故 embargo＝0 時 Test 起點最早；實作前以 Rust `split.rs` 與 exact／+1 測試再驗證。） |
| B3 | 評估只走既有 per-candidate pipeline（split＋embargo＋benchmarks＋gate＋score），不提供任意區間的 `backtest.run`。 |
| B4 | 每次 agent 評估都登記為 trial，並計入 data-mining 證據；回應附上同一 dataset 的累計評估次數。精確計數單位在 AGENT-API-5-design 決定。 |
| B5 | gate／score 設定使用凍結預設；覆寫欄位不在 agent schema 內（`additionalProperties: false` 直接拒絕）。 |
| B6 | agent 儲存的策略只能是 `params` 或 `dsl` 類型（`code` 模式維持人工專用，AGENTS.md）；`lifecycle` 固定為 `candidate`，來源標記為 agent。 |
| B7 | Validation 記錄的 `record_json` 回傳前檢查：不含任何 Test 期間的績效數值（只允許區間定義）。 |

### 2.5 明確不提供

任意 shell、任意 SQL、任意檔案路徑讀寫、實盤下單、API key 讀取、gate／score 覆寫、
P13 Validation／Test 一次性揭露（由 P13 擁有，尚未上線）、AI 生成（P15 未完成）、視窗／pop-out 命令。

---

## 3. 命令目錄草案（v1）

類型：R＝唯讀、W＝mutating（`requestId` 冪等）、LR＝long-running（透過事件帳本追蹤）。「來源」為要包裝的既有實作。

| 命令 | 類型 | 來源 | 邊界 | Slice |
| --- | --- | --- | --- | --- |
| `system.info` | R | `get_workspace_info`＋`/v1/info` | — | 1 |
| `commands.list` | R | 目錄本身 | — | 1 |
| `ownership.read`、`events.read` | R | 既有 | — | 1（補 schema） |
| `discovery.start`／`pause`／`resume`／`cancel` | W／LR | 既有 | B5 | 1（補 schema） |
| `discovery.progress`、`discovery.active` | R | 既有 | — | 1（補 schema） |
| `campaign.freeze`、`campaign.start` | W／LR | 既有 | B5 | 1（補 schema） |
| `dataset.list` | R | `get_datasets` | — | 2 |
| `dataset.candles` | R | `get_candles`，分頁、截斷 | B2 | 2 |
| `strategy.list`、`strategy.get` | R | `get_strategies`、`prepare_saved_strategy` | — | 2 |
| `result.list`、`result.get` | R | `get_backtest_results`、`get_backtest_result_detail` | B1 | 2 |
| `validation.list`、`validation.get` | R | `list_validation_records`、`get_validation_record` | B1、B7 | 2 |
| `research.attempt.list`、`research.attempt.get`、`research.hypothesis.list` | R | `research_commands.rs` | B1 | 2 |
| `market.instrument.list`、`market.snapshot.list` | R | `campaign_commands.rs` | — | 2 |
| `campaign.list`、`campaign.preview`、`campaign.admission` | R | `campaign_commands.rs` | — | 2 |
| `strategy.validate` | R（純計算） | `discovery_core::dsl::validate_strategy_dsl`＋params 規則 | B6 | 3 |
| `dataset.splitPlan` | R（純計算） | `discovery_core::split` | B2 | 3 |
| `strategy.save` | W | `save_strategy` | B6 | 4 |
| `dataset.import` | W | `import_candles`（含 market-data-quality 檢查與 dataset hash） | — | 4 |
| `evaluation.run` | W／LR | runner per-candidate pipeline（單一候選） | B3、B4、B5 | 5（先 design） |
| `market.fetch` | W／LR（需網路） | service `fetch` 子命令 | — | 選配 |
| `report.build` | R | 報告 JSON／CSV 文字（不寫檔） | B1 | 選配 |

---

## 4. 分段實作（每段一個 PR，前一段 merge 後才開下一段）

| Slice | 內容 | 風險 | 主要驗收 |
| --- | --- | --- | --- |
| **AGENT-API-0** | 本文件、tasks.md、handoff（docs only） | 低 | 維護者完成第 6 節裁決 |
| **AGENT-API-1** | 目錄中繼資料＋既有 10 個命令的 JSON Schema、`system.info`、`commands.list`；`commands`／`call` CLI；`docs/agent-api.md`＋drift 測試；真實 binary smoke（沿用 `tests/service_smoke.rs` 模式） | 低 | agent 只讀 `docs/agent-api.md` 就能啟動 service、列目錄、跑 discovery 並讀進度 |
| **AGENT-API-2** | 第 3 節的唯讀查詢，server-side B1／B2／B7 | 中（資訊邊界） | 任何查詢都不回 `test`／`full`；K 線截斷在 exact／+1 邊界正確 |
| **AGENT-API-3** | `strategy.validate`、`dataset.splitPlan` | 低 | 與 TS 參考實作 parity fixture 一致 |
| **AGENT-API-4** | `strategy.save`、`dataset.import` | 中（持久化） | 冪等重送、B6 拒絕 `code`／非 candidate、匯入品質檢查 |
| **AGENT-API-5-design** | `evaluation.run` 契約：trial 計數單位、單一候選 runner 重用、回應形狀 | 高 | 契約凍結（不寫程式） |
| **AGENT-API-5** | `evaluation.run` 實作 | 高 | B3／B4／B5 全部有測試 |
| **AGENT-API-6**（＝P16） | MCP stdio adapter，tools 直接來自目錄 | 中（協定） | Claude Code／Codex 以 MCP 完成第 5 節流程 |

若維護者主要透過 MCP 使用 agent，AGENT-API-6 可移到 AGENT-API-2 之後（adapter 只依賴目錄，不依賴後續命令）。

---

## 5. 目標使用流程（AGENT-API-5 完成後）

```bash
alpha-factor-forge-service run --data-dir <workspace>      # 一次，背景執行
alpha-factor-forge-service commands --json                  # 讀目錄（取代讀原始碼）
alpha-factor-forge-service call dataset.list
alpha-factor-forge-service call strategy.validate --payload-file candidate.json
alpha-factor-forge-service call strategy.save --payload-file candidate.json
alpha-factor-forge-service call evaluation.run --payload '{"strategyId":12,"datasetId":3}'
alpha-factor-forge-service call validation.list --payload '{"strategyId":12}'
```

桌面若開著，須在 connect／背景模式；agent 寫入的策略與結果在桌面上可見（同一個 DB）。

---

## 6. 待維護者裁決（實作前必須回答）

| # | 問題 | 建議 |
| --- | --- | --- |
| Q1 | 此工作是否插隊在進行中的 P13c-4b-2c-5b 之前？（AGENTS.md §8 不得默默重排） | 插隊做 AGENT-API-1／2（不碰 P13 模組）；P13c 照原順序並行 |
| Q2 | `full` segment 與 Test 區間 K 線是否對 agent 隱藏（B1／B2）？ | 隱藏 |
| Q3 | agent 是否可寫入（策略、匯入資料、啟動評估／discovery）？ | 可，但受 B5／B6 限制 |
| Q4 | 每次 agent 評估是否計入 trial 證據（B4）？ | 是，否則 data-mining penalty 失真 |
| Q5 | adapter 順序：CLI 先、MCP 後？ | CLI 先（可測、可除錯、無協定依賴），MCP 緊接 |
| Q6 | desktop-embedded 模式是否也發佈控制端點？ | 不做；維持單一 owner，文件要求 service／背景模式 |

---

## 7. 整體驗收標準

1. agent 只讀 `docs/agent-api.md`（或 `commands --json`）即可完成：列資料集 → 驗證策略 → 儲存 → 評估 → 讀結果，不需讀 `src/`。
2. 目錄與文件有 drift 測試；每個命令至少一個成功案例與一個拒絕案例。
3. 邊界測試：任何 agent 命令都不回傳 `test`／`full` segment、Test 區間 K 線，也不接受 gate／score 覆寫。
4. 冪等：mutating 命令以同一 `requestId` 重送時回放第一次結果（沿用 P03b 測試模式）。
5. 既有 Rust／Vitest／E2E 套件數量不減且全數通過；桌面 UI 行為不變。

## 8. 風險

| 風險 | 處置 |
| --- | --- |
| 把 UI 層過濾誤當成保證（F2） | 邊界只在 server-side 實作，並以測試鎖定 |
| agent 在 shell 層繞過 API（F5） | 文件明示、不宣稱隔離；以 trial 計數與帳本保留稽核 |
| schema 與實作漂移 | 目錄是單一來源，文件由目錄產生並有 drift 測試 |
| 長任務與 lease | 長任務沿用 discovery 事件帳本；`call` 不自行持有 lease |
| Linux 建置需要 GUI 系統套件（F6） | CI 驗證；是否讓 `tauri` 變 optional 另案決定 |
