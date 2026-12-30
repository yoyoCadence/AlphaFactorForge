"""Diagnosis after the out-of-sample run. Nothing here can promote a strategy.
python3 followup.py ablate|survivors|funds PANELS MARKET SEGMENT[,SEGMENT...]"""
import sys, os, json, numpy as np, pandas as pd
import engine as E
from study import Seg, OUT, alpha
from search import signal, measure, MUSE

def ratio_boot(xa, ma, xb, mb, B=4000, seed=9):
    """Mean of A minus mean of B with a 95% interval; the same months are drawn for both."""
    u = np.unique(np.concatenate([ma, mb])); f = lambda x, m: (np.bincount(np.searchsorted(u, m), x, len(u)), np.bincount(np.searchsorted(u, m), minlength=len(u)).astype(float)); (sa, na), (sb, nb) = f(xa, ma), f(xb, mb)
    i = np.random.default_rng(seed).integers(0, len(u), (B, len(u)))
    with np.errstate(all="ignore"): d = sa[i].sum(1) / na[i].sum(1) - sb[i].sum(1) / nb[i].sum(1)
    d = d[np.isfinite(d)]; return xa.mean() - xb.mean(), *np.quantile(d, [.025, .975])

def variants(s, name):
    r5 = (s.X["rsv"] <= 5) & s.valid; v = s.valid; fib = s.F["fib618_year"]; ded = s.F["ma20_up"]; ma = s.X["ma60"]; up = v & (s.p["c"] > ma)
    if name in MUSE:
        x = MUSE[name][1]; r1 = (s.X["rsv"] <= 1) & v
        return {"muse_rsv5_hold10": [("without RSV (any day)", v, x), ("exit RSV>=80", r5, "R80")], "muse_rsv1_rsv80": [("without RSV (any day)", v, x), ("RSV<=5", r5, x), ("exit after 10 bars", r1, "T10")],
                "muse_rsv5_fib": [("without Fibonacci", r5, x), ("without RSV", fib & v, x)], "muse_rsv5_deduction": [("without deduction", r5, x), ("without RSV", ded & v, x), ("exit after 10 bars", s.X["muse_ded"] & v, "T10")],
                "muse_rsv5_ma60": [("without MA60", r5, x), ("without RSV", up, x)]}[name]
    t, st, f, g, x = name.split("|"); out = []
    if t != "always": out.append((f"without trigger {t}", signal(s, "|".join(("always", st, f, g, x)))[0], x))
    if st != "none": out.append(("without state down", signal(s, "|".join((t, "none", f, g, x)))[0], x))
    for a, b in ((f, g), (g, f)):
        if a != "none": out.append((f"without filter {a}", signal(s, "|".join((t, st, b, "none", x)))[0], x))
    base = "T20" if E.EXITS[x][0] > 20 else "T10"
    if x.endswith("s"): out.append(("without stop", signal(s, name)[0], x[:-1]))
    out.append((f"exit {base} instead of {x}", signal(s, name)[0], base)); return out

def ablate(panels, market, segs):
    fr = json.load(open(f"{OUT}/frozen_{market}.json")); rows = []
    for seg in segs:
        s = Seg(panels, market, seg); mon = s.dates.astype("datetime64[M]").astype(int)
        def get(sig, x): R, _ = s.matrix(x); a = sig & np.isfinite(R); t = np.where(a)[0]; return R[a], mon[t]
        for n in [c for c in fr["candidates"] if c != "COMPOSITE"] + fr["reference"]:
            sig, x = signal(s, n); A = get(sig, x)
            if len(A[0]) < 30: continue
            rows.append(dict(market=market, seg=seg, strategy=n, variant="(full)", signals=len(A[0]), mean=A[0].mean()))
            for lab, q, y in variants(s, n):
                B = get(q, y)
                if len(B[0]) < 30: continue
                d, lo, hi = ratio_boot(A[0], A[1], B[0], B[1]); rows.append(dict(market=market, seg=seg, strategy=n, variant=lab, signals=len(B[0]), mean=B[0].mean(), full_minus_variant=d, lo=lo, hi=hi, part_helps="yes" if lo > 0 else "hurts" if hi < 0 else "not shown"))
    d = pd.DataFrame(rows); d.to_csv(f"{OUT}/ablation_{market}.csv", index=False, float_format="%.5g"); return d

def survivors(panels, market, segs):
    fr = json.load(open(f"{OUT}/frozen_{market}.json")); rows = []
    for seg in segs:
        for only in (False, True):
            s = Seg(panels, market, seg, survivors_only=only)
            for n in [c for c in fr["candidates"] if c != "COMPOSITE"] + fr["reference"]:
                d, _ = measure(s, n); rows.append(dict(market=market, seg=seg, universe="only names still in the universe at the end" if only else "names of that day", **{k: d[k] for k in ("name", "trades", "mean", "win", "cagr", "mdd", "sharpe", "alpha_y", "alpha_t")}))
            v = s.X["valid"] if s.alive is None else s.X["valid"] & s.alive[None, :]; c = s.p["c"]; r = np.array([np.nanmean((c[t] / c[t - 1] - 1)[v[t - 1]]) if v[t - 1].any() else 0 for t in range(s.a + 1, s.b + 1)]); r = np.nan_to_num(r); q = np.cumprod(1 + r)
            rows.append(dict(market=market, seg=seg, universe=rows[-1]["universe"], name="(hold everything, equal weight)", cagr=q[-1] ** (s.per_year / len(r)) - 1, mdd=float((q / np.maximum.accumulate(q) - 1).min())))
    d = pd.DataFrame(rows); d.to_csv(f"{OUT}/survivors_{market}.csv", index=False, float_format="%.5g"); return d

def funds(panels, market, segs, src="/home/user/eliangcs/pystock-data"):
    """The archive of small caps also lists some funds and notes. Does taking them out change the answer?"""
    import glob, tarfile, re
    f = sorted(glob.glob(f"{os.environ.get('PYSTOCK', src)}/201[567]/*.tar.gz"))[::15]; drop = set(); word = re.compile(r"\b(ETF|ETN|Fund|Funds|Trust|Proshares|Ishares|SPDR|Direxion|Velocityshares|Ipath|Powershares)\b", re.I); keep = re.compile(r"\b(REIT|Realty|Bank|Bancorp|Properties|Residential|Lodging|Hospitality|Financial)\b", re.I)
    for x in f:
        with tarfile.open(x) as t:
            for line in t.extractfile("symbols.txt").read().decode("utf-8", "replace").splitlines() if "symbols.txt" in t.getnames() else ():
                a = line.split("\t")
                if len(a) > 1 and word.search(a[1]) and not keep.search(a[1]): drop.add(a[0])
    s = Seg(panels, "US", "oos_small"); fr = json.load(open(f"{OUT}/frozen_US.json")); k = ~np.isin(s.p["ids"], list(drop)); rows = []
    for lab in ("all", "without funds and notes"):
        if lab != "all": s.valid = s.valid & k[None, :]; s.down = s.down & k[None, :]; s._m = {}
        for n in fr["candidates"] + fr["reference"]: d, _ = measure(s, n); rows.append(dict(universe=lab, names=int(s.valid.any(0).sum()), **{q: d[q] for q in ("name", "trades", "mean", "cagr", "mdd", "alpha_y", "alpha_t")}))
    d = pd.DataFrame(rows); d.to_csv(f"{OUT}/small_without_funds.csv", index=False, float_format="%.5g"); return d

if __name__ == "__main__":
    d = {"ablate": ablate, "survivors": survivors, "funds": funds}[sys.argv[1]](sys.argv[2], sys.argv[3], sys.argv[4].split(",")); pd.set_option("display.width", 250); pd.set_option("display.max_colwidth", 60); print(d.to_string(index=False, float_format="%.4f"))
