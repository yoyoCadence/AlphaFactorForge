"""The one out-of-sample run of a market.   python3 oos.py PANELS MARKET SEGMENT"""
import sys, json, numpy as np, pandas as pd
import engine as E, features as X, market_level
from study import Seg, alpha, OUT, p_two
from search import signal, measure, random_same_day, MUSE

def month_boot(x, mon, B=5000, seed=5):
    """One-sided p that the mean is not above zero, and a 95% interval; whole months are drawn, not trades."""
    u, k = np.unique(mon, return_inverse=True); S = np.bincount(k, x); n = np.bincount(k).astype(float); rng = np.random.default_rng(seed)
    i = rng.integers(0, len(u), (B, len(u))); m = S[i].sum(1) / n[i].sum(1); return float((m <= 0).mean()), *np.quantile(m, [.025, .975])

def random_dates(s, sig, x, pool, runs=500, seed=12):
    """As many trades, drawn from the whole pool of all days: does the timing add anything?"""
    R, _ = s.matrix(x); a = sig & np.isfinite(R); v = R[pool & np.isfinite(R)]; n = int(a.sum()); rng = np.random.default_rng(seed)
    if not n: return np.nan, np.nan
    r = np.array([v[rng.integers(0, len(v), n)].mean() for _ in range(runs)]); return float(r.mean()), float((R[a].mean() > r).mean() * 100)

def excess_month(s, sig, x, pool):
    """Signal minus the same-day mean of the rest of the pool, with a month-clustered t value (A2.2)."""
    R, _ = s.matrix(x); ok = np.isfinite(R); a = sig & ok; b = pool & ok & ~sig; nb = b.sum(1); base = np.where(b, R, 0).sum(1) / np.maximum(nb, 1); t, i = np.where(a & (nb >= 3)[:, None])
    if len(t) < 20: return np.nan, np.nan
    d = R[t, i] - base[t]; mon = s.dates[t].astype("datetime64[M]").astype(int); g = pd.Series(d - d.mean()).groupby(mon).sum(); return float(d.mean()), float(d.mean() / (np.sqrt((g ** 2).sum()) / len(d)))

def judge(s, name):
    d, eq, ex, tr, r = measure(s, name, full=True); sig, x = signal(s, name); pool = s.down if "|down|" in name or name == "COMPOSITE" else s.valid; y = s.per_year
    if d["trades"] < 5: return dict(name=name, seg=s.seg, trades=d["trades"]), eq, tr
    v = tr[:, 4]; mon = s.dates[tr[:, 2].astype(int)].astype("datetime64[M]").astype(int); p, lo, hi = month_boot(v, mon)
    me, ran, pc = random_same_day(s, sig, x, pool); rd, rp = random_dates(s, sig, x, pool); xm, xt = excess_month(s, sig, x, pool); st, _ = measure(s, name, E.STRESS[s.market])
    m = np.concatenate([[1], np.cumprod(1 + ex[:-1].mean() * s.mret[1:])]); same = m[-1] ** (y / len(m)) - 1
    yr = s.dates[s.a:s.b + 1].astype("datetime64[Y]").astype(int) + 1970; e = pd.Series(eq); ann = e.groupby(yr).last() / e.groupby(yr).last().shift(1).fillna(1.0) - 1; g = np.log1p(ann); pos = g.clip(lower=0).sum()
    seeds = [measure(s, name, seed=k)[0]["cagr"] for k in range(1, 21)]; o = np.sort(v)[::-1]; k = max(1, int(np.ceil(len(v) * .01))); pnl = pd.Series(tr[:, 5]).groupby(s.p["ids"][tr[:, 0].astype(int)]).sum(); gain = pnl.clip(lower=0).sum()
    eqs = pd.Series(eq); dd = r[1:]
    d.update(seg=s.seg, p_boot=p, mean_lo=lo, mean_hi=hi, signal_mean=me, same_day_mean=float(np.mean(ran)), same_day_pct=pc, random_date_mean=rd, random_date_pct=rp, excess_same_day=xm, excess_t=xt,
             same_exposure_cagr=same, stress_mean=st["mean"], stress_cagr=st["cagr"], seeds_positive=float(np.mean(np.array(seeds) > 0)), seed_cagr_min=min(seeds), seed_cagr_max=max(seeds), top_year_share=float(g.max() / pos) if pos > 0 else np.nan,
             trim_mean=float(o[k:].mean()), top5_name_share=float(pnl.nlargest(5).clip(lower=0).sum() / gain) if gain > 0 else np.nan, worst=float(v.min()), cvar5=float(np.sort(v)[:max(1, len(v) // 20)].mean()), day_cvar1=float(np.sort(dd)[:max(1, len(dd) // 100)].mean()),
             skew=float(pd.Series(v).skew()), hold=float((tr[:, 3] - tr[:, 2] + 1).mean()), trades_per_year=d["trades"] / (len(eq) / y), years={int(a): round(float(b), 4) for a, b in ann.items()})
    return d, eq, tr

def verdict(d, p_holm, least=100):
    c = dict(trades=d["trades"] >= least, mean=d.get("mean", -1) > 0 and p_holm < .05, same_day=d.get("same_day_pct", 0) >= 95, timing=d.get("random_date_pct", 0) >= 95, alpha=d.get("alpha_y", -1) > 0 and d.get("alpha_t", 0) >= 2, beats_same_exposure=d.get("cagr", -1) > d.get("same_exposure_cagr", 9),
             drawdown=d.get("mdd", -1) > -.35, one_year=d.get("top_year_share", 1) <= .5, trimmed=d.get("trim_mean", -1) > 0, stress=d.get("stress_mean", -1) > 0, seeds=d.get("seeds_positive", 0) >= .9)
    watch = d.get("mean", -1) > 0 and d.get("same_day_pct", 0) >= 90 and d.get("alpha_y", -1) > 0
    return ("candidate" if all(c.values()) else "watch" if watch else "rejected"), [k for k, v in c.items() if not v]

def dca(curve, dates):
    """The same amount every month: end value over money paid in, minus 1."""
    m = pd.Series(np.arange(len(dates))).groupby(dates.astype("datetime64[M]").astype(int)).first().to_numpy(); return float((curve[-1] / curve[m]).mean() - 1)

def switch(on, c, o, a, b, cb, cs):
    """Daily returns of holding the index while `on`: decided at the close of t, traded at o[t+1] (o = c: at that close)."""
    w = np.append(0.0, on[a:b]); old = np.append(0.0, w[:-1]); r = np.zeros(b - a + 1); k = np.arange(a + 1, b + 1)      # w: held after the fill of the day
    r[1:] = (1 + old[1:] * (o[k] / c[k - 1] - 1)) * (1 - np.where(w[1:] > old[1:], cb, np.where(w[1:] < old[1:], cs, 0.0))) * (1 + w[1:] * (c[k] / o[k] - 1)) - 1
    return r

def references(s):
    """Buy and hold, moving average 200, RSI2 dips on the index, and an equal-weight universe; same period and costs."""
    c = s.p["mkt"]; cb, cs = E.COST[s.market]; a, b = s.a, s.b; y = s.per_year; dates = s.dates[a:b + 1]; out = {}
    def add(n, r):
        q = np.cumprod(1 + r); out[n] = dict(total=q[-1] - 1, cagr=q[-1] ** (y / len(r)) - 1, sharpe=r.mean() / r.std() * np.sqrt(y) if r.std() > 0 else 0, mdd=float((q / np.maximum.accumulate(q) - 1).min()), dca=dca(q, dates))
    bh = s.mret.copy(); bh[0] = -cb; add("buy_and_hold", bh)
    o = c if s.cfg["fill"] == "close" else s.p["mkto"]; ts = 0.001425 + 0.001 + 0.001 if s.market == "TW" else cs      # as in market_level: an ETF pays 0.1% tax
    timed = lambda on: switch(on, c, o, a, b, cb, ts)
    add("ma200", timed(s.F["mkt_up200"][:, 0].astype(float)))
    r2 = X.rsi(c[:, None], 2)[:, 0]; h = np.zeros(len(c)); on = 0
    for t in range(len(c)): on = 1 if r2[t] <= 10 else 0 if r2[t] >= 70 else on; h[t] = on
    add("rsi2_dip", timed(h))
    v = s.X["valid"]; p = s.p["c"]; q = np.full(b - a + 1, np.nan)
    with np.errstate(all="ignore"):
        for t in range(a + 1, b + 1): x = (p[t] / p[t - 1] - 1)[v[t - 1]]; q[t - a] = np.nanmean(x) if len(x) else 0
    q[0] = 0; add("equal_weight_daily_no_cost", np.nan_to_num(q))
    if s.market == "US" and "QQQ" in s.p and np.isfinite(s.p["QQQ"][a]): z = s.p["QQQ"]; add("QQQ", np.append(-cb, z[a + 1:b + 1] / z[a:b] - 1))
    return out

if __name__ == "__main__":
    panels, market, seg = sys.argv[1:4]; fr = json.load(open(f"{OUT}/frozen_{market}.json")); s = Seg(panels, market, seg); C = fr["candidates"] + fr.get("failed_validation", []); rows = []; curves = {}; allt = []
    for n in C + fr["reference"]:
        d, eq, tr = judge(s, n); rows.append(d); curves[n] = eq; d["dca"] = dca(eq, s.dates[s.a:s.b + 1])
        allt.append(pd.DataFrame(dict(strategy=n, name=s.p["ids"][tr[:, 0].astype(int)], signal=s.dates[tr[:, 1].astype(int)], entry=s.dates[tr[:, 2].astype(int)], exit=s.dates[tr[:, 3].astype(int)], net_return=tr[:, 4])))
    q = sorted((d.get("p_boot", 1.0), i) for i, d in enumerate(rows[:len(C)])); run = 0.0
    for k, (p, i) in enumerate(q): run = max(run, min(1.0, p * (len(C) - k))); rows[i]["p_holm"] = run
    for i, d in enumerate(rows):
        v, bad = verdict(d, d.get("p_holm", d.get("p_boot", 1.0))); d["verdict"] = v if i < len(C) and d["name"] not in fr.get("failed_validation", []) else "reference:" + v if d["name"] in MUSE else "record:" + v; d["failed"] = bad
    ix = [market_level.run(s, *(lambda a, b: (a, int(b)))(*n.split("|")))[0] for n in fr["index"]]
    json.dump(dict(market=market, seg=seg, start=str(s.dates[s.a]), end=str(s.dates[s.b]), strategies=rows, references=references(s), index=ix), open(f"{OUT}/oos_{market}_{seg}.json", "w"), indent=1, default=float)
    pd.concat(allt).to_csv(f"{OUT}/trades_{market}_{seg}.csv.gz", index=False, float_format="%.5f")
    np.savez_compressed(f"{panels}/curves_{market}_{seg}.npz", dates=s.dates[s.a:s.b + 1], market=np.cumprod(1 + s.mret), **{k.replace("|", "~"): v for k, v in curves.items()}); print("written", market, seg)
