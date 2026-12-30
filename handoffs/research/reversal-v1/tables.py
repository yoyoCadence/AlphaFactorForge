"""Writes TABLES.md: every number of the report that comes from a result file.   python3 tables.py"""
import os, json, pandas as pd, numpy as np
from study import OUT, HERE, SEG
L = []; pc = lambda x, n=1: "—" if x is None or not np.isfinite(x) else f"{x * 100:+.{n}f}%"; nu = lambda x, n=2: "—" if x is None or not np.isfinite(x) else f"{x:.{n}f}"
def table(head, rows): L.append("| " + " | ".join(head) + " |"); L.append("|" + "---|" * len(head)); L.extend("| " + " | ".join(str(c) for c in r) + " |" for r in rows); L.append("")
code = lambda s: "`" + s.replace("|", "·") + "`"
NAMES = {"oos": "樣本外", "oos_old": "樣本外：1997–2007", "oos_small": "樣本外：非 S&P 500 中小型股"}
WHY = dict(trades="筆數不足", mean="每筆平均不顯著 >0", same_day="沒贏過同日隨機", timing="沒贏過隨機日期", alpha="alpha 不顯著", beats_same_exposure="輸給同曝險大盤", drawdown="回撤 >35%", one_year="獲利集中單一年", trimmed="拿掉最好 1% 就沒賺", stress="壓力成本下虧損", seeds="抽籤結果不穩")
L += ["# 反轉因子研究 v1：數字總表", "", "由 `tables.py` 從 `out/` 產生，不要手改。策略名稱的格式是 `觸發·狀態·濾網·濾網2·出場`，縮寫見 `features.py` 與 `engine.py`。", ""]
L += ["## 1. 樣本外：策略", "", "`muse_*` 是對照組，不能晉級。美股 1997–2007 沒有成交量，用到成交量的策略在那裡沒有交易。", ""]
for m in SEG:
    for g in SEG[m]["seg"]:
        f = f"{OUT}/oos_{m}_{g}.json"
        if not g.startswith("oos") or not os.path.exists(f): continue
        d = json.load(open(f)); L += [f"### {m} {NAMES[g]}（{d['start']} 至 {d['end']}）", ""]
        table(["策略", "筆數", "勝率", "每筆平均", "同日隨機百分位", "減同日同池 (t)", "alpha／年 (t)", "年化", "同曝險大盤", "Sharpe", "最大回撤", "每月定額報酬", "最差一筆", "最差 5% 平均", "判定", "不合格原因"],
              [[code(x["name"]), x["trades"]] + (["—"] * 12 if x["trades"] < 5 else [pc(x["win"], 0), pc(x["mean"], 2), nu(x["same_day_pct"], 0), f"{pc(x['excess_same_day'], 2)} ({nu(x['excess_t'], 1)})", f"{pc(x['alpha_y'])} ({nu(x['alpha_t'], 1)})", pc(x["cagr"]), pc(x["same_exposure_cagr"]), nu(x["sharpe"]), pc(x["mdd"]), pc(x["dca"]), pc(x["worst"], 0), pc(x["cvar5"], 0)]) + [("對照：" if x["name"].startswith("muse") else "") + {"candidate": "全部通過", "watch": "只達觀察", "rejected": "不合格"}[x["verdict"].split(":")[-1]], ("沒有任何交易" if not x["trades"] else "、".join(WHY[k] for k in x["failed"]) or "無")] for x in d["strategies"]])
        table(["對照", "總報酬", "年化", "Sharpe", "最大回撤", "每月定額報酬"], [[{"buy_and_hold": "大盤買進持有", "ma200": "大盤 MA200 進出", "rsi2_dip": "大盤 RSI2 超跌", "equal_weight_daily_no_cost": "全部成分等權（每日再平衡，未計成本）", "QQQ": "QQQ 買進持有"}[k], pc(v["total"]), pc(v["cagr"]), nu(v["sharpe"]), pc(v["mdd"]), pc(v["dca"])] for k, v in d["references"].items()])
        table(["買指數策略", "進場次數", "每筆平均", "勝率", "年化", "最大回撤", "alpha／年 (t)"], [[code(x["name"]), x["trades"], pc(x["mean"], 2), pc(x["win"], 0), pc(x["cagr"]), pc(x["mdd"]), f"{pc(x['alpha_y'])} ({nu(x['alpha_t'], 1)})"] for x in d["index"]])
        Y = sorted({y for x in d["strategies"] for y in (x.get("years") or {})}); table(["逐年報酬"] + Y, [[code(x["name"])] + [pc(x["years"].get(y), 0) for y in Y] for x in d["strategies"] if x.get("years")])
L += ["## 2. Validation：入圍的全部策略", ""]
for m in SEG:
    v = pd.read_csv(f"{OUT}/validation_{m}.csv").sort_values("alpha_t", ascending=False); L += [f"### {m}", ""]
    table(["策略", "筆數", "勝率", "訊號平均", "同日隨機平均", "百分位", "年化", "最大回撤", "alpha t", "壓力成本平均", "通過"], [[code(x.name), x.trades, pc(x.win, 0), pc(x.signal_mean, 2), pc(x.random_mean, 2), nu(x.random_pct, 0), pc(x.cagr), pc(x.mdd), nu(x.alpha_t), pc(x.stress_mean, 2), "是" if x.passed else ""] for x in v.itertuples(index=False)])
L += ["## 3. 因子：與同一天、同樣大跌、沒有訊號的標的相比（20 根 K 棒，未扣成本）", "", "每格是報酬差（t 值）。合併欄是各段的反變異數加權平均。", ""]
s = pd.read_csv(f"{OUT}/summary_factors.csv")
for m in SEG:
    segs = [g for g in SEG[m]["seg"] if os.path.exists(f"{OUT}/factors_{m}_{g}.csv")]; F = {g: pd.read_csv(f"{OUT}/factors_{m}_{g}.csv").query("pool=='down' and h==20").set_index("factor") for g in segs}; q = s[s.market == m].set_index("factor"); L += [f"### {m}", ""]
    pool = F["train"].loc["(pool)"]; table(["因子"] + segs + ["合併", "95% 區間"], [["（全部大跌標的的平均報酬）"] + [f"{pc(F[g].loc['(pool)', 'mean'], 2)}，勝率 {pc(F[g].loc['(pool)', 'win'], 0)}" for g in segs] + ["", ""]] + [[f"`{k}`"] + [f"{pc(F[g].edge.get(k, np.nan), 2)} ({nu(F[g].t.get(k, np.nan), 1)})" for g in segs] + [f"{pc(q.pooled[k], 2)} ({nu(q.t[k], 1)})", f"{pc(q.lo[k], 2)} 至 {pc(q.hi[k], 2)}"] for k in q.sort_values("t").index])
L += ["## 4. 消融：完整策略的每筆平均，減去拿掉一個零件後的每筆平均", "", "「有用」＝95% 區間全在 0 以上；「有害」＝全在 0 以下。", ""]
for m in SEG:
    if not os.path.exists(f"{OUT}/ablation_{m}.csv"): continue
    a = pd.read_csv(f"{OUT}/ablation_{m}.csv"); full = a[a.variant == "(full)"].set_index(["seg", "strategy"])["mean"]; a = a[a.variant != "(full)"]; L += [f"### {m}", ""]
    table(["段", "策略", "變體", "完整", "變體平均", "差", "95% 區間", "判讀"], [[x.seg, code(x.strategy), x.variant.replace("|", "·"), pc(full[(x.seg, x.strategy)], 2), pc(x.mean, 2), pc(x.full_minus_variant, 2), f"{pc(x.lo, 2)} 至 {pc(x.hi, 2)}", {"yes": "有用", "hurts": "有害", "not shown": "看不出"}[x.part_helps]] for x in a.itertuples(index=False)])
L += ["## 5. 倖存者偏差：同一套規則，換成「事後知道還活著」的名單", ""]
for m in SEG:
    if not os.path.exists(f"{OUT}/survivors_{m}.csv"): continue
    a = pd.read_csv(f"{OUT}/survivors_{m}.csv"); x = a[a.universe == "names of that day"].set_index("name"); y = a[a.universe != "names of that day"].set_index("name"); L += [f"### {m}（樣本外期間）", ""]
    table(["策略", "年化：當時名單", "年化：倖存者", "差"], [[code(n) if "hold" not in n or "muse" in n else "全部等權持有", pc(x.cagr[n]), pc(y.cagr[n]), pc(y.cagr[n] - x.cagr[n])] for n in x.index])
open(f"{HERE}/TABLES.md", "w").write("\n".join(L).rstrip() + "\n"); print("lines", len(L))
