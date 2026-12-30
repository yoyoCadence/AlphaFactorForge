"""Tables of the report that read the written results.   python3 summary.py families | consistency | years PANELS MARKET | deflated PANELS MARKET"""
import sys, os, numpy as np, pandas as pd
from study import Seg, daydiff, hac, OUT, p_two, SEG
import features as X
pd.set_option("display.width", 220)
def families():
    rows = []
    for m in ("US", "CRYPTO", "TW"):
        d = pd.read_csv(f"{OUT}/trials_{m}_train.csv.gz"); d = d[d.stage.isin([1, 3])]; q = d.name.str.split("|", expand=True); q.columns = ["trigger", "state", "filter", "filter2", "exit"]; d = pd.concat([d, q], axis=1)
        for dim in ("trigger", "state", "filter", "exit"):
            x = d[(d.trades >= 30) & ((d.stage == 1) if dim != "trigger" else True)]
            for k, g in x.groupby(dim): rows.append(dict(market=m, part=dim, value=k, strategies=len(g), positive_alpha=(g.alpha_t > 0).mean(), median_alpha_t=g.alpha_t.median(), best_alpha_t=g.alpha_t.max(), median_mean_trade=g["mean"].median(), median_cagr=g.cagr.median(), median_mdd=g.mdd.median()))
    f = pd.DataFrame(rows); f.to_csv(f"{OUT}/summary_families.csv", index=False, float_format="%.4g")
    for dim in ("trigger", "filter", "exit", "state"):
        t = f[f.part == dim].pivot(index="value", columns="market", values=["strategies", "positive_alpha", "median_alpha_t", "best_alpha_t"]); print(dim); print(t.to_string(float_format="%.2f"))
def consistency():
    out = []
    for m in ("US", "CRYPTO", "TW"):
        segs = [s for s in SEG[m]["seg"] if os.path.exists(f"{OUT}/factors_{m}_{s}.csv")]; F = {s: pd.read_csv(f"{OUT}/factors_{m}_{s}.csv").query("pool=='down' and h==20 and factor!='(pool)'").set_index("factor") for s in segs}
        for k in F["train"].index:
            e = pd.Series({s: F[s].edge.get(k) for s in segs}).astype(float); t = pd.Series({s: F[s].t.get(k) for s in segs}).astype(float); se = (e / t).abs(); w = 1 / se ** 2; ok = np.isfinite(e) & np.isfinite(w)
            if not ok.any(): continue
            mu = (e * w)[ok].sum() / w[ok].sum(); s = 1 / np.sqrt(w[ok].sum()); het = float((((e - mu) / se)[ok] ** 2).sum())
            out.append(dict(market=m, factor=k, segments=int(ok.sum()), same_sign=int(max((e[ok] > 0).sum(), (e[ok] < 0).sum())), pooled=mu, t=mu / s, lo=mu - 1.96 * s, hi=mu + 1.96 * s, heterogeneity_Q=het, **{f"edge_{a}": e[a] for a in segs}))
        I = {s: pd.read_csv(f"{OUT}/interactions_{m}_{s}.csv").assign(k=lambda d: d.a + " x " + d.b).set_index("k") for s in segs}; a, b = I["train"], I["val"]
        hit = a.index[(a.p < .05) & (np.sign(a.extra) == np.sign(b.extra.reindex(a.index))) & (b.p.reindex(a.index) < .05)]
        print(m, "interactions tested", int(a.p.notna().sum()), "| p<.05 on Train", int((a.p < .05).sum()), "| kept after FDR", int(a.fdr10.sum()), "| same sign and p<.05 on Validation too:", [(h, *(f"{s}: {I[s].extra[h] * 100:+.1f}% t {I[s].t[h]:.1f}" for s in segs)) for h in hit])
    d = pd.DataFrame(out); d.to_csv(f"{OUT}/summary_factors.csv", index=False, float_format="%.5g"); d[["pooled", "lo", "hi"]] *= 100
    for m, g in d.groupby("market"): print(g.sort_values("t")[["market", "factor", "segments", "same_sign", "pooled", "t", "lo", "hi", "heterogeneity_Q"]].to_string(index=False, float_format="%.2f"))
def by_year(panels, market):
    rows = []
    for seg in [s for s in ("oos_old", "train", "val", "oos") if s in SEG[market]["seg"] and os.path.exists(f"{OUT}/factors_{market}_{s}.csv")]:
        s = Seg(panels, market, seg); R, _ = s.trades(s.valid, None, (0.0, 0.0), H=10); y = s.dates.astype("datetime64[Y]").astype(int) + 1970; up = s.F["mkt_up200"][:, 0]; pan = s.F["mkt_panic"][:, 0]
        for k in ("rsv_le10", "rsi2_le5", "ded20", "ma20_turn", "fib_deep", "zz_up", "div_rsi", "vol_cap", "lowvol", "mom_neg"):
            if k == "vol_cap" and not s.X["has_vol"].any(): continue
            for pool, q in (("all", s.valid), ("down", s.down)):
                d, _ = daydiff(R, q & s.F[k], q & ~s.F[k])
                for a in np.unique(y[s.a:s.b]): z = (y == a); z[:s.a] = False; z[s.b:] = False; m, t, n = hac(d[z], 10); rows.append(dict(market=market, seg=seg, factor=k, pool=pool, split="year", value=str(a), days=n, edge=m, t=t))
                for lab, z in (("market above its 200-day mean", up), ("market below", ~up), ("panic days", pan), ("other days", ~pan)): z = z.copy(); z[:s.a] = False; z[s.b:] = False; m, t, n = hac(d[z], 10); rows.append(dict(market=market, seg=seg, factor=k, pool=pool, split="regime", value=lab, days=n, edge=m, t=t))
    d = pd.DataFrame(rows); d.to_csv(f"{OUT}/summary_years_{market}.csv", index=False, float_format="%.5g"); d["edge"] *= 100
    x = d[(d.split == "year") & (d["pool"] == "all") & d.factor.isin(["rsv_le10", "rsi2_le5", "fib_deep", "ded20"])]; print(market, "10 bars, all names, % edge by year"); print(x.pivot(index="value", columns="factor", values="edge").round(2).T.to_string()); 
    r = d[(d.split == "regime") & (d["pool"] == "down")]; r = r.assign(v=r.edge.map("{:+.2f}".format) + " (" + r.t.map("{:.1f}".format) + ")"); print(r.pivot(index=["factor", "value"], columns="seg", values="v").to_string())
def deflated(panels, market):
    """Deflated Sharpe ratio on Train: is the best of all tries better than the best that luck alone would give?"""
    import json; from search import measure, dsr
    s = Seg(panels, market, "train"); srs = np.load(f"{panels}/sr_{market}.npy"); d = pd.read_csv(f"{OUT}/trials_{market}_train.csv.gz"); fr = json.load(open(f"{OUT}/frozen_{market}.json")); best = d[(d.stage > 0) & (d.trades >= 100)].sort_values("sharpe").name.iloc[-1]; rows = []
    for n in [best] + [c for c in fr["candidates"] if c != "COMPOSITE"]:
        m, r = measure(s, n); r = r.astype(float); z = (r - r.mean()) / r.std(); rows.append(dict(market=market, name=n, role="best Sharpe of all tries" if n == best else "frozen", tries=len(srs), sharpe=m["sharpe"], deflated_sharpe_probability=dsr(r.mean() / r.std(), len(r), (z ** 3).mean(), (z ** 4).mean(), srs)))
    q = pd.DataFrame(rows); q.to_csv(f"{OUT}/summary_dsr_{market}.csv", index=False, float_format="%.4g"); print(q.to_string(index=False))
if __name__ == "__main__": {"deflated": deflated, "families": families, "consistency": consistency, "years": by_year}[sys.argv[1]](*sys.argv[2:])
