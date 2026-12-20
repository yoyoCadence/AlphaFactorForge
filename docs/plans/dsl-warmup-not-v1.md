# DSL-WARMUP-NOT-001：暖機與缺值下的邏輯取反（設計 v1）

> 撰寫日期：2026-12-19。基準：`main` @ `b09acc8`。
> 性質：設計（AGENTS.md §1 Mode A），不含程式。§8 的決定由維護者做出之後，實作才依本文件分片進行。
> 來源：2026-10-13 專案審查 A3（[handoff](../../handoffs/2026-10-13-project-review-v1.md)），列為「需維護者決定後才能動工」。

---

## 0. 問題

指標還在暖機（值為 `NaN`）時，比較的結果是 `false`。再經過 `NOT`（DSL）或 `!`（code 模式）取反，就變成 `true`。
結果是指標還不存在，訊號就先發出了。

例：`NOT(RSI(14) > 70)` 的本意是「RSI 不在超買區」。RSI 有值以前，這個條件每一根都是 `true`，所以策略會在第 1 根就進場。
那時根本沒有 RSI 可看。

問題不只在暖機。序列中段也會出現缺值：

- `DIV` 的分母是 0（契約規定結果為 `NaN`），例如價格沒有波動、`HIGH − LOW = 0` 的 bar；
- `ROC` 的基期值是 0，例如 `VOLUME` 為 0 的 bar。

這些 bar 上，`NOT(比較)` 一樣是 `true`，而且可能落在 Validation，甚至 Test。

## 1. 已查證的事實

| # | 事實 | 來源 |
| --- | --- | --- |
| F1 | TS DSL 評估器：比較只要有一個運算元不是有限值就是 `false`；`NOT` 直接把布林值取反。`SHIFT`（布林）在 `index < n` 時、`RISING`／`FALLING` 在 `index < n` 或遇到非有限值時、`CROSS_*` 在第 0 根或前後值非有限時，都是 `false`。 | `src/core/strategy-dsl/evaluator.ts` |
| F2 | Rust DSL 評估器的規則逐條相同（TS／Rust parity）。 | `src-tauri/src/discovery_core/dsl.rs` `evaluate`（`NOT` 分支） |
| F3 | code 模式：比較遇到非有限值回傳 `0`。`!v` 等於 `isTruthy(v) ? 0 : 1`，所以 `!NaN` 是 `1`。比較的結果是 `1`／`0` 的**數字**，還能再參與算術與比較，所以 `(rsi > 70) == 0`、`1 - (rsi > 70)` 也是取反，只是換了寫法。`buildCodeSignals` 只把第 0 根強制設為 `false`。 | `src/services/exprInterpreter.ts` `evaluate`；`src/services/strategySignals.ts` `buildCodeSignals` |
| F4 | DSL 契約只寫了「暖機值為 `NaN`，含 `NaN` 的比較為 false」與「除以 0 得 `NaN`」，沒有規定取反。 | `docs/strategy-dsl-contract.md` |
| F5 | parity fixture 把這個行為鎖住了：case `one-bar-shift-and-trend` 的 entry 是 `NOT(SHIFT(GT(CLOSE, 2), 1))`，預期 `entry[0] = true`。第 0 根沒有前一根可看，這個 `true` 就是 bug 本身。 | `fixtures/rs-core/strategy-dsl-v1.json` |
| F6 | 結果落在哪裡：runner 以 candle 前綴 `[0, end)` 產生訊號，Train 從第 0 根開始，所以暖機 bar 落在 Train，也落在 walk-forward 的內層 Train。Validation 前面隔著 embargo，而 embargo ≥ 最大 lookback，所以 Validation 不會碰到**暖機**的 `NaN`，但會碰到**序列中段**的 `NaN`（F7）。code 模式的互動回測從第 1 根開始。 | `discovery_runner/execution.rs`（`build_signals` 的呼叫、`run_segment`）；`discovery_core/split.rs` |
| F7 | 序列中段 `NaN` 的來源：`DIV` 分母為 0；`ROC` 基期值為 0；`NaN` 經算術傳遞。RSI 在沒有下跌時回傳 100，不是 `NaN`。 | `docs/strategy-dsl-contract.md`；`src/core/indicators/index.ts`（`rsi`、`roc`） |
| F8 | Blocks 模式只有規則的 AND（單調），params 模式是固定訊號，都沒有取反，**不受影響**。 | `strategySignals.ts` `buildBlocksSignals` |
| F9 | 今天 DSL 從哪裡進來：`discovery-config-v2` 的 DSL 候選，其 `contracts.strategyDsl` 釘住 `strategy-dsl-v1`。agent 的 `discovery.start`／`campaign.start` 不在 B6 之內，只凍結 gate 與 score，所以 **agent 今天就能跑 DSL discovery**。P15 的 AI 也只產出 DSL。桌面 UI 沒有建立 DSL 的入口。 | `discovery_core/config.rs`；`runtime/agent_cli.rs` `check_agent_profile`、catalog 的 B6 清單 |
| F10 | 版本化的前例：DSL 文件本身帶 `version`，strategy hash 涵蓋它。手動策略定義帶 `definitionVersion`／`numericPolicy` 標記，strategy-v2 hash 也涵蓋它們；沒有標記的文件沿用舊的解讀。Rust 端只接受確切的標記值。 | `src/services/manualStrategyDefinition.ts`；`src-tauri/src/identity/manual_definition.rs` |
| F11 | P13c confirmation 的 original lineage 語意，只接受 `discovery-config-v2` 釘住 `strategy-dsl-v1`。 | `research/confirmation_inputs/source_rows/graph/original_lineage/semantics.rs` |

## 2. 核心觀察：差異只出現在取反

把「未知」（運算元不是有限值）當成第三個值 U，邏輯運算採 Kleene 三值邏輯：

- `AND`：有任一 F → F；否則有任一 U → U；否則 T；
- `OR`：有任一 T → T；否則有任一 U → U；否則 F；
- `NOT`：T 與 F 互換，U 仍是 U。

最後的訊號是「值等於 T」。

令 h 把 T 對到 T、F 對到 F、U 對到 F，也就是現行做法。對 `AND` 與 `OR` 而言，h 是同態：
`h(AND(a, b)) = AND(h(a), h(b))`，`OR` 亦同。逐一檢查九種組合即可，例如 `OR(U, F) = U → F`，`OR(F, F) = F`。
`NOT` 不是：`h(NOT U) = F`，但 `NOT(h(U)) = NOT F = T`。這正是本 bug。

由此得到兩個推論，實作的測試要把它們當成性質來驗證：

- **P1（不含取反的文件不變）。** DSL 文件若沒有 `NOT`，三值語意與現行語意在每一根上都逐位相同。DSL 的型別檢查禁止把布林值拿去算術，所以 DSL 裡唯一能取反的就是 `NOT`。現有的 v1 文件，只有含 `NOT` 的會改變結果。
- **P2（補集律）。** 三值語意下，`NOT(GT(a, b))` 與 `LTE(a, b)` 在每一根都相同：兩者在有限值時等價，在 U 時都是 F。De Morgan 律也成立。換句話說，作者寫 `NOT(a > b)` 與寫 `a <= b`，回測結果會相同。現行語意下兩者在暖機時不同。

code 模式則不同（F3）：比較結果是數字，`(a > b) == 0` 這類寫法不經過 `!` 也能取反。所以 code 模式沒有 P1 這種「只看有沒有 `!`」的捷徑，必須整體改語意並加版本。

## 3. 選項

| 選項 | 內容 | 結論 |
| --- | --- | --- |
| A. 三值邏輯（Kleene） | 比較遇到非有限值得 U，邏輯運算依 §2，最後只有 T 才發訊號 | **採用（待 D1 確認）**。一條規則同時處理暖機與序列中段的缺值；P1 讓不含 `NOT` 的文件完全不受影響；P2 讓 `NOT(a > b)` 與 `a <= b` 結果相同。 |
| B. 暖機遮罩 | `index < maxLookbackBars` 的訊號一律 `false` | **否決**。只處理開頭，序列中段的 `NaN`（F7，可能落在 Validation 與 Test）照樣取反成 `true`。還要求 lookback 與實際的 `NaN` 前綴逐根一致，等於多綁一個不變式。 |
| C. 在 admission 禁止 `NOT` | 要求作者把 `NOT(a > b)` 改寫成 `a <= b` | **否決**。`CROSS_UP`／`CROSS_DOWN`、`RISING`／`FALLING` 沒有對應的補集運算子；`NOT(AND(...))` 要人工套 De Morgan。限制太大，code 模式也無從禁止（F3）。 |
| D. 「子樹碰過 `NaN` 時，`NOT` 回傳 false」 | 只修 `NOT` | 就 `NOT` 本身而言與 A 相同，但「碰過」在 `AND`／`OR` 之下還是得定義，最後一樣會走到 A。不另立。 |

## 4. 決定（提案，選項 A）

### 4.1 DSL：`strategy-dsl-v2`

文法、admission、上限、型別規則與 `maxLookbackBars`（因此 embargo）都與 v1 **完全相同**，只有評估規則不同：

| 節點 | v2 規則 |
| --- | --- |
| `GT`／`LT`／`GTE`／`LTE` | 任一運算元非有限 → U；否則 T／F |
| `CROSS_UP`／`CROSS_DOWN` | 前一根的比較（`LTE`／`GTE`）與本根的比較（`GT`／`LT`）取 Kleene `AND`；第 0 根沒有前一根，視為 U。（S1 實作修訂：原文「四個值中任一非有限 → U」與 D1 的 Kleene 原則及本表 `RISING` 列不一致。依 Kleene，本根已確定不會交叉時結果是 F，即使前一根為 U。這只在 `NOT` 之下與原文不同；v1 結果不變，P1 照樣成立。） |
| `RISING`／`FALLING`（n） | `index < n` → U。否則逐對檢查窗內：有任一對**有限值**違反方向 → F；否則有任一非有限 → U；否則 T。也就是對窗內各對取 Kleene `AND`。v1 遇到第一個非有限值就回傳 `false`，即使後面的有限對已經違反方向 |
| `SHIFT`（布林，n） | `index < n` → U；否則取 `input[index − n]`，保留 U |
| `AND`／`OR`／`NOT` | 依 §2 |
| 數值節點 | 不變（非有限值照舊傳遞為 `NaN`） |
| 根（entry／exit） | `signal[i] = (value[i] == T)` |

- DSL 文件的 `version` 改為 `strategy-dsl-v2`，strategy hash 隨之不同，所以 v1 與 v2 的結果不會混成同一個 identity。
- `discovery-config-v2` 的 `contracts.strategyDsl` 可以釘 `strategy-dsl-v2`，而且必須與文件的 `version` 一致。
- DSL 契約文件加上本節的規則，以及 P1、P2。

### 4.2 code 模式：以 `NaN` 表示 U

code 模式的值域是數字，所以 U 直接用 `NaN` 表示。這樣算術會自然把 U 傳下去，也就涵蓋了 F3 的各種隱性取反：

| 運算 | 新規則（`f` 表示有限值） |
| --- | --- |
| 比較 `> < >= <= == !=` | 任一運算元非有限 → `NaN`（原本是 `0`）；否則 `1`／`0` |
| `!v` | `v` 非有限 → `NaN`；`v == 0` → `1`；其他 → `0` |
| `a && b` | 任一邊是有限的 `0` → `0`；否則任一邊非有限 → `NaN`；否則 `1` |
| `a \|\| b` | 任一邊是有限的非 0 → `1`；否則任一邊非有限 → `NaN`；否則 `0` |
| `crossUp`／`crossDown` | 前一根的比較（`<=`／`>=`）與本根的比較（`>`／`<`）取 Kleene `&&`。（S2 實作修訂，與 S1 對 DSL 交叉的修訂一致：本根已確定不會交叉時為 `0`，即使前一根未知。） |
| `prev`、`+ - * /`、一元 `-` | 不變 |
| 根 | `isTruthy(v)`（不變：只有有限的非 0 才是 `true`） |

例：`(rsi > 70) == 0` 在暖機時，左邊是 `NaN`，比較得 `NaN`，根判定為 `false`。`1 - (rsi > 70)` 也是 `NaN`，不發訊號。

版本標記（D2）：code 模式的定義加上一個新欄位，例如 `codeLogic: "kleene-nan-v1"`，只在 `mode === "code"` 時出現。
沒有這個欄位的 code 策略沿用現行語意（F10 的前例），params／blocks 的定義與 hash 完全不變。
Rust 的 `identity/manual_definition.rs` 必須接受這個欄位與它的確切值；這屬於高風險的 identity 範圍，實作要附 hash 的 fixture。
（S2 查證：Rust identity 對整份定義計算 hash，preparation 也原樣交回每個欄位，所以 Rust 不必改。S2 以同一份定義與 hash 字面值做 TS／Rust 交叉測試。）

### 4.3 既有結果與新的 run（D3）

- **既有紀錄不動。** v1 DSL 文件與沒有標記的 code 策略，永遠用舊語意評估：重播、resume 與審查都會得到與當初逐位相同的結果。不改寫資料、不重算 hash、不重產 v1 fixture。
- **新的 run（提案）：**
  - 含 `NOT` 的 v1 DSL 文件，新的 `discovery.start`／`campaign.start` 一律拒絕，錯誤訊息指向 v2；已存在的 run 照常 resume。
  - 不含 `NOT` 的 v1 文件照常接受，因為 P1 保證結果與 v2 相同。
  - agent 與 P15 的 AI 一律產出 v2。
- **code 模式：** 編輯器新存的 code 策略會帶標記。開啟沒有標記的舊 code 策略時顯示提示，照舊語意執行，直到使用者重新儲存為止；重新儲存會得到新的 identity。
  - S2 實作修訂：改成「使用者按提示中的『改用三值邏輯』才升級」，不在儲存時默默加上標記。
  - 理由：回測結果與 identity 由同一個記憶體中的策略算出。如果儲存時才補上標記，hash 會指向三值邏輯，結果卻是用舊邏輯算的，兩者不一致。
  - 所以標記放在策略本身：進入 code 模式即帶標記，離開 code 模式即移除，儲存時原樣寫入。

### 4.4 範圍之外

- `maxLookbackBars`／embargo、數值運算、metrics、gate、score、params 與 blocks 模式都不變。
- `NUMERIC-JSON-002` 與 `DSL-NAME-FALSEPOS-001` 是另外的問題，不併入本設計。
- P13c 的 confirmation 語意（F11）要接受 `strategy-dsl-v2`，但那條線目前由另一個帳號的 agent 負責，見 D4。

## 5. 驗收（實作 PR）

1. **v2 parity fixture。** 新增 `fixtures/rs-core/strategy-dsl-v2.json`，TS 與 Rust 都必須產生 fixture 中的訊號。v1 fixture 一個位元都不改：它是舊語意的鎖，F5 的 `entry[0] = true` 照舊。新增的 case 至少要有：
   - `NOT` 套在暖機中的 `GT`（RSI）、`SHIFT`、`RISING`、`CROSS_UP` 上；
   - `NOT` 套在序列中段 `DIV` 分母為 0（`HIGH == LOW`）的 bar 上；
   - `NOT(NOT(x))`：x 已知時等於 x，未知時為 `false`；
   - P2 的補集律：`NOT(GT(a, b))` 與 `LTE(a, b)` 逐根相同；以及一組 De Morgan 對。
2. **P1 性質。** 對 v1 fixture 中每個不含 `NOT` 的 case，以及隨機產生、不含 `NOT` 的樹，v2 與 v1 的訊號逐位相同。
3. **code 模式。**
   - `!`、`&&`、`||`、比較、`crossUp`、`(a > b) == 0`、`1 - (a > b)` 在暖機與序列中段都不發訊號；
   - 沒有標記的舊定義仍得到逐位相同的舊結果（golden）；
   - 標記被 strategy-v2 hash 涵蓋：同一份定義加或不加標記，hash 不同；Rust 端接受標記，未知值則拒絕。
4. **admission。** 含 `NOT` 的 v1 文件，新 run 被拒；舊 run 的 resume 照常；v2 與不含 `NOT` 的 v1 都接受。
5. **mutants（都必須被抓到）：**
   - `NOT` 把 U 當成 F 再取反（也就是現行 bug）；
   - `AND` 先看 U 才看 F（`AND(U, F)` 應為 F）；
   - `OR(U, T)` 不是 T；
   - v2 的比較遇到 `NaN` 回傳 F 而不是 U；
   - `RISING` 遇到第一個非有限值就回傳 F；
   - `SHIFT` 在 `index < n` 回傳 F；
   - v1 文件被用 v2 評估，或 v2 文件被用 v1 評估；
   - code 模式的 `!NaN` 回傳 `1`。

## 6. 實作切片（D1–D4 確定後）

| 切片 | 內容 | 風險 |
| --- | --- | --- |
| S1 | DSL v2：TS 評估器、Rust `dsl.rs`、v2 fixture、契約文件，`discovery-config-v2` 接受釘住 v2。v1 路徑不變 | 中：parity 與 config 契約；F11 需要協調 |
| S2 | code 模式：`exprInterpreter` 的三值規則，`codeLogic` 標記，Rust identity 接受該標記，瀏覽器 mock 的舊版解析器 | 高：identity 與 hash |
| S3 | admission 政策：含 `NOT` 的 v1 文件不得開新 run；agent 的文件與錯誤訊息；P15 預設產出 v2 | 低 |

## 7. 殘餘風險

- **使用者既有的 code 策略。** 在重新儲存之前，舊的 code 策略照舊會在暖機時取反。提示只能降低、不能消除這個風險。
- **與作者原意不同的地方。** 有人可能刻意利用「暖機時 `NOT` 為真」，例如「指標還沒出來就先進場」。v2 之後必須明寫出來（例如比較 bar index），不能再靠缺值。
- **只修正邏輯層。** 數值層的缺值政策（例如 `DIV` 分母為 0 回傳 `NaN`）不變；它們改成產生 U，而不是誤觸訊號。
- **跨線協調。** S1 會碰到 P13c 的語意檢查（F11），必須與另一個 agent 協調，避免兩邊同時修改同一個檔案。

## 8. 需要維護者決定

| # | 問題 | 選項 | 建議 |
| --- | --- | --- | --- |
| D1 | 修正語意 | A 三值邏輯／B 暖機遮罩／C 禁止 `NOT` | **A**（§3） |
| D2 | 版本化方式 | DSL：新的 `strategy-dsl-v2`，或維持 v1 只改評估。code 模式：只在 code 定義加 `codeLogic` 欄位，或把 `definitionVersion` 整體升到 v2 | DSL **升 v2**：改語意卻不改版本，會讓同一個 hash 對應到兩種結果。code 模式**只加 `codeLogic` 欄位**：整體升版會讓所有 params／blocks 策略的 hash 改變，而它們的語意並沒有變 |
| D3 | 舊文件的新 run | 拒絕含 `NOT` 的 v1／全部拒絕 v1／全部接受但警告 | **只拒絕含 `NOT` 的 v1**（P1 保證其他 v1 文件結果相同） |
| D4 | F11 的 P13c 語意檢查 | 交給另一個 agent 修改／由本 session 只改那一行並請對方審查 | **交給另一個 agent**，S1 等那一行合併後再開 |

## 9. 維護者決定（2026-12-19）

維護者接受 §8 的四項建議：

| # | 決定 |
| --- | --- |
| D1 | 採用選項 A：Kleene 三值邏輯。 |
| D2 | DSL 升為 `strategy-dsl-v2`；code 模式只在 code 定義加 `codeLogic` 欄位，`definitionVersion` 不動。 |
| D3 | 新的 run 只拒絕含 `NOT` 的 v1 文件；其他 v1 文件照常接受。既有紀錄不改寫。 |
| D4 | P13c `semantics.rs` 接受 `strategy-dsl-v2` 的那一行，交給 P13c 線的負責人（另一個帳號的 agent）修改。 |

**D4 的順序修訂（決定之後查證）。** §8 原本寫「S1 等那一行合併後再開」。查證後，S1 不必等：

- `semantics.rs` 的 `contracts()` 要求 `strategyDsl` 必須**正好**等於 `"strategy-dsl-v1"`，不符就以 `require` 拒絕。
- 所以 S1 合併之後，釘住 v2 的 run 在 confirmation 會被拒絕（fail-closed），不會被誤收。
- S1 也完全不碰 `semantics.rs`，D4 的目的（兩邊不同時修改同一個檔案）照樣成立。

代價是：P13c 加上那一行之前，v2 的 run 不能進 confirmation。S1 的文件與錯誤訊息都要寫明這一點。

**S3 實作（2026-12-20）。** 檢查放在 `DiscoveryRunner::start_inner`：所有新 run，包括 campaign 與之後才啟動的已存 campaign，都會經過它。
resume 走另一條路徑重讀已存設定，不受影響。測試以僅限測試建置的旁路，建立一個規則生效前的 v1 run；暫停之後重新啟動同一份文件會被拒絕，但 resume 照常完成。

**給 P13c 負責人的請求。** 在 `original_lineage/semantics.rs` 的 `contracts()` 中，讓 `strategyDsl` 也接受 `"strategy-dsl-v2"`。

- 只需改版本字串：評估語意由 `discovery_core/dsl.rs` 依文件的 `version` 決定。
- `engine.configContracts` 與 `raw.contracts` 必須相等的檢查照舊。
- S1 合併之後再改即可；之前改也無妨，因為 S1 合併前不會有 v2 的 run。
