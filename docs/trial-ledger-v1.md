# Trial ledger v1（`trial-ledger-v1` / `trial-family-v1`）— P12b 規格

> **狀態：規格已接受（2026-09-23，PR #116）。** P12b-1a registry 核心與 P12b-1b 匯出／匯入均已合併，實作紀錄見 §16–17。
> P12b-2a 綁定檢查在本地分支實作（§18）；工作區 migration、runner 接線與回填（P12b-2b）及 admission 阻擋（P12d）尚未實作，runtime 尚無 ledger 呼叫者。
> 修訂（同日）：依 [PR #116 驗收審查](../handoffs/2026-09-23-pr116-acceptance-review-v1.md) R1–R4 修正——
> 匯出含批次與收據（§8）、以雜湊鏈取代計數水位（§7）、payload 納入 split／seed／benchmark 身分（§4.3）、
> 批次 ID 綁定完整內容且重播前一律逐筆比對（§6.1）；`originRegistryId` 移出事件雜湊（§4.3）。
> 修訂二（同日）：依覆驗 R5 區分「歷史收據」與「admission 用的目前計數」（§5、§6.3、§6.4），
> 並加入新鮮度圍欄與 A31–A32。
> 修訂三（2026-09-29）：依 [PR #116–#125 驗收](../handoffs/2026-09-29-pr116-125-acceptance-review-v1.md) R1–R5 修正——
> 匯出改為 `trial-ledger-export-v2`，保留家族隔離、來源衝突與 genesis 證據（§8）；已記錄衝突的來源永久不能授權替換、
> 空 registry 以 genesis 證據恢復（§7.3）；每次成功開啟都保存觀察到的鏈頭（§7.2）；`splitHash` 綁定實際推導的切分（§4.3）。
> 實作紀錄與相容性說明見 §20。
> 修訂四（2026-10-01，維護者決定）：家族的 `testsPerTrial` **只升不降**——宣告較多檢定的登記會升級家族、較少的拒絕；
> 匯入時 protocol 不同改為取最大值聯集，不再隔離；匯出升為 `trial-ledger-export-v3` 帶出升級紀錄；discovery 每個 trial
> 登記 2 個檢定（淨報酬、相對 buy-and-hold 的超額）。取代下文 §3、§8.2、A17 與 §19 的相關舊規則，見 §22。
> 上游：[`plans/active-plan.md`](plans/active-plan.md) §4.4／§4.5 與 §5 P12 列；
> 決策來源：[`../handoffs/2026-09-23-pr115-acceptance-review-v1.md`](../handoffs/2026-09-23-pr115-acceptance-review-v1.md)
> 的「Follow-up answers」與維護者 2026-09-23 的回覆；消費端：[`research-precision-v1.md`](research-precision-v1.md)（P12a）。
> 需遵守：[`research-history-v1.md`](research-history-v1.md)（P05 hypothesis／attempt）、
> [`market-foundation-v1.md`](market-foundation-v1.md)（P06 instrument／snapshot）、
> [`research-runtime-contract.md`](research-runtime-contract.md)（workspace 所有權、`workspaceId`）。

本文回答 P12 驗收的後半：**試驗計數不可重設**。它定義試驗帳本存在哪裡、家族如何識別、哪些事件算有效試驗、
登記如何與 runner 排序、以及還原／匯入如何合併。它**不**定義統計檢定、alpha 分配或 Validation／Test 消耗
（P12e／P13）。

---

## 0. 已採用的決策（維護者 2026-09-23）

| 問題 | 決策 |
| --- | --- |
| 精度公式 | 維持 P12a 現況；`ELIGIBLE` 只代表抽樣可行 |
| 帳本位置 | **所有工作區之外**的共用 SQLite registry，是 `priorTrials` 唯一權威來源；工作區只存引用 |
| 防止歸零 | 穩定 family／trial ID；還原與匯入採**事件聯集＋去重＋衝突拒絕**，不覆蓋、不取較大計數 |
| 試驗分類 | 事前定義；會影響候選選擇的 diagnostic 不能靠改標籤免計；固定 benchmark 與完全相同的重播可依明確規則不新增有效試驗，但事件仍保存 |
| 並行 | 登記與權威計數讀取在同一筆 registry 寫入交易；SQLite 單一寫入者 |
| P12e／P13 | P12 做純計算與規則（P12e-1..3）；P13 做確認批次凍結、alpha 原子預約與消耗、Validation／Test 一次性揭露與崩潰／重試恢復 |

本文把這些決策轉成可驗收的規則；§15 記錄 v1 的六項政策決定。

---

## 1. 名詞

| 名詞 | 定義 |
| --- | --- |
| registry | 本文的 SQLite 資料庫檔，與任何工作區資料庫分離 |
| family（試驗家族） | 共享同一個多重比較校正的試驗集合（§3） |
| trial event（登記事件） | 一次登記；永遠保存，不修改、不刪除 |
| effective trial（有效試驗） | 依 §4.2 規則計入多重比較的事件 |
| event count／effective count／test count | 三個不同量：全部事件數；有效試驗數；有效試驗數 × 家族固定的 `testsPerTrial`（= P12a 的 `m`） |

---

## 2. 位置、開啟與版本

### 2.1 路徑

- 預設：`<platform data_local_dir>/com.alphafactorforge.evidence/trial-ledger.sqlite3`
  （Windows：`%LOCALAPPDATA%\com.alphafactorforge.evidence\`）。
  預設工作區是 `%APPDATA%\com.alphafactorforge.desktop`（Roaming），兩者不同目錄；Linux／macOS 上
  `data_local_dir` 可能等於 `data_dir`，但 `com.alphafactorforge.evidence` 仍是與工作區目錄**並列**的兄弟目錄。
- 覆寫：環境變數 `AFF_REGISTRY_DIR`（與既有 `AFF_DATA_DIR` 同樣只供隔離測試／native smoke）。
- **包含檢查**：開啟時把 registry 目錄與工作區目錄都 canonicalize；任一方在另一方之內即拒絕開啟
  （`registry_inside_workspace`／`workspace_inside_registry`）。工作區備份（P14）因此不可能帶到 registry。
- 必須在本機非同步磁碟：路徑落在 OneDrive／網路磁碟時拒絕寫入（SQLite 鎖在網路檔案系統上不可靠），
  理由碼 `registry_on_unsupported_volume`。偵測規則由實作定義並列入測試。
- 隔離測試必須同時設定 `AFF_DATA_DIR` 與 `AFF_REGISTRY_DIR`。只設前者時，測試試驗會寫入使用者真實 registry；
  這只會**增加**計數（保守方向），不會繞過規則，但仍列為測試紀律。
- **實作註記（2026-09-29，§20）**：P12b-2b 起 runtime 實際使用
  `<platform data_local_dir>/com.alphafactorforge.trial-ledger/trial-ledger.sqlite3`
  （`research::trial_ledger_workspace::registry_dir`；Windows 為 `%LOCALAPPDATA%\com.alphafactorforge.trial-ledger\`）。
  debug build 的隔離 seam 是 `AFF_TEST_TRIAL_REGISTRY_DIR`，且只對 temp 目錄下 `aff-` 開頭的工作區生效，release build 忽略；
  單元測試一律使用每個工作區各自的 temp registry。上面的 `com.alphafactorforge.evidence`／`AFF_REGISTRY_DIR`
  只存在於尚無呼叫者的 `default_registry_dir()`。**備份與還原請以實際路徑為準**；兩者如何統一留待維護者決定。

### 2.2 開啟與遷移

- registry 有自己的 migration 序列（`registry_migrations/0001_trial_ledger.sql` 起），與工作區
  `migrations/0001..0008` 分開；由同一個 Rust 模組在工作區開啟流程之後開啟。
- `registry_meta` 保存 `registry_id`（首次建立時 16 bytes 隨機 hex，永不改）與 schema 版本；
  schema 比本 build 新時拒絕（與工作區 P03a 規則一致）。
- 連線設定：WAL、`busy_timeout = 5000`、`foreign_keys = ON`；每次寫入使用 `BEGIN IMMEDIATE`。
- **不使用 workspace ownership lease。** 多個工作區（桌面、service、不同 `AFF_DATA_DIR`）可同時寫同一個 registry；
  互斥由 SQLite 寫鎖提供，冪等由 §4.3 的鍵提供。工作區的 OS 鎖不保護 registry。

---

## 3. 家族身分（`trial-family-v1`）

```text
familyKey  = canonical_json({"version":"trial-family-v1","instrumentId":<P06 instrument id>})
familyId   = "trial-family-v1:" + sha256(familyKey)
```

- v1 家族**只以標準化 instrument 劃分**。同一 instrument 上的所有試驗共享一個家族，不論 interval、日期範圍、
  資料來源、dataset hash、策略型別、工作區或目標。理由：這些欄位都能被任意更換；若納入家族鍵，換一個就得到
  零計數的新家族（AlphaBTC 反例的「開新 DB」變形）。
- `instrumentId` 取自試驗所用 dataset 的 P06 snapshot（`market_snapshots.instrument_id`，以 `dataset_id` 對應）。
  同一 dataset 對應到兩個以上不同的 `instrument_id` 時，視為家族不明。
  **沒有 snapshot 的 legacy dataset 沒有家族**：其試驗登記為 `familyId = NULL`，理由 `family_unknown`，
  且依 P06 本就不能取得新資格。家族不明 → 停止資格判定，不猜測。
- v1 只接受**單一 instrument** 的試驗；多 instrument 試驗在 v1 登記時拒絕（`multi_instrument_unsupported`），
  待多資產工作另訂版本，避免以子集／超集切出新家族。
- **Protocol 釘在家族上，不進家族鍵。** 家族第一次有效登記時凍結 `protocol_json =
  {"correction":"holm","testsPerTrial":<n>}`；之後任何登記的 protocol 不同即拒絕（`family_protocol_mismatch`）。
  因此一個家族的 `testsPerTrial` 必然一致，符合 P12a v1 的假設，也不能靠改 protocol 開新家族。
  改變 protocol 需要新的契約版本與維護者決定。
  **§22 修訂（2026-10-01）**：上述「不同即拒絕」改為「只升不降」。宣告較少檢定的登記仍拒絕；宣告較多者在同一交易升級家族，
  家族的有效 `testsPerTrial` 為首次釘選值與所有升級中的最大值，一個家族在任一時刻仍只有一個 m。首次釘選的列本身不變。
- 已知缺口：同一經濟標的在不同場所（例如兩個交易所的 BTC）是不同 instrument id，v1 視為不同家族。
  跨場所別名延後至具明確等價與合併規則的契約版本（§15）；v1 的計數保證限於單一標準化 instrument。

---

## 4. 試驗事件與分類

### 4.1 種類（v1 封閉列舉）

| `kind` | 何時使用 | 有效試驗？ |
| --- | --- | --- |
| `hypothesis` | 某 hypothesis 的第一個候選評估 | **是** |
| `variant` | 同一 hypothesis 的參數或結構變體（含 discovery 的每個候選） | **是** |
| `diagnostic` | 成本壓力、鄰近參數、敏感度等 | **是**（v1 一律計入，見 §4.2） |
| `benchmark` | `benchmark-suite` 固定白名單上的基準，參數完全等於凍結預設 | 否 |
| `reproduction` | 與既有已登記事件完全相同的重播（§4.2 條件全部成立） | 否 |
| `legacy` | §9 回填的既有 attempt | **是** |

### 4.2 有效性規則（登記時計算並凍結，不能事後改）

- `hypothesis`／`variant`／`diagnostic`／`legacy`：一律有效。v1 不提供「此 diagnostic 不影響選擇」的豁免，
  因為 v1 沒有能證明選擇時未讀取該結果的機制；要豁免需先有該機制並提升版本。
- `benchmark`：只有 [`benchmark-suite-contract.md`](benchmark-suite-contract.md) 的四個確定性基準
  （`buyHold`／`smaCross`／`rsiReversion`／`bollingerReversion`，參數等於契約凍結值）與 `random-entry-v1`、`random-entry-v2`
  （依其契約的 seed 與配對規則）不計入；其他任何「基準」都拒絕登記為 `benchmark`，須改登記為 `variant`。
  判定所需的身分寫在事件本身（§4.3 `benchmarkId`、`benchmarkParamsHash`），因此匯入時可重新驗證白名單，
  不依賴登記端的說法。
  **白名單與參數雜湊只能驗證宣稱，不能證明實際執行。** 本機登記的非計數豁免還須由後端基準執行路徑產生憑據，
  並核對事件的策略、資料、split、seed、引擎身分；隨機進場亦須核對候選交易的持有期間配對。缺少可驗證憑據的
  白名單宣稱仍登記，但保守計入有效試驗。匯入端若無法驗證非計數基準的執行來源，必須拒絕匯入或隔離家族，
  不得僅憑公開的參數雜湊承認豁免。
- `reproduction`：必須指明 `reproductionOf = <eventId>`，且下列欄位與被參照事件的 payload **逐一相等**且皆非 null：
  `strategyHash`、`datasetHash`、`splitHash`（split＋embargo）、`seedsHash`、`engineFingerprintHash`。
  任何一項不同或為 null → 拒絕（`reproduction_mismatch`），須登記為 `variant`。被參照事件必須已在同一 registry
  （或同一匯入檔）中；找不到 → `reproduction_reference_missing`。這些欄位都在不可變 payload 內，所以匯入端可獨立重驗。
  §9 回填的 `legacy` 事件若無法還原 `splitHash`／`seedsHash`（為 null），就不能作為 reproduction 的對象。
  另外（§20），reproduction 的 `splitHash` 必須是 `trial-split-v1:` 版本化切分身分；因為必須與被參照事件相等，
  §20 之前只雜湊契約名稱的未版本化值也不能作為免費 reproduction 的主體或對象（`reproduction_mismatch`），
  匯入時同樣重驗（`import_integrity_failed`）。舊事件不改寫，仍照常計數。
- 事件的 `kind` 與 `effective` 屬於事件內容的一部分（進入 `eventId` 雜湊），因此「改標籤」只能透過新增事件，
  且同一冪等鍵已存在時會觸發 §4.3 的衝突。

### 4.3 冪等鍵與事件 ID

```text
idempotencyKey = "<workspaceId>:request:<requestId>:candidate:<index>"   # 新登記（§6.2）
               | "<workspaceId>:<attemptKey>"                              # 僅 §9 legacy 回填
eventPayload   = canonical_json({version:"trial-event-v1", familyId, kind, effective,
                                 idempotencyKey, workspaceId, requestId, candidateIndex, legacyAttemptKey,
                                 hypothesisHash, strategyHash, datasetHash, snapshotId,
                                 splitHash, seedsHash, engineFingerprintHash,
                                 benchmarkId, benchmarkParamsHash, reproductionOf})
eventId        = "trial-event-v1:" + sha256(eventPayload)
```

| 欄位 | 定義 |
| --- | --- |
| `splitHash` | `sha256(canonical_json(split plan + embargo breakdown))`：Train／Validation／Test 範圍與 embargo 推導結果（split／embargo 契約版本一併納入）。§20 起的實作格式為 `trial-split-v1:<sha256>`，逐候選由驗證後的 bar 數推導，v3 另含 fold 宣告與 fold 視窗 |
| `seedsHash` | `sha256(canonical_json({rootSeed, seeds}))`，取自 P05 attempt 的 `input_fingerprint_json` |
| `benchmarkId`／`benchmarkParamsHash` | 僅 `kind = benchmark` 時非 null；參數為 canonical JSON 的 sha256 |
| `reproductionOf` | 僅 `kind = reproduction` 時非 null |

- 所有欄位**一律出現**在 canonical JSON 中；不適用者為 `null`，因此「缺欄位」與「欄位為 null」不會產生兩種雜湊。
- **`originRegistryId` 不在 payload 內**，而是事件列的來源欄位（`origin_registry_id`，第一個登記它的 registry；
  不參與識別）。因此同一次登記（相同冪等鍵與內容）即使在兩個 registry 各自寫入（例如 registry 被替換後重試），
  仍得到**同一個 `eventId`**，聯集時自然去重；同一冪等鍵但內容不同才是衝突（§8.2）。

- 新登記不能使用 P05 `attempt_key`（`run:<run_id>:…`），因為 `run_id` 要到工作區交易才產生，晚於登記。
  改用入隊命令既有的 `research-command-v1` `requestId`（P03b，入隊前即存在且冪等）；attempt 另存 `trial_event_id`
  作為連結。直接呼叫、沒有命令信封的內部入隊路徑必須先產生並持久化一個 requestId 才能登記。
- 同一 `idempotencyKey` 再次登記：payload 相同 → 回傳既有事件（重試）；payload 不同 → 拒絕
  （`idempotency_conflict`），不寫入。**新的變體不是重試**：它有新的冪等鍵（新的 candidate index 或新的 requestId），因此是新事件。
- 時間戳（`registered_at`）不在 payload 內，以免同一登記在兩份 registry 產生不同 ID。
- `eventId` 是內容雜湊；在上述 `originRegistryId` 規則下，跨 registry 聯集時同一登記必得同一 ID（§8）。

---

## 5. 計數與 P12a 對應

P12a plan 只能由 §6.4 的 `admissionCount`（**讀取當下**的計數快照）組成：

```text
familyEffectiveTrials = 快照當下家族中 effective = 1 的事件數（含本批）
batchEffectiveTrials  = 本批 effective = 1 的事件數
P12a priorTrials      = familyEffectiveTrials − batchEffectiveTrials
P12a plannedTrials    = batchEffectiveTrials
testsPerTrial         = 家族 protocol_json.testsPerTrial
m                     = familyEffectiveTrials × testsPerTrial      # 即 P12a familyTests
```

- 這裡的 `priorTrials` 是「快照當下家族中**本批以外**的全部有效試驗」，**包含本批之後才登記的試驗**；
  它不是「本批登記時已存在的試驗數」。後者只存在於歷史收據（§6.3），**不得**用於 plan（R5）。
- 只有後端從 registry 計算這些數字；**沒有任何命令、CLI 參數或 UI 欄位可以傳入 `priorTrials`**。
  P12a 的 plan JSON 由後端組裝。
- 失敗、取消、跳過、孤兒登記（§6.2）全部仍計入：登記即代表一次選擇機會，不退還。
- 計數是從事件表重新計算的投影，不是可寫欄位。若加快取表，必須可由事件表完全重建並在啟動時驗證。

---

## 6. 登記交易與跨資料庫順序

### 6.1 單一 registry 交易

一批只屬於一個家族（`familyId` 可為 null，代表 `family_unknown`），且每個事件恰好屬於一批。

```text
batchId = "trial-batch-v1:" + sha256(canonical_json({version:"trial-batch-v1", familyId,
                                     members: [[idempotencyKey, eventId], ...]}))   # 依 idempotencyKey 排序
```

`batchId` 綁定**整批每個事件的完整內容**（經由 `eventId`），不只是冪等鍵。
`register_batch(family, events[]) -> {batchId, eventIds, testsPerTrial, admissionCount, registrationReceipt}`
在一個 `BEGIN IMMEDIATE` 交易中依序：

1. 檢查家族衝突隔離（§8.2 第 2 點）；已隔離 → 拒絕。
2. 依 §4 驗證每個事件並計算其 `eventId`，再算出 `batchId`。
3. **逐筆比對（永遠先做，不能被步驟 4 略過）**：對每個冪等鍵查既有事件——
   - 存在但 `eventId` 不同 → 整批拒絕（`idempotency_conflict`），不寫入；
   - 存在且 `eventId` 相同但屬於另一批 → 整批拒絕（`batch_conflict`）：v1 不允許與既有批次部分重疊。
4. 若 `batchId` 已存在（由步驟 3 可知此時每個事件都逐位相同）→ 這是整批重試：不寫入；
   `registrationReceipt` 取既有的歷史收據（§6.3）。
5. 否則（本批沒有任何既有鍵）：依序寫入批次、事件（附 §7 雜湊鏈）與本 registry 的歷史收據
   （`familyEffectiveBefore` = 寫入前家族有效事件數，`batchEffectiveTrials` = 本批有效事件數）；首次有效登記時凍結家族 protocol。
6. **不論步驟 4 或 5**，仍在同一交易內讀出目前計數快照 `admissionCount`（§6.4）。
7. COMMIT。

首次登記時兩者一致（`admissionCount.familyEffectiveTrials` = 收據的 `familyEffectiveBefore` ＋ `batchEffectiveTrials`）；整批重試時，
收據是登記當下的舊數字，`admissionCount` 則包含這段期間其他批次新增的試驗（R5）。

因此「同一組冪等鍵、但 strategy hash 或 kind 改變」的整批重送會在步驟 3 以 `idempotency_conflict` 失敗，
不可能拿到舊收據。

長時間工作（回測、bootstrap）一律在交易外執行。`SQLITE_BUSY` 在 busy timeout 後以同一冪等鍵重試。

### 6.2 與工作區的順序（兩個資料庫不能原子提交）

**順序固定為：registry 先 COMMIT，工作區後寫入。** runner 入隊（P05 `start_discovery_run_with_lineage`）
改為：

1. 以入隊命令的 `requestId` 與候選 index 產生冪等鍵與事件 payload；
2. `register_batch` COMMIT；
3. 工作區交易：建立 jobs／attempts，attempt 保存對應 `trial_event_id`；
4. 之後才可 claim／執行。

崩潰情境：

| 崩潰點 | 結果 |
| --- | --- |
| 2 之前 | 兩邊都沒有寫入；重新入隊是全新批次 |
| 2 之後、3 之前 | registry 有登記、工作區沒有 run → **孤兒登記**：仍計入，不退還。以同一 `requestId` 重試入隊會取回相同事件（整批重播）與**重試當下**的 `admissionCount`，並完成第 3 步；任何 admission 判定都用這個新快照，不用歷史收據（§6.4）。換新 requestId 則是新批次、新事件 |
| 3 之後 | 正常；重試入隊由 P03b 命令冪等回傳既有結果 |

- claim 的工作區交易必須確認對應 attempt 的 `trial_event_id` 非 NULL（與 P05「恰好一筆 attempt」規則同一交易）；
  否則 rollback（`trial_not_registered`）。事件是否存在於目前 registry 屬跨資料庫檢查，在 claim 前讀 registry
  驗證，並由 §7 的綁定檢查涵蓋 registry 被替換的情況。
- 孤兒登記只能由工作區端辨識（registry 看不到工作區）；啟動時列出 `trial_event_id` 對應不到 attempt 的
  本工作區事件作為報告，不修改任何計數。

### 6.3 批次收據

- 收據 = `(batchId, receiptRegistryId, familyEffectiveBefore, batchEffectiveTrials)`，存於 `batch_receipts`，主鍵
  `(batch_id, receipt_registry_id)`。它記錄「該批在某個 registry 登記當下」的計數，**只是歷史稽核資料**：
  供重試辨認批次、以及事後查閱登記當時的家族規模。它**不是**計數來源（計數一律由事件表重新計算，§5），
  也**不得**作為 P12a plan 或任何資格判定的輸入——那只能用 §6.4 的 `admissionCount`（R5）。
- 整批重試的回傳：若目前 registry 有自己的收據，回傳它；否則（此批只經匯入得知）回傳批次
  `origin_registry_id` 的收據。兩者都沒有 → 資料不一致，拒絕（`batch_receipt_missing`）。
- 同一批可能在兩個 registry 各自登記（例如 registry 被替換後以同一 requestId 重試），因此可能有多張收據；
  匯入時以主鍵聯集，同主鍵不同數值 → 衝突（§8.2）。

### 6.4 目前計數（`admissionCount`）與新鮮度圍欄

```text
admissionCount = {registryId, familyId, familyEffectiveTrials, batchEffectiveTrials,
                  testsPerTrial, seq, chainHead}
```

- 只有兩個來源，而且都在**單一 registry 交易**內一次讀出，所以計數與鏈頭描述同一個 registry 狀態：
  - `register_batch` 的步驟 6：首次登記或整批重播都一樣，與登記／重播驗證在同一筆 `BEGIN IMMEDIATE` 交易內
    （符合 §0「登記與權威計數讀取在同一筆寫入交易」）；
  - `read_admission_count(batchId)`：唯讀交易，供之後重讀。
- `familyId` 為 null（`family_unknown`）或家族已隔離 → 不回傳快照，改回報對應理由；資格判定停止。
- 使用 `admissionCount` 之前，工作區綁定必須已通過 §7 檢查。

**新鮮度圍欄。** 依某個 `admissionCount` 做出的判定，只對該快照的 `familyEffectiveTrials` 有效。之後任何階段要依據
**`ELIGIBLE`** 判定行動之前（P12d 派送可執行的確認工作；P13 凍結確認批次或預約 alpha），都必須以
`read_admission_count` 重讀，並依序：

1. **先證明快照看到的事件都還在**：同一 `registryId` 時，registry 在 `snapshot.seq` 的鏈值必須等於
   `snapshot.chainHead`；`registryId` 不同時，依 §7.3 以 `(snapshot.registryId, snapshot.seq, snapshot.chainHead)`
   驗證檢查點。不成立 → 依 §7 停止資格判定。
2. **再比較家族有效計數**：
   - 相等 → 家族沒有新增有效試驗，原判定可沿用；
   - 變大 → 原判定過時：以新快照重算 P12a，連同新快照保存新判定；重算仍為 `ELIGIBLE` 才能繼續；
   - 變小 → 步驟 1 通過時不可能發生（事件只增不刪、有效性登記時凍結）；若發生即視為不一致，停止資格判定。

- 只有 `ELIGIBLE` 需要圍欄：家族有效計數只增不減，而 P12a 的需求值不會因家族變大而降低
  （P12a `growing_the_family_can_only_raise_requirements`），所以過時的 `NOT_ELIGIBLE` 不可能因重讀變成 `ELIGIBLE`。
- 已保存的判定經 P03b 重送時逐字重播（含其快照）；圍欄仍在該判定被用來行動之前套用。
  尚未保存判定的重試，則由 `register_batch` 取得新的 `admissionCount`（A31）。
- P12d 派送前的重讀，是為了不派送明顯過時的判定；它與工作區寫入之間仍可能有其他批次登記。
  **不留空隙的保證屬於 P13**，並作為交給 P13 的要求：確認凍結所用的最後一次計數，與凍結／alpha 預約之間，
  不得有「有效試驗已登記卻沒被看到」的空隙——在同一筆 registry 寫入交易內讀取並預約；或在預約提交後重讀比對，
  不相等即作廢該預約、重新判定。P12b 不實作這個預約。

---

## 7. 工作區綁定與回退偵測

計數水位不足以證明「看過的事件都還在」：舊副本只有 A，再加入 C 後計數與「A、B」相同，卻遺失了 B。
因此 v1 以**每個 registry 自己的 append-only 雜湊鏈**作為包含證據。

### 7.1 雜湊鏈

```text
chain_0   = sha256("trial-ledger-v1:genesis:" + registryId)
chain_seq = sha256(chain_{seq-1} || eventId_seq)          # seq = 本 registry 的插入順序，從 1 起連續
```

- 每筆事件列保存 `seq` 與 `chain`。本地登記與匯入的事件都依寫入順序接在**本 registry** 的鏈上。
- `chain_seq` 承諾了 seq ≤ 該值的**全部**事件及其順序，所以「在 seq = N 時的鏈頭相同」等於「前 N 筆事件完全相同」。
- registry 開啟時重算整條鏈；任何不一致 → `registry_chain_broken`，停止資格判定。
  （這偵測的是不一致，不是防竄改：能改檔的人也能重算整條鏈，見 §14。）

### 7.2 工作區綁定

工作區在 `app_settings` 保存 `trial_ledger_binding = {registryId, seq, chainHead}`（自 §23 起為 `trial-ledger-binding-v2`，另帶證據快照；P13b-2a 升為 [v3](research-alpha-workspace-binding-v1.md)，加入經內容驗證的 alpha 身分集合；P13b-2b 再以 [v4](research-alpha-transfer-v1.md) 保存舊匯入來源的未知 alpha 狀態），並在寫入 attempts 的
同一筆工作區交易（§6.2 步驟 3）中更新為 `register_batch` 回傳之 `admissionCount` 的 `(seq, chainHead)`
（與計數同一筆 registry 交易讀出，§6.4）。這個鏈頭涵蓋本工作區當時看得到的所有事件，包括其他工作區的事件。

| 開啟時觀察 | 判定 |
| --- | --- |
| 未綁定，registry 存在或新建 | 綁定目前鏈頭 |
| `registryId` 相同，且 registry 在 `binding.seq` 的 `chain` = `binding.chainHead` | 正常，更新為目前鏈頭 |
| `registryId` 相同，registry 最大 seq < `binding.seq` | **回退**：`registry_rolled_back` |
| `registryId` 相同，`binding.seq` 位置的 `chain` ≠ `binding.chainHead` | **分歧**：`registry_diverged`（同計數、內容不同的副本在此被擋下） |
| registry 不存在，但工作區有綁定 | **缺失**：`registry_missing`；**不自動新建空 registry 取代** |
| `registryId` 不同 | 見 §7.3；不成立 → `registry_replaced` |
| 事件前綴成立，但已保存的隔離家族或分歧來源消失，或某家族的檢定數低於已保存的高水位 | **證據回退**：`registry_evidence_rolled_back`（§23） |

以上除第一、二列外都停止資格判定。

「更新為目前鏈頭」在每次成功開啟都執行（§20）：包括同一 registry 看到新事件、以及 §7.3 接受替換後改綁新 registry；
寫入在 owner 檢查的工作區交易中完成，因此開啟時觀察到的新歷史立即成為回退界線。legacy 回填仍只在首次綁定執行。

### 7.3 更換 registry

新 registry 只有在**持有舊 registry 的已驗證鏈檢查點**時才被接受：
`origin_checkpoints` 中存在 `(origin_registry_id = binding.registryId, origin_seq = binding.seq)`，
且其 `origin_chain = binding.chainHead`。這些檢查點只能經 §8.2 匯入，匯入時已由事件 ID 從
創世值重算驗證，而對應事件也都已寫入本 registry。成立 → 改綁新 registry 的目前鏈頭；否則 `registry_replaced`。

只比對匯入事件數是不夠的：「匯入了等量事件但缺少工作區看過的某一筆」會使鏈值不同而被拒絕。

- **已知分歧的來源（§20）**：只要 `registry_conflicts` 有 `binding.registryId` 的任何紀錄（本地匯入時偵測，或完整轉移帶入），
  該來源永久不能授權替換；之前已寫入的檢查點也不再有效，之後的匯入也不再為它寫入檢查點。結果為 `registry_replaced`。
- **空前綴（§20）**：`binding.seq = 0` 時沒有事件可作檢查點。改以 `origin_genesis` 中存在 `binding.registryId`
  為證據——代表本 registry 曾驗證該來源的完整匯出（直接或經另一份完整匯出帶入）。只有 `seq = 0` 且鏈頭等於該來源
  創世值的綁定能用此證據；caller 自己提供的 `seq = 0` 不構成證據。

- 「停止資格判定」表示：探索與回測仍可執行，但任何需要 `priorTrials` 的確認／資格流程回報
  `NOT_ELIGIBLE`，理由為上述代碼。
- 限制：離線系統無法偵測使用者把**所有**副本（registry、全部工作區、全部備份）一致刪除或回退；本設計不宣稱防竄改。
  來源無法證明時不沿用原資格。

---

## 8. 匯出、匯入與還原（事件聯集）

### 8.1 匯出格式 `trial-ledger-export-v1`

JSON Lines；第一行 header：
`{version, registryId, schemaVersion, exportedAt, familyCount, batchCount, eventCount, headSeq, headChain, bodySha256}`。
其後依下列順序，每行一筆帶 `type` 的紀錄（匯出是**完整**的，不做部分匯出）：

| `type` | 內容 |
| --- | --- |
| `family` | `familyId`、`familyKey`、`protocol_json` |
| `batch` | `batchId`、`familyId`、`originRegistryId`、`members`（依 idempotencyKey 排序的 `[idempotencyKey, eventId]`） |
| `event` | 完整 payload、`originRegistryId`、`batchId`、`seq`、`chain`（皆為來源 registry 的值，依 `seq` 遞增） |
| `receipt` | `batchId`、`receiptRegistryId`、`familyEffectiveBefore`、`batchEffectiveTrials` |
| `originCheckpoint` | 來源 registry 持有的其他 registry 檢查點（`originRegistryId`、`originSeq`、`eventId`、`originChain`），每個來源都從 seq 1 起完整列出 |
| `protocolUpgrade` | v3（§22）：家族高於首次釘選的 `testsPerTrial`（`familyId`、`testsPerTrial`）；緊接在 `family` 之後，家族須在檔內且已釘選，數值須大於釘選值 |
| `originGenesis` | v2：來源已驗證其創世值的其他 registry（`originRegistryId`，不可為來源自己） |
| `familyConflict` | v2：來源 `family_conflicts` 的每個相異內容（`familyId`、`kind`、`detailJson`），不含本地時間戳 |
| `registryConflict` | v2：來源 `registry_conflicts` 的每個相異內容（`originRegistryId`、`detailJson`） |

批次與收據都在檔內，所以匯入不需要合成任何列，重試收據原樣保留（R1）。

**版本 v2（§20）**：header 的 `version` 為 `trial-ledger-export-v2`，`schemaVersion` 為 registry 最新 migration；
後三種紀錄依上表順序附在 `originCheckpoint` 之後。v1 檔無法表示來源是否已隔離家族，匯入會洗掉隔離，因此一律拒絕
（`import_integrity_failed`）；runtime 尚未提供匯出命令，實際上不存在需要相容的 v1 檔。

**版本 v3（§22）**：header 的 `version` 為 `trial-ledger-export-v3`；`protocolUpgrade` 列在 `family` 之後、`batch` 之前。
v2 檔無法帶出升級後的檢定數，匯入會讓目標家族的 m 變小，因此與 v1 一樣拒絕。

### 8.2 匯入規則

1. **完整性（寫入前全部檢查）**：header 與 `bodySha256`；每個 `familyId = hash(familyKey)`；每個
   `eventId = hash(payload)`；每個 `batchId = hash(familyId, members)`，members 中每個 `eventId` 都有對應的
   `event` 紀錄且其 `batchId` 相符，每個事件恰屬一批；每張收據的 `batchId` 存在於檔內；
   依 §4.2 重驗每個 `benchmark`（白名單與參數雜湊）與 `reproduction`（參照事件在檔內或本 registry，且五個識別欄位相等）；
   從來源 `registryId` 的創世值依序重算 `event.chain` 至 `headSeq`／`headChain`；每個 `originCheckpoint`
   來源也從其創世值重算。任一失敗 → 整份拒絕（`import_integrity_failed`），不部分寫入。
2. **衝突偵測**（對照本 registry）：同一 `idempotencyKey` 對應不同 `eventId`；事件已存在但屬於另一批；
   同一 `familyId` 的 `protocol_json` 不同；同一 `(batchId, receiptRegistryId)` 收據數值不同。
   衝突的列不寫入；在 `family_conflicts` 追加紀錄並**隔離該家族**。其他家族照常匯入。
   同一 `(originRegistryId, originSeq)` 的檢查點鏈值不同（同一 registry 出現兩段歷史）→ 該來源的檢查點全部不寫入，
   在 `registry_conflicts` 追加紀錄；§7.3 因而無法以該來源接受替換。
   **§22 修訂**：`protocol_json` 不同不再是衝突，不隔離家族；檢定數只升不降，聯集取所有釘選值與升級中的最大值
   （高於本地釘選值者記為本地升級）。`familyKey` 不同仍是衝突。
3. **單一交易、依外鍵順序寫入**（`foreign_keys = ON`）：家族 → 批次 → 事件（以來源 `seq` 順序接到本地鏈，
   保存 `origin_registry_id`）→ 收據 → 檢查點（來源 registry 自己的鏈，以及檔內其他來源的檢查點）。
   已存在的相同列略過。
4. 追加 `registry_imports`（來源 `registryId`、檔案 sha256、`headSeq`／`headChain`、新增與略過數、衝突數、時間）。
5. 計數由聯集後的事件表重新計算。**禁止**覆蓋 registry 檔、以 `max(countA, countB)` 合併或刪除任何事件。
6. **永久證據的聯集（v2，§20）**：檔內 `familyConflict`／`registryConflict` 依內容去重追加，所以重複匯入冪等。
   帶入的家族隔離立即生效；該家族在來源中的列與本 registry 不衝突，仍照常聯集，以保留計數與批次（admission 回報
   `family_quarantined`）。已存在或帶入的 `registryConflict` 使該來源的檢查點與 genesis 一律不寫入。
   來源本身、檔內 `originGenesis` 與檔內檢查點的來源寫入 `origin_genesis`（本 registry 自己除外）。
   已存在於本地的隔離家族事件不算來源鏈的缺口，因此重新匯入同一來源的新歷史仍能延伸其檢查點。

### 8.3 還原

- **工作區還原**（P14）不含 registry（§2.1 包含檢查），因此還原舊工作區不會還原乾淨的研究歷史；
  還原後的綁定較舊，只要目前 registry 仍含該鏈頭的前綴就正常接受，計數不會變少。
- **registry 還原**只能以匯入（聯集）進行：從備份匯出檔匯入到目前 registry。直接用舊檔取代 registry
  會在下一次工作區開啟時由 §7 偵測為回退或分歧。
- 隔離中的家族在 v1 不提供解除途徑；解除須由後續契約版本定義可稽核、僅追加的流程（§15）。

---

## 9. 既有資料回填

- P12b 實作的工作區 migration 為每個既有 `research_attempts` 列產生一筆 `legacy` 事件：
  idempotencyKey 使用既有 `workspaceId:attempt_key`，家族依 attempt 的 dataset 解析 snapshot instrument；
  解析不到 → `familyId = NULL`（`family_unknown`）。
- 回填依家族分批：每個 `(workspaceId, familyId)` 一批（`familyId` 為 null 者一批），走一般的
  `register_batch`，因此適用相同的冪等、衝突與收據規則。`splitHash`／`seedsHash` 能由 attempt 的
  input fingerprint 與既有 run 設定還原者填入，否則為 null。
- 回填是冪等的（同一批重跑回傳既有收據），在該工作區第一次綁定 registry 時執行一次，並寫入綁定鏈頭。
- 不回填 P05 之前、沒有 attempt 列的歷史執行（`validation_records` 單獨存在者）：v1 無法可靠還原其候選數。
  這類工作區若其 dataset 有 snapshot，實作須在報告中列出「存在未計入的 pre-P05 紀錄」並對該家族回報
  `legacy_trials_unknown`，停止資格判定；恢復資格須由後續契約版本定義（§15）。
- 不匯入 AlphaBTC 的任何紀錄（plan §6）。

---

## 10. Schema 草案（registry `0001_trial_ledger`）

```sql
-- 建表與寫入順序即外鍵順序：families → batches → events → receipts（§8.2 第 3 點）
CREATE TABLE registry_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);   -- registry_id, schema_version
CREATE TABLE trial_families (
  family_id     TEXT PRIMARY KEY,           -- trial-family-v1:<sha256(family_key)>
  family_key    TEXT NOT NULL,              -- canonical JSON
  protocol_json TEXT,                       -- NULL 直到第一筆有效事件；之後凍結
  created_at    TEXT NOT NULL
);
CREATE TABLE trial_batches (                -- 批次身分（§6.1）；不含計數
  batch_id           TEXT PRIMARY KEY,      -- trial-batch-v1:<sha256(familyId, sorted [key, eventId])>
  family_id          TEXT REFERENCES trial_families(family_id),     -- NULL = family_unknown
  members_json       TEXT NOT NULL,         -- 排序後的 [idempotencyKey, eventId]，可重算 batch_id
  origin_registry_id TEXT NOT NULL,
  created_at         TEXT NOT NULL
);
CREATE TABLE trial_events (
  event_id           TEXT PRIMARY KEY,      -- trial-event-v1:<sha256(payload)>
  seq                INTEGER NOT NULL UNIQUE,   -- 本 registry 的鏈位置，從 1 起連續
  chain              TEXT NOT NULL,         -- §7.1
  family_id          TEXT REFERENCES trial_families(family_id),     -- NULL = family_unknown
  idempotency_key    TEXT NOT NULL UNIQUE,
  kind               TEXT NOT NULL CHECK (kind IN ('hypothesis','variant','diagnostic','benchmark','reproduction','legacy')),
  effective          INTEGER NOT NULL CHECK (effective IN (0,1)),
  batch_id           TEXT NOT NULL REFERENCES trial_batches(batch_id),   -- 每個事件恰屬一批
  payload_json       TEXT NOT NULL,         -- canonical，可重算 event_id
  origin_registry_id TEXT NOT NULL,         -- 來源，不參與識別（§4.3）
  registered_at      TEXT NOT NULL
);
CREATE TABLE batch_receipts (               -- §6.3；不是計數來源
  batch_id            TEXT NOT NULL REFERENCES trial_batches(batch_id),
  receipt_registry_id TEXT NOT NULL,
  family_effective_before INTEGER NOT NULL,   -- 刻意不叫 prior_trials：不是 P12a 輸入
  batch_effective_trials  INTEGER NOT NULL,
  PRIMARY KEY (batch_id, receipt_registry_id)
);
CREATE TABLE origin_checkpoints (           -- §7.3；只經匯入寫入且已重算驗證
  origin_registry_id TEXT NOT NULL,
  origin_seq         INTEGER NOT NULL,
  event_id           TEXT NOT NULL REFERENCES trial_events(event_id),
  origin_chain       TEXT NOT NULL,
  PRIMARY KEY (origin_registry_id, origin_seq)
);
CREATE TABLE registry_imports (...);        -- §8.2 第 4 點
CREATE TABLE family_conflicts (...);        -- §8.2 第 2 點；存在任一列即隔離該家族
CREATE TABLE registry_conflicts (...);      -- §8.2 第 2 點；檢查點分歧
-- registry migration 0002_origin_genesis（§20）
CREATE TABLE origin_genesis (               -- §7.3 空前綴證據；只經匯入寫入
  origin_registry_id TEXT PRIMARY KEY,
  recorded_at        TEXT NOT NULL
);                                          -- migration 由 registry_imports 與 origin_checkpoints 回填
-- registry migration 0003_family_protocol_upgrades（§22）
CREATE TABLE family_protocol_upgrades (     -- 只升不降；有效 testsPerTrial = max(釘選值, 本表)
  family_id       TEXT    NOT NULL REFERENCES trial_families(family_id),
  tests_per_trial INTEGER NOT NULL CHECK (tests_per_trial >= 2),
  protocol_json   TEXT    NOT NULL,
  recorded_at     TEXT    NOT NULL,
  PRIMARY KEY (family_id, tests_per_trial)
);
```

所有表以 `BEFORE UPDATE`／`BEFORE DELETE` 觸發器 `RAISE(ABORT)`，唯一例外是 `trial_families.protocol_json`
由 NULL 設為非 NULL 的單次轉換。工作區側：`research_attempts` 追加可為 NULL 的 `trial_event_id`
（新工作區 migration `0009`），P12b 之後建立的 attempt 必須非 NULL（由 runner 的交易檢查保證，舊列允許 NULL
直到回填）。

---

## 11. Rust 介面草案（純後端）

```rust
pub struct TrialLedger { /* registry connection */ }
pub struct BatchRegistration {
    pub batch_id: String,
    pub event_ids: Vec<String>,
    /// Current count, read in the same transaction as the registration or verified replay (§6.4).
    pub admission_count: AdmissionCount,
    /// Historical audit only (§6.3); never an input to a precision plan.
    pub registration_receipt: RegistrationReceipt,
}
/// Fields are private with read-only getters: only the ledger constructs one,
/// so a caller cannot assemble a count from a receipt or from UI/CLI input.
pub struct AdmissionCount {
    registry_id: String,
    family_id: String,
    family_effective_trials: u64,
    batch_effective_trials: u64,
    tests_per_trial: u64,
    seq: u64,
    chain_head: String,
}
pub struct RegistrationReceipt {
    pub receipt_registry_id: String,
    pub family_effective_before: u64, // deliberately not named prior_trials
    pub batch_effective_trials: u64,
}
impl TrialLedger {
    pub fn open(registry_dir: &Path, workspace_dir: &Path) -> Result<Self, LedgerError>;
    pub fn register_batch(&self, batch: &TrialBatch) -> Result<BatchRegistration, LedgerError>;
    pub fn read_admission_count(&self, batch_id: &str) -> Result<AdmissionCount, LedgerError>;
    pub fn export(&self, out: &Path) -> Result<ExportSummary, LedgerError>;
    pub fn import(&self, file: &Path) -> Result<ImportReport, LedgerError>;
}
pub fn check_binding(ledger: &TrialLedger, binding: Option<&LedgerBinding>) -> BindingStatus;
/// The only ledger-to-P12a path. Takes a current `AdmissionCount`; a `RegistrationReceipt` cannot be passed.
pub fn precision_plan_from_count(count: &AdmissionCount, sampling: &SamplingPlan) -> PrecisionPlan;
```

- 不新增前端命令。P12d 以 `register_batch` 回傳的 `admission_count`（或之後以 `read_admission_count` 重讀的值）
  經 `precision_plan_from_count` 組成 P12a plan；歷史收據在型別上無法傳入（R5）。
- 匯出／匯入先只提供 service CLI 子命令（與 P07 `fetch` 同一模式），UI 留給 P21。

---

## 12. 驗收案例（P12b 實作必須全部以隔離 registry＋工作區測試）

| # | 情境 | 期望 |
| --- | --- | --- |
| A1 | 新工作區（新 `AFF_DATA_DIR`）對同一 instrument 登記 | 計數延續既有家族，不歸零 |
| A2 | 同 instrument 改 interval／日期範圍／來源／重新匯入 dataset（hash 不同） | 同一家族，計數延續 |
| A3 | 同一冪等鍵重試登記（含同一 requestId 重試入隊） | 回傳相同 eventId 與相同歷史收據，不增加計數；`admissionCount` 為重試當下的計數 |
| A4 | 同一冪等鍵改 `kind`（例如 variant → diagnostic／benchmark） | `idempotency_conflict`，無寫入 |
| A5 | 不在白名單或參數不同的 benchmark | 拒絕為 benchmark |
| A6 | reproduction 任一識別欄位不同 | `reproduction_mismatch` |
| A7 | 失敗、取消、孤兒登記 | 全部仍計入 |
| A8 | 兩個程序同時 `register_batch` 同一家族 | 兩批皆成功或以 busy 重試成功；最終計數 = 兩批和；兩張收據的 `familyEffectiveBefore` 依交易順序銜接、不重疊；後完成者的 `admissionCount` 含兩批 |
| A9 | registry COMMIT 後、工作區寫入前崩潰 | 孤兒登記計入；重啟報告；重試入隊取回同事件 |
| A10 | 未登記的 attempt 嘗試 claim | `trial_not_registered`，rollback |
| A11 | 刪除 registry 檔後開啟已綁定工作區 | `registry_missing`；不自動新建取代 |
| A12 | 以舊 registry 檔取代 | 依情況 `registry_rolled_back`、`registry_diverged` 或 `registry_replaced`；皆停止資格判定 |
| A13 | 重複匯入同一匯出檔 | 無新增、計數不變 |
| A14 | 兩份 registry 各自新增試驗後互相匯入 | 聯集；計數 = 去重後總數，不是較大值 |
| A15 | 匯入含相同 idempotencyKey、不同 payload 的事件 | 家族隔離，資格判定停止 |
| A16 | 匯出檔被改一個位元組 | `import_integrity_failed`，無部分寫入 |
| A17 | 家族第二批使用不同 `testsPerTrial` | `family_protocol_mismatch`（§22 修訂：只有**較少**時拒絕；較多時升級家族，m 變大） |
| A18 | 無 snapshot 的 legacy dataset | `family_unknown`，不能取得資格 |
| A19 | registry 目錄設在工作區內（或反之） | 開啟被拒 |
| A20 | P12a 串接 | 依 §5 組出的 plan 對 AlphaBTC 等價計數得 `146/1001` 且 `NOT_ELIGIBLE` |
| A21 | 在 `foreign_keys = ON` 下，把匯出檔匯入全新 registry；之後以同一批重試登記 | 匯入成功，無合成列；重試回傳來源的歷史收據（數值不變），計數不變；`admissionCount` 為匯入後的目前計數 |
| A22 | 工作區看過 A、B；以只含 A 的舊副本（同 `registryId`）再加入 C 後開啟 | 計數相同，但 `registry_diverged` |
| A23 | 更換成新 registry：匯入了等量事件，卻缺少工作區看過的某一筆 | 檢查點鏈值不符，`registry_replaced` |
| A24 | 更換成新 registry：匯入含舊 registry 至綁定 seq 的完整匯出 | 接受並改綁；計數延續 |
| A25 | 匯出／匯入後，reproduction 的 `seedsHash` 或 `splitHash` 與原事件不同 | 匯入時 `import_integrity_failed`；直接登記時 `reproduction_mismatch` |
| A26 | 匯出檔中 benchmark 事件的 `benchmarkId` 不在白名單或參數雜湊不符 | `import_integrity_failed` |
| A27 | 整批重送：冪等鍵全相同，但其中一筆的 strategy hash 或 kind 改變 | `idempotency_conflict`，不回傳舊收據、無寫入 |
| A28 | 與既有批次部分重疊的新批次 | `batch_conflict`，無寫入 |
| A29 | 同一登記在兩個 registry 各自寫入後聯集 | 同一 `eventId`，只計一次；兩張收據都保留 |
| A30 | registry 檔中某筆 `chain` 被改動 | 開啟時 `registry_chain_broken` |
| A31 | 家族原為 0；批次 A（1 筆有效）登記後、工作區寫入與 admission 前崩潰；批次 B 新增 10 筆；以同一 requestId 重試 A。P12a 參數：alpha 50,000 ppm、SE 200,000 ppm、`testsPerTrial` 2、B = 975、上限 100,000 | 重試回傳相同事件與歷史收據（`familyEffectiveBefore` 0、`batchEffectiveTrials` 1）；`admissionCount` = 家族 11、本批 1。plan 為 prior 10、planned 1（m = 22）→ `NOT_ELIGIBLE`（precision 需 10,975）。若誤用收據（m = 2）會得到 `ELIGIBLE`——測試必須證明 plan 只由 `admissionCount` 組成 |
| A32 | 已保存的 `ELIGIBLE` 判定，快照為家族 11（m = 22，B = 10,975，其餘同 A31）；派送前批次 C 又新增 5 筆 | 重讀：鏈前綴成立、家族 16 > 11 → 判定過時；以 m = 32 重算為 `NOT_ELIGIBLE`（precision 需 15,975）→ 不建立可執行的確認工作。若期間無新增（仍為 11）→ 原判定沿用 |

---

## 13. 實作切分建議

| 子項 | 範圍 | 不含 |
| --- | --- | --- |
| P12b-1 | registry 模組、schema、`register_batch`（含同交易 `admissionCount`）、`read_admission_count`、歷史收據、雜湊鏈、計數、冪等、衝突、匯出／匯入、包含檢查、`precision_plan_from_count`；A3–A6、A8、A13–A17、A19、A21、A25–A31 | runner 接線、工作區 migration |
| P12b-2 | 工作區 migration `0009`（`trial_event_id`、綁定鏈頭）、runner 入隊先登記、claim 檢查、回填、§7 偵測；A1、A2、A7、A9–A12、A18、A22–A24 | admission 阻擋（P12d） |

P12d 再用 A20 串接 P12a、用 A32 驗收 §6.4 的新鮮度圍欄，並讓預檢失敗時不建立可執行的確認工作。
A31 的 registry 部分（重試回傳目前計數、plan 只能由 `admissionCount` 組成）屬 P12b-1；「崩潰」以
「已登記、未寫工作區」的狀態模擬即可。

---

## 14. 不在範圍與已知限制

- 統計檢定、alpha 分配與噪音模擬（P12e-1..3）；確認批次、alpha 原子預約／消耗、Validation／Test 揭露（P13）。
- 不防竄改：本機使用者可刪除或一致回退所有副本（§7）。§7 的雜湊鏈能偵測回退、分歧與不一致的修改，
  但能改檔的人可以重算整條鏈；它是包含證據，不是簽章。
- v1 家族不處理跨場所同標的與多 instrument 試驗（§3）。
- 不遷移 AlphaBTC 紀錄。

---

## 15. v1 政策決定（2026-09-23 覆驗）

1. **家族粒度**：接受單一標準化 instrument 為家族；interval、期間、dataset、工作區及 protocol 不進家族鍵。
   保證範圍明確限於同一 instrument，不宣稱涵蓋同一經濟標的的所有場所。
2. **跨場所別名**：v1 不加入 alias 表；留待具備經濟等價判準、既有家族合併與 protocol 衝突規則的後續版本。
   v1 不支援跨場所／多 instrument 的聯合確認，不得用隱含別名取得資格。
3. **diagnostic**：v1 一律計入；尚無證據機制能證明結果未參與候選選擇，不提供豁免。
4. **pre-P05 歷史**：保留 `legacy_trials_unknown`，停止受影響家族的資格判定；不接受人工估計值當作已驗證計數。
5. **隔離解除**：v1 不提供人工解除；衝突家族持續不可取得資格，待後續版本定義留下完整紀錄的解除流程。
6. **registry 路徑**：接受 `%LOCALAPPDATA%\com.alphafactorforge.evidence\`。工作區移轉後 registry 缺失時維持不合格，
   直到經已驗證的事件匯出／匯入還原證據。

以上決定不代表本規格已完成驗收；[PR #116 覆驗](../handoffs/2026-09-23-pr116-acceptance-review-v1.md) 的 R5 仍待修正。
（更新：R5 已依 §5、§6.3、§6.4 修正並加入 A31–A32，待再次覆驗。）

---

## 16. 實作紀錄：P12b-1a registry 核心（2026-09-23）

P12b-1 再拆成兩半：**P12b-1a**（本節，registry 核心）與 **P12b-1b**（匯出／匯入、聯集、檢查點與衝突隔離的寫入）。

| 項目 | 位置 |
| --- | --- |
| 模組 | `alpha-factor-forge/src-tauri/src/research/trial_ledger.rs` |
| registry migration | `alpha-factor-forge/src-tauri/registry_migrations/0001_trial_ledger.sql`（版本記錄於 append-only 的 `registry_migrations`） |

**已實作**：§2 開啟（雙向包含檢查、不支援磁碟的拒絕、schema 較新即拒絕、`registry_id`）；§3 家族身分；§4 分類驗證與事件 ID；
§6.1 `register_batch`；§6.3 歷史收據；§6.4 `admissionCount` 與 `read_admission_count`；§7.1 雜湊鏈與開啟時驗證；
§11 `precision_plan_from_count`。

**實作時確定、規格未明寫的細節**：

1. **衝突優先序**：同一次登記同時出現「既有鍵內容不同」與「既有鍵屬於另一批」時，先掃描全部鍵，回報 `idempotency_conflict`；
   沒有內容衝突才檢查批次歸屬、回報 `batch_conflict`。這讓 A27（整批內容改變）與 A28（部分重疊）同時成立。
2. **鏈編碼**：digest 一律小寫 hex；`chain_n = sha256(chain_{n-1} 的 hex 文字 ＋ eventId 文字)`，創世值同 §7.1。
3. **各 kind 的必填欄位**：`hypothesis`／`variant`／`diagnostic` 需要 strategy、dataset、split、seeds、engine 五個 hash；
   `legacy` 需要 strategy、dataset、engine（split／seeds 可為 null）；`benchmark` 需要 strategy、dataset、split、seeds、engine；
   `reproduction` 缺任一識別欄位即 `reproduction_mismatch`。`snapshotId` 恰在批次有 `instrumentId` 時出現。
   一批只能有一個 `requestId`（或全為 legacy），`workspaceId`／`requestId` 不得含 `:`。
4. **benchmark 凍結身分與憑據**：`{benchmark, contract, params}`，`params` 只含策略參數；每次執行不同的成本不屬於身分。
   `benchmark-suite-v1`、`random-entry-v1` 或 `random-entry-v2` 版本改變時，測試會失敗，強制重審白名單。非計數豁免另需由 Rust 後端
   `run_and_attest_*_benchmark` 實際執行後建立的程序內憑據，且憑據須與整個事件輸入、workspace 與 instrument 相符；隨機進場事件的
   `hypothesisHash` 承諾候選 closed trades（v2 另含部位大小），`seedsHash` 承諾明示 seed。未附憑據者保守計數。程序內憑據未寫入
   `trial-event-v1` payload；P12b-1b 匯入不得直接信任來源事件的 `effective = false`，必須補上可驗證的執行來源或
   拒絕／隔離。P12b-2 仍須把憑據與同一個 workspace snapshot、候選結果和執行指紋接起來。
5. **不支援的磁碟**：UNC／映射的遠端磁碟（Windows `GetVolumePathNameW`／`GetDriveTypeW`），或位於
   `OneDrive`、`OneDriveConsumer`、`OneDriveCommercial` 環境變數所指目錄之下；無法判定 Windows 磁碟區時拒絕。
6. **開啟時鏈不一致**：仍可登記（接在最後一個儲存的鏈值之後），但所有 admission 回報 `registry_chain_broken`，直到另有處理。
7. **admission 的另一個阻擋理由** `no_effective_trials`：本批沒有有效試驗（例如只有已驗證的 benchmark），沒有可確認的對象。
8. **schema 一次到位**：`origin_checkpoints`、`registry_imports`、`family_conflicts`、`registry_conflicts` 已在 0001 建立，
   P12b-1b 不需再改 schema；本階段只有測試會寫入 `family_conflicts`。
9. **舊批次重播**：家族釘住 protocol 前登記的非計數批次，即使後來釘住另一個 `testsPerTrial`，仍可用相同事件與
   批次 ID 取得原收據；新批次與有效批次重播仍受已釘住的 protocol 約束。非計數批次的原宣告 protocol 不在
   `trial_batches` 身分內，不能用它改動計數或取得資格。

**已驗收**：A3、A4、A5、A6、A8、A17、A19、A27、A28、A30、A31，以及 AlphaBTC 計數對應 `146/1001`、未知家族、隔離家族、
append-only 觸發器、較新 schema 拒絕、事件／批次 ID 與 registry 無關（A29 的識別部分）。
**本切片當時尚未**：A13–A16、A21、A25、A26、A29 的聯集部分（P12b-1b，見 §17）；A1、A2、A7、A9–A12、A18、A22–A24（P12b-2）；A20、A32（P12d）。

---

## 17. 實作紀錄：P12b-1b 匯出／匯入（2026-09-23）

`research::trial_ledger::transfer` 提供 `export_json_lines` 與 `import_json_lines`，仍未接 runtime command。
匯出在同一讀取交易中產生完整的 family、batch、event、receipt、origin checkpoint JSON Lines；header 的
`bodySha256` 包含 body 的每一個位元組與換行。匯入先核對版本、canonical JSON、筆數、family／event／batch ID、
批次成員、收據、來源雜湊鏈、其他來源的連續檢查點，再以 `prepare_batch` 重建每個事件 payload，重驗分類規則。
任何完整性錯誤都在寫入前回傳 `import_integrity_failed`。

有效檔案在單一 `BEGIN IMMEDIATE` 交易中依外鍵順序聯集。相同事件跳過且不重複計數；同一家族的冪等鍵、
批次、protocol 或收據衝突會追加 `family_conflicts` 並永久隔離該家族，其他家族照常匯入。
同一來源與序號的檢查點分歧追加 `registry_conflicts`，不接受該來源的新檢查點；衝突家族造成的來源鏈缺口也
不寫入不完整的檢查點。匯入完成後再次驗證本地事件鏈與批次成員，失敗就回滾。

**保守邊界**：P12b-1a 的 benchmark 程序內憑據未存入事件或匯出檔，因此 `effective = false` 的 benchmark
目前無法跨 registry 獨立驗證；此類匯入整份拒絕，無部分寫入。未附憑據、已計數的白名單 benchmark 可以匯入。
P12b-2 若要讓非計數 benchmark 可攜，須先定義並持久化可重驗的執行來源，再擴充匯出契約；不得直接信任
來源 payload 的 `effective` 值。這一限制不影響 variant、hypothesis、diagnostic、legacy 與精確 reproduction 的聯集。

本地回歸測試覆蓋 A13–A16、A21、A25、A26、A29，另含來源檢查點分歧、跨家族部分匯入、永久隔離、
精確 reproduction 與上述 benchmark 拒絕條件。

---

## 18. 實作紀錄：P12b-2a 綁定檢查（2026-09-24）

P12b-2 拆成兩個可獨立驗證的切片。**P12b-2a** 提供 §7.2–7.3 的 registry 開啟與綁定判定；
**P12b-2b** 才將工作區 migration `0009`、legacy 回填、先登記再入隊、claim 檢查和 runtime 啟動接線一起落地。
這避免在 `trial_event_id` 尚未寫入時，讓新 attempt 以 NULL 入隊／執行。

`TrialLedger::open_existing` 供已有綁定的工作區使用：registry 目錄或檔案不存在、檔案為空庫時回報
`registry_missing`，不建立替代 registry。未綁定的首開仍使用 `open`。`LedgerBinding` 在工作區
`app_settings.trial_ledger_binding` 讀寫 `{registryId, seq, chainHead}`；讀取時拒絕格式損壞，寫入函式供
P12b-2b 在建立 attempts 的同一筆工作區交易內呼叫，不自行提交。

`check_binding` 在同一 registry 讀取交易中驗證目前事件鏈並比對儲存的前綴：相同 registry 可接受後續新增事件；
序號落後回報 `registry_rolled_back`，鏈值不同回報 `registry_diverged`。registry ID 改變時，只有匯入產生的
舊 registry、舊序號與舊鏈值檢查點存在且其事件仍在新 registry，才回傳新鏈頭；否則回報
`registry_replaced`。鏈已損壞時回報 `registry_chain_broken`。此切片只有可測試的底層 API，
尚不改變任何 runtime 行為或資格判定。

---

## 19. 實作紀錄：P12b-2b 工作區與 runner 接線（2026-09-24）

- 工作區 migration `0009` 增加可回填的 `research_attempts.trial_event_id`；第一次由 NULL 寫入後，trigger 禁止修改。既有 terminal attempt 只允許這次補鏈，不重新開放其狀態或結果。
- desktop 與 service 共用 `runtime::open_workspace`：取得工作區 ownership 後，開啟使用者本機資料目錄中的共享 registry，檢查既有 binding；若 registry 遺失或鏈回退／分歧，停止開啟。第一次綁定會依家族回填現有 P05 attempt，registry 先提交，事件 ID 與鏈頭再由同一工作區交易提交；中斷後重試可重放原批次。
- 對沒有 attempt 的 pre-P05 `validation_records`，啟動報告列出可辨識 snapshot 的受影響家族 `legacy_trials_unknown`。registry 已登記、工作區尚未有 attempt 的事件列為 orphan；兩類都保留證據，不補造歷史次數。
- runner 於入隊前以 frozen lineage 登記本批 variant，並在同一工作區交易寫入 job、attempt、事件 ID 與鏈頭。恢復更早、沒有 P05 attempt 的 queued run 時，先補 legacy 事件再建 attempt。claim 前驗證 binding 與 registry 中的事件；工作區 claim 交易也拒絕 NULL 連結（`trial_not_registered`）。失敗／取消不刪除已登記事件。
- 無唯一 dataset snapshot 時使用 `family_unknown`，不猜測 instrument 或 snapshot；舊 attempt 無法可靠還原的 split／seeds 保持 NULL。現行 discovery 每個 candidate 暫以一個檢定宣告 `testsPerTrial = 1`；P12d 必須在使用 P12a admission 前凍結並核對完整 campaign protocol，若要改變已釘選的家族 protocol，需先制定新契約版本。（§22 起改為 2，並以只升不降規則升級既有家族。）
- 此切片只建立試驗登記與執行圍欄；P12a–c 的資格／確認阻擋仍由 P12d 接線，portable 非有效 benchmark 證明仍待後續契約。

---

## 20. 實作紀錄：PR #116–#125 驗收修復 R1–R5（2026-09-29）

依 [PR #116–#125 驗收](../handoffs/2026-09-29-pr116-125-acceptance-review-v1.md)。審查者的五項反例原樣納入正式測試
（僅 `adopt` 多一個 `epoch` 參數，測試傳 `None`），另加回歸測試。`trial-ledger-v1` 的事件、批次、家族與鏈編碼都不變；
變的是匯出 wire 版本、registry schema、綁定判定，以及 runner 產生的 `splitHash` 內容。

| 項目 | 修復 | 位置 |
| --- | --- | --- |
| R1 | 匯出 v2 帶出家族衝突；匯入依內容去重追加、立即隔離，但來源的列仍聯集（計數與批次不遺失）。已存在的隔離家族事件不再被當成來源鏈缺口 | `research/trial_ledger_transfer.rs` |
| R2 | `check_binding` 在同一讀取交易查 `registry_conflicts`，有紀錄即拒絕替換；匯入把既有與帶入的衝突來源一併排除於檢查點與 genesis 之外；`registryConflict` 隨匯出轉移 | `trial_ledger_binding.rs`、`trial_ledger_transfer.rs` |
| R3 | `splitHash` 改為逐候選的 `trial-split-v1` 身分；新登記與 legacy 回填共用 `discovery_runner::candidate_split_hashes`；ledger 拒絕以未版本化 `splitHash` 作 reproduction | `discovery_runner/execution.rs`、`discovery_runner/mod.rs`、`trial_ledger_workspace.rs`、`trial_ledger.rs` |
| R4 | `adopt(…, epoch)` 每次成功採納都在 `ownership::write_transaction_quiet(epoch)` 中寫回目前鏈頭（含接受替換後的新 `registryId`）；runtime 傳入剛取得的 epoch | `trial_ledger_workspace.rs`、`runtime/mod.rs` |
| R5 | registry migration `0002_origin_genesis`；匯入記錄已驗證來源的 genesis 並隨匯出轉移；`seq = 0` 的綁定只憑此證據接受 | `registry_migrations/0002_origin_genesis.sql`、`trial_ledger_transfer.rs`、`trial_ledger_binding.rs` |

**切分身分。** `execution::trial_split_identity` 產生

```text
{contracts:{split, embargo}, totalBars, holdingAllowanceBars,
 embargo: <該候選的 EmbargoDerivation> | null,
 split:   <plan_validation_split 的 Train/Validation/Test 與 embargo 範圍> | null,
 walkForward: null | {declaration: <v3 walkForward 宣告>, report: <evaluate_walk_forward_plan 報告，含 folds> | null}}
splitHash = "trial-split-v1:" + sha256(canonical_json({version: "trial-split-v1", identity}))
```

推導失敗的欄位記為 null（該候選之後在執行時失敗），輸入本身仍在身分中，所以任何輸入改變都會改變雜湊。
新登記使用 `load_verified_dataset` 驗證後的 bar 數，並核對 lineage 的候選 index 與 strategy hash 等於凍結設定重新列舉的結果。
legacy 回填使用 `datasets.candle_count`，且只有在 run config 符合 attempt 的 `configHash`、設定中的 dataset 等於 attempt 的
dataset、候選 index 存在且其 strategy hash 相符時才填入；否則為 null（不能作為 reproduction 對象）。

**相容性與已知限制**

- registry schema 升為 `0002_origin_genesis`：舊 build 開啟新 registry 會回報 `registry_schema_newer`。
  migration 以既有 `registry_imports` 來源與 `origin_checkpoints` 來源回填 genesis 證據（不含自己）。
- `trial-ledger-export-v1` 檔一律拒絕（§8.1）。
- 既有事件不改寫：本修復之前登記的 variant 與已回填的 legacy 事件保留未版本化 `splitHash`，照常計數，
  但不能作為免費 reproduction 的依據。
- 舊 build 已提交 registry、但工作區尚未寫入的批次（孤兒登記，或首次綁定時在兩步之間中斷），升級後以同一 requestId／
  attempt 重試會算出不同 `splitHash`，得到 `idempotency_conflict` 而停止（fail closed，不會少計）。新 requestId 即為新批次；
  首次綁定中斷的工作區在 v1 沒有自動修復途徑，需人工處理。
- attempt 的 `configHash`（gate、score、random entry 等選擇設定）仍不在事件身分中；它們不改變評估的 bar 範圍，
  不屬 R3 的切分身分範圍。
- `ImportSummary.conflicts` 只計本次新偵測的衝突，帶入的證據不計入。
- genesis 證據與檢查點相同，只證明工作區當時看過的前綴；來源在那之後新增、但工作區未觀察到的事件不在其保證內（§7.3）。

**測試**：原反例 `review_quarantine_survives_export_into_replacement`、`review_divergent_origin_cannot_authorize_replacement`、
`review_changed_embargo_cannot_replay_registered_trial`、`review_reopen_persists_newly_observed_registry_head`、
`review_empty_export_can_restore_empty_workspace_binding`；新增 `r1_quarantine_survives_chained_and_repeated_transfers`
（A→C→D、重複匯入、其他家族可用、隔離家族重新匯入不擋檢查點）、`r1_v1_files_and_malformed_evidence_are_refused_before_writes`、
`r2_a_divergent_origin_stays_refused_after_replay_reopen_and_transfer`、`r3_import_refuses_a_reproduction_of_an_unversioned_split`、
`an_unversioned_split_can_never_back_a_free_reproduction`、`registered_trials_carry_the_candidate_split_identity`、
`trial_split_hash_binds_bars_embargo_and_fold_declaration`、`legacy_split_is_recovered_only_from_the_frozen_run_config`（改寫為
完整邊界矩陣）、`r4_the_reopen_watermark_detects_a_later_rollback`、`r4_an_accepted_replacement_is_persisted_immediately`、
`r5_an_empty_origin_restores_through_transfers_only_with_evidence`、`r5_genesis_evidence_never_overrides_a_recorded_divergence`、
`schema_v2_backfills_origin_genesis_from_v1_evidence`。

---

## 21. 實作紀錄：P12d-2b §6.4 新鮮度圍欄（2026-09-29）

- `TrialLedger::fence_admission(batchId, earlier)` 在**同一筆 registry 讀取交易**中依 §6.4 執行：先以 §7 的前綴判定
  （同一 registry 比對 `earlier.seq` 的鏈值；不同 registry 依 §7.3 檢查點／genesis 與來源衝突）證明 `earlier` 看到的事件都還在，
  再讀該批的目前 `admissionCount` 比較家族有效計數。`check_binding` 與圍欄共用同一個前綴判定。
- `earlier` 是 `AdmissionSnapshot`（`AdmissionCount::snapshot()` 的可序列化副本：registryId、batchId、familyId、兩個有效計數、
  testsPerTrial、seq、chainHead），由保存判定的一方存下；圍欄只拿它比較，不會把它變回計數或 P12a 輸入。
- 結果：`Unchanged`（原判定可沿用）、`Grew`（以回傳的新計數重算 P12a）、`Blocked`：`Prefix`（回報原 §7 代碼）、
  `Admission`（例如判定之後家族被隔離）或 `Inconsistent`（`admission_count_inconsistent`：家族計數變小，或家族、
  protocol、batchId 或批次有效數改變——不能用同家族、同大小的另一批沿用原判定）。批次不存在 → `batch_not_found`。
- A32 以帳本測試（`a32_the_fence_proves_the_prefix_before_comparing_the_family`）與 campaign 評估測試驗收；
  A20 由 campaign admission 以真實帳本組出 `146/1001`、`NOT_ELIGIBLE`。替換後的圍欄、無證據的 registry 與判定後隔離
  由 `the_fence_follows_a_proven_replacement_and_reports_a_later_quarantine` 覆蓋。
- 本節只提供圍欄；何時呼叫（P12d-2c 保存判定、P13 派送確認工作）見
  [`research-campaign-declaration-v1.md`](research-campaign-declaration-v1.md) 的 P12d-2b 一節。
- 圍欄回傳前已結束讀取交易，僅證明該次讀取的狀態；`Unchanged` 不是可延後使用的派送許可。
  P13 必須把最後圍欄與確認入隊同步，避免中間新增試驗或匯入後仍用舊判定。

---

## 22. 實作紀錄：P12e-0 檢定數只升不降（2026-10-01）

**維護者決定（2026-10-01）**：每個 trial 做兩個檢定——淨報酬大於零，以及相對 buy-and-hold 的逐 bar 超額大於零，分開報告
（P12e）。既有家族已被 discovery 釘在 `testsPerTrial = 1`，因此帳本改為「只升不降」，而不是開新家族版本：
開新版本會讓計數從零開始，正是本規格要防止的重設。

- **登記（§6.1 第 1 點之後）**：家族已釘選時，批次宣告的 `testsPerTrial` 小於家族有效值 → `family_protocol_mismatch`；
  大於 → 在同一筆 `BEGIN IMMEDIATE` 交易追加一列 `family_protocol_upgrades`（只能追加），家族有效值變成新值；相等 → 照常。
  非有效批次的重播仍不受檢查（§16 第 9 點）。有效值 = 首次釘選值與所有升級中的最大值；`admissionCount.testsPerTrial` 取有效值。
- **registry migration `0003_family_protocol_upgrades`**：`(family_id, tests_per_trial)` 為主鍵，`tests_per_trial ≥ 2`，
  有 UPDATE／DELETE 觸發器。每列都大於該家族的釘選值。
- **匯出 v3／匯入**：新增 `protocolUpgrade` 紀錄；匯入時 protocol 不同不再隔離，而是把來源的釘選值與升級中大於本地釘選值者
  記為本地升級（聯集取最大值，重複匯入冪等）。v1、v2 檔一律拒絕。
- **圍欄（§21）**：有效 `testsPerTrial` 變大與家族變大一樣回傳 `Grew`（以新的 m 重算 P12a）；變小才是 `Inconsistent`。
  因此升級前做出的 `ELIGIBLE` 判定在被使用前一定會重算。
- **runner**：discovery 的變體、legacy 回填與 pre-P05 恢復改以 `DISCOVERY_TESTS_PER_TRIAL = 2` 登記。既有釘在 1 的家族在
  下一次登記時升為 2，舊事件照常計數，m 從此以 2 計算。
- **限制**：升級只能提高檢定數；若日後要降低或改用不同的多重比較校正，仍需新的契約版本。

**測試**：`a17_a_family_test_count_only_rises`（降低拒絕、重播可升級、只記一列、釘選值不變、升級表只能追加）、
`different_protocols_union_to_the_larger_test_count`（不隔離、取最大值、隨 v3 轉移、較小值不會降低、重複匯入冪等）、
`v2_files_and_invalid_protocol_upgrades_are_refused`、`a_raised_test_count_makes_an_earlier_decision_stale`、
`an_earlier_single_test_family_rises_to_two_tests_on_the_next_run`（runner 端到端，m 由 2 變 4）；
原 `a15` 的 protocol 衝突部分依本節移除，收據衝突部分保留。


## 23. 實作紀錄：綁定的證據快照（2026-10-04，FU-1）

**來源**：PR #126–#130 驗收 A-R1 與 PR #131–#140 驗收 R1 是同一個缺口：隔離（§20）、來源分歧（§20）與檢定數升級（§22）
都可能不新增事件就寫入 registry，§7 的綁定只錨定事件鏈，把 registry 檔還原成較舊複本時看不出它們消失。
**維護者決定（2026-10-04）**：D1 選 (a)——工作區綁定加入版本化、單調的證據快照；D2 隔離與檢定數一起修；
回退時使用新的狀態碼 `registry_evidence_rolled_back`（與事件鏈回退的 `registry_rolled_back` 區分）。
完整方案見 [`handoffs/2026-10-04-acceptance-followups-work-order-v2.md`](../handoffs/2026-10-04-acceptance-followups-work-order-v2.md) §5.1。

- **格式 `trial-ledger-binding-v2`**：`{version, registryId, seq, chainHead, evidence: {quarantinedFamilies, conflictedOrigins, familyTests}}`。
  兩個集合以排序、不重複的陣列保存；`familyTests` 是每個已釘選家族的有效 `testsPerTrial`（釘選值與所有升級的最大值），
  是**觀察到的高水位**，不是允許的上限。
- **檢查（§7.2 第 7 列）**：事件前綴先依 §7.2／§7.3 判定；成立後在**同一筆 registry 讀取交易**中由 registry 表算出目前證據，
  要求「已保存的隔離家族 ⊆ 目前」「已保存的分歧來源 ⊆ 目前」「每個已保存家族的檢定數 ≤ 目前」；
  目前已隔離的家族視為滿足其檢定數（任何計數都不能取得 admission）。不比對整份證據的雜湊——正常新增證據也會改變雜湊。
  替換 registry（不同 `registryId`）在 §7.3 接受後同樣檢查；完整匯出會帶出這三類證據，所以正常替換與多次轉移仍為 `Current`。
- **證據分類**：`origin_checkpoints`、`origin_genesis` 遺失只會讓替換證明失敗而被拒絕（`registry_replaced`），不會放寬；
  `registry_imports` 只被寫入（另由 migration `0002` 回填 genesis 時讀取一次），不參與任何判定，因此都不放進快照。
- **寫回**：`check_binding` 的 `Current` 帶著**目前**證據；production 中寫入綁定的三處都直接寫這個值——
  開啟工作區（`adopt`）、啟動 run 的入隊交易、繼續 run 的 resume 交易。只檢查不寫入的呼叫（逐候選 claim／commit、登記前）不擴大保護。
  未來若加入匯入命令，必須在同一個 owner 交易中寫回新的綁定，否則匯入產生的證據要到下一次寫回才受保護。
- **相容性**：沒有 `version` 的舊格式 `{registryId, seq, chainHead}` 仍可讀取，視為「證據未知」，只證明事件前綴；
  下一次成功採納時寫回 v2。舊格式沒有留下的歷史證據無法追溯復原。未知 `version`、缺欄位、未排序或格式錯誤的 v2 一律
  `registry_state_invalid`，不會退回空快照；沒有證據的綁定不能寫入。檢查失敗時不覆蓋最後一個有效綁定。
  **降級**：寫入 v2 之後，舊版程式讀不懂綁定，會以 `registry_state_invalid` 拒絕開啟工作區（fail closed，與 registry 的
  `registry_schema_newer` 相同性質）。
- **圍欄不變**：`fence_admission` 只檢查事件前綴（與 `check_binding` 共用前綴判定，不從 `AdmissionSnapshot` 組出帶空證據的綁定）；
  它自己的計數比較已涵蓋該批次的家族——隔離會讓 admission 被擋，檢定數下降是 `Inconsistent`。P13 的最終 admission 同步要求不變。
- **限制**：只保護已持久保存的觀察；registry 與工作區一起還原到舊狀態時仍無法偵測（§7.3 的離線限制）；不宣稱防竄改。

**測試**：`r23_a_restored_registry_cannot_drop_a_protocol_upgrade_unseen`、
`r23_a_restored_registry_cannot_release_an_import_quarantine_unseen`（兩份驗收反例；後者的中間斷言改為「事件鏈不變、快照加入隔離」，
最終斷言為 `registry_evidence_rolled_back`）、`r23_each_kind_of_saved_evidence_is_required`、`r23_a_replacement_must_carry_the_saved_evidence`
（完整替換與兩次轉移接受、隔離前的匯出被拒）、`r23_the_stored_binding_is_versioned_and_never_defaults_its_evidence`、
`r23_a_persisted_upgrade_refuses_a_restored_registry_and_keeps_the_last_good_binding`、`r23_a_pre_evidence_binding_is_upgraded_on_the_next_adoption`。
七個突變（快照比較恆真、忽略分歧來源、取消隔離優先、忽略升級、接受任何版本、允許無證據寫入、接受未排序集合）都被測試抓到。

---

## 24. 實作紀錄：備份與還原（2026-12-24，P14）

- `alpha-factor-forge-service backup` 把帳本的完整匯出（v5，`export_witnessed_json_lines`）放進工作區備份；
  `restore` 以聯集匯入目前使用者的帳本（§8.3），本機沒有帳本時先建一本新的，再由 §7.3 決定工作區能否改綁。
  匯入成功而綁定檢查不通過時，還原失敗，工作區不會出現。設計見 [workspace-backup-v1](plans/workspace-backup-v1.md)。
- 帳本遺失時的 `registry_missing` 訊息會指出這個命令。沒有備份時仍然無法開啟（§19）；是否改照 §7.3 只停止資格判定，
  由維護者決定（該設計的 D2）。
- 同一個工作區的兩份副本可以在兩台電腦上各自使用再合併：事件鍵含每次請求的隨機代號，不會互相矛盾。只有在兩邊用**同一個自訂的
  requestId** 跑不同內容時，合併才會記為衝突並隔離該家族。
