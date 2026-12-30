# Handoff: 跨市場短期交易機會研究（弱勢資產反轉與突破）v1

Date: 2026-12-21 (Asia/Taipei)
Repo: yoyoCadence/AlphaFactorForge
Branch: docs/tactical-alpha-research-2026-12-21
Status: **Exploratory Research / 未獨立重現、未確認、不可用作實盤資格**
Origin: 2026-12-21 ChatGPT 投資研究對話（技術指標、長期輸家與短期交易）

## Summary

問題並非「哪個資產會是十年後的贏家」，而是「即使資產長期貶值，能否在當時可知的候選池中，識別 5–30 個交易日內具有正期望值的交易，並在同等現金流及可比較風險下超越 ETF 定投？」 原始討論由日線波浪、黃金分割、MA 扣抵值及 RSV 歸零訊號展開。使用歷史名單而非今日市值贏家，降低選股偏誤；同時保留失敗案例與反例。不能據此認定已消除存活者偏誤。

最重要的觀察：部分長期輸家在固定波段交易規則下確實出現獲利，然而共用資金池的弱勢反轉策略雖在五年定投比較中勝過 QQQ，對 XLM 的單次極端行情高度敏感，在 2021–2022 和 2026 年初又落後。**研究假說有探索價值，但未證實存在穩定可交易的 alpha。** 不應憑本次研究增加實盤部位、部署自動交易或調整長期核心配置。

## Required Action / Decision

1. 保留這份手動研究的假說、規則、原始結果摘要與負面證據；不可把本文件轉成已通過的 validation record、confirmation PASS、registry admission 或可部署策略。
2. 後續若明確啟動研究任務，先凍結策略、資料、候選池與成本契約，再以 AlphaFactorForge 現有 Strategy DSL、研究歷史及版本化契約獨立重現。現有 DSL 是否可表達跨資產資金共用、歷史名單與波段錨點，必須先驗證；不應假設已支援或為本 handoff 擅自更改架構。
3. 擴大歷史時點候選池、保留下架與失敗樣本；等重現、統計確認、封存 test 和必要的 paper 驗證後，才判斷是否存在實務研究價值。
4. 此次僅保存知識，不開啟新開發工作。Morrow 等其他 repo 不需更新或重啟；若未來發現真正需要事件驅動、鏈上或即時監控能力，再對其價值與維護成本另行評估。

## Review Notes

### 1. Hypothesis & alternative explanations

- H1：弱勢資產仍可能有短期反轉／趨勢交易機會，交易價值不必等於長期基本面價值。
- H2：相對純超跌買入，價格突破及已發生的趨勢確認可能具備更佳的報酬不對稱性。
- H3：跨標的共用資金池有機會減少資金被單一標的長期閒置的情況，但集中配置及高週轉可能增加回撤與成本。
- Null / 反例：所見收益可能是 beta、波動風險、單一極端行情、選擇偏誤、多次嘗試、執行假設或倖存資料造成，並非具預測力的訊號。ETF 定投是機會成本，不是完美的同風險對照。

### 2. Dataset / historical universe

| 市場 | 規則與歷史來源 | 原始測試窗口 |
|---|---|---|
| Crypto | 2020-12-27 CoinMarketCap 歷史市值前 20；排除穩定幣 USDT/USDC、包裝 WBTC，因缺可靠價格排除 LEO；實際 16 種（見下） | 2021-01-04–2025-12-31；另看分段以及 2026-01-01–2026-05-23 |
| US | 2020 年末 DJIA 歷史成分中可取得連續資料的 18/30 檔（不是完整指數成分） | 2021-01-04–2022-11-28 |
| TW | 2016-12-02 公布的臺灣中型100指數候補名單 10 檔（非當時全市場） | 2017-01-03–2020-12-31 |

Crypto: BTC, ETH, XRP, LTC, BCH, BNB, LINK, ADA, DOT, XLM, BSV, XMR, EOS, XEM, TRX, XTZ.

US: AAPL, BA, CVX, CSCO, KO, GS, HD, INTC, JNJ, JPM, MCD, MSFT, CRM, UNH, V, WBA, WMT, DIS.

TW: 大成(1210)、國票金(2889)、美律(2439)、超豐(2441)、東和鋼鐵(2006)、中石化(1314)、大榮(2608)、神基(3005)、文曄(3036)、億光(2393)。台股計算對齊共同交易日（研究中為 970 日，0050 基準為 972 日），原始未還原價格，未加回股息。

Sources / provenance (先前對話使用公開資料，以下是重現線索，並非本次 commit 新下載的 frozen snapshots)：

- 歷史市值名單：[CoinMarketCap 2020-12-27](https://coinmarketcap.com/historical/20201227/)。
- Crypto 每日價格：Coin Metrics 開放資料 [coinmetrics/data/csv](https://github.com/coinmetrics/data/tree/master/csv)，每幣 CSV 的 PriceUSD 與美元現貨成交量；[PriceUSD 指標定義](https://coverage.coinmetrics.io/asset-metrics/PriceUSD)，UTC 日終參考價。並非特定交易所可成交 OHLC。
- US 股價：公開鏡像 [bskstockalert/data](https://github.com/bskstockalert/data) 的 ticker CSV，使用 Adj Close；High/Low 按 Adj Close / Close 乘數調整，忽略資料內預算的指標。
- 美國歷史指數背景：[SEC 2020-12 DJIA 連結文件](https://www.sec.gov/Archives/edgar/data/1419828/000156459020058081/gs-424b2.htm)。
- ETF QQQ/SPY：[manisahni/marketdata daily_adjclose.csv](https://github.com/manisahni/marketdata/blob/main/daily_adjclose.csv)（第三方 yfinance 調整收盤鏡像，須以獨立來源核對）。
- Taiwan 歷史名單：[臺灣指數公司 2016-12-02 正式公告](https://taiwanindex.com.tw/news/31)；價量：[taiwanan/TW_Stock_Exchange_Crawler/tse_trading_raw_data](https://github.com/taiwanan/TW_Stock_Exchange_Crawler/tree/master/tse_trading_raw_data)（TWSE 原始歷史行情第三方鏡像）。
- 台股成本背景：[臺灣證券交易所投資指南](https://accessibility.twse.com.tw/zh/about/company/guide.html)。
- EOS 2025 改名及 1:1 代幣交換：[Binance 公告](https://www.binance.com/en/support/announcement/detail/f5a19fab8c5d4078a1235a17f542dfc5)。未完整串接新舊代幣；後段 legacy EOS 成交量／價格及該標的長期報酬不得視為完整經濟收益。

2022-01-02 歷史市值前 20（含 Terra 舊 LUNA）也曾調查，但數個關鍵資產的可靠長期價格資料缺失，**未完成該 cohort**；不可宣稱已涵蓋 LUNA 崩盤或全市場下架風險。2017 年 cohort 亦未完成。這兩個缺口必須保留；缺資料不能視為零風險或零報酬。

### 3. Strategy definitions — historical prototype, not validated DSL

均使用日線。訊號日收盤後才可知，次一可交易日參考收盤成交，持倉期間每日市價；原始測試為 long-only、無槓桿，閒置現金收益 0。Crypto 單邊費用 0.2%（壓力 0.5%）；US 0.1%（單邊）；TW 買入 0.1425%、賣出 0.4425%（含 0.3% 證交稅），未計最低手續費。佣金是假設而非個人券商實績。Crypto 20 日的平均美元現貨成交額至少 1M 才可新進場，跌破門檻退出；不等於可在任一特定交易所成交。停損是訊號、非保證成交價；沒有 intraday fills。

定義：MA20 向上等價於當日收盤高於 20 個觀測日前的收盤；MA100 以含訊號日的過去 100 收盤均值。高低點突破的回看窗排除當日，防止把當日高點混入門檻。股票 RSV(9) = 100 × (C - 9 日最低 Low) / (9 日最高 High - 9 日最低 Low)；Crypto 因只有每日 reference close，改用 9 日收盤區間 **proxy**，不是實際 OHLC RSV。區間為零設為中性。日數以各自觀測交易日計，crypto 為日曆日。

| ID | Entry | Exit |
|---|---|---|
| A: rsv | RSV <=5；近 20 日含當日收盤高點回撤至少 crypto 10%、股票 5% | RSV >=80；或持有 10 日上限；或訊號價低於入場價 15%（crypto）/8%（股票） |
| B: fib | 前 60 日區間低點先於高點，波段幅度 >=20%（crypto）/10%（股票）；自高點回撤 50%–78.6%；RSV <=20；收盤 > MA100 且 MA20 向上 | RSV >=80、15 日上限、或同 A 停損 |
| C: break20 | 收盤突破前 20 日最高收盤且收盤 > MA100、MA20 向上 | 跌破前 10 日最低收盤或 MA100，或 20 日上限 |
| D: break55 | 同 C 但突破前 55 日最高收盤 | 跌破前 20 日最低收盤或 MA100；無固定持有上限 |
| E: trend | 收盤 > MA100 且 MA20 向上 | 任一趨勢條件失效 |
| F: weak20 | C 加入 180 日過往報酬為負 | 同 C |
| G: weak55 / weakRSV | 分別 D 或 A 加入 180 日過往報酬為負 | 原策略退場 |

A–G 預設為每資產獨立資金 sleeve，初始等權、不定期重新平衡；買入持有也初始等權不再平衡。策略 G 為探索變體，尚非正式候選。

共用資金池（主要 F 與 C 變種）：最多 5 檔持倉；先處理退出，再在有空位且符合條件者依前 20 日漲幅降序選取，單筆預算最多當時 NAV / 5 與手邊現金較小者；不強制持倉再平衡、不槓桿。退出後可再入場，無額外冷卻。此投組規則和獨立 sleeves 不是同一套資金使用率，勿混淆。
另試每週取前 3 名的相對動能輪動（20 日漲幅、選擇性要求 MA100/MA20 趨勢）；週初在前一日訊號後調整為每檔 1/3，未滿保留現金，依權重周轉扣費。

### 4. Interpretation and reporting conventions

- 單筆本金累計收益及 CAGR：一開始投入初始資金、本金複利；MDD 以該每日 NAV 峰值至谷值算。期末持倉依價格評價，未額外假設強制平倉。
- 定投累計收益：每月首個可用觀測日，以策略 NAV 購入等額單位，以期末價值／總投入 − 1 計算；不是 CAGR 或 XIRR。所有定投策略採相同投入頻率與本金；原型未對每次新增資金獨立重算額外摩擦成本，股市基準未估券商費。
- 不含外匯、個人稅負、現金利息、實際成交深度／完整滑價、停牌／下架／代幣遷移及台股權息調整；跨市場績效不可直接宣稱同風險美元總報酬。
- 以下是先前對話的實際原型計算摘要（四捨五入）；**未在 AlphaFactorForge 原生引擎核對、未凍結資料雜湊或程式版本、不是正式樣本外證明**。分段重新從空倉開始，與同一資金路徑切割不同。

### 5. Exploratory results — preserve wins and failures

#### Crypto 2021-01-04–2025-12-31 (60 monthly contributions)

| Strategy | CAGR | MDD | DCA cumulative return |
|---|---:|---:|---:|
| Equal initial buy and hold | 27.3% | -78.7% | +77.2% |
| QQQ | 15.4% | -35.1% | +63.6% |
| SPY | 14.7% | -24.5% | +51.4% |
| A | -0.8% | -52.5% | +2.2% |
| B | 3.0% | -12.6% | +11.5% |
| C | 24.5% | -41.4% | +64.0% |
| D | 29.5% | -37.3% | +58.6% |
| E | 31.3% | -37.8% | +58.6% |
| F independent sleeves | 5.7% | -34.8% | +42.1% |
| G weak55 independent sleeves | 4.4% | -30.5% | +19.3% |
| G weakRSV independent sleeves | 1.4% | -46.5% | +5.2% |
| Weekly top3 momentum + trend | 9.0% | -85.7% | -10.1% |
| Weekly top3 relative momentum only | -1.8% | -92.6% | -12.8% |

C 597 trades, win rate 36.7%, mean duration 11.1 days; D 269 trades, win rate 37.2%, mean 28.2 days; A 1362 trades, win rate 54.8%, mean 7.1 days。較高勝率不保證較高複利。單邊成本 0.5% 時 C 定投只剩 +45.9%，D +50.0%，E +26.3%，A -16.1%；這些皆落後 QQQ。

Long-term losers（事後診斷組，**不是事前選股條件**；單筆初始資金五年累計報酬）：

| Asset | Hold | C | D | E |
|---|---:|---:|---:|---:|
| DOT | -81% | +69% | +104% | +281% |
| XTZ | -79% | +5% | +265% | +127% |
| XEM | -99% | +10% | -42% | -68% |
| LINK | -10% | +10% | -23% | -34% |
| LTC | -50% | -85% | -82% | -81% |
| BSV | -90% | -83% | -88% | -95% |

#### 共用資金池 Crypto (same full window)

| Strategy | CAGR | MDD | DCA cumulative | Exposure | Trades | Win rate | Mean days |
|---|---:|---:|---:|---:|---:|---:|---:|
| F weak20 | 10.7% | -58.9% | +86.9% | 19.3% | 168 | 36.3% | 10.3 |
| C all-strength break20 | 33.5% | -64.7% | +86.7% | 44.2% | 361 | 37.1% | 11.1 |
| QQQ | 15.4% | -35.1% | +63.6% | 100% | — | — | — |

F 平均獲利交易 +22.2%、平均虧損交易 -7.8%、單筆報酬簡單平均 +3.12%；低勝率與極端右尾同時存在。平均使用率 19.3% 並不表示風險可直接按該比例放大。DCA 優勢與初始本金 CAGR 不一致，表示現金流時點及市場 regime 重要。

| F robustness | F DCA cumulative | QQQ 同期 |
|---|---:|---:|
| 2021–2022 reset | -38.8% | -18.7% |
| 2023–2025 reset | +98.9% | +45.5% |
| 2026-01-01–2026-05-23 reset | -3.7% | +15.9% |
| 全期排除 BNB（事後 stress） | +83.4% | +63.6% |
| 全期單邊費升至 0.5% | +70.1% | +63.6% |
| 全期排除 XLM（事後 stress） | +30.6% | +63.6% |
| 2023–2025 排除 XLM（事後 stress） | +42.6% | +45.5% |

XLM 在 2024-11-07–2024-11-27 一筆 20 日交易約 +372.1%（原型參考價及費用模型）。剔除 XLM 後超額收益消失；此 leave-one-asset-out 是事後敏感度，不代表事前排除 XLM 合理。2026 年初負面結果不得刪除。全期 F 單筆本金 CAGR 低於 QQQ、MDD 較深；不能只靠定投 +86.9% 宣稱策略已勝過 ETF。

#### US 18/30 partial DJIA cohort (2021-01-04–2022-11-28, 23 monthly contributions)

| Strategy | Lump-sum cumulative | MDD | DCA cumulative |
|---|---:|---:|---:|
| QQQ | -7.7% | -35.1% | -14.4% |
| SPY | +10.0% | -24.5% | -3.5% |
| A (true OHLC RSV) | +7.6% | -7.2% | +3.4% |
| C shared pool | +8.2% | -13.8% | +4.1% |
| F shared pool | +6.2% | -9.2% | +2.6% |

短期窗口包含 2022 熊市，不證明跨完整牛熊循環長期超額。B 組合僅 7 筆已完成交易，即使勝率看似高也無足夠統計支持。

#### Taiwan 10 historical mid-cap candidate stocks (2017–2020, 48 monthly contributions)

| Strategy | CAGR | MDD | DCA cumulative |
|---|---:|---:|---:|
| 0050 price-only | 14.2% | -30.5% | +46.5% |
| Ten-stock initial equal weight hold | 6.6% | -29.5% | +17.2% |
| A | 0.4% | -15.6% | +1.2% |
| B | -0.5% | -3.8% | -0.8% |
| C | -4.7% | -25.3% | -10.4% |
| D | -1.4% | -15.9% | +0.2% |
| E | -3.3% | -26.2% | -3.2% |
| F shared pool | -3.3% | -16.1% | -7.2% |
| C shared pool | -8.9% | -42.0% | -19.2% |

受測策略皆未超過 0050；比較為同市場原始價格，不是含息、可完全成交的總報酬比較。

#### 獨立 RSV 事件研究：是否支持「RSV 歸零買勝率 80–90%」？

訊號後次日買入、固定持有 5 或 10 日，費用扣除，同資產避免密集重疊（採訊號後跳過後續 10 觀測日）。不是 A 的動態退場規則。

| Market / threshold | Events | Win rate at 5 days | Win rate at 10 days |
|---|---:|---:|---:|
| Taiwan OHLC RSV = 0 | 174 | 42.0% | 52.3% |
| US adjusted OHLC RSV = 0 | 10 | 20.0% | 20.0% |
| Crypto close-zone proxy = 0 | 1477 | 50.2% | 47.3% |
| Taiwan OHLC RSV <=5 | 267 | 43.8% | 48.7% |
| US adjusted OHLC RSV <=5 | 248 | 45.6% | 52.8% |
| Crypto close-zone proxy <=5 | 1532 | 49.3% | 47.1% |

US 真正 RSV=0 僅 10 筆、不能推廣；crypto proxy 不等於真正 RSV；市場／持有期間／勝率定義與交易人其他未提供條件可能不同。**此結果不支持無條件 80–90% 勝率，不代表已反駁任何未提供完整定義的個人交易法。** 下一輪需比較無條件同期持有報酬、風險調整及基準事件。

### 6. Follow-up research, only when commissioned

A. 先釐清與重現本 prototype：取得真 OHLCV / adj OHLC / corporate-action event、利息及台灣交易時間；凍結日曆、源版本、source witness、snapshotId、datasetHash、策略執行契約、費用／滑價、成交模型與回測引擎版本。對持有上限、突破窗口、RSV 等號、反轉條件、波段因果、交易時序、跨資產競爭排序與同日退場後再進場寫單元／golden tests。核對每筆交易（尤其 XLM）、NAV、定投現金流、MDD 並留存可稽核 JSON/CSV；先核對價格、費用、樣本數與重現差異，不刻意調參以追上既有數字。

B. Point-in-time cohorts：台灣上市櫃中小型／週期產業；美股歷年 Russell 2000 或其他可取得完整 constituents/listing 歷史的 universe；crypto 歷年市值前 100。包含下架/破產/改名/合併/停牌及不可買標的；欠資料以 missing/ineligible/uncertain 具名，禁止事後挑贏家或悄悄刪除。對流動性、容量及日線成交假設建立規則；先做小樣本資料審核，不承諾立即涵蓋全部市場。

C. 候選假說：真正弱勢反轉 vs 一般短期突破；成交量相對放大、波動率、市場 regime 條件，與無訊號／random entry、簡單均線、buy-and-hold same-universe 及 QQQ/SPY/0050 定投比較。評估全部市場共同規則及市場特化規則，區分均值回歸、正向趨勢及買入時點 beta；加入同風險、同資金占用及同現金流基準。黃金分割及波浪若要測，錨點須 causal / fully specified，不能人工看完走勢重畫。

D. 依 repo 的 [research-history-v1](../docs/research-history-v1.md)、[research-campaign-declaration-v1](../docs/research-campaign-declaration-v1.md)、[validation-split-contract](../docs/validation-split-contract.md)、[research-walk-forward-v1](../docs/research-walk-forward-v1.md)、[trial-ledger-v1](../docs/trial-ledger-v1.md)、[strategy-dsl-contract](../docs/strategy-dsl-contract.md) 進行。凍結候選 hypothesis 與 failure modes，按有效獨立樣本量與 holdout 成本設定標準，登記實際試驗／多重比較、相關性，以及明確的失效判準。已看過的 2017–2026 歷史窗口不可假稱未見 test；之後取真正未曝光且確認後不回頭調參的資料，使用封存 test、時間順序與 embargo。保留所有結果（含失敗／跳過），做分市場、分 regime、leave-one-asset/event-out、交易成本／滑價敏感性及 tail concentration 分析。另做 paper 觀察；不因漂亮績效自動晉級。

E. 成功標準須事前指定：費後相對同風險同現金流基準的超額是否穩健、是否依賴單一標的／行情、前瞻可執行性、統計不確定性、最大回撤及容量是否可接受。不預先指定任意報酬門檻或用樣本內勝率作部署資格。優先處理負面證據；Morrow 與 Personal Portfolio OS 不承擔本實驗。

## Verification

- 此 handoff 將原對話中已報告的數字及方法轉錄到 repo，不宣稱本次有執行新回測。產生原型的短暫計算環境、完整原始 CSV 快照、程式檔、逐筆交易資料及 engine fingerprint 未隨本 commit 保存；因此後續必須獨立重現，差異需另附紀錄，不能將此摘要灌入正式 registry。
- 本次變更限於新增本 Markdown 檔。沒有改動 runtime、schema、strategy DSL、research policy、task board 或其他 repo；沒有建立已排程的實作任務。
- GitHub 讀回檢查文件內容與 scope；不因文件提交而宣稱產品測試或統計確認通過。

## Resolution (added when acted on)

Pending independent reproduction; do not delete or overwrite this record. When work is commissioned and completed, append source snapshots, exact strategy/dataset/engine identifiers, artifact references, commit and verification outcome here. Keep any discrepancies and failures.
