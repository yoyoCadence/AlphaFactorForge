# SCORE-AGENT-001：agent 反覆評估的搜尋成本（設計 v1）

> 撰寫日期：2026-12-19。基準：`main` @ `b3bf3d4`。
> 性質：設計（AGENTS.md §1 Mode A），不含程式。實作必須照本文件進行；要偏離本文件，先修訂本文件。
> 來源：[agent 評估契約](agent-api-evaluation-v1.md) §5 R1 提議另開這個任務。

---

## 0. 問題

score-v1 的 data-mining 懲罰是 `clamp01(log10(N) / 4)`，N 是**單一 run** 的 `testedCombinations`
（[score 契約](../score-contract.md)）。agent 用 `evaluation.run` 一次評估一個策略，所以每次的 N 都是 1、
懲罰都是 0。評估 50 次之後挑出最好的那一個，它的 score 看起來和第一次就評估的策略一樣乾淨。
這正是 data mining：嘗試次數越多，最高的 Validation score 越可能只是運氣。

這個成本現在已經被**記錄**（每次評估都登記成 trial，`trials.datasetTrialCount` 會回報），但沒有
**反映在 agent 看到的分數上**。

## 1. 已查證的事實

| # | 事實 | 來源 |
| --- | --- | --- |
| F1 | score-v1 是純函式：只讀單一候選的 Validation 結果與 `testedCombinations`，有 TS／Rust parity，以 `formulaVersion` 標明版本；只有同版本、同設定的 score 可以互相比較。 | `docs/score-contract.md` |
| F2 | 真正的多重檢定修正在 confirmation（P13，揭露 Test）。精度規劃使用 `prior_trials = family_effective_trials − batch_effective_trials`，也就是 trial ledger 中同一個 family 先前所有的有效 trial。 | `research/trial_ledger.rs` `precision_plan_from_count` |
| F3 | agent 評估一律透過 `discovery.start` 登記 trial。dataset 若有唯一的 snapshot（`unique_snapshot`），event 會帶 instrument family，因此計入之後 confirmation 的 `prior_trials`。agent 匯入、沒有 snapshot 的 dataset 屬於 unknown family，永遠不會進入 confirmation（agent 評估契約 R2）。 | `discovery_runner/mod.rs` `register_lineage`；`trial_ledger_workspace.rs` `unique_snapshot` |
| F4 | `evaluation.run` 的可重現紀錄（B8）以 `outcomeDigest` 覆蓋 Train／Validation 結果、gate 與 score，**不**覆蓋 `trials`：trial 數取決於工作區與 registry 的狀態，不是輸入的函式。 | `docs/plans/agent-api-evaluation-v1.md` §3 |
| F5 | agent profile 凍結了 Gate／Score 設定（B5），所以 agent 評估的 data-mining 權重一律是 `DEFAULT_SCORE_CONFIG` 的 1，`caps.dataMiningLog10` 是 4：N ≥ 10⁴ 時懲罰達到滿額。 | `runtime/agent_cli.rs` `check_agent_profile` |

## 2. 選項

| 選項 | 內容 | 結論 |
| --- | --- | --- |
| A. score-v2：N = max(run 的 N, dataset 的 trial 數) | 修改 score 公式本身 | **否決**。這樣 score 就不再是輸入的純函式，而是依賴 registry 狀態（違反 F1）。同樣的輸入在兩個工作區會得到不同的 score，`outcomeDigest` 也跟著不同（違反 F4，B8 失效）。另外得同時改 TS／Rust parity，並讓所有 score-v1 結果失去可比性。 |
| B. 在 agent 輸出旁邊另外提供「依搜尋次數調整」的檢視 | score-v1 不變；agent 讀結果時，另外得到一個以目前 trial 數重算 data-mining 懲罰後的數字 | **採用**。純粹附加、在讀取時計算、明確標為非權威，也不進入 digest。 |
| C. 在 Train／Validation 階段做 Deflated Sharpe 等統計修正 | 在 confirmation 之外再做一次多重檢定修正 | **不在這裡做**。統計修正已經在 F2 的 confirmation；在 Validation 再做一次，等於兩套修正、兩個權威。 |

## 3. 決定（選項 B）

### 3.1 `search` 區塊

`evaluation.run` 的 `result`，以及新增的唯讀命令 `evaluation.searchCost`（§3.3），都會附上：

```json
"search": {
  "version": "agent-search-cost-v1",
  "datasetTrialCount": 50,
  "runTestedCombinations": 1,
  "dataMiningWeight": 1,
  "runPenalty": 0,
  "searchPenalty": 0.4247,
  "scoreAtSearch": 1.234
}
```

定義（K = 讀取當下的 `datasetTrialCount`；N = record score breakdown 的 `testedCombinations.n`；w 與 cap 取自**這筆 record 自己的 score breakdown `config`**（`weights.dataMining`、`caps.dataMiningLog10`；`ScoreBreakdown` 本身就保存它算分時用的完整設定），不假設預設值，因此沒有 run 的 record（例如桌面版手動存的）也能計算）：

- `runPenalty = w × clamp01(log10(N) / cap)`：必須與 breakdown 中 dataMining 項的 `contribution` 逐位相等；不相等時拒絕（`Validation`），不輸出半套結果。
- `searchPenalty = w × clamp01(log10(max(N, K)) / cap)`。
- `scoreAtSearch = score − (searchPenalty − runPenalty)`。score 是線性的，所以這正好等於「data-mining 的 N 改用 max(N, K)」時的 score，其餘項目都不變。
  （實作修訂，2026-12-19：上式是精確算術下的定義。實作改用 score-v1 自己的加總順序重算——components 由左至右加總，
  減去 penalties 由左至右加總，dataMining 換成 `searchPenalty`——而不是做減法。浮點下兩者可能差一個 ulp；重算則保證
  `scoreAtSearch` 與 score-v1 以 N = max(N, K) 算出的分數**逐位**相同，K ≤ N 時也逐位等於 `score`。
  重算之前，先確認以 `runPenalty` 重算可以逐位還原 breakdown 自己的 `score`，否則拒絕。）
- Gate 沒通過時 score 為 `null`，整個 `search` 區塊也是 `null`（沿用 D3）。run 沒有完成時同樣是 `null`。
- 資料列的 gate 結果、`score` 欄位與 breakdown 三者必須一致（gate 通過 ⇔ 欄位與 breakdown 都有分數，且分數相等）；
  不一致時拒絕（`Validation`），不輸出半套結果。

### 3.2 語意與界線

- **非權威。** `score` 與 gate 都不變，排序、Validation record、`outcomeDigest` 也都不使用 `scoreAtSearch`。這個區塊只用來回答一個問題：「依你在這個 dataset 上總共的嘗試次數，這個分數還剩多少？」
- **讀取時計算。** K 是讀取當下 registry 的計數。重送同一個 `requestId`，或之後再查詢，K 可能比評估當時大，`scoreAtSearch` 就會變小。這是刻意的：比較候選時，應該用同一個「目前的嘗試次數」去衡量所有候選。
- **不進可重現紀錄。** `search` 不寫進 `agent-evaluation-record-v1`（F4）。紀錄仍是輸入的純函式，`trials.datasetTrialCount` 照舊只供審查。
- **不取代 confirmation。** 真正的多重檢定修正與晉級門檻仍屬 P13（F2）。文件要明說：`scoreAtSearch` 低不代表策略失敗，高也不代表通過任何檢定。

### 3.3 新命令 `evaluation.searchCost`

- 唯讀，scope 為 host，輸入 `{ validationRecordId }`。
- 輸出 `{ validationRecordId, datasetId, gatePassed, score, search }`。K 取 record 所屬 dataset 的目前計數。
- 用途：agent 評估很多次之後，可以用「同一個目前的 K」重新衡量任何一筆過去的評估，不必重送 `evaluation.run`。
- B1／B7 不變：record 照樣先經過允許清單檢查。

## 4. 驗收（實作 PR）

1. **數值**：`runPenalty` 與 record score breakdown 中的 dataMining 貢獻逐位相等；K ≤ N 時 `scoreAtSearch == score`；K = 10、100、10⁴、10⁵ 時與獨立計算相符（包含 clamp 在 10⁴ 達到上限）。
2. **線性**：從 breakdown 把 dataMining 換成 N = max(N, K) 重算的總分，等於 `scoreAtSearch`。
3. **讀取時計算**：評估兩次之後，以第一個 `requestId` 重送，K 變成 2；`searchCost` 對第一筆 record 回傳目前的 K。
4. **非權威**：`outcomeDigest`、`record`、Validation record 與 score 在加入 `search` 前後逐位元相同。
5. **Gate 未通過**：`search` 為 `null`；`searchCost` 照樣回傳，`search` 為 `null`。
6. **B1／B7**：`searchCost` 遇到含 Test 資料的 record 會拒絕；`docs/agent-api.md` 由目錄重新產生；MCP tool 自動出現。
7. **Mutants**：懲罰改用 K 而非 max(N, K)、少了 clamp、`scoreAtSearch` 的正負號反了、`search` 寫進 record、權重寫死成 1（而不是取自 breakdown），都必須被測試抓到。

## 5. 殘餘風險

- **被當成權威。** 唯一的緩解是命名與文件（`version`、"non-authoritative" 字樣、§3.2）。若之後要讓它影響任何排序或晉級，必須另開設計，並回頭檢討選項 A 與 C。
- **K 的範圍。** K 是綁定 registry 中所有工作區、所有來源（包含桌面版 discovery）在這個 dataset hash 上的有效 trial。這比「這個 agent 自己的嘗試」更保守，也更接近 confirmation 的 family 計數。刪除 registry 會讓 K 歸零，文件已要求 agent 保留 registry。
- **只看單一 dataset。** 同一個想法換不同 dataset 反覆試，不會累積在同一個 K 上。跨 dataset 的計數屬於 confirmation 的 family（instrument）層級，不在本設計範圍內。
