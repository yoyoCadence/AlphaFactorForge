# AlphaFactorForge

**讓 AI 提出策略，讓歷史資料檢查它是否值得相信。**

AlphaFactorForge 的核心目標，是讓 AI 生成受約束的 JSON Strategy DSL 策略候選，再用歷史 K 線、明確的執行假設與嚴格的資料切分，檢查策略是否值得進入下一階段驗證。它不是要替 AI 的答案找一張漂亮績效圖，而是要建立一條可以重現、檢查、淘汰與稽核的策略研究流水線。

歷史回測無法保證未來獲利，但可以更早排除只在已知資料上成立、依賴特定參數或無法解釋訊號來源的候選策略。

![AlphaFactorForge — 把訊號鍛成可驗證的證據](showcase/hero.png)

## 核心產品循環

`AI 生成策略候選 → DSL 白名單驗證 → 歷史回測 → Holdout 樣本外檢驗 → 淘汰或繼續驗證`

| 階段 | 作用 | 目前狀態 |
|---|---|---|
| AI 生成策略候選 | 由 AI 提出新的指標組合與策略假說，只允許輸出受限 JSON Strategy DSL | **產品核心目標；完整 AI Strategy Lab 前端與 provider 串接仍在 Phase C** |
| DSL 安全驗證與執行 | `strategy-dsl-v1` 以 TS／Rust 白名單 validator 與 evaluator 拒絕不合法結構；固定 DSL 可經 `discovery-config-v2` 進入 backend runner | **P11 已完成；AI 生成／approve 尚待 P15** |
| 歷史資料回測 | 在費用、滑價、倉位與成交模型下重算策略表現 | **目前工作區已具備** |
| 樣本內外檢驗 | 使用 Holdout 與樣本內參數掃描，避免未見資料參與調參 | **目前工作區已具備** |
| 稽核與決策 | 逐根回放訊號、綁定輸入脈絡，並匯出 JSON／CSV 證據 | **目前工作區已具備** |

> 現況界線：目前可直接展示與驗證的是歷史回測工作區、可執行 `strategy-dsl-v1`（含 backend runner admission）、Discovery backend 與下列檢驗工具；完整 AI 生成／人工 approve 操作流程尚未在前端接線。本 README 會同時說明產品目標與目前可查驗的能力，不把 roadmap 當成已完成介面。

> **P08（2026-09-20）已完成 ETF 日線純核心契約**：股息應收／付款、分割、原幣成本與實際時間年化，並有 TS／Rust 共用驗證案例。開發介面與限制見 [ETF 語意說明](docs/etf-semantics-v1.md)。目前 UI 回測沿用既有契約；成交／paper 接線仍待 P18+。
>
> **P09（2026-09-21）已實作 Tiingo US ETF adapter**：`fetch-tiingo` 逐檔下載與稽核 SPY／QQQ／VTI／TLT／GLD，保存原始價、調整價及公司事件原件，核對付款日並回報資格阻擋。憑證由 Rust 讀取 Windows 認證管理員；[設定與使用步驟](docs/market-source-tiingo-v1.md)。自動測試可用；真實帳戶下載驗收仍待 token 配置，不能宣稱資料已齊全。
>
> **P10（2026-09-21）已完成 FinMind／TWSE 台灣 ETF adapter**：`fetch-tw-etf` 逐檔處理 0050／006208／0056／00878／00713，以 FinMind raw 日線建立資料集、以 TWSE 月行情逐列核對，保存 2025 交易日、停牌、配息付款與分割證據。[設定、使用方式與真實來源結果](docs/market-source-tw-etf-v1.md)。五檔小範圍 smoke 均通過資料稽核；範例成本未確認，所以 snapshot 刻意維持 degraded。排程及 paper 尚未交付。

## 給 AI 代理 · For AI agents · AI エージェント向け

代理不必操作畫面，也不必讀原始碼：同一套研究功能可以用一個命令列程式直接呼叫，含匯入資料或從 Binance 下載 BTC／ETH K 線、驗證與保存策略、歷史評估、探索、讀取結果與報告。每個指令都附完整、可直接執行的範例。

Agents do not need the UI or the source: one command-line program offers the same research functions, each with a complete, working example. / エージェントは UI もソースコードも不要です。同じ研究機能を一つのコマンドラインプログラムから呼び出せ、各コマンドに実行可能な例があります。

```bash
cd alpha-factor-forge/src-tauri
cargo build --locked --no-default-features --bin alpha-factor-forge-service   # 不需要圖形介面套件 / no GUI packages
target/debug/alpha-factor-forge-service commands --json
```

→ **[docs/agent-api.md](docs/agent-api.md)**（也可作為 MCP server：`alpha-factor-forge-service mcp`）

## AI 策略要通過哪些歷史檢驗？

### 1. 先保留未見資料，再談好成績

Holdout 將末段 K 線保留為樣本外資料，並列全期、樣本內與樣本外績效。AI 產生的候選若只記住已知行情，落差會更容易被看見。

![Holdout 樣本外驗證](showcase/02-holdout-proof.png)

### 2. 掃描參數，但不偷看樣本外

支援 1–2 軸、最多 256 組參數組合；啟用 Holdout 時，最佳化只使用樣本內資料，保留末段資料作為獨立檢驗。

![樣本內參數掃描](showcase/03-in-sample-sweep.png)

### 3. 逐根回放訊號形成過程

透過滑桿、單步與 1×–4× 播放重看 K 線、訊號與持倉，並隱藏游標之後的行情，檢查策略在當時究竟看見了什麼。

![K 線逐根回放](showcase/04-bar-replay.png)

### 4. 讓每次結果保留當時的輸入脈絡

完成結果綁定資料集、策略與 Holdout 設定；輸入變更後舊結果失效，重新回測後才能儲存或匯出 JSON 報告與交易 CSV。

![結果脈絡綁定與匯出](showcase/05-result-context-export.png)

> Campaign 畫面使用隔離的 deterministic SAMPLE 示範資料；其中績效數字只用來展示產品輸出格式，不代表實際或未來報酬。策略通過歷史回測也不等於可以直接使用，仍需要隱藏測試、paper trading 與風險審查。

[瀏覽完整產品 Campaign](showcase/contact-sheet.png) · [查看素材與實證 metadata](showcase/)

---

**Automated Indicator Discovery Workstation**<br>
中文定位：**自動因子鍛造與驗證工作站**<br>
日本語：**自動インジケーター発見・検証ワークステーション**

Repository: `https://github.com/yoyoCadence/AlphaFactorForge`

Languages:

- [中文](#中文)
- [English](#english)
- [日本語](#日本語)

---

## 畫面 · Screenshots · スクリーンショット

> 實機截圖 / Real screenshots / 実機スクリーンショット

![Backtest workspace](docs/screenshots/workspace.png)

回測工作站：K 線與 MA／成交量／RSI、進出場標記、末價標籤，下方為資料集、策略表單與績效表
（淨報酬、CAGR、最大回撤、Sharpe／Sortino／Calmar、勝率、Profit Factor…）。

十種可切換皮膚，右上角即時切換——不只換色，K 棒畫法、密度、字體與版面比例都跟著變：

| 午夜行情帶 (midnight-tape) | 早報紙本 (broadsheet) |
|---|---|
| ![midnight-tape](docs/screenshots/skin-midnight-tape.png) | ![broadsheet](docs/screenshots/skin-broadsheet.png) |

---


## 中文

### 專案概述

AlphaFactorForge 最初來自 Claude Design 產出的單檔 PWA，用於加密貨幣行情、策略回測與 paper trading。現在的產品方向更聚焦：**自動設計新的技術指標與策略假說，並在信任任何結果前，用可重現、可審計、避免過擬合的流程進行驗證**。

目前工作區同時保留兩個層次：

- `AlphaFactorForge.dc.html`：既有 browser-only PWA prototype，是 UI 與功能行為的參考。
- `alpha-factor-forge/`：Tauri v2 + React + TypeScript + Rust + SQLite 本機工作站；已從 Phase A scaffold 演進至回測 UI、Discovery runner 與研究 service。

目前方向：保留既有 Web UI 概念，把耐久資料、長時間任務與安全敏感操作移到 Tauri/Rust；SQLite 作為主要資料庫；AI/API key 由 backend 與 OS keychain 管理，不能留在 frontend。

### 目前狀態

> **目前狀態的唯一事實來源是根目錄 `tasks.md` 的「Current Snapshot」。** 本段僅為概述；數字類進度（測試數、slice 進度）一律以 `tasks.md` 為準，避免多處敘述分歧。

- 目前可用：下載 Binance BTC／ETH 或匯入 CSV／JSON K 線、三種策略編輯模式、回測與 Holdout、參數掃描、權益曲線與逐月報酬、過擬合風險旗標、策略探索與研究歷史。畫面設定會在重新開啟後恢復。
- 原始壓縮檔 `區塊鏈交易策略PWA.zip` 已解壓並整合到此工作區。
- 專案已初始化 Git，並持續透過 PR 在 `yoyoCadence/AlphaFactorForge` 開發。
- 前端 baseline 驗證指令皆通過：`npm install` → `npm test` → `npm run typecheck` → `npm run build`（實際測試數見 `tasks.md`）。
- Native Tauri 已在本機驗證：Rust/Cargo 就緒，`cargo check` 與 `cargo tauri dev` 皆通過，多尺寸 icon 已生成。
- CI 於每個 PR 執行 typecheck（含 production npm audit）/ test / build / cargo-check（含 `cargo test`）/ minimum-rust / cargo-audit / mock e2e / native-smoke。各 lane 的驗證範圍見 tasks.md。
- 2026-07-16 的 [npm audit 盤點與修復](docs/security-audit-npm.md) 當時清除 5 個 dev-tool findings；目前工具版本、未修項與 audit 政策以該文件為準。後續仍**不要直接跑 `npm audit fix --force`**。

### 工作區內容

- `AlphaFactorForge.dc.html`, `Canvas.dc.html`, `support.js`, `manifest.webmanifest`：legacy PWA prototype 與 runtime files。
- `alpha-factor-forge/`：Tauri desktop 工作站；[模組對照](alpha-factor-forge/TODO.md)、[本機驗證](alpha-factor-forge/PHASE_A_VERIFY.md)。
- `STRATEGY_DISCOVERY.md`：Strategy Discovery Engine v3 設計，Tauri Desktop 架構已定案。
- `STRATEGY_GUIDE.md`：策略編輯器使用指南，包含 params、rule blocks、code mode。
- `HISTORY.md`：前次 agent 工作的高層次交接摘要。
- `CONVERSATION_HISTORY.md`：更完整的歷史對話脈絡。
- `tasks.md`：唯一 active task board；舊 `task.md` 已合併，不應重建第二份任務板。
- `AGENTS.md`：Codex / Claude Code / human contributors 的協作契約與專案上下文。
- `screenshots/`, `uploads/`：prototype 截圖與支援圖片。

### 架構摘要

Legacy prototype `AlphaFactorForge.dc.html` 目前是 browser-only：

- Canvas K 線圖，包含 zoom、pan、hover OHLC tooltip、MA/EMA/BB/RSI/VOL overlays、buy/sell markers。
- Binance、OKX、Coinbase market data fallback。
- 可匯出/匯入 frozen dataset，確保回測可重現。
- 三種策略編輯模式：params、rule blocks、manual JavaScript expression code mode。
- 回測支援 fees、slippage、position sizing、fill mode、long/short/both、stop-loss/take-profit、Bar Magnifier、holdout comparison、parameter sweep heatmap、report export、Bar Replay。
- Browser paper trading simulation。
- prototype 階段使用 localStorage 保存策略與 paper state。

Target desktop app `alpha-factor-forge/`：

- Frontend：Vite, React 18, TypeScript。
- Core logic：`src/core/*` 純 TypeScript modules，不依賴 React/DOM/IO。
- Bridge：frontend 透過 typed `src/tauri-client/*` wrappers 呼叫 backend。
- Backend：Tauri v2, Rust 1.89+（以 `alpha-factor-forge/src-tauri/Cargo.toml` 的 `rust-version` 為準）, `rusqlite` bundled SQLite。
- Storage：SQLite 由 Rust/Tauri commands 管理。
- Worker：frontend Web Worker 只負責輕量 interactive backtests、short sweeps、indicator precompute。
- Heavy jobs：Strategy Discovery 應在 Rust backend job runner 執行。
- AI：由 backend 管理 keychain/secure storage；frontend 不可儲存或讀取 API keys。

SQLite schema 來源：`alpha-factor-forge/src-tauri/src/db/mod.rs` 的有序 MIGRATIONS 清單與 `migrations/`（目前 0001–0010）；初始表在 0001、驗證紀錄在 0002、runner 在 0003，後續只追加。工作區外的 trial registry 使用獨立 `registry_migrations/`。

- `datasets`
- `candles`
- `strategy_def`
- `backtest_summary`
- `trades`
- `discovery_runs`
- `discovery_jobs`
- `ai_generations`
- `app_settings`

### 不可妥協的邊界

- API keys 不可進 frontend code、localStorage、SQLite 或 plain config files。
- Frontend 不可直接呼叫 AI APIs。
- AI 只能產生通過 whitelist validator 的 JSON Strategy DSL。
- Manual code mode 僅供人類使用；AI 不可使用 code mode。
- Test data 不可用於 generation、tuning、ranking 或 AI prompts。
- Long-running Strategy Discovery 不可跑在 UI thread。
- Tauri migration 期間，`localStorage` 只可保存非敏感 UI preferences。

### Roadmap

Phase A: Tauri Foundation

- 驗證本機 Rust/Tauri prerequisites。
- 補齊 Tauri icons。
- 執行 `cd alpha-factor-forge/src-tauri && cargo check`。
- 啟動 `cargo tauri dev`，確認 SQLite 會在 OS app data 初始化。
- 完成 `backtest_summary` / `trades` persistence。
- 將 PWA UI 移植到 React/Tauri structure，並移除 frontend direct persistence。

Phase B: Discovery And Validation

- Train/Validation/Test split with embargo。
- Gate + Score。
- Benchmarks：Buy & Hold, SMA, RSI, Bollinger, Random Entry。
- 使用 `strategy_hash` + `dataset_hash` 做 duplicate skip。
- Rust backend discovery queue，支援 pause/resume/cancel/checkpoint。
- Tauri event protocol：progress/result/done。
- Results Explorer 只用 Validation ranking，隱藏 Test。
- Lifecycle minimum：`candidate -> validated -> rejected`。

Phase C: Minimal AI Strategy Lab

- AI keys 存入 OS keychain/secure storage。
- Backend AI connection test。
- 僅生成 JSON Strategy DSL。
- 使用 whitelist validator 驗證 DSL。
- AI strategies 進 queue 前必須人工批准。

Phase D: Deferred Automation

- paper live / promoted / quarantined lifecycle。
- Hidden Test one-time reveal flow。
- Clustering and family refinement。
- Meme/low-liquidity risk filters。
- Fully automatic walk-forward。
- Full closed-loop AI automation。

Phase D 明確不屬於第一輪實作範圍。

持續研究計畫（2026-09-16 起）：`docs/plans/active-plan.md` 把 Phase C／D 與 AlphaBTC 承接工作重排為 P00–P22 共 23 個有界 phase（每次一個 phase）。已完成 **P00 契約與相容性預檢**：第一個 AI provider 定為 **Codex／ChatGPT 訂閱**（經本機 `codex app-server`，不轉成 API key；上面 Phase C 的 keychain 路徑保留給其他 provider），runtime／AI／市場契約已凍結（`docs/research-runtime-contract.md`、`docs/ai-provider-contract.md`、`docs/market-contract.md`），可用／阻擋能力登記在 `docs/autonomous-research-capability-registry.md`。**P01 Results Explorer 已完成（2026-09-16）**：可重新開啟已保存的驗證紀錄（Validation 排名、Test 隱藏）、回測摘要與交易明細，缺漏的歷史明細如實呈現。**P02–P03 已完成（2026-09-17）**：runner／DB 層不再依賴 Tauri，桌面以 OS 鎖＋ownership epoch＋heartbeat 持有工作區（第二個宿主會被拒、舊 worker 不能寫入、舊版程式拒開較新 schema），並有 `research-command-v1` 冪等命令 envelope 與跨重啟的持久事件帳本（見 `STRATEGY_DISCOVERY.md` §4）。**P04a 已完成（2026-09-17）**：無介面研究 service `alpha-factor-forge-service`（同一 Cargo package 的第二個 binary；`run` 持有工作區並在 `127.0.0.1` 動態 port 提供 token 保護的 loopback 控制介面，`stop` 讓它把進行中的 run drain 到 checkpoint 再退出，`status` 顯示端點；`--data-dir` 可指定隔離工作區）。**P04b 已完成（2026-09-18）**：桌面啟動時若 service 已持有工作區，會核對其端點後以 connect 模式啟動（探索命令代理給 service、service 的事件轉送到視窗、採用同一個 run）；探索面板的「在背景繼續」會讓桌面停收新工作、等進行中的探索到 checkpoint、釋放工作區、啟動桌面旁的 `alpha-factor-forge-service` 並連上它——之後關閉視窗不會中斷探索；「收回桌面」則停止 service 並收回。**P05 已完成（2026-09-19）**：完整研究歷史——每個探索候選在入隊時凍結假說與輸入／引擎指紋，完成時把完整結果（兩段摘要、全部交易、驗證紀錄）以不可變檔案保存在工作區 `artifacts/`，重跑只覆寫「最新結果」投影、不覆寫舊嘗試；失敗與取消各自帶原因；「研究歷史」面板可查。**P06 已完成（2026-09-20）**：市場資料基礎契約——商品（instrument）與交易日曆改為版本化、不可編輯的紀錄，每次向來源取得資料（包含**被拒絕的**）都保存原件校驗碼與請求範圍，修訂只新增不覆蓋；一份資料要成為研究可讀的 snapshot，必須先通過以交易日曆推導的涵蓋率稽核（缺漏、重複、未對齊、未收盤、非交易日、停牌各自有代碼、範圍與建議動作），未確認公司事件或成本設定的 snapshot 標為 degraded 且不得晉級。這一階段**不連網、不下載任何資料**（下載屬 P07／P09／P10），**既有資料集與回測完全不受影響**：沒有 snapshot 的資料集維持 legacy，照常匯入與回測，只是不能自動取得資格。**P07 已完成（2026-09-20）**：Binance 加密貨幣 adapter——**這是本專案第一次真的去抓市場資料**。`alpha-factor-forge-service fetch --instrument crypto:binance:BTCUSDT --interval 1h --from 2025-01-01 --to 2026-01-01` 會自行決定該抓哪些單位（月封存；該月尚未公布時改抓日封存；再之後的已收盤 bar 由同一交易所的 REST 補），逐檔比對官方公布的 SHA-256、讀取封存內唯一的檔案、保留原件，並把每一次拒絕連同**失敗的原始 bytes** 一起留存。封存自 2025 年起把時間戳由毫秒改成微秒：本 adapter **以整個檔案為單位判定**、同檔混用即拒、無法精確換算即拒（不四捨五入），並把用了哪個單位寫進該檔的來源紀錄。實測結果：BTC／ETH 1h **2025 全年各 8760／8760 根**；2026-09 當月由 19 個日封存＋1 頁 REST 組成（462／463，1 根尚未收盤）；2017-07→09 則如實報出上市前缺少 1132 根並**拒絕該區間**——**不宣稱多年完整**。**P09 Tiingo adapter 已實作，真實帳戶驗收待 token**（見 `docs/market-source-tiingo-v1.md`）。**P10 FinMind／TWSE 台灣 ETF adapter 已完成真實公開來源小範圍驗證**（見 `docs/market-source-tw-etf-v1.md`）。目前 **AI unattended 模式與 paper 帳戶仍未交付**；phase 狀態以 `tasks.md` 為準。

P11 更新（2026-09-22）：`strategy-dsl-v1` 已完成 TS／Rust parity 與嚴格型別、arity、lookback、因果驗證；固定 DSL 只會經驗證過的 `discovery-config-v2` 進 runner，且執行前保存 DSL 與研究 lineage（見 `docs/strategy-dsl-contract.md`）。AI provider／自動 approve 仍待 P15。

P12 更新（2026-10-04，進行中）：研究可行性與試驗帳本。已完成：統計精度預檢（`docs/research-precision-v1.md`）；跨工作區共用、只能追加的試驗帳本，含匯出／匯入、回退偵測與證據快照（`docs/trial-ledger-v1.md`）；Train 內的 walk-forward 與樣本長度預檢（`docs/research-walk-forward-v1.md`）；凍結的研究 campaign 宣告、admission 與撰寫 UI，結果只會是 ELIGIBLE／NOT_ELIGIBLE，**不是確認 PASS**（`docs/research-campaign-declaration-v1.md`）。確認統計 `research-confirmation-statistics-v2` 的**最終驗收已通過**，僅支持已測試的 256／512／1024 bars、係數 0 和 0.3 與宣告的家族／生成器。P13 的統計前置條件已滿足，確認執行仍未實作；native campaign 人工驗收仍待完成。詳細狀態以 `tasks.md` 為準。

### 已知問題與待確認

Legacy PWA：

- RSI panel 在 symbol/interval 變更後偶爾可能未刷新，移植前或移植中需驗證。
- MA period wiring 需確認 chart drawing 是否與 strategy state 一致。
- Bar Replay UI 已存在，但 signal-to-bar alignment 仍需再檢查。
- `manifest.webmanifest` 已存在；Service Worker 尚未實作。
- Optional product features：walk-forward analysis、multi-asset portfolio backtesting、alerts/webhooks。

Tauri 工作站：

- `save_backtest_result`／`get_backtest_results` 已實作：持久化到 `backtest_summary`（依 strategy+dataset+segment upsert）。已通過本機 `cargo check` 與 CI `cargo test`。
- `export_report`（依 result_id 產報告）仍是 stub；實際匯出走 Slice 7-2 的 `save_report`。
- Discovery commands／backend runner 已實作，含 checkpoint、Train／Validation、Gate／Score、benchmarks 與事件；摘要／交易／驗證可保存並由 Results Explorer 讀回。
- DSL 驗證／固定 DSL 執行已完成；AI generation／approve 與通用 secrets commands 仍待 P15。P12 原生 campaign/operator 驗收、P13 confirmation runtime 與 numeric identity 相容性修復仍開放，見 tasks.md。
- App icon 已就位：`icons/icon.png`（另有 `app-icon-source.png` 1254×1254 原圖）。
- Rust/Cargo 已就緒；`cargo check` 與 `cargo tauri dev` 均已通過。

### 驗證指令

Frontend/core baseline:

```bash
cd alpha-factor-forge
npm install
npm test
npm run typecheck
npm run build
```

Native/Tauri baseline:

```bash
cd alpha-factor-forge/src-tauri
cargo check
```

Rust/Tauri prerequisites 與 icons 準備好後再啟動 desktop app：

```bash
cd alpha-factor-forge
cargo tauri dev
```

無介面 service（P04a／P04b；桌面與 service 只能有一方持有工作區鎖，Windows 預設工作區為 `%APPDATA%\com.alphafactorforge.desktop`；桌面在 service 執行中啟動會自動以 connect 模式連上，探索面板的「在背景繼續」會自行啟動桌面旁的 service exe；`AFF_DATA_DIR` 可讓兩個 binary 改用隔離工作區）：

```bash
cd alpha-factor-forge/src-tauri
cargo run --bin alpha-factor-forge-service -- run      # 持有工作區並服務，直到 stop
cargo run --bin alpha-factor-forge-service -- status   # 顯示已發布的端點與是否回應
cargo run --bin alpha-factor-forge-service -- stop     # drain 進行中的 run 到 checkpoint 後退出
# 備份整個工作區到新資料夾；桌面版在「資料集」卡片裡也有同樣的按鈕（程式開著也可以；不要只複製資料庫檔，那會漏掉最近的資料）
cargo run --bin alpha-factor-forge-service -- backup --out <新資料夾>
cargo run --bin alpha-factor-forge-service -- verify-backup --from <備份資料夾>
# 還原到新的或空的資料夾，不覆蓋任何東西；不加 --data-dir 就是預設工作區的位置（例如換新電腦時）
cargo run --bin alpha-factor-forge-service -- restore --from <備份資料夾> [--data-dir <新資料夾>]
# 隔離工作區：加 --data-dir <目錄>；exit code：2 另一宿主持有、3 資料庫較新、4 無 service
```

新版程式第一次開啟舊的工作區時會升級資料庫，之後舊版就打不開它。所以升級前會先在工作區的 `backups/` 存一份副本；存不成就不升級。副本的檔名是升級前的資料庫版本加上時間，只留最近兩份。要換回舊版：

1. 關閉桌面程式與背景 service。
2. 把工作區的 `alphafactorforge.sqlite3`、`alphafactorforge.sqlite3-wal`、`alphafactorforge.sqlite3-shm` **全部**移到別處。後兩個不一定存在，但漏掉它們可能弄壞換回的資料庫。
3. 把副本複製到工作區，改名為 `alphafactorforge.sqlite3`，再開啟舊版程式。

升級之後才新增的策略與結果不在副本裡；試驗次數在另外的帳本，不會減少。副本不能代替備份：它和原來的資料庫在同一顆硬碟上，也不含研究文件。

---

## English

### Overview

AlphaFactorForge began as a Claude Design single-file PWA for crypto market data, strategy backtesting, and paper trading. The product direction is now sharper: **automatically design new indicators and strategy hypotheses, then validate them through reproducible, auditable, anti-overfitting workflows before trusting any result**.

This workspace keeps two layers:

- `AlphaFactorForge.dc.html`: the existing browser-only PWA prototype, used as the UI and behavior reference.
- `alpha-factor-forge/`: the local Tauri v2/React/TypeScript/Rust/SQLite workstation, evolved from the Phase A scaffold with backtest UI, Discovery runner and research service.

Current direction: preserve the useful Web UI concepts, move durable storage, long-running jobs, and security-sensitive operations into Tauri/Rust, use SQLite as the main database, and keep AI/API-key handling in the backend and OS keychain.

### Current Status

> **The single source of truth for current status is the "Current Snapshot" section in the root `tasks.md`.** This section is an overview only; for progress numbers (test counts, slice progress) defer to `tasks.md` so claims never diverge.

- Available now: Binance BTC/ETH download or CSV/JSON candle import, three strategy editing modes, backtest with Holdout, parameter sweeps, equity curve and monthly returns, overfitting risk flags, discovery and research history. The workspace comes back as it was after a restart.
- The original archive `區塊鏈交易策略PWA.zip` has been unpacked and integrated into this workspace.
- The project is a Git repository developed via PRs in `yoyoCadence/AlphaFactorForge`.
- The frontend baseline commands all pass: `npm install` → `npm test` → `npm run typecheck` → `npm run build` (see `tasks.md` for the current test count).
- Native Tauri has been verified locally: Rust/Cargo are set up, `cargo check` and `cargo tauri dev` both pass, and multi-size icons are generated.
- CI runs typecheck (with production npm audit) / test / build / cargo-check (incl. `cargo test`) / minimum-rust / cargo-audit / mock e2e / native-smoke on every PR. See tasks.md for each lane's scope.
- The [2026-07-16 npm audit triage](docs/security-audit-npm.md) cleared five dev-tool findings at that time; that document records current versions, open items and audit policy. **Do not run `npm audit fix --force` for future advisories.**

### Workspace Contents

- `AlphaFactorForge.dc.html`, `Canvas.dc.html`, `support.js`, `manifest.webmanifest`: legacy PWA prototype and runtime files.
- `alpha-factor-forge/`: Tauri desktop workstation; [module map](alpha-factor-forge/TODO.md), [local verification](alpha-factor-forge/PHASE_A_VERIFY.md).
- `STRATEGY_DISCOVERY.md`: Strategy Discovery Engine v3 design with the Tauri Desktop architecture finalized.
- `STRATEGY_GUIDE.md`: strategy editor guide for params, rule blocks, and code mode.
- `HISTORY.md`: handoff summary from previous agent work.
- `CONVERSATION_HISTORY.md`: fuller chronological conversation history.
- `tasks.md`: the single active task board. The former `task.md` has been merged and should not be recreated.
- `AGENTS.md`: collaboration contract and project context for Codex, Claude Code, and humans.
- `screenshots/`, `uploads/`: prototype screenshots and supporting images.

### Architecture

The legacy prototype `AlphaFactorForge.dc.html` is browser-only:

- Canvas candlestick chart with zoom, pan, hover OHLC tooltip, MA/EMA/BB/RSI/VOL overlays, and buy/sell markers.
- Market data fallback across Binance, OKX, and Coinbase.
- Dataset export/import for reproducible frozen datasets.
- Three strategy editor modes: params, rule blocks, and manual JavaScript expression code mode.
- Backtesting with fees, slippage, position sizing, fill mode, long/short/both direction, stop-loss/take-profit, Bar Magnifier, holdout comparison, parameter sweep heatmap, report export, and Bar Replay.
- Browser paper trading simulation.
- Prototype-stage localStorage persistence for strategy and paper-trading state.

The target desktop app is `alpha-factor-forge/`:

- Frontend: Vite, React 18, TypeScript.
- Core logic: pure TypeScript modules under `src/core/*`, with no React/DOM/IO dependency.
- Bridge: the frontend calls the backend through typed `src/tauri-client/*` wrappers.
- Backend: Tauri v2, Rust 1.89+ (the `rust-version` in `alpha-factor-forge/src-tauri/Cargo.toml` is authoritative), `rusqlite` with bundled SQLite.
- Storage: SQLite managed by Rust/Tauri commands.
- Worker: frontend Web Worker only for light interactive backtests, short sweeps, or indicator precompute.
- Heavy jobs: Strategy Discovery belongs in the Rust backend job runner.
- AI: backend-managed keychain/secure storage only; the frontend must never store or read API keys.

SQLite schema source: the ordered MIGRATIONS in `alpha-factor-forge/src-tauri/src/db/mod.rs` and `migrations/` (currently 0001–0010). 0001 defines initial tables, 0002 validation records, 0003 the runner; later migrations append. The trial registry outside workspaces has separate `registry_migrations/`.

- `datasets`
- `candles`
- `strategy_def`
- `backtest_summary`
- `trades`
- `discovery_runs`
- `discovery_jobs`
- `ai_generations`
- `app_settings`

### Non-Negotiable Boundaries

- API keys never go into frontend code, localStorage, SQLite, or plain config files.
- The frontend must not call AI APIs directly.
- AI may only produce validated JSON Strategy DSL.
- Manual code mode is for humans only; AI must never use code mode.
- Test data must not drive generation, tuning, ranking, or AI prompts.
- Long-running Strategy Discovery must not run on the UI thread.
- During the Tauri migration, `localStorage` is acceptable only for non-sensitive UI preferences.

### Roadmap

Phase A: Tauri Foundation

- Verify local Rust/Tauri prerequisites.
- Add required Tauri icons.
- Run `cd alpha-factor-forge/src-tauri && cargo check`.
- Launch `cargo tauri dev` and confirm SQLite initializes in OS app data.
- Complete `backtest_summary` / `trades` persistence.
- Port the PWA UI into the React/Tauri structure without direct frontend persistence.

Phase B: Discovery And Validation

- Train/Validation/Test split with embargo.
- Gate + Score.
- Benchmarks: Buy & Hold, SMA, RSI, Bollinger, Random Entry.
- Duplicate skip via `strategy_hash` + `dataset_hash`.
- Rust backend discovery queue with pause/resume/cancel/checkpoint.
- Tauri event protocol for progress/result/done.
- Results Explorer that ranks Validation only and hides Test.
- Lifecycle minimum: `candidate -> validated -> rejected`.

Phase C: Minimal AI Strategy Lab

- Store AI keys through OS keychain/secure storage.
- Backend AI connection test.
- Generate JSON Strategy DSL only.
- Validate DSL through the whitelist validator.
- Require manual approval before queueing AI strategies.

Phase D: Deferred Automation

- paper live / promoted / quarantined lifecycle.
- Hidden Test one-time reveal flow.
- Clustering and family refinement.
- Meme/low-liquidity risk filters.
- Fully automatic walk-forward.
- Full closed-loop AI automation.

Phase D is explicitly out of the first implementation pass.

Continuous research plan (from 2026-09-16): `docs/plans/active-plan.md` re-sequences Phase C/D and the AlphaBTC transfer work into 23 bounded phases, P00–P22 (one phase per session). **P00, the contract and compatibility precheck, is done**: the first AI provider is the **Codex/ChatGPT subscription** via the local `codex app-server` (never converted to an API key; the keychain path in Phase C above is kept for other providers), the runtime/AI/market contracts are frozen (`docs/research-runtime-contract.md`, `docs/ai-provider-contract.md`, `docs/market-contract.md`), and available/blocked capabilities are recorded in `docs/autonomous-research-capability-registry.md`. **P01 Results Explorer is done (2026-09-16)**: saved validation records (Validation ranking, Test hidden), backtest summaries, and trades can be re-opened, with missing history stated honestly. **P02–P03 are done (2026-09-17)**: the runner and database layer no longer depend on Tauri, the desktop owns its workspace through an OS lock + ownership epoch + heartbeat (a second host is refused, a stale worker cannot write, an older build refuses a newer schema), and the `research-command-v1` idempotent command envelope plus a restart-safe event ledger exist (see `STRATEGY_DISCOVERY.md` §4). **P04a is done (2026-09-17)**: the headless research service `alpha-factor-forge-service` (a second binary of the same Cargo package; `run` owns the workspace and serves a token-protected loopback control API on a `127.0.0.1` port the OS picks, `stop` drains a running run to a checkpoint before it exits, `status` shows the endpoint; `--data-dir` selects an isolated workspace). **P04b is done (2026-09-18)**: a desktop that starts while a service owns the workspace verifies the service's endpoint and starts in connect mode (discovery commands are proxied to the service, its events are forwarded to the window, the same run is adopted); "在背景繼續" in the discovery panel makes the desktop stop taking new work, let the running discovery reach a checkpoint, release the workspace, start `alpha-factor-forge-service` beside itself and connect to it — closing the window no longer interrupts the research; "收回桌面" stops the service and takes the workspace back. **P05 is done (2026-09-19)**: the full research history — every discovery candidate freezes its hypothesis and input/engine fingerprints when it is enqueued and, on completion, keeps its complete result (both summaries, all trades, the validation record) as an immutable file under the workspace's `artifacts/`; a re-run overwrites only the latest-result projection, never an earlier attempt; failures and cancellations each keep their reason; the "研究歷史" panel shows it. **P06 is done (2026-09-20)**: the market data foundation — instruments and session calendars are now versioned, immutable records; every retrieval (including the **rejected** ones) keeps its raw checksum and request scope, and a revision is added beside what it revises rather than overwriting it; a dataset becomes a research-readable snapshot only after a coverage audit derived from its calendar finds nothing blocking (missing, duplicate, unaligned, unclosed, non-trading-day, and halted bars each have a code, a range, and a suggested action), and a snapshot whose corporate actions or cost model are unconfirmed is marked degraded and cannot qualify. This phase **does not reach the network and downloads nothing** (that is P07/P09/P10), and **existing datasets and backtests are completely unaffected**: a dataset without a snapshot stays legacy, imports and backtests exactly as before, and simply cannot acquire new qualification. **P07 is done (2026-09-20)**: the Binance crypto adapter — **the first time this project actually retrieves market data**. `alpha-factor-forge-service fetch --instrument crypto:binance:BTCUSDT --interval 1h --from 2025-01-01 --to 2026-01-01` works out which units a range needs (the monthly archive file; the daily files when that month is not published yet; the same exchange's REST endpoint for the closed bars after that), verifies each file against its published SHA-256, reads the single entry inside it, keeps the raw bytes, and keeps every refusal together with **the bytes that failed**. The archive switched from millisecond to microsecond timestamps in 2025: the unit is resolved **per file**, a file whose own rows disagree is refused, a conversion that would not be exact is refused rather than rounded, and the unit that was used is recorded with that file's provenance. Real results: BTC and ETH 1h for **all of 2025, 8760/8760 bars each**; September 2026 assembled from 19 daily archives plus one REST page (462/463, one bar not closed yet); 2017-07→09 honestly reports 1132 bars missing before the listing and **refuses that range** — **no claim of multi-year completeness**. **P09 Tiingo ingestion is implemented; authenticated live acceptance awaits the operator token** (`docs/market-source-tiingo-v1.md`). **P10 FinMind/TWSE Taiwan ETF ingestion is complete with a bounded real-source smoke** (`docs/market-source-tw-etf-v1.md`). **AI unattended mode and paper accounts are not delivered yet**; phase status lives in `tasks.md`.

P11 update (2026-09-22): `strategy-dsl-v1` now has TypeScript/Rust parity plus strict type, arity, lookback, and causality validation. A fixed DSL reaches the runner only through validated `discovery-config-v2`, with its DSL and research lineage persisted before execution (`docs/strategy-dsl-contract.md`). The AI provider and approval flow remain P15.

P12 update (2026-10-04, in progress): research feasibility and the trial ledger. Done: the statistical precision precheck (`docs/research-precision-v1.md`); a shared, append-only trial ledger across workspaces with export/import, rollback detection and an evidence snapshot (`docs/trial-ledger-v1.md`); walk-forward inside Train with sample-length feasibility (`docs/research-walk-forward-v1.md`); frozen research campaign declarations, admission and an authoring UI whose outcome is only ELIGIBLE/NOT_ELIGIBLE, **never a confirmation PASS** (`docs/research-campaign-declaration-v1.md`). The confirmation statistic `research-confirmation-statistics-v2` passed **final acceptance**, only for the tested 256/512/1024-bar lengths, coefficients 0 and 0.3, and the declared family/generator. P13 calibration is satisfied; runtime confirmation and native campaign acceptance remain unfinished. `tasks.md` is authoritative for status.

### Known Issues And Open Questions

Legacy PWA:

- RSI panel may occasionally fail to refresh after symbol/interval changes.
- MA period wiring should be verified in chart drawing against strategy state.
- Bar Replay UI exists, but signal-to-bar alignment needs another pass.
- `manifest.webmanifest` exists; Service Worker is not implemented.
- Optional product features: walk-forward analysis, multi-asset portfolio backtesting, alerts/webhooks.

Tauri workstation:

- `save_backtest_result` / `get_backtest_results` are implemented: they persist to `backtest_summary` (upsert on strategy+dataset+segment). Verified via local `cargo check` and CI `cargo test`.
- `export_report` (render-by-result_id) is still a stub; actual export goes through the Slice 7-2 `save_report` command.
- Discovery commands/backend runner implement checkpointing, Train/Validation, Gate/Score, benchmarks and events. Summaries/trades/validation records persist and can be re-opened in Results Explorer.
- DSL validation/fixed DSL execution exist; AI generation/approval and generic secrets commands await P15. P12 native campaign/operator acceptance, P13 confirmation runtime and numeric identity compatibility repair remain open in tasks.md.
- App icon is in place: `icons/icon.png` (plus `app-icon-source.png`, 1254×1254 source).
- Rust/Cargo are set up; `cargo check` and `cargo tauri dev` both pass.

### Verification

Frontend/core baseline:

```bash
cd alpha-factor-forge
npm install
npm test
npm run typecheck
npm run build
```

Native/Tauri baseline:

```bash
cd alpha-factor-forge/src-tauri
cargo check
```

Run the desktop app only after Rust/Tauri prerequisites and icons are ready:

```bash
cd alpha-factor-forge
cargo tauri dev
```

---

## 日本語

### 概要

AlphaFactorForge は、もともと Claude Design で作られた暗号資産マーケットデータ、戦略バックテスト、paper trading 用の単一ファイル PWA から始まりました。現在のプロダクト方針はより明確です。**新しいインジケーターと戦略仮説を自動生成し、結果を信頼する前に、再現可能で監査しやすく、過剰最適化を避ける検証フローに通すこと**が中心です。

このワークスペースには 2 つの層があります。

- `AlphaFactorForge.dc.html`：既存の browser-only PWA prototype。UI と挙動の参照元です。
- `alpha-factor-forge/`：Tauri v2 + React + TypeScript + Rust + SQLite のローカル workstation。Phase A scaffold から UI、Discovery runner、research service へ実装が進んでいます。

現在の方向性：既存 Web UI の良い部分を残しつつ、永続データ、長時間ジョブ、セキュリティ上重要な処理を Tauri/Rust に移します。SQLite を主要データベースとし、AI/API key は backend と OS keychain で管理します。

### 現在の状態

> **現在の状態の唯一の情報源はルートの `tasks.md`「Current Snapshot」です。** 本節は概要のみで、数値的な進捗（テスト数・slice 進捗）は `tasks.md` を参照してください。

- 現在使える機能：Binance BTC／ETH のダウンロードまたは CSV／JSON の読み込み、3 種類の戦略編集モード、バックテストと Holdout、パラメータスイープ、資産曲線と月次リターン、過剰適合の警告、戦略探索と研究履歴。再起動後も画面の設定は元に戻ります。
- 元のアーカイブ `區塊鏈交易策略PWA.zip` は解凍され、このワークスペースに統合済みです。
- Git repository として `yoyoCadence/AlphaFactorForge` で PR ベースに開発中です。
- Frontend baseline コマンドはすべて通過：`npm install` → `npm test` → `npm run typecheck` → `npm run build`（テスト数は `tasks.md` 参照）。
- Native Tauri はローカル検証済み：Rust/Cargo 準備済み、`cargo check` と `cargo tauri dev` が通り、マルチサイズ icon も生成済みです。
- CI は各 PR で typecheck（production npm audit 含む）/ test / build / cargo-check（`cargo test` 含む）/ minimum-rust / cargo-audit / mock e2e / native-smoke を実行します。各 lane の範囲は tasks.md を参照してください。
- [2026-07-16 の npm audit 調査](docs/security-audit-npm.md)は当時の dev-tool findings 5 件を解消しました。現在のバージョン、未修正項目、audit 方針は同文書が正です。**`npm audit fix --force` は実行しないでください**。

### ワークスペース内容

- `AlphaFactorForge.dc.html`, `Canvas.dc.html`, `support.js`, `manifest.webmanifest`：legacy PWA prototype と runtime files。
- `alpha-factor-forge/`：Tauri desktop workstation。[モジュール対応表](alpha-factor-forge/TODO.md)、[ローカル検証](alpha-factor-forge/PHASE_A_VERIFY.md)。
- `STRATEGY_DISCOVERY.md`：Strategy Discovery Engine v3 設計。Tauri Desktop architecture は確定済みです。
- `STRATEGY_GUIDE.md`：params、rule blocks、code mode を含む strategy editor guide。
- `HISTORY.md`：以前の agent 作業の handoff summary。
- `CONVERSATION_HISTORY.md`：より完全な会話履歴。
- `tasks.md`：唯一の active task board。旧 `task.md` は統合済みで、再作成しないでください。
- `AGENTS.md`：Codex、Claude Code、人間の contributor 向け協業ルールと project context。
- `screenshots/`, `uploads/`：prototype screenshots と supporting images。

### アーキテクチャ

Legacy prototype `AlphaFactorForge.dc.html` は browser-only です。

- Canvas candlestick chart：zoom、pan、hover OHLC tooltip、MA/EMA/BB/RSI/VOL overlays、buy/sell markers。
- Binance、OKX、Coinbase の market data fallback。
- 再現可能な frozen dataset の export/import。
- 3 つの strategy editor modes：params、rule blocks、manual JavaScript expression code mode。
- Fees、slippage、position sizing、fill mode、long/short/both、stop-loss/take-profit、Bar Magnifier、holdout comparison、parameter sweep heatmap、report export、Bar Replay に対応した backtesting。
- Browser 上の paper trading simulation。
- Prototype 段階では localStorage に strategy / paper state を保存。

Target desktop app は `alpha-factor-forge/` です。

- Frontend：Vite, React 18, TypeScript。
- Core logic：`src/core/*` 配下の pure TypeScript modules。React/DOM/IO に依存しません。
- Bridge：frontend は typed `src/tauri-client/*` wrappers を通して backend を呼びます。
- Backend：Tauri v2, Rust 1.89+（`alpha-factor-forge/src-tauri/Cargo.toml` の `rust-version` が正）, bundled SQLite 付き `rusqlite`。
- Storage：SQLite は Rust/Tauri commands が管理します。
- Worker：frontend Web Worker は軽量な interactive backtests、short sweeps、indicator precompute のみに使用します。
- Heavy jobs：Strategy Discovery は Rust backend job runner で実行します。
- AI：keychain/secure storage は backend 管理のみ。frontend は API keys を保存・閲覧してはいけません。

SQLite schema は `alpha-factor-forge/src-tauri/src/db/mod.rs` の有序 MIGRATIONS と `migrations/`（現在 0001–0010）が正です。0001 は初期表、0002 は validation、0003 は runner、以降は追記です。workspace 外の trial registry は独立した `registry_migrations/` を使います。

- `datasets`
- `candles`
- `strategy_def`
- `backtest_summary`
- `trades`
- `discovery_runs`
- `discovery_jobs`
- `ai_generations`
- `app_settings`

### 譲れない境界

- API keys は frontend code、localStorage、SQLite、plain config files に置かない。
- Frontend は AI APIs を直接呼ばない。
- AI は whitelist validator を通過する JSON Strategy DSL のみ生成できる。
- Manual code mode は人間専用。AI は code mode を使わない。
- Test data は generation、tuning、ranking、AI prompts に使わない。
- Long-running Strategy Discovery は UI thread で実行しない。
- Tauri migration 中の `localStorage` は、非センシティブな UI preferences のみに限定する。

### Roadmap

Phase A: Tauri Foundation

- ローカル Rust/Tauri prerequisites を確認する。
- 必要な Tauri icons を追加する。
- `cd alpha-factor-forge/src-tauri && cargo check` を実行する。
- `cargo tauri dev` を起動し、SQLite が OS app data に初期化されることを確認する。
- `backtest_summary` / `trades` persistence を完成させる。
- PWA UI を React/Tauri structure に移植し、frontend direct persistence をなくす。

Phase B: Discovery And Validation

- Embargo 付き Train/Validation/Test split。
- Gate + Score。
- Benchmarks：Buy & Hold, SMA, RSI, Bollinger, Random Entry。
- `strategy_hash` + `dataset_hash` による duplicate skip。
- Pause/resume/cancel/checkpoint 対応の Rust backend discovery queue。
- Progress/result/done 用 Tauri event protocol。
- Validation のみで ranking し、Test を隠す Results Explorer。
- 最小 lifecycle：`candidate -> validated -> rejected`。

Phase C: Minimal AI Strategy Lab

- AI keys を OS keychain/secure storage に保存する。
- Backend AI connection test。
- JSON Strategy DSL のみ生成する。
- Whitelist validator で DSL を検証する。
- AI strategies を queue に入れる前に manual approval を必須にする。

Phase D: Deferred Automation

- paper live / promoted / quarantined lifecycle。
- Hidden Test one-time reveal flow。
- Clustering and family refinement。
- Meme/low-liquidity risk filters。
- Fully automatic walk-forward。
- Full closed-loop AI automation。

Phase D は最初の実装範囲には含めません。

継続研究計画（2026-09-16 以降）：`docs/plans/active-plan.md` は Phase C／D と AlphaBTC 移管作業を P00–P22 の 23 の有界フェーズに再編します（1 セッション 1 フェーズ）。**P00 契約・互換性事前確認は完了**：最初の AI プロバイダはローカル `codex app-server` 経由の **Codex／ChatGPT サブスクリプション**（API key へは変換しない。上記 Phase C の keychain 経路は他プロバイダ用に保持）、runtime／AI／市場契約を凍結（`docs/research-runtime-contract.md`、`docs/ai-provider-contract.md`、`docs/market-contract.md`）、利用可能／ブロック中の能力は `docs/autonomous-research-capability-registry.md` に記録。**P01 Results Explorer は完了（2026-09-16）**：保存済みの検証記録（Validation 順位、Test は非表示）、バックテスト要約、約定明細を再び開けます。欠けた履歴はそのまま明示します。**P02–P03 は完了（2026-09-17）**：runner／DB 層は Tauri に依存せず、デスクトップは OS ロック＋ownership epoch＋heartbeat でワークスペースを保持します（第二のホストは拒否、古い worker は書き込めず、古いビルドは新しい schema を開きません）。`research-command-v1` の冪等コマンド envelope と再起動をまたぐイベント台帳もあります（`STRATEGY_DISCOVERY.md` §4）。**P04a は完了（2026-09-17）**：ヘッドレス研究サービス `alpha-factor-forge-service`（同じ Cargo package の第二バイナリ。`run` はワークスペースを保持し、OS が選ぶ `127.0.0.1` ポートで token 保護の loopback 制御 API を提供、`stop` は実行中の run を checkpoint まで drain してから終了、`status` はエンドポイントを表示。`--data-dir` で隔離ワークスペースを指定可）。**P04b は完了（2026-09-18）**：サービスがワークスペースを保持している状態でデスクトップを起動すると、エンドポイントを検証して connect モードで起動します（探索コマンドはサービスへ中継、サービスのイベントはウィンドウへ転送、同じ run を引き継ぎ）。探索パネルの「在背景繼續」は、新規作業の受付停止 → 実行中の探索の checkpoint 到達待ち → ワークスペース解放 → デスクトップ隣の `alpha-factor-forge-service` 起動 → 接続を行い、以後ウィンドウを閉じても探索は中断しません。「收回桌面」はサービスを停止して取り戻します。**P05 は完了（2026-09-19）**：完全な研究履歴——各探索候補はキュー投入時に仮説と入力／エンジンの指紋を凍結し、完了時に完全な結果（両セグメントの要約、全約定、検証記録）をワークスペースの `artifacts/` に不変ファイルとして保存します。再実行は「最新結果」の投影だけを上書きし、過去の試行は書き換えません。失敗・取消はそれぞれ理由を保持し、「研究歷史」パネルで参照できます。**P06 は完了（2026-09-20）**：市場データ基盤——銘柄（instrument）と取引カレンダーはバージョン管理された不変レコードになり、取得のたびに（**却下されたものも含めて**）原本のチェックサムとリクエスト範囲を保存し、改訂は上書きではなく追記します。データがリサーチから読める snapshot になるには、カレンダーから導いたカバレッジ監査（欠損・重複・グリッド不一致・未確定・非取引日・売買停止にそれぞれコード、範囲、推奨アクション）でブロッキングが無いことが条件です。コーポレートアクションやコスト設定が未確認の snapshot は degraded となり昇格できません。本フェーズは**ネットワークに接続せず、何もダウンロードしません**（取得は P07／P09／P10）。**既存のデータセットとバックテストには一切影響しません**：snapshot の無いデータセットは legacy のまま、これまで通り取り込み・バックテストでき、ただ自動で資格を得られないだけです。**P07 は完了（2026-09-20）**：Binance 暗号資産アダプタ——**本プロジェクトが実際に市場データを取得した最初のフェーズ**です。`alpha-factor-forge-service fetch --instrument crypto:binance:BTCUSDT --interval 1h --from 2025-01-01 --to 2026-01-01` が必要な単位を自分で決めます（月次アーカイブ、その月が未公開なら日次アーカイブ、その先の確定済みバーは同一取引所の REST）。各ファイルは公開された SHA-256 と照合し、アーカイブ内の唯一のエントリを読み、原本を保存し、**失敗したバイト列ごと**すべての却下を残します。アーカイブは 2025 年からタイムスタンプをミリ秒→マイクロ秒に変更しました：単位は**ファイル単位で**判定し、同一ファイル内で混在すれば却下、正確に変換できなければ（丸めずに）却下し、使用した単位をそのファイルの来歴に記録します。実測：BTC／ETH 1h の **2025 年通年で各 8760／8760 本**、2026 年 9 月は日次 19 本＋REST 1 ページで構成（462／463、1 本は未確定）、2017-07→09 は上場前の 1132 本欠損をそのまま報告し**その範囲を拒否**——**複数年の完全性は主張しません**。**P09 Tiingo アダプタは実装済み、実アカウント検証は token 設定待ち**（`docs/market-source-tiingo-v1.md`）。**P10 FinMind／TWSE 台湾 ETF アダプタは実公開ソースの限定 smoke を含め完了**（`docs/market-source-tw-etf-v1.md`）。**AI 無人モードと paper 口座はまだ未提供**。フェーズ状況は `tasks.md` が正です。

P11 更新（2026-09-22）：`strategy-dsl-v1` は TypeScript／Rust parity と厳格な type・arity・lookback・causality 検証を備えます。固定 DSL は検証済み `discovery-config-v2` のみから runner に入り、実行前に DSL と research lineage を保存します（`docs/strategy-dsl-contract.md`）。AI provider／approve は P15 のままです。

P12 更新（2026-10-04、進行中）：研究の実現可能性と試行台帳。完了：統計精度の事前確認（`docs/research-precision-v1.md`）、ワークスペース間で共有する追記専用の試行台帳（エクスポート／インポート、ロールバック検出、証拠スナップショット。`docs/trial-ledger-v1.md`）、Train 内の walk-forward とサンプル長の事前確認（`docs/research-walk-forward-v1.md`）、凍結された研究 campaign 宣言・admission・作成 UI（結果は ELIGIBLE／NOT_ELIGIBLE のみで、**確認 PASS ではありません**。`docs/research-campaign-declaration-v1.md`）。確認統計 `research-confirmation-statistics-v2` は**最終検証に合格**しました。対応範囲は検証した 256／512／1024 bars、係数 0 と 0.3、宣言された生成器と family のみです。P13 の統計前提は満たされましたが、確認の実行と native campaign の手動検証は未完了です。状況は `tasks.md` が正です。

### 既知の問題と確認事項

Legacy PWA：

- Symbol/interval 変更後、RSI panel が更新されない場合があるため確認が必要です。
- MA period wiring が chart drawing と strategy state に対して正しいか確認が必要です。
- Bar Replay UI は存在しますが、signal-to-bar alignment は再確認が必要です。
- `manifest.webmanifest` はありますが、Service Worker は未実装です。
- Optional product features：walk-forward analysis、multi-asset portfolio backtesting、alerts/webhooks。

Tauri workstation：

- `save_backtest_result` / `get_backtest_results` は実装済みです：`backtest_summary` に永続化します（strategy+dataset+segment で upsert）。ローカル `cargo check` と CI `cargo test` で検証済みです。
- `export_report`（result_id からのレポート生成）は依然 stub です。実際のエクスポートは Slice 7-2 の `save_report` を使います。
- Discovery commands/backend runner は checkpoint、Train/Validation、Gate/Score、benchmarks、イベントを実装済みです。摘要・trades・validation records は保存して Results Explorer で再読できます。
- DSL 検証・固定 DSL 実行は提供済みですが、AI generation/approve と汎用 secrets commands は P15 待ちです。P12 native campaign/operator 検証、P13 confirmation runtime、numeric identity 互換修正は tasks.md で未完了です。
- App icon は配置済みです：`icons/icon.png`（`app-icon-source.png` 1254×1254 原図あり）。
- Rust/Cargo は準備済みで、`cargo check` と `cargo tauri dev` は通過します。

### 検証コマンド

Frontend/core baseline:

```bash
cd alpha-factor-forge
npm install
npm test
npm run typecheck
npm run build
```

Native/Tauri baseline:

```bash
cd alpha-factor-forge/src-tauri
cargo check
```

Rust/Tauri prerequisites と icons の準備後に desktop app を起動してください。

```bash
cd alpha-factor-forge
cargo tauri dev
```
