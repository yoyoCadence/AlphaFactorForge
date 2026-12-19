# Agent evaluation contract v1（AGENT-API-5-design，`agent-evaluation-v1`）

> 撰寫日期：2026-12-09。基準：`main` @ `a46b258`（#251，AGENT-API-4）。
> 性質：**契約文件，不含程式**（AGENTS.md §1 Mode A；[agent API 計畫](agent-api-plan-v1.md) §4 AGENT-API-5-design）。
> 實作（AGENT-API-5）只能在本文件合併後依此進行；任何偏離本文件的決定須先修訂本文件。

---

## 0. 目的

讓 agent 用一個命令完成「在一個資料集上，用凍結的規則評估一個策略」，並取得：
Train／Validation 證據、gate、score、這次評估在 trial ledger 中的計數，以及一份任何人都能重跑驗證的
**可重現紀錄**（計畫 B8）。結果永遠不含 Test（B1／B3）。

---

## 1. 已查證的現況（決定設計的事實）

| # | 事實 | 來源 |
| --- | --- | --- |
| E1 | **單一候選的 discovery 就是一次評估。** `discovery.start` 搭配 `axes: []` 只列舉一個候選，走完整 per-candidate pipeline（split、embargo、benchmarks、random entry、gate、score），並寫入 validation record。AGENT-API-3a 的測試已用 agent 匯入的 dataset 跑完這條路徑。 | `discovery_runner/execution.rs`；`discovery_runner/tests/agent_cli.rs` |
| E2 | **計數已內建。** 每個 run 在執行前把所有候選登記成一個 trial batch（`TrialKind::Variant`），帶 dataset hash、split hash、seeds 與 engine fingerprint。沒有 instrument 的 dataset（例如 agent 匯入的）屬於 unknown family：照樣記錄，但永遠不會被 admission 使用。 | `discovery_runner/mod.rs` `register_batch` |
| E3 | **兩種 identity。** runner 把候選以「不含 definition 標記」的原始 strategy 存成自己的列（`source` 為 `sweep`／`traditional`），所以評估時的 strategy hash 與 agent 策略庫列（含 `manual-strategy-definition-v1` 標記）的 hash **不同**，即使參數完全相同。 | `discovery_runner/mod.rs` `candidate_strategy_def`；`discovery_core/enumerate.rs` |
| E4 | **結果連結。** 每個 run 的每個候選都有一筆 research attempt（`research_attempts.discovery_run_id`），其 `outcome.recordId` 指向**該 run 寫入的那一筆** validation record，另有不可變的 candidate-result artifact。`validation_records(strategy_id, dataset_id)` 只附加、不覆寫，存 gate／score 與 `record_json`（只有 Train／Validation 指標，計畫區間不含 Test 結果）。backtest summaries 則是會被後續 run 覆寫的「最新投影」，不能拿來代表某一個 run。 | `migrations/0007_research_history.sql`、`0002_validation_records.sql`；`research/history.rs` `list_attempts`；`discovery_runner/tests/history.rs` |
| E5 | **桌面的 config 建構方式。** `buildDiscoveryConfig` 的欄位：單一 base（strategy 深拷貝）、`benchmarkCosts` 取自 strategy 的 fee／slip、凍結的 gate／score 預設、`startEquity` 10000、`randomEntry.runs` 200、`caps.candidates` 256、`maxConcurrency: null`、呼叫端給的 `rootSeed` 與 `holdingAllowanceBars`。 | `src/services/discoveryRunConfig.ts` |
| E6 | **Score 的 data-mining penalty 只看單一 run**（`dataMining` 使用 `testedCombinations` N，由 runner 從該 run 的列舉推導），不含跨 run 的 ledger 計數。 | `docs/score-contract.md`（dataMining 列）；`docs/discovery-config-contract.md`（SCORE-001 Resolution） |
| E7 | **runner validation record 的頂層 key 是固定的**：`version`、`contracts`、`strategyId`、`strategyHash`、`datasetId`、`datasetHash`、`embargo`、`splitPlan`（只有區間）、`trainMetrics`、`validationMetrics`、`benchmark`、`gate`、`gatePassed`、`score`、`testedCombinations`（data-mining 的 N，不是 Test 資料）。 | `discovery_runner/execution.rs` `build_validation_record` |

---

## 2. 命令：`evaluation.run`

- 類型：long-running（mutating；以 `requestId` 冪等，沿用 `discovery.start` 的 dispatcher 路徑與前景等待）。
- Scope：command line（host）負責建構 config，然後**透過 dispatcher 的 `discovery.start`** 執行。不新增 runner、不新增第二條執行路徑，也不改 dispatcher 白名單。

### 2.1 輸入（封閉物件，未知 key 一律拒絕）

| 欄位 | 型別 | 必填 | 規則 |
| --- | --- | --- | --- |
| `strategyId` | 正整數 | 是 | 策略庫中的 **params** 策略；以 `verified_strategy_definition` 驗證後去掉 `definitionVersion`／`numericPolicy` 標記，作為 base strategy。其他 mode 依 B6 拒絕。 |
| `datasetId` | 正整數 | 是 | 工作區內的 dataset；其 `dataset_hash` 寫入 config。 |
| `rootSeed` | u32 | 否 | 預設為決定性推導值：`sha256("agent-evaluation-seed-v1" ‖ 0x00 ‖ sourceStrategyHash ‖ 0x00 ‖ datasetHash)` 的前 4 bytes（big-endian）。同一組輸入因此永遠得到同一個 seed。 |
| `holdingAllowanceBars` | 整數 ≥ 0 | 否 | 預設 0，上限交由 parser 檢查。 |

不開放的欄位（全部凍結，B5）：gate／score 設定、`randomEntry.runs`、`startEquity`、`benchmarkCosts`（取自策略）、`caps`、`maxConcurrency`、envelope 版本與 contracts（取自這個 build 的常數）。

### 2.2 伺服器建構的 config（`discovery-config-v1`，與 E5 逐欄一致）

```text
envelopeVersion   discovery-config-v1
contracts         這個 build 的 discovery contract versions
dataset           { id: datasetId, contentHash: dataset_hash }
bases             [{ id: "agent-evaluation", presetVersion: discovery-preset-v1,
                     strategy: <去掉標記的策略>, axes: [] }]
embargo           { holdingAllowanceBars }
execution         { startEquity: 10000 }
benchmarkCosts    { feePct: strategy.feePct, slipPct: strategy.slipPct }
randomEntry       { runs: 200 }
gateConfig        DEFAULT_GATE_CONFIG
scoreConfig       DEFAULT_SCORE_CONFIG（caps、weights）
rootSeed          輸入值或 §2.1 的推導值
caps              { candidates: 256 }
maxConcurrency    null
```

Config 先以 runner 自己的 `parse_discovery_config` 解析，失敗時回 `Validation`，不送出 dispatch。

### 2.3 輸出（`result`）

```json
{
  "runId": 0,
  "status": "completed | failed | cancelled | paused",
  "dataset": { "datasetId": 0, "datasetHash": "dataset-content-v2:…" },
  "sourceStrategy": { "strategyId": 0, "strategyHash": "strategy-v2:…" },
  "evaluatedStrategy": { "strategyId": 0, "strategyHash": "strategy-v2:…" },
  "outcome": {
    "gatePassed": true,
    "score": 0.0,
    "validationRecordId": 0,
    "train": { "values": {}, "nonFinite": {} },
    "validation": { "values": {}, "nonFinite": {} }
  },
  "trials": { "datasetTrialCount": 0, "eventIds": ["trial-event-v1:…"] },
  "record": { "…": "§3 agent-evaluation-record-v1" }
}
```

- `outcome` 從 E4 的**逐 run 連結**讀取：本 run 唯一的 research attempt → `outcome.recordId` → 那一筆 validation record。**不使用「該策略與資料集最新的一筆」**，否則重送，或同一候選之後用不同 seed 的評估，會讀到別的 run 的結果。`train`／`validation` 原樣取自該 record 的 `trainMetrics`／`validationMetrics`。**不回傳任何 `test`、`full` 或 Test 區間的數值（B1）。**
- `score` 依 D3 不變式，gate 未通過時為 `null`。
- `status` 不是 `completed` 時（例如被中斷而 paused），回傳 `outcome: null`，且不產生 record。
- `trials.datasetTrialCount`：這個工作區所綁定的 registry 中，`dataset_hash` 等於本 dataset 的 effective trial events 數量，**包含本次**。`eventIds` 是本次 run 登記的 event（E2）。
- 同一個 `requestId` 重送時，回放第一次的 run，`trials` 與 `record` 重新讀取，內容不變。

---

## 3. 可重現紀錄（B8，`agent-evaluation-record-v1`）

```json
{
  "recordVersion": "agent-evaluation-record-v1",
  "engine": { "serviceVersion": "0.1.0", "catalogVersion": "command-catalog-v1", "contracts": {} },
  "inputs": {
    "datasetHash": "…",
    "sourceStrategyHash": "…",
    "evaluatedStrategyHash": "…",
    "strategy": {},
    "config": {},
    "rootSeed": 0,
    "holdingAllowanceBars": 0
  },
  "outcome": { "gatePassed": true, "score": 0.0, "train": {}, "validation": {} },
  "trials": { "datasetTrialCount": 0 },
  "outcomeDigest": "sha256:…"
}
```

- `inputs.config` 是 §2.2 實際送出的 envelope，但**去掉 `dataset.id`**（工作區內的流水號，換了工作區就不同）。資料集只以 `datasetHash` 識別。
- `outcomeDigest` = `sha256(canonical_bytes(outcome))`，使用既有的 canonical encoder。**重現準則**：在任何工作區匯入同樣內容的資料（得到同一個 `datasetHash`），以同樣的 `inputs` 重跑 `evaluation.run`，`outcomeDigest` 必須逐位元相同。引擎本身具決定性，並有 TS／Rust parity 測試保證。
- 紀錄不含時間戳記、工作區 id、run id 或路徑，所以可以跨工作區比較。`trials.datasetTrialCount` 是「產生這份紀錄的工作區」當時的計數；它不屬於 `outcomeDigest`，用途是審查。
- **N2 落實**：agent 把紀錄存成 repo 內的
  `research-runs/agent/<datasetHash 前 12 個 hex>/<evaluatedStrategyHash 前 12 個 hex>-<rootSeed>.json`
  （LF、UTF-8、pretty JSON），以 PR 提交。永遠不提交 SQLite 檔或原始 K 線。
  CLI 提供客戶端旗標 `--record-out <path>`，把 `result.record` 寫到該路徑；這只是客戶端寫檔，與 `--payload-file` 對稱，dispatcher 仍不接受任何檔案路徑。

---

## 4. 結果查詢命令（同屬 AGENT-API-5）

| 命令 | 輸入 | 輸出 | 邊界 |
| --- | --- | --- | --- |
| `validation.list` | `{ strategyId?, datasetId?, limit ≤ 200 }` | id、strategy／dataset、gatePassed、score、createdAt | B1 |
| `validation.get` | `{ validationRecordId }` | 上面欄位，加上 `record_json` 依 E7 允許清單的投影 | B1、B7：fail-closed 的允許清單 |
| `result.list` | `{ strategyId?, datasetId?, limit ≤ 200 }` | 只有 `segment ∈ {train, validation}` 的 summary；**伺服器端過濾掉 `test` 與 `full`** | B1 |

B7 的實作規則是**允許清單，不是字串比對**：`record_json` 的頂層 key 必須是 E7 的子集合（桌面寫的 `validation-record-v2` 另有自己固定的 key 集合，同樣列入清單）。出現任何不在清單上的 key（例如 `testMetrics`）時，整筆以 `Validation` 拒絕，不做部分過濾。`testedCombinations` 與 `splitPlan.test`（區間）是允許的：前者是 data-mining 計數，後者只是 bar 區間，兩者都不含 Test 期間的績效。

---

## 5. 待維護者知悉的殘餘風險與決定

- **R1，跨 run 的 data-mining（E6）。** 每次評估都登記在 trial ledger 並回報 `datasetTrialCount`，B4「計入、回報」已滿足。但 score v1 的 penalty 只看單一 run，agent 反覆評估不會降低 score。把 ledger 計數納入 score 需要修改 score 契約（高風險、parity 範圍），**不在本契約**。建議另開 `SCORE-AGENT-001` 設計任務；在那之前，審查者應把 `datasetTrialCount` 與 score 一起看。
  （2026-12-19 補註：已由 SCORE-AGENT-001 處理，方式是不改 score，而在旁邊提供非權威的 `search` 區塊與 `evaluation.searchCost`，見 [設計](score-agent-001-v1.md)。）
- **R2，unknown family（E2）。** agent 匯入的 dataset 沒有 instrument，trial 只記錄、不參與 confirmation admission。這符合「agent 結果停在 Train／Validation 證據」（計畫 B9），不需處理。
- **R3，兩種 identity（E3）。** 紀錄同時保存 source 與 evaluated 兩個 hash，查詢時以 evaluated strategy 連結結果。若之後要讓 runner 直接使用策略庫的 identity，屬於 runner 契約的變更，不在本契約。

---

## 6. AGENT-API-5 驗收條件

1. `evaluation.run` 以 agent 匯入的 dataset 與 agent 存的 params 策略完成。輸出符合 §2.3，`outcome` 與**本 run attempt 的 `recordId` 所指**的 validation record 逐欄相等，不含任何 test／full 數值。同一個候選再用不同 `rootSeed` 評估之後，以第一個 `requestId` 重送，仍回放第一個 run 自己的 outcome。
2. 決定性：在兩個不同的工作區分別匯入同樣內容的資料並存同一個策略，各跑一次，得到相同的 `outcomeDigest` 與相同的 `inputs`（除了不屬於 digest 的 `trials`）。
3. 計數：同一個 dataset 連續兩次評估（不同的 `requestId`），`datasetTrialCount` 遞增；同一個 `requestId` 重送時回放，計數不變。
4. B5／B6：輸入中出現 gate／score／runs／equity／caps 這類 key 時拒絕；非 params 策略拒絕。被拒絕時不寫入任何東西（沒有 run、沒有 trial event）。
5. B1／B7：`result.list` 只回傳 train／validation；`validation.get` 遇到含 Test 數值的 `record_json` 會整筆拒絕。這需要一個以 SQL 構造的負向案例。
6. `--record-out` 寫出的檔案與 `result.record` 逐位元相同（LF），並且是 pretty JSON。
7. 既有的 Rust 套件與兩個 source pin controls 不變；`docs/agent-api.md` 由目錄重新產生；真實 binary smoke 涵蓋 `evaluation.run` 與 `--record-out`。
