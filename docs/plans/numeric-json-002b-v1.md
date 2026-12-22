# NUMERIC-JSON-002b：執行期的數值 JSON 邊界（設計 v1）

> 撰寫日期：2026-12-21。基準：`main` @ `8f9cf3b`（serde_json 鎖在 1.0.150，未啟用 `float_roundtrip`）。
> 性質：設計（AGENTS.md §1 Mode A），不含程式。§8 的決定由維護者做出之後，實作才依本文件進行。
> 決定：2026-12-22 維護者接受 D1–D3 的建議。002b-1 的實作結果與對本文件的更正見 §9。
> 來源：[NUMERIC-JSON-001 稽核](../numeric-json-identity-audit-v1.md)、[手動策略數值政策 v1](../manual-strategy-numeric-policy-v1.md)（NUMERIC-JSON-002a，#166）。

---

## 0. 問題

serde_json 的預設 parser 讀某些合法的十進位數字時，結果與 JavaScript 和正確捨入的 Rust parser 差一個 ULP。
NUMERIC-JSON-002a 已用 hash 涵蓋的標記，修好手動策略的儲存與載入。
它留下的其他邊界是：discovery 設定（admission 與 resume）、idempotent request、dataset 匯入、研究 artifact 重播。

稽核當時對這些邊界只列出「暴露」，沒有實際重現失敗。本設計重新探測，**確認了兩個實際失敗**（F3–F5），也量出了發生頻率（F1）。

## 1. 已查證的事實

| # | 事實 | 來源 |
| --- | --- | --- |
| F1 | 每組 100 萬個樣本、固定種子：17 位有效數字的十進位數，**29.1%** 被預設 parser 讀錯；隨機 f64 的最短表示（serde／JS 寫出的格式）**9.9%** 讀錯；**10 位以內**的十進位數讀錯 **0** 個；「預設讀 → 寫出 → 預設讀」**5.5%** 會漂移一個 ULP。 | 臨時 probe（release 建置，未提交；方法見 §5.1） |
| F2 | runner 寫入候選策略時，定義**沒有**數值政策標記（`candidate_strategy_def`：`serde_json::to_string(&candidate.strategy)`）。repository 儲存前驗證 identity，用的是舊的預設 parser。 | `discovery_runner/mod.rs`；`identity.rs`；`identity/manual_definition.rs` |
| F3 | **確認：** discovery 設定以 JSON 文字傳入，其中 `feePct` 為 `0.0097041736903000409`（合法的 17 位小數）。預設 parser 讀成 `…eb`；runner 寫成 `0.009704173690300041`；repository 再讀成 `…ea`。結果 `start` 以 **"strategy identity mismatch"** 失敗。五張表都沒有寫入（fail-closed）。 | 臨時 runner 測試（未提交） |
| F4 | **確認：** 呼叫者直接傳入正確捨入的值 `0.0076775681202877035`（`…4d`，不經 JSON 文字）時，`start` 同樣以 identity mismatch 失敗。 | 同上 |
| F5 | **確認（agent）：** `strategy.save` 接受 `feePct 0.0076775681202877035`，因為 agent 的儲存走 002a 的正確捨入標記。但同一個策略的 `evaluation.run` 以 `Validation: strategy identity mismatch` 失敗。**agent 能存，卻永遠無法評估。** | 臨時 agent CLI 測試（未提交） |
| F6 | 傳輸都先用預設 parser 讀：桌面版 `dispatch_research_command(envelope: Value)` 在 Rust 拿到之前就已由 Tauri 解析；agent CLI 的 `call` 用 `serde_json::from_str(payload_text)`；loopback API 也是解析 body。 | `commands/runtime_commands.rs`；`runtime/agent_cli.rs`；`runtime/control_api.rs` |
| F7 | resume 用預設 parser 重讀已存的 `config_json`。候選策略的數值在 start 時已走過同一段「寫出 → 重讀」，所以能 start 的值，resume 也會讀到同樣的位元。但**只出現在設定、不出現在候選定義**的浮點數（axis 的 min/max/step），start 時不經這個檢查，resume 時可能漂移，導致候選不符、暫停的 run 無法 resume。這是由 F1 推論，**沒有重現**。 | `discovery_runner/mod.rs`（`resume`、`resume_candidates`） |
| F8 | idempotency：`payload_hash` 是預設解析後 Value 的 canonical JSON。同一份文字在同一個建置上解析結果是決定性的，所以重送穩定。只有 parser 政策改變時才會受影響。 | `runtime/commands.rs` |
| F9 | dataset：市場資料多半在 10 位有效數字以內，依 F1 不會讀錯。agent 的 `dataset.import` 在 Rust 內由解析後的值計算 identity，結果自洽。只有經過計算的價格才有風險。 | `runtime/agent_cli.rs`（`dataset.import`）；F1 |
| F10 | artifact：存放時驗證位元組；agent 讀取已改用正確捨入的 reader（#255）。重播並不依賴重新計算 hash。 | `research/artifacts.rs`；AGENT-API-6b |

## 2. 根因

同一個數值穿過一段「寫出 → 以另一個 parser 重讀」的邊界，而兩邊的 parser 對它的讀法不同。runner 的候選策略正好如此：
值以正確捨入或預設 parser 讀入，寫成最短表示，再由 repository 以預設 parser 讀回驗證。
只要這個值落在 F1 那 5.5%～9.9% 之內，start 就會失敗。

## 3. 選項

| 選項 | 內容 | 結論 |
| --- | --- | --- |
| A. 全域啟用 `float_roundtrip` | 所有讀取都改正確捨入 | **否決**（同稽核）。Cargo feature 會統一套用，舊的 config、定義與 run 都會被重新解讀，舊 identity 失效。 |
| B. 新版 runner 契約：候選定義帶 002a 的標記，設定以正確捨入 parser 從**文字**讀入 | 在根源修好 F3–F5，也讓 TS 與後端逐位一致 | **暫緩**。每個新候選的 identity 都會改變（標記在 hash 內）；P13c 的 original producer 與其 fixture 描述的是**沒有標記**的候選（屬另一個 agent 負責的線），要對方接受才行。桌面版的 envelope 在 Rust 拿到前已被解析（F6），必須改成以文字傳輸，等於改動 command 簽名。 |
| C. 新 run 的 admission 守門，不改任何版本 | 每次**新的** start，在 parse 與 enumerate 之後、任何寫入之前，對每個候選定義與整份設定做一次真正的「寫出 → 預設重讀」。數值不一致時拒絕，指出 JSON 路徑與值，並建議 15 位有效數字 | **建議採用（D1）**。不改 identity、不改契約、不重算 hash。這個檢查正是系統稍後實際會做的那趟來回，所以不會誤擋（F3–F5 的情形今天本來就失敗）。它把晦澀的 identity mismatch 變成可行動的早期拒絕，也擋住 F7 的 resume 漂移。 |
| D. 在入口把數字捨入到 15 位 | 默默改值 | **否決**。這是沒有通知的語意改變，使用者看到的值和實際執行的值不同。 |

C 的限制：對「穩定但讀錯」的值（例如經傳輸的 `0.0076775681202877035`：TS 是 `…4d`，後端是 `…4e`，而 `…4e` 本身穩定），C 不會擋。
run 會以比 TS 意圖差一個 ULP 的值執行，數值影響可以忽略，但 identity 與 TS 自行計算的不同。
桌面版目前沒有拿 runner 的候選 identity 和 TS 計算的值比對，所以這個差異看不到。真正需要逐位一致時，再做 B。

## 4. 決定（提案）

### 4.1 新 run 的守門（002b-1）

- **位置：** `DiscoveryRunner::start_inner`，在設定 parse、enumerate 之後，任何寫入之前，緊接在 DSL-WARMUP-NOT-001 S3 的檢查旁邊。所有新 run（含 campaign 與之後才啟動的已存 campaign）都會經過；**resume 不經過**，已存在的 run 不受影響。
- **檢查一（候選定義）：** 對每個候選，`serde_json::to_string(&candidate.strategy)` 之後以預設 parser 重讀，逐一比較所有數值的位元。不一致就拒絕，例如：`bases[0] candidate 3 strategy.feePct 0.0097041736903000409 does not survive storage (re-read as 0.00970417369030004); use at most 15 significant digits`。
- **檢查二（整份設定）：** 對 `raw_config` 做同樣的「寫出 → 預設重讀」並比較所有數值。這一項保護 F7（resume 重讀 `config_json`）。
- **agent 的 `strategy.save`（D2）：** 用同樣的檢查，拒絕無法被 runner 評估的數值，讓 agent 在存檔時就知道，而不是等到 `evaluation.run`。已存在的資料列不受影響。
- **桌面版手動儲存：** 不變。手動策略用在 TS 的互動回測，不經 runner；把它送進 discovery 時，才在 start 被守門擋下，並看到清楚的錯誤。
- **不變的部分：** idempotency（F8）、dataset 匯入（F9）、artifact 重播（F10）都不改，理由見 §1。

### 4.2 文件

- agent API 文件（B 規則或 `evaluation.run` 段落）寫明：數值最多 15 位有效數字，超過的值可能無法儲存，會被拒絕。
- DSL 與 discovery 設定的契約文件加上同一句。

## 5. 驗收（實作 PR）

1. **重現轉為拒絕：** F3、F4 的值在 start 被拒絕，錯誤訊息含路徑與值，且不寫入任何資料；F5 的值在 agent `strategy.save` 被拒絕。
2. **不誤擋：** 現有所有 fixture、測試設定，以及 10 位以內的十進位數都照常通過。性質測試：隨機設定中，守門通過 ⇔ start 成功且 resume 成功。
3. **resume 不受影響：** 守門只在 start；以測試確認 resume 路徑不呼叫它。
4. **mutants：** 不檢查候選、不檢查設定、只檢查第一個數字、比較時用 `==` 而非位元（`-0.0` 與 `0.0`）、守門也套用在 resume 上，都必須被測試抓到。

### 5.1 探測方法（供重現）

- 隨機數用 xorshift64* 產生，固定種子；每組 100 萬個樣本，release 建置。
- 「正確捨入」以 Rust 的 `str::parse::<f64>` 為準；「預設」為 `serde_json::from_str::<Value>`。
- 四組樣本：
  - 17 位有效數字的十進位數；
  - 隨機 f64 的最短表示；
  - 10 位以內的十進位數；
  - 「預設讀 → 寫出 → 預設讀」。
- F3–F5 是在 runner 與 agent CLI 測試中重現的，測試結束後已移除，沒有提交。

## 6. 實作切片

| 切片 | 內容 | 風險 |
| --- | --- | --- |
| 002b-1 | §4.1 守門（runner start ＋ agent `strategy.save`）與 §4.2 文件 | 低：只會拒絕今天本來就會失敗，或之後 resume 會失敗的情形 |
| 002b-2（視需要） | 選項 B：有版本的正確捨入 runner 契約，以文字傳輸設定 | 高：新的候選 identity，桌面 command 簽名，P13c 需要接受 |

## 7. 殘餘風險

- **長小數仍無法在 discovery 使用。** 例如 sweep「套用最佳」算出的值，現在會被清楚拒絕，而不是晦澀地失敗，但使用者要自己捨入。若常見，就做 002b-2。
- **TS 與後端仍可能差一個 ULP**（§3 C 的限制），數值上可以忽略，但 identity 不同。
- **probe 數據來自一台機器、一個 serde_json 版本。** 升級 serde_json 時要重跑 §5.1。

## 8. 需要維護者決定

| # | 問題 | 選項 | 建議 |
| --- | --- | --- | --- |
| D1 | 修正方式 | C 守門／B 有版本的正確捨入契約／兩者都做 | **先做 C**，B 等有實際需要再做 |
| D2 | agent `strategy.save` 是否也拒絕無法評估的數值 | 拒絕／只在 `evaluation.run` 拒絕 | **拒絕**：讓失敗提早出現，在 agent 能修正的地方 |
| D3 | NUMERIC-JSON-002 母任務 | 002b-1 合併後關閉（idempotency、dataset、artifact 依 F8–F10 判定不需改）／保持開啟直到 B | **關閉**，B 另開新任務 |

## 9. 實作紀錄與更正（002b-1，2026-12-22）

維護者於 2026-12-22 接受 D1（C 守門）、D2（agent 存檔也拒絕）、D3（合併後關閉母任務，B 另開）。

實作時在真正的 runner 上重測，發現三件事需要更正或補充：

| # | 內容 | 對設計的影響 |
| --- | --- | --- |
| F11 | **一般的小數 sweep 今天就會失敗。** axis 的值是 `min + i × step`，會算出 `1.9000000000000001` 這類值。`slPct 0.5..2 step 0.1` 與 `slPct 1..2 step 0.05` 在 main 上都以 "strategy identity mismatch" 無法 start。臨時 probe（1～3 位小數的 min 與 step，每個 axis 20 個值，共 59,400 個 axis）：10.1% 的值會漂移，**84% 的 axis 至少有一個值會漂移**。 | §3 低估了影響範圍：不只是 17 位長小數。C 讓這種 sweep 得到清楚的錯誤，但**仍不能執行**，而且「最多 15 位有效數字」對算出來的值沒有用，所以錯誤訊息改為要求調整 axis 的 `min` 或 `step`。真正的修復另開 NUMERIC-SWEEP-001。 |
| F12 | **失敗的 start 會留下孤兒策略。** 候選逐一寫入、各自 commit；第 n 個失敗時，前面的已經留在 `strategy_def`（上述兩個 sweep 分別留下 11 與 5 列）。 | F3 的「五張表都沒有寫入」只對單一候選成立。守門在任何寫入之前，所以同時修好這一點。 |
| F13 | **F7 已重現。** 只出現在設定的 axis `max` 漂移時，start 成功，但暫停後 resume 以 "input fingerprint changed before resume" 失敗，run 從此卡住。 | F7 從推論變成事實；檢查二有必要。 |

與 §4.1 的差異：

- **先檢查整份設定，再檢查候選。** 設定的路徑（例如 `discoveryConfig.bases[0].strategy.feePct`）就是使用者寫的欄位；設定通過之後，候選只可能因 axis 算出的值而不同。
- **agent `strategy.validate` 也做同樣的檢查**（params 與 DSL）。否則 validate 會說可以，save 或 start 卻拒絕。

F1 的補充：15 位以內的十進位數，在一般量級（小於約 9e14）全部通過；更大的值會寫成 `….0`，仍可能被讀錯。
