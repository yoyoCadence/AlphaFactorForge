# 研究用交易成本 v1

日期：2026-12-27
狀態：維護者於 2026-12-27 確認本頁數字（「照這組開 PR，選 R1」）。費率規則由維護者指定：台股用國泰證券一般客戶的基本折扣，滑價依研究與實務推算。

這一頁記錄研究改用真實資料時用的成本數字、來源與推算方式。它不是投資建議，也不代表任何人實際拿到的費率。

## 1. 台灣 ETF（0050、006208、0056、00878、00713）

寫在 `alpha-factor-forge/config/tw-etf-2025.json` 的 `costs`，版本 `cathay-online-2026-12-v1`。範例檔 `tw-etf-2025.example.json` 維持 `costs: null` 不變。

| 欄位 | 值 | 來源與理由 |
|---|---|---|
| `commissionRate` | 0.000399（0.0399%） | 國泰證券台股費用頁：牌告 1.425‰，網路下單 2.8 折（0.399‰）；人工下單無折扣。<https://www.cathaysec.com.tw/cathaysec/Products/TradeFee/TWS.aspx>（2026-12-27 讀取）。證交所受益憑證買賣辦法第 21 條：ETF 手續費準用上市股票費率。 |
| `minimumCommission` | 20（TWD） | **未查實。** 國泰的費用頁沒寫最低手續費；20 元是證交所歷史上的規定（證交所 60 週年特刊 p.293）。本金小時這一項比費率影響大，應以實際對帳單為準。 |
| `slippageRate` | 0.0005（0.05%） | 推算見 §3。 |
| `buyTaxRate` | 0 | 證交稅只對賣方課徵。 |
| `sellTaxRate` | 0.001（0.1%） | 證交所 ETF 專區：「證交稅：ETF賣方課徵0.1%」；證券交易稅條例第 2 條第 2 款。這五檔是股票型，不適用債券 ETF 的停徵（第 2 條之 1，至 2026-12-31）。<https://www.twse.com.tw/zh/products/securities/etf/overview/rules.html> |

上市日、休市日、配息與分割沿用範例檔的內容與證據（2026-09-21 查證），本次未重查。設定只涵蓋 2025 年；2026 年要另建 calendar 與設定檔。

## 2. 加密貨幣現貨（BTCUSDT、ETHUSDT）

成本目錄依 #326 選 R1：目錄只固定成本模型，數字由每次研究的設定自己帶，並由 `numericCostsHash` 綁定。研究設定請用：

| 欄位 | 值 | 來源與理由 |
|---|---|---|
| `feePct` | 0.1 | 幣安現貨一般用戶費率 0.1%；不計 BNB 抵扣的 25% 折扣。<https://www.binance.com/en/support/faq/detail/e85d6e703b874674840122196b89780a>（頁面更新 2026-01-06） |
| `slipPct` | 0.02 | 推算見 §3。 |

注意：App 新策略的預設是 `feePct` 0.05，低於上表。本頁不改程式預設值；研究設定要自己填 0.1。

上市日：BTC/USDT 與 ETH/USDT 都是 2017-08-17 北京時間 12:00（UTC 04:00）。幣安公告：<https://www.binance.com/ru/support/announcement/detail/115001094331>。登記設定在 `alpha-factor-forge/fixtures/binance/listing-btcusdt-settings-v1.json`（既有）與 `listing-ethusdt-settings-v1.json`（本次新增，共用同一份公告摘錄）。

## 3. 滑價的推算方式

模型：每邊滑價 ≈ 半個買賣價差 ＋ 市場衝擊。研究用的是小額虛擬本金，衝擊視為 0，所以只算半個價差，再取上界。

- **台灣 ETF：** 這五檔流動性高，買賣價差通常是一個跳動單位。跳動單位依證交所受益憑證買賣辦法第 7 條：未滿 50 元 0.01 元，50 元以上 0.05 元。半個價差占價格的比例是 `tick / (2 × price)`，最大值出現在價格剛到 50 元、跳動 0.05 元時：0.05 / 100 = 0.05%。所以取 0.05%，對這五檔在任何價位都是上界。研究在開盤成交，開盤是集合競價，實際付出的價差通常更小，這個數字偏保守。
- **加密貨幣：** Kaiko 的價差研究指出，幣安上 BTC、ETH 的 USDT 交易對價差是所有幣種中最窄的（<https://www.kaiko.com/resources/a-cheatsheet-for-bid-ask-spreads>，2023）；S&P Global 2025 年的報告也說它們低於大型 S&P 500 股票。repo 先前量過 2025 年 BTCUSDT 1h：下一根開盤與收盤最多差 1.6 bp、中位數 0（`handoffs/2026-12-22-open-decisions-v1.md` 第 1 項）。取 0.02%，即 repo 先前用的假設值，留有餘裕。

## 4. 建議的檢查

每個通過的策略再用兩倍滑價（台灣 ETF 0.1%、加密貨幣 0.04%）跑一次對照。績效在兩倍滑價下消失的策略，結果主要來自低成本假設，不應採信。

## 5. 未涵蓋

- 台灣 ETF 的 `priceStep`、`minNotional`：設定檔沒有這兩個欄位，匯入時寫死為空值。要讓執行核心使用跳動規則需另開程式修改。
- 美國 ETF：成本仍是 `null`，而且需要 Tiingo 帳號，本次未處理。
- 幣安 BTCUSDT、ETHUSDT 的交易單位與最小跳動：未查（`api.binance.com` 在代理環境不可用）。
