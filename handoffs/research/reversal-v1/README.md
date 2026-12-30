# 反轉因子研究 v1

結論在 [`REPORT.md`](REPORT.md)。規則在看結果之前就提交：[`PREREG.md`](PREREG.md)、[`AMENDMENTS.md`](AMENDMENTS.md)。這兩個檔不要改。

這是研究腳本，不是產品程式：`alpha-factor-forge/` 沒有任何改動，也不連接任何下單功能。

## 檔案

| 檔案 | 用途 |
|---|---|
| `REPORT.md`、`TABLES.md` | 結論；由結果檔產生的全部表格 |
| `download_binance.py`、`panel.py`、`panel_small.py` | 下載加密日線；把原始檔做成「每天當時的名單」面板 |
| `features.py` | 35 個因子的客觀定義，只用當天以前的資料 |
| `engine.py` | 成交、成本、停損、共用資金的帳戶 |
| `study.py` | 期間切分、統計、單一因子與交互作用 |
| `search.py` | 產生策略（Train）、篩選（Validation）、凍結 |
| `composite.py`、`market_level.py` | 合成分數；買指數的策略 |
| `oos.py` | 樣本外判定，沒有凍結檔就拒絕執行 |
| `followup.py`、`summary.py`、`tables.py` | 消融、倖存者、拿掉基金；合併各段；產生 `TABLES.md` |
| `crosscheck.py`、`crosscheck.ts` | 和 AlphaFactorForge 自己的引擎逐筆比對 |
| `appcheck.py` | 用 AlphaFactorForge 的 Strategy Discovery 與 Gate v2 再判一次 |
| `test_research.py` | 轉折點延遲、無未來資料、帳目、植入訊號找得回來 |
| `out/frozen_*.json` | 凍結的策略與當時程式的雜湊 |
| `out/trials_*_train.csv.gz` | 試過的 21,762 個策略，全部 |
| `out/trades_*.csv.gz` | 樣本外每一筆交易 |

策略名稱是 `觸發|前提|濾網1|濾網2|出場`，定義在 `features.py` 與 `search.py`；中文說明在 PREREG。

## 資料

原始價格不在 repo 裡：多半不能再散布。放進同一個 `RAW` 資料夾：

| 檔案 | 來源 | 版本 |
|---|---|---|
| `us_prices.parquet` | https://github.com/Johnbrick123/sp500-data ，release `data` | SHA-256 `b99e82ba903eae4014ba31ba11018fc4062306e07d6a86ba209c9911ed8d789c` |
| `us_membership_intervals.parquet` | 同上 | SHA-256 `a68fc79922980db6545d2d23e2e2ad8ac90c0a03072efeeb3dcbe1f73349998b` |
| `binance_1d.parquet` | `python3 -I download_binance.py RAW/binance_1d.parquet` | 到 2026-11-30。以後的月份要自己剪掉 |
| `tse_trading_raw_data/` | https://github.com/taiwanan/tw_stock_exchange_crawler | commit `e1ba4ef5` |
| `PYSTOCK`（另一個資料夾） | https://github.com/eliangcs/pystock-data | commit `79fd5f4` |

## 重跑

Python 套件：numpy 2.5.3、pandas 3.0.5、pyarrow 27.0.0、duckdb 2.0.1、numba 0.68.1、scipy 1.18.1。

```bash
python3 -I panel.py RAW PANELS US_F
```

`US_B`、`CRYPTO`、`TW` 同樣各跑一次，再跑中小型股：

```bash
python3 -I panel_small.py PYSTOCK RAW PANELS
```

```bash
python3 test_research.py PANELS
```

然後對每個市場 M（`US`、`CRYPTO`、`TW`）依序：

```bash
python3 study.py factors PANELS M train
```

```bash
python3 search.py train PANELS M
```

```bash
python3 search.py validate PANELS M
```

```bash
python3 oos.py PANELS M oos
```

`composite.py PANELS M` 與 `search.py freeze M` 會寫凍結檔。凍結檔已經提交，**不要重寫**：樣本外看過以後再凍結就沒有意義。

最後的表格：

```bash
python3 tables.py
```

## 台股樣本外怎麼接

1. 在 `panel.py` 加一個 `TW_OOS` 面板：每日全部上市股票的開高低收量（含後來下市的）與除權息參考價，2020-10 起（前面是暖身），到 2026-11-30。
2. 資料檢查要在算任何策略之前做完並提交。
3. 執行一次 `python3 oos.py PANELS TW oos`。不管結果如何都寫進報告。
4. 通過標準在 PREREG 第 6 節，紙上交易的淘汰條件在 REPORT 第 8 節，都已經定了，不能再改。
