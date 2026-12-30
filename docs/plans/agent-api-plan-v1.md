# Agent API 計畫 v1（`agent-api-v1`）

> 撰寫日期：2026-12-08。基準：`main` @ `b446a8b`（#245）。
> 性質：**Mode A 規劃文件**（AGENTS.md §1）。本文件不改任何程式、schema 或執行行為。
> 與既有計畫的關係：擴充 [`active-plan.md`](active-plan.md) 的 **P16 VS Code MCP adapter**（依賴 P04／P05／P12 皆已 Done）。
> P16 的既有驗收「不能揭露 Test、不能改閘門」原封保留，並在本文件第 2.4 節具體化。

## 修訂紀錄

| 版次 | 日期 | 內容 |
| --- | --- | --- |
| r1 | 2026-12-08 | 初版提案：以常駐 service 的 loopback API 為執行者，CLI／MCP 為 adapter。 |
| r2 | 2026-12-08 | 維護者裁決 Q1–Q6（第 6 節），並補充新需求：**沒有常駐 service；agent 要把 repo 帶到自己的環境直接跑出結果**。執行者改為**程序內（in-process）CLI**，新增「無 GUI 依賴建置」為第一段前置工作（含可行性 spike 結果，第 1.3 節），新增資料取得與結果保存兩個待決事項（第 6.2 節）。 |
| r3 | 2026-12-08 | 維護者裁決 N1＝(a)、N2＝(a)，並釐清 Q1：只排在 P13c-4b-2c-5b-1 之後，之後新增的 P13c 子任務不得排到 AGENT-API 前面。補上 N1 需要的主機清單與 Tiingo 在 Linux 不可用的限制（F9）。規劃階段（AGENT-API-0）完成。 |

---

## 0. 目標與一句話結論

**目標**：之後的 agent 讀這個 repo，就能**在它自己的環境裡**（例如雲端容器）建置並直接呼叫研究功能：
匯入或下載資料、驗證策略、儲存策略、評估、查結果、跑 discovery。不模擬 UI 操作，不讀完整原始碼，也**不依賴維護者機器上常駐的 service**。

**結論**：

1. API 的單位是**研究動作（use-case）**，不是函式。
2. 執行者仍是**同一個** Rust `research-command-v1` dispatcher（不新增第二套引擎、不新增 Node 執行路徑），
   但改由 CLI **在程序內**開啟 agent 指定的工作區目錄、取得 lease、執行一個命令、釋放後結束。沒有 HTTP、token 或常駐程序。
3. 前置條件是讓 CLI **在沒有 GUI 套件的 Linux 上建得起來**：把 `tauri` 改為預設開啟的 `desktop` feature，CLI 以 `--no-default-features` 建置。

---

## 1. 現況盤點（2026-12-08）

### 1.1 功能目前在哪裡

| 能力 | 目前位置 | agent 今天能在自己環境直接呼叫嗎 |
| --- | --- | --- |
| discovery 啟動／暫停／恢復／取消／進度／active、`events.read`、`ownership.read`、`campaign.freeze`、`campaign.start`（共 10 個命令） | Rust `runtime/commands.rs` dispatcher，只透過 service loopback HTTP（`runtime/control_api.rs`）對外 | **不能**：需要常駐 service；且 Linux 建置需要 GUI 套件（F6） |
| 資料集列表／K 線讀取／匯入、策略儲存／列表／讀取、回測結果存取、驗證紀錄存取、研究歷史、市場 instrument／snapshot、campaign 預覽／列表／admission、報告存檔 | Tauri `#[tauri::command]`（`src-tauri/src/commands/*`，`main.rs` `generate_handler!`） | **不能**：只有桌面 WebView 能 `invoke` |
| 市場資料下載（Binance／Tiingo／TW ETF）、crypto listing 註冊 | service CLI 子命令（`runtime/service.rs` `USAGE`：`fetch`、`fetch-tiingo`、`fetch-tw-etf`、`register-crypto-listing`），**已是程序內執行**（自己持有工作區 lease） | 指令存在，但同樣受 F6 建置限制，且 agent 環境的網路政策可能擋掉資料來源（第 1.3 節） |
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
- **F4　（r2 修訂）agent 環境沒有常駐 service。** r1 依賴的 loopback 端點在 agent 環境不存在，所以 CLI 必須在程序內執行。
  既有 `fetch` 子命令已示範這條路：自己取得 lease、做完即釋放；有其他 holder 時以 exit 2 拒絕。
- **F5　API 不是隔離牆。** agent 擁有自己的環境與資料檔，可以自行計算任何東西。API 能做的是讓**誠實路徑最省力**、
  每次評估都計數並留下可重現的紀錄；文件不得宣稱 API 提供不可繞過的隔離。
- **F6　（r2 升級為阻擋項）Linux 建置需要 GUI 套件。** service binary 本身不使用 `tauri`，
  但同一 Cargo package 無條件依賴 `tauri`／`tauri-build`，在 Linux 需要 webkit2gtk 等系統套件。
  agent 的乾淨容器沒有這些套件（本次環境已確認 `pkg-config webkit2gtk-4.1` 不存在）。
- **F7　（r2 新增）agent 環境的網路通常擋掉市場資料來源。** 本次雲端環境實測：`data.binance.vision`、`api.binance.com`、
  `www.twse.com.tw`、`api.finmindtrade.com` 全部被 proxy 以 403 拒絕。repo 內只有 4 天的 Binance 小時線（P07 測試 fixture），不足以做研究。
- **F8　（r2 新增）agent 的工作區是暫時的。** 容器會被回收，SQLite 與 trial 計數也跟著消失。
  結果若要可信，必須留下**可重現**的紀錄（資料 hash、策略 hash、引擎版本、設定、該工作區的評估次數），而不是只留一個數字。
- **F9　（r3 新增）Tiingo 只能在 Windows 使用。** `market/tiingo_credentials.rs` 只從 Windows Credential Manager 讀 token，
  其他平台回 `credential_platform_unsupported`。因此 Linux agent 環境在 v1 只能取得 crypto（Binance）與台股 ETF（FinMind／TWSE）資料；
  美股 ETF 需要另案設計非 Windows 的憑證來源（例如由環境的網路層注入 token），不在 v1 範圍。

### 1.3 可行性 spike：無 GUI 套件建置（r2，未提交任何程式）

在 scratch 複本（repo 未改動）做最小修改：`tauri`、`tauri-build`、`tauri-plugin-single-instance` 改為 optional，
新增 `default = ["desktop"]`、`desktop = [...]`，桌面 bin 加 `required-features = ["desktop"]`，`build.rs` 以 `#[cfg(feature = "desktop")]` 包住 `tauri_build::build()`，
`custom-protocol` 改為同時開啟 `desktop`。執行：

```text
cargo build --locked --no-default-features --bin alpha-factor-forge-service
```

結果（2026-12-08，本次雲端 Linux 容器，rustc 1.97.0，無 webkit2gtk）：

| 檢查 | 結果 |
| --- | --- |
| 建置 | 成功，46 秒（冷快取），72 個 crate，**沒有任何** `tauri`／`wry`／webkit／gtk crate 被編譯，0 個 warning |
| `--locked` | 通過，`Cargo.lock` 不需變動 |
| 預設 feature 的依賴 | `cargo tree` 仍解析出 `tauri`、`tauri-build`、`tauri-plugin-single-instance`，與現況相同（完整桌面建置需 webkit，本環境無法驗證，留給 AGENT-API-1 的 CI） |
| 執行 | 對全新 `--data-dir` 執行 `run` → `status` → `stop`：建立並 migrate SQLite、取得 lease（epoch 1）、發佈與撤下端點、drain 後正常結束 |

結論：無 GUI 建置可行，且改動限於 `Cargo.toml` feature 宣告與 `build.rs` 一行條件；共用模組不需修改。

共用模組（`db`、`discovery_runner`、`runtime`、`market`、`research`）除註解外不引用 `tauri`，與 `runtime::boundary_tests` 的既有保證一致。

---

## 2. 架構決策

### 2.1 單一執行者，程序內呼叫

所有 agent 命令都經 `Dispatcher::dispatch`（`research-command-v1`）。CLI 每次呼叫：

1. 開啟（必要時建立）`--data-dir` 指定的工作區：依 `ownership-lease-v1` §1.2 順序取得 OS 鎖 → 開 SQLite → migration → ownership row → orphan recovery。
2. 組 envelope（`workspaceId` 取自工作區；mutating 命令未給 `--request-id` 時自動產生並在輸出附上）。
3. 執行命令。**long-running 命令**（`discovery.start`、`campaign.start`、`evaluation.run`）在前景跑到終局狀態才返回；
   進度寫 stderr，最終結果寫 stdout。被中斷時沿用既有 orphan recovery（下一次開啟時 run 變 paused），可用 `discovery.resume` 續跑。
4. 釋放 lease 後結束。工作區已被其他 holder（桌面或 service）持有時以 exit 2 拒絕，與 `fetch` 相同。

沿用既有規則：exact `protocolVersion`、白名單、`requestId` 冪等（P03b）、結構化錯誤 `{code, message, retryable}`、事件只在 commit 後進帳本。
既有 service／loopback API 不變；CLI 不經過它（Q6：不新增桌面端點）。

### 2.2 命令目錄（`command-catalog-v1`）為單一事實來源

每個命令在 Rust 端登記一筆中繼資料：

| 欄位 | 說明 |
| --- | --- |
| `name` | `<domain>.<verb>`，與 dispatcher 白名單同一字串 |
| `summary` | 一句話用途（給 agent 選命令用） |
| `kind` | `read`／`mutating`／`long-running`（long-running 一律 mutating） |
| `inputSchema`／`outputSchema` | JSON Schema（draft 2020-12），`additionalProperties: false` |
| `errors` | 可能的錯誤碼與何時發生 |
| `boundary` | 此命令適用的資訊邊界規則（2.4 節編號） |
| `example` | 一組可直接執行的 payload 與回應 |

`commands.list` 回傳整份目錄；`docs/agent-api.md` 由同一份資料產生，並有測試比對（不一致即失敗），避免文件漂移。

### 2.3 CLI 介面（Q5：先做 CLI；MCP 延後）

新增在既有 `alpha-factor-forge-service` binary 上的子命令（不新增 binary target，與 `fetch` 一致）：

- `commands [--json]`：印出目錄，不需要工作區。
- `call <command> --data-dir <dir> [--payload <json> | --payload-file <path>] [--request-id <id>]`：
  stdout 只印**一個** JSON 物件（成功 `{"result":…}`／失敗 `{"error":…}`），exit code 依錯誤碼固定對應。
  `--payload-file` 由 CLI 在客戶端讀取，送進 dispatcher 的仍是資料本身；dispatcher 不接受檔案路徑參數。
- 建置：`cargo build --locked --no-default-features --bin alpha-factor-forge-service`（第 1.3 節）。

MCP stdio（＝P16）之後以同一份目錄產生 tools，同樣在程序內執行；伺服器名稱不得用 `memory`（避免與 Claude Code 記憶伺服器同名）。

### 2.4 Agent 資訊邊界（Q2：以「相對精準可靠的結果」為目標，由 agent 執行者決定）

理由：只有搜尋過程從未看過的 Test 區間，才能給出不偏的樣本外估計。agent 每多看一次，Test 就少一分可信度。
因此 agent 的輸出永遠停在 Train／Validation 證據，Test 保留給一次性、留紀錄的最終檢驗。

| 編號 | 規則 |
| --- | --- |
| B1 | 結果查詢只回 `train`、`validation` segment；`test` **與 `full`** 一律不回（`full` 含 Test 區間）。 |
| B2 | K 線讀取只到「永不屬於 Test」的前綴：以 embargo＝0 計算 `planValidationSplit` 得到最大的 Test 區間，回傳 `[0, test.from)`。（`allocateUsableBars` 的 Test 張數隨可用 bar 數單調不減，故 embargo＝0 時 Test 起點最早；實作前以 Rust `split.rs` 與 exact／+1 測試再驗證。） |
| B3 | 評估只走既有 per-candidate pipeline（split＋embargo＋benchmarks＋gate＋score），不提供任意區間的 `backtest.run`。 |
| B4 | （Q4：要）每次 agent 評估都登記為 trial，並計入 data-mining 證據；回應附上同一 dataset 在此工作區的累計評估次數。精確計數單位在 AGENT-API-5-design 決定。 |
| B5 | gate／score 設定使用凍結預設；覆寫欄位不在 agent schema 內（`additionalProperties: false` 直接拒絕）。 |
| B6 | （Q3：可寫入）agent 儲存的策略只能是 `params` 或 `dsl` 類型（`code` 模式維持人工專用，AGENTS.md）；`lifecycle` 固定為 `candidate`，來源標記為 agent。 |
| B7 | Validation 記錄的 `record_json` 回傳前檢查：不含任何 Test 期間的績效數值（只允許區間定義）。 |
| B8 | （r2 新增）每個評估結果附**可重現紀錄**：引擎套件版本與 git commit、各契約版本、dataset hash、strategy hash、完整設定、工作區 id、該工作區累計評估次數。任何人以同一資料與命令重跑，必須得到逐位元相同的結果（引擎為決定性，沿用 parity 測試保證）。 |
| B9 | （r2 新增）Test 的一次性揭露不在 agent API v1；由 P13 一次性揭露 registry 上線後再評估是否開放，且必須是每個（策略, 資料集）只能一次、留帳本紀錄。 |

### 2.5 明確不提供

任意 shell、任意 SQL、dispatcher 層的檔案路徑參數、實盤下單、API key 讀取、gate／score 覆寫、
Test 揭露（B9）、AI 生成（P15 未完成）、視窗／pop-out 命令、桌面端點（Q6）。

---

## 3. 命令目錄草案（v1）

類型：R＝唯讀、W＝mutating（`requestId` 冪等）、LR＝long-running（前景跑到終局）。「來源」為要包裝的既有實作。

| 命令 | 類型 | 來源 | 邊界 | Slice |
| --- | --- | --- | --- | --- |
| `system.info` | R | `get_workspace_info` 的資料 | — | 2 |
| `commands.list` | R | 目錄本身 | — | 2 |
| `ownership.read`、`events.read` | R | 既有 | — | 2（補 schema） |
| `discovery.start`／`resume` | W／LR | 既有 | B5 | 2（補 schema、前景等待） |
| `discovery.pause`／`cancel` | W | 既有 | — | 2（補 schema） |
| `discovery.progress`、`discovery.active` | R | 既有 | — | 2（補 schema） |
| `campaign.freeze` | W | 既有 | B5 | 2（補 schema） |
| `campaign.start` | W／LR | 既有 | B5 | 2（補 schema、前景等待） |
| `dataset.import` | W | `import_candles`（含 market-data-quality 檢查與 dataset hash） | — | 3 |
| `dataset.list` | R | `get_datasets` | — | 3 |
| `dataset.candles` | R | `get_candles`，分頁、截斷 | B2 | 3 |
| `dataset.splitPlan` | R（純計算） | `discovery_core::split` | B2 | 3 |
| `market.instrument.list`、`market.snapshot.list` | R | `campaign_commands.rs` | — | 3 |
| `market.fetch` | W／LR（需網路，N1） | 既有 `fetch`、`fetch-tw-etf` 子命令的流程（Tiingo 除外，F9） | — | 3 |
| `strategy.validate` | R（純計算） | `discovery_core::dsl::validate_strategy_dsl`＋params 規則 | B6 | 4 |
| `strategy.save` | W | `save_strategy` | B6 | 4 |
| `strategy.list`、`strategy.get` | R | `get_strategies`、`prepare_saved_strategy` | — | 4 |
| `evaluation.run` | W／LR | runner per-candidate pipeline（單一候選） | B3、B4、B5、B8 | 5（先 design） |
| `result.list`、`result.get` | R | `get_backtest_results`、`get_backtest_result_detail` | B1 | 5 |
| `validation.list`、`validation.get` | R | `list_validation_records`、`get_validation_record` | B1、B7 | 5 |
| `research.attempt.list`、`research.attempt.get`、`research.hypothesis.list` | R | `research_commands.rs` | B1 | 6 |
| `campaign.list`、`campaign.preview`、`campaign.admission` | R | `campaign_commands.rs` | — | 6 |
| `report.build` | R | 報告 JSON／CSV 文字（不寫檔） | B1、B8 | 6 |

---

## 4. 分段實作（每段一個 PR，前一段 merge 後才開下一段）

Q1 裁決：**不插隊**。AGENT-API-1 排在 `tasks.md` Next 的 P13c-4b-2c-5b-1 之後，不搶 In Progress 的 P13c 工作；維護者釐清：之後才新增的 P13c 子任務不得排到 AGENT-API 前面。

| Slice | 內容 | 風險 | 主要驗收 |
| --- | --- | --- | --- |
| **AGENT-API-0** | 本文件、tasks.md、handoff（docs only） | 低 | 維護者完成第 6 節裁決 |
| **AGENT-API-1** | 無 GUI 建置：`tauri` 系列依賴改為預設 `desktop` feature；`build.rs` 條件化；桌面 bin `required-features`；CI 新增一個不裝 webkit 的 Linux job 建置 service binary | 中（建置設定屬高風險區） | 預設 feature 下桌面建置、`cargo test`、native smoke 全部不變；`--no-default-features` 在乾淨 Linux 建得起來；`Cargo.lock` 不變 |
| **AGENT-API-2** | 程序內 `commands`／`call`；目錄＋既有 10 個命令的 JSON Schema、`system.info`、`commands.list`；long-running 前景等待；`docs/agent-api.md`＋drift 測試；真實 binary smoke（沿用 `tests/service_smoke.rs` 模式） | 低-中 | agent 只讀 `docs/agent-api.md` 就能建置、建立工作區、跑一次 discovery 並讀結果 |
| **AGENT-API-3** | 資料進來：`dataset.import`／`list`／`candles`／`splitPlan`、market 唯讀命令、`market.fetch`（N1：crypto 與台股 ETF） | 中（資訊邊界、持久化） | K 線截斷在 exact／+1 邊界正確；匯入品質檢查與 dataset hash 與桌面一致 |
| **AGENT-API-4** | 策略：`strategy.validate`／`save`／`list`／`get` | 中 | 冪等重送；B6 拒絕 `code`／非 candidate；與 TS 參考 parity |
| **AGENT-API-5-design** | `evaluation.run` 契約：trial 計數單位、單一候選 runner 重用、可重現紀錄（B8）形狀 | 高 | 契約凍結（不寫程式） |
| **AGENT-API-5** | `evaluation.run`＋結果／驗證紀錄查詢 | 高 | B1／B3／B4／B5／B7／B8 全部有測試；同輸入重跑逐位元相同 |
| **AGENT-API-6** | 研究歷史、campaign 唯讀命令、`report.build` | 低-中 | B1 測試 |
| **AGENT-API-7**（＝P16） | MCP stdio adapter，tools 直接來自目錄 | 中（協定） | Claude Code／Codex 以 MCP 完成第 5 節流程 |

---

## 5. 目標使用流程（AGENT-API-5 完成後，在 agent 自己的環境）

```bash
cd alpha-factor-forge/src-tauri
cargo build --locked --no-default-features --bin alpha-factor-forge-service
AFF=target/debug/alpha-factor-forge-service
$AFF commands --json                                              # 讀目錄（取代讀原始碼）
$AFF call dataset.import --data-dir ./ws --payload-file btc-1h.json
$AFF call strategy.validate --data-dir ./ws --payload-file candidate.json
$AFF call strategy.save --data-dir ./ws --payload-file candidate.json
$AFF call evaluation.run --data-dir ./ws --payload '{"strategyId":1,"datasetId":1}'
$AFF call validation.list --data-dir ./ws --payload '{"strategyId":1}'
```

---

## 6. 裁決紀錄與待決事項

### 6.1 維護者裁決（2026-12-08）

| # | 問題 | 裁決 |
| --- | --- | --- |
| Q1 | 是否插隊在進行中的 P13c-4b-2c-5b 之前 | **不插隊**；只排在 P13c-4b-2c-5b-1 之後（之後新增的 P13c 子任務排在 AGENT-API 後面） |
| Q2 | `full` segment 與 Test 區間 K 線是否對 agent 隱藏 | 維護者授權以「相對精準可靠的結果」為目標自行決定 → **隱藏**（第 2.4 節理由、B1／B2／B9） |
| Q3 | agent 是否可寫入 | **可**，受 B5／B6 限制 |
| Q4 | 每次 agent 評估是否計入 trial | **要**（B4） |
| Q5 | CLI 先還是 MCP 先 | **CLI 先** |
| Q6 | desktop-embedded 是否發佈端點 | **不要** |
| 補充 | 執行環境 | 維護者沒有常駐 service；agent 要在自己的環境直接跑出結果 → 本 r2 修訂 |

### 6.2 r2 新增事項（r3：已裁決）

| # | 問題 | 選項 | 建議 |
| --- | --- | --- | --- |
| N1 | agent 環境的研究資料從哪裡來（F7） | (a) 在 agent 雲端環境的網路設定允許 `data.binance.vision`（以及需要時的 `api.binance.com`、`www.twse.com.tw`、`api.finmindtrade.com`），由 `market.fetch` 下載；(b) 把整理好的資料集提交進 repo；(c) 每次任務由維護者提供資料檔 | **(a)**：Binance 每日封存檔不可變且附官方 checksum，搭配 dataset hash 可完全重現；(b) 有授權（尤其 Tiingo 禁止再散布）與 repo 體積問題；(c) 最安全但最不自動 |
| N2 | 暫時工作區的結果保存在哪裡（F8） | (a) agent 把 B8 可重現紀錄（小型 JSON，不含 SQLite）提交到 repo 的固定目錄並開 PR；(b) 只回報在對話中；(c) 未來做工作區匯出／匯入到桌面 | **(a)**：有版本紀錄、可審查、可重跑驗證；(c) 列為後續，可與 trial ledger transfer 契約整合 |

**維護者裁決（2026-12-08）**：N1＝**(a)**，N2＝**(a)**。

- N1 落實：agent 雲端環境的網路設定需允許下列主機（環境的 Network access 設定，Allowed domains）：

  | 主機 | 用途 | 必要性 |
  | --- | --- | --- |
  | `data.binance.vision` | Binance 每日／每月封存檔與 CHECKSUM | crypto 必要 |
  | `api.binance.com` | 尚未封存的最近幾天（REST）；`--no-rest` 可不用 | 選用 |
  | `api.finmindtrade.com` | 台股 ETF 價格 | 台股 ETF 必要 |
  | `www.twse.com.tw` | TWSE 官方月報價，與 FinMind 逐日對帳（只作比對證據，不補缺值；取得或對帳失敗即不建立資料集） | 台股 ETF 必要 |

  不需要時不放寬；`api.tiingo.com` 在 v1 不列入（F9）。網路設定在 AGENT-API-3 開工時才提出變更，屆時由維護者在核准卡片上確認。
- N1 限制：既有下載流程需要維護者的確認與設定（例如台股 ETF settings 的 `corporate_actions_confirmed`，以及 crypto 下載前必須先完成的 instrument 註冊）。agent 不得自行做這些確認；需要的 settings 由維護者提供並提交，AGENT-API-3 設計時明訂來源與檢查方式。2026-12-30：crypto 已完成，`market.fetch` 只使用維護者在 #345 提交的上市日與成本；台股 ETF 待決定（見 `handoffs/2026-12-30-agent-api-3b-campaign-data-v1.md`）。
- N2 落實：B8 可重現紀錄（不含 SQLite 與原始 K 線）提交到 repo 內一個固定目錄並開 PR；目錄名稱、檔名規則與 JSON 形狀在 AGENT-API-5-design 凍結。

---

## 7. 整體驗收標準

1. agent 在乾淨的 Linux 容器（無 GUI 套件、無常駐 service）只讀 `docs/agent-api.md`（或 `commands --json`）即可完成：
   建置 → 取得資料 → 驗證策略 → 儲存 → 評估 → 讀結果，不需讀 `src/`。
2. 目錄與文件有 drift 測試；每個命令至少一個成功案例與一個拒絕案例。
3. 邊界測試：任何 agent 命令都不回傳 `test`／`full` segment、Test 區間 K 線，也不接受 gate／score 覆寫。
4. 冪等：mutating 命令以同一 `requestId` 重送時回放第一次結果（沿用 P03b 測試模式）。
5. 可重現：同一工作區輸入與命令重跑，評估輸出逐位元相同（B8）。
6. 既有 Rust／Vitest／E2E 套件數量不減且全數通過；桌面建置、native smoke 與 UI 行為不變。

## 8. 風險

| 風險 | 處置 |
| --- | --- |
| 把 UI 層過濾誤當成保證（F2） | 邊界只在 dispatcher 層實作，並以測試鎖定 |
| agent 自行計算或重開工作區規避計數（F5、F8） | 文件明示、不宣稱隔離；B8 紀錄附工作區 id 與評估次數，審查時可見 |
| feature-gate 影響桌面建置（AGENT-API-1） | 預設 feature 不變；CI 既有 Windows native smoke 與新的無 GUI Linux job 同時把關 |
| 資料來源被網路政策擋住（F7） | N1 裁決；`dataset.import` 永遠可用作為退路 |
| schema 與實作漂移 | 目錄是單一來源，文件由目錄產生並有 drift 測試 |
| long-running 命令在前景被中斷 | 沿用 orphan recovery → paused → `discovery.resume`；冪等 `requestId` 防重複建立 |
