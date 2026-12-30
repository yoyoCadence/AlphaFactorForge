"""Segments, statistics, and the factor study.   python3 study.py factors PANELS MARKET SEGMENT"""
import sys, os, json, numpy as np, pandas as pd
import engine as E, features as X
HERE = os.path.dirname(os.path.abspath(__file__)); OUT = f"{HERE}/out"
SEG = {  # market: panel, fill, slots, haircut on a name whose data ends, and the segments
 "US": dict(fill="close", slots=20, haircut=0.0, seg={"train": ("US_F", "2008-01-02", "2015-12-31"), "val": ("US_F", "2016-01-04", "2019-12-31"),
            "oos": ("US_F", "2020-01-02", "2026-12-28"), "oos_old": ("US_B", "1997-01-02", "2007-12-31"), "oos_small": ("SMALL", "2015-03-23", "2017-03-31")}),
 "CRYPTO": dict(fill="open", slots=10, haircut=0.10, seg={"train": ("CRYPTO", "2018-03-06", "2020-12-31"), "val": ("CRYPTO", "2021-01-01", "2022-12-31"), "oos": ("CRYPTO", "2023-01-01", "2026-11-30")}),
 "TW": dict(fill="open", slots=20, haircut=0.0, seg={"train": ("TW", "2015-10-01", "2018-12-31"), "val": ("TW", "2019-01-02", "2021-04-29"), "oos": ("TW_OOS", "2021-05-03", "2026-11-30")})}

class Seg:
    """One segment. Rows after its end are deleted before anything is computed; earlier rows are warm-up only."""
    def __init__(s, panels, market, seg, survivors_only=False):
        if seg.startswith("oos") and not os.path.exists(f"{OUT}/frozen_{market}.json"):
            sys.exit(f"refused: {market} {seg} is out of sample and out/frozen_{market}.json does not exist yet")
        cfg = SEG[market]; name, a, b = cfg["seg"][seg]
        z = np.load(f"{panels}/{name}.npz"); d = z["dates"]; n = int(np.searchsorted(d, np.datetime64(b), "right"))
        p = {k: (z[k] if k == "ids" else z[k][:n]) for k in z.files}
        s.alive = np.isfinite(z["c"][-1]) & z["member"][-1] if survivors_only else None
        s.market, s.seg, s.cfg, s.p = market, seg, cfg, p
        s.F, s.X = X.build(p, market == "CRYPTO", name == "US_B")
        s.a = int(np.searchsorted(d[:n], np.datetime64(a))); s.b = n - 1; s.dates = d[:n]
        s.fill = p["c"] if cfg["fill"] == "close" else p["o"]
        s.width = np.where(np.isfinite(s.X["theta"]), s.X["theta"], 0.0)
        live = np.zeros(p["c"].shape, bool); live[s.a:s.b] = True
        s.valid = s.X["valid"] & live
        if s.alive is not None: s.valid &= s.alive[None, :]
        s.down = s.X["down"] & s.valid
        s.mret = np.append(0.0, p["mkt"][s.a + 1:s.b + 1] / p["mkt"][s.a:s.b] - 1)
        s._m = {}
    def exsig(s, x): n = E.EXITS[x][1]; return s.X[n] if n else np.zeros(s.valid.shape, bool)
    def trades(s, want, x, cost=None, H=None):
        """Every signal in `want` as its own trade (matrix)."""
        cb, cs = cost if cost is not None else E.COST[s.market]
        h, n, st, tl = E.EXITS[x] if H is None else (H, None, 0, 0)
        return E.trade_matrix(want, s.fill, s.p["c"], s.p["buyok"], s.p["sellok"], s.exsig(x) if H is None else np.zeros(want.shape, bool), s.width, h, n is not None, bool(st), bool(tl), cb, cs, s.cfg["haircut"], s.b)
    def matrix(s, x, cost=None):
        k = (x, cost)
        if k not in s._m: s._m[k] = s.trades(s.valid, x, cost)
        return s._m[k]
    def account(s, sig, x, cost=None, slots=None, seed=1):
        cb, cs = cost if cost is not None else E.COST[s.market]; h, n, st, tl = E.EXITS[x]
        return E.portfolio(sig & s.valid, s.fill, s.p["c"], s.p["buyok"], s.p["sellok"], s.exsig(x), s.width, h, n is not None, bool(st), bool(tl), cb, cs, s.cfg["haircut"], slots or s.cfg["slots"], s.a, s.b, seed)
    @property
    def per_year(s): return 365.0 if s.market == "CRYPTO" else 252.0

def hac(x, lag):
    """Mean, t value (Newey-West), n."""
    x = x[np.isfinite(x)]; n = len(x)
    if n < 20: return np.nan, np.nan, n
    e = x - x.mean(); v = e @ e / n
    for k in range(1, min(lag, n - 1) + 1): v += 2 * (1 - k / (lag + 1)) * (e[k:] @ e[:-k]) / n
    return x.mean(), x.mean() / np.sqrt(max(v, 1e-18) / n), n

def alpha(r, m, lag=10):
    """OLS alpha per day of r on m, with a HAC t value, and beta."""
    A = np.column_stack([np.ones(len(m)), m]); inv = np.linalg.inv(A.T @ A); co = inv @ A.T @ r; e = r - A @ co; u = A * e[:, None]
    S = u.T @ u
    for k in range(1, lag + 1): g = u[k:].T @ u[:-k]; S += (1 - k / (lag + 1)) * (g + g.T)
    V = inv @ S @ inv
    return co[0], co[0] / np.sqrt(max(V[0, 0], 1e-30)), co[1]

def p_two(t):
    from math import erfc, sqrt
    return erfc(abs(t) / sqrt(2)) if np.isfinite(t) else np.nan

def bh(p, q=0.10):
    p = np.asarray(p, float); ok = np.isfinite(p); o = np.argsort(np.where(ok, p, 2)); m = ok.sum(); out = np.zeros(len(p), bool)
    if m:
        c = np.where(p[o][:m] <= q * np.arange(1, m + 1) / m)[0]
        if len(c): out[o[:c.max() + 1]] = True
    return out

def daydiff(R, f, g, least=3):
    """Per day: mean R where f, minus mean R where g. A market move on that day cancels out."""
    ok = np.isfinite(R); a, b = f & ok, g & ok; na, nb = a.sum(1), b.sum(1); Z = np.where(ok, R, 0.0)
    with np.errstate(all="ignore"): d = (Z * a).sum(1) / na - (Z * b).sum(1) / nb
    return np.where((na >= least) & (nb >= least), d, np.nan), na

def factor_table(s, pool, horizons=(5, 20, 60)):
    rows = []
    for h in horizons:
        R, _ = s.trades(s.valid, None, (0.0, 0.0), H=h)
        for k, f in s.F.items():
            use = pool & (s.X["has_vol"] if k in X.VOL else s.X["has_hl"] if k in X.HL else True)
            if k in X.MARKET:                            # the same for every name: compare days, not names
                with np.errstate(all="ignore"): day = np.where((use & np.isfinite(R)).sum(1) >= 3, np.nanmean(np.where(use, R, np.nan), axis=1), np.nan)[s.a:s.b]
                g = f[s.a:s.b, 0]; ok = np.isfinite(day); n = int((ok & g).sum())
                if n < 20 or (ok & ~g).sum() < 20: m = t = np.nan
                else:
                    y, w = day[ok], g[ok].astype(float); m, t, _ = slope(y, w, h)
                ev = float(np.nanmean(np.where(use & f, R, np.nan))) if n else np.nan; nev = int((use & f & np.isfinite(R)).sum())
            else:
                d, na = daydiff(R[s.a:s.b], (use & f)[s.a:s.b], (use & ~f)[s.a:s.b]); m, t, n = hac(d, h)
                x = R[use & f]; x = x[np.isfinite(x)]; ev = float(x.mean()) if len(x) else np.nan; nev = len(x)
            y = R[use & f]; y = y[np.isfinite(y)]
            rows.append(dict(market=s.market, seg=s.seg, h=h, factor=k, events=nev, days=n, mean=ev, median=float(np.median(y)) if len(y) else np.nan, win=float((y > 0).mean()) if len(y) else np.nan, edge=m, t=t, p=p_two(t)))
        base = R[pool]; base = base[np.isfinite(base)]
        rows.append(dict(market=s.market, seg=s.seg, h=h, factor="(pool)", events=len(base), mean=float(base.mean()), median=float(np.median(base)), win=float((base > 0).mean())))
    return pd.DataFrame(rows)

def event_excess(s, pool, h=20):
    """Supplement (A1.3): every event minus the same-day mean of the other names in the pool, clustered by month."""
    R, _ = s.trades(s.valid, None, (0.0, 0.0), H=h); ok = np.isfinite(R) & pool; mon = s.dates.astype("datetime64[M]").astype(int); rows = []
    for k, f in s.F.items():
        if k in X.MARKET: continue
        a = ok & f; b = ok & ~f; nb = b.sum(1); base = np.where(b, R, 0.0).sum(1) / np.maximum(nb, 1); t, i = np.where(a & (nb >= 3)[:, None])
        if len(t) < 20: rows.append(dict(factor=k, events=len(t))); continue
        x = R[t, i] - base[t]; g = pd.Series(x - x.mean()).groupby(mon[t]).sum(); se = np.sqrt((g ** 2).sum()) / len(x)
        rows.append(dict(factor=k, events=len(x), months=len(g), excess=x.mean(), excess_median=float(np.median(x)), t=x.mean() / se, p=p_two(x.mean() / se)))
    d = pd.DataFrame(rows).assign(market=s.market, seg=s.seg); d["fdr10"] = bh(d.p) if "p" in d else False
    return d

def slope(y, w, lag):
    a, t, b = alpha(y, w, lag); A = np.column_stack([np.ones(len(w)), w]); inv = np.linalg.inv(A.T @ A); co = inv @ A.T @ y; e = y - A @ co; u = A * e[:, None]; S = u.T @ u
    for k in range(1, lag + 1): g = u[k:].T @ u[:-k]; S += (1 - k / (lag + 1)) * (g + g.T)
    V = inv @ S @ inv
    return co[1], co[1] / np.sqrt(max(V[1, 1], 1e-30)), len(y)

def fama_macbeth(s, pool, names, h=20):
    """Daily cross-section of forward returns on all factors at once: what each adds when the others are known."""
    R, _ = s.trades(s.valid, None, (0.0, 0.0), H=h); B = []
    for t in range(s.a, s.b):
        i = pool[t] & np.isfinite(R[t]) & (s.X["has_vol"][t] & s.X["has_hl"][t])
        if i.sum() < 40: continue
        A = np.column_stack([np.ones(i.sum())] + [s.F[k][t, i].astype(float) for k in names]); use = np.r_[True, (A[:, 1:].sum(0) >= 2) & ((1 - A[:, 1:]).sum(0) >= 2)]
        co = np.full(A.shape[1], np.nan); co[use] = np.linalg.lstsq(A[:, use], R[t, i], rcond=None)[0]; B.append(co)
    B = np.array(B) if B else np.full((0, len(names) + 1), np.nan)
    return pd.DataFrame([dict(factor=k, coef=x[0], t=x[1], days=x[2]) for k, x in ((k, hac(B[:, j + 1], h)) for j, k in enumerate(names))])

CORE = ["rsv_le10", "rsv_turn", "ma20_turn", "ded20", "ded60", "fib_shallow", "fib_deep", "zz_up", "ew5", "abc", "w3break"]
OTHER = ["vol_cap", "vol_dry", "vspike", "vcontract", "hammer", "div_rsi", "idio", "mom_pos", "lowvol", "liquid"]
def interactions(s, pool, h=20):
    """Extra return of having A and B together, beyond the sum of the two alone (same-day comparison)."""
    R, _ = s.trades(s.valid, None, (0.0, 0.0), H=h); rows = []
    al = CORE + OTHER
    for i, a in enumerate(CORE):
        for b in al[i + 1:]:
            use = pool & s.X["has_vol"] & s.X["has_hl"]; A, B = s.F[a], s.F[b]; cell = []
            for q in (A & B, A & ~B, ~A & B, ~A & ~B):
                z = (use & q & np.isfinite(R))[s.a:s.b]; n = z.sum(1)
                with np.errstate(all="ignore"): cell.append(np.where(n >= 2, np.where(z, R[s.a:s.b], 0).sum(1) / n, np.nan))
            m, t, n = hac(cell[0] - cell[1] - cell[2] + cell[3], h)
            j = R[use & A & B]; j = j[np.isfinite(j)]
            rows.append(dict(market=s.market, seg=s.seg, a=a, b=b, days=n, both_events=len(j), both_mean=float(j.mean()) if len(j) else np.nan, extra=m, t=t, p=p_two(t)))
    d = pd.DataFrame(rows); d["fdr10"] = bh(d.p); return d

if __name__ == "__main__":
    _, panels, market, seg = sys.argv[1:5]; s = Seg(panels, market, seg); os.makedirs(OUT, exist_ok=True)
    a = factor_table(s, s.down).assign(pool="down"); b = factor_table(s, s.valid, (20,)).assign(pool="all")
    pd.concat([a, b]).to_csv(f"{OUT}/factors_{market}_{seg}.csv", index=False, float_format="%.6g")
    fama_macbeth(s, s.down, [k for k in s.F if k not in X.MARKET and k not in ("rsv_le1", "fib_touch", "placebo_touch", "mom_neg", "ma20_up", "fib618_year")]).to_csv(f"{OUT}/joint_{market}_{seg}.csv", index=False, float_format="%.6g")
    interactions(s, s.down).to_csv(f"{OUT}/interactions_{market}_{seg}.csv", index=False, float_format="%.6g")
    event_excess(s, s.down).to_csv(f"{OUT}/events_{market}_{seg}.csv", index=False, float_format="%.6g")
    print("written", market, seg)
