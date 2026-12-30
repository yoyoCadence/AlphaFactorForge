"""Strategy generation on Train, selection on Validation, freeze.
python3 search.py train PANELS MARKET | validate PANELS MARKET | freeze MARKET"""
import sys, os, json, itertools, hashlib, multiprocessing as mp, numpy as np, pandas as pd
import engine as E, features as X
from study import Seg, alpha, hac, OUT, SEG, p_two

TRIGGERS = ["rsv_le10", "rsv_le1", "rsv_turn", "kd_cross", "rsi2_le5", "ded20", "ma20_turn", "reclaim20", "zz_up", "ew5", "abc", "w3break", "hammer", "div_rsi"]
STATES = ["none", "down"]
FILTERS = ["none", "vol_cap", "vol_dry", "vspike", "vcontract", "fib_shallow", "fib_deep", "fib_touch", "ded60", "mkt_panic", "mkt_up200", "mkt_fall", "idio", "mom_pos", "mom_neg", "lowvol"]
# rules of the Muse simulator, taken over unchanged: never tuned, never selected, reported on every segment
MUSE = {"muse_rsv5_hold10": ("rsv5", "T10"), "muse_rsv1_rsv80": ("rsv1", "R80"), "muse_rsv5_fib": ("rsv5fib", "T10"), "muse_rsv5_deduction": ("rsv5ded", "R80"), "muse_rsv5_ma60": ("rsv5ma", "T10")}

INDEX = {"US": ["panic80_up200|10", "panic80_up200|20"], "CRYPTO": ["fall_turn|20", "fall_turn|10"], "TW": ["panic80_over|60", "panic80_over|10"]}   # amendment A2.4

def signal(s, name):
    """name = trigger|state|filter|filter2|exit"""
    if name in MUSE:
        k, x = MUSE[name]; r = s.X["rsv"] <= 5
        return {"rsv5": r, "rsv1": s.X["rsv"] <= 1, "rsv5fib": r & s.F["fib618_year"], "rsv5ded": s.X["muse_ded"], "rsv5ma": s.X["muse_ma60"]}[k] & s.valid, x
    if name == "COMPOSITE":
        import composite; return composite.score_signal(s), "T20"
    t, st, f, g, x = name.split("|"); q = s.valid & (s.F[t] if t != "always" else True)
    if st == "down": q = q & s.X["down"]
    for k in (f, g):
        if k != "none": q = q & s.F[k]
    return q, x

def grid_always():                                  # amendment A1.1: no signal on the name itself
    one = ["|".join(("always", st, f, "none", x)) for st, f, x in itertools.product(STATES, FILTERS, E.EXITS)]
    two = ["|".join(("always", st, *sorted((m, f)), x)) for st, m, f, x in itertools.product(STATES, ("mkt_panic", "mkt_fall"), FILTERS[1:], E.EXITS) if not f.startswith("mkt")]
    return one + two
def grid(): return ["|".join((t, st, f, "none", x)) for t, st, f, x in itertools.product(TRIGGERS, STATES, FILTERS, E.EXITS)]

def drawdown(eq): return float((eq / np.maximum.accumulate(eq) - 1).min())

def measure(s, name, cost=None, seed=1, slots=None, full=False):
    sig, x = signal(s, name); eq, ex, tr = s.account(sig, x, cost, slots, seed); r = np.append(0.0, eq[1:] / eq[:-1] - 1); y = s.per_year; n = len(tr)
    a, t, b = alpha(r, s.mret); h = len(r) // 2
    a1, a2 = (alpha(r[:h], s.mret[:h])[0], alpha(r[h:], s.mret[h:])[0]) if n else (0, 0)
    sd = r.std(); tv = tr[:, 4] if n else np.array([np.nan])
    d = dict(name=name, trades=n, total=eq[-1] - 1, cagr=eq[-1] ** (y / len(r)) - 1 if eq[-1] > 0 else -1, sharpe=r.mean() / sd * np.sqrt(y) if sd > 0 else 0.0, mdd=drawdown(eq), exposure=ex.mean(),
             mean=tv.mean(), median=np.median(tv), win=(tv > 0).mean(), alpha_y=a * y, alpha_t=t if n else np.nan, beta=b, a_first=a1 * y, a_second=a2 * y)
    return (d, eq, ex, tr, r) if full else (d, r.astype(np.float32))

S = None
def job(n): return measure(S, n)
def run(s, names):
    global S; S = s
    with mp.get_context("fork").Pool(4) as p: out = p.map(job, names, chunksize=32)
    return pd.DataFrame([o[0] for o in out]), np.array([o[1] for o in out])

def smooth(d):
    """Half the candidate's own alpha t, half the median of its neighbours (one component changed): a lone peak scores low."""
    p = d.name.str.split("|", expand=True); t = d.alpha_t.fillna(-9).to_numpy(); ix = {n: i for i, n in enumerate(d.name)}; out = np.zeros(len(d))
    dom = [TRIGGERS, STATES, FILTERS, ["none"], list(E.EXITS)]
    for i, parts in enumerate(p.itertuples(index=False)):
        nb = []
        for j in range(5):
            for v in dom[j]:
                if v != parts[j]:
                    q = list(parts); q[j] = v; k = ix.get("|".join(q))
                    if k is not None: nb.append(t[k])
        out[i] = 0.5 * t[i] + 0.5 * np.median(nb)
    return out

def eligible(d, least): return (d.trades >= least) & (d["mean"] > 0) & (d.a_first > 0) & (d.a_second > 0) & (d.mdd > -0.5)

def dsr(sr, T, sk, ku, srs):
    """Deflated Sharpe ratio (Bailey & Lopez de Prado): chance that the true Sharpe is above what the best of N lucky tries would show."""
    from scipy.stats import norm
    N = len(srs); v = np.var(srs); g = 0.5772156649; z = np.sqrt(v) * ((1 - g) * norm.ppf(1 - 1 / N) + g * norm.ppf(1 - 1 / (N * np.e)))
    return float(norm.cdf((sr - z) * np.sqrt(T - 1) / np.sqrt(max(1 - sk * sr + (ku - 1) / 4 * sr * sr, 1e-9))))

def reality(ret, m, B=500, block=20, seed=3):
    """White's reality check on daily alpha (return minus beta times market): p value that the best of all tries is luck."""
    rng = np.random.default_rng(seed); T = ret.shape[1]; mm = m - m.mean(); b = (ret @ mm) / (mm @ mm); e = ret - b[:, None] * m[None, :]; mu = e.mean(1); sd = e.std(1); k = sd > 0
    e, mu, sd = e[k], mu[k], sd[k]; best = (mu / sd).max(); W = np.zeros((B, T), np.float32)
    for i in range(B):
        t = 0
        while t < T:
            n = rng.geometric(1 / block); j = rng.integers(T); q = (j + np.arange(min(n, T - t))) % T; np.add.at(W[i], q, 1.0); t += n
    null = ((e @ W.T) / T - mu[:, None]) / sd[:, None]
    return float((null.max(0) >= best).mean()), float(best * np.sqrt(T))

def random_same_day(s, sig, x, pool, runs=500, seed=11):
    """Same dates, same number of names, same exit, same cost; the names are drawn from the pool of that day."""
    R, _ = s.matrix(x); ok = np.isfinite(R); a = sig & ok; g = pool & ok; rng = np.random.default_rng(seed); tot = np.zeros(runs); n = 0
    for t in np.where(a.any(1))[0]:
        k = int(a[t].sum()); v = R[t, g[t] | a[t]]; n += k; tot += rng.permuted(np.tile(v, (runs, 1)), axis=1)[:, :k].sum(1)
    me = R[a].mean() if n else np.nan
    return me, tot / max(n, 1), float((me > tot / max(n, 1)).mean() * 100) if n else np.nan

def train(panels, market):
    s = Seg(panels, market, "train"); g = grid(); d, r = run(s, g); d["score"] = smooth(d); d["stage"] = 1
    e = d[eligible(d, 100)].copy(); e["trigger"] = e.name.str.split("|").str[0]
    top = e.sort_values("score", ascending=False).groupby("trigger").head(5).head(30)
    second = []
    for n in top.name:
        q = n.split("|")
        for f in FILTERS[1:]:
            if f != q[2] and q[2] != "none": second.append("|".join((q[0], q[1], *sorted((q[2], f)), q[4])))
    second = sorted(set(second)); d2, r2 = run(s, second) if second else (d.head(0), r[:0]); d2["stage"] = 2; d2["score"] = d2.alpha_t
    dm, rm = run(s, list(MUSE)); dm["stage"] = 0
    da, ra = run(s, grid_always()); da["stage"] = 3; da["score"] = da.alpha_t; r2 = np.vstack([r2, ra]) if len(r2) else ra
    a = pd.concat([d, d2, da, dm], ignore_index=True); R = np.vstack([r, r2]); ok = np.concatenate([d.trades, d2.trades, da.trades]) >= 30
    pv, tb = reality(R[ok], s.mret.astype(np.float32)); srs = (R[ok].mean(1) / np.where(R[ok].std(1) > 0, R[ok].std(1), np.inf))
    os.makedirs(OUT, exist_ok=True); a.to_csv(f"{OUT}/trials_{market}_train.csv.gz", index=False, float_format="%.5g")
    e2 = d2[eligible(d2, 100)].copy(); e2["trigger"] = e2.name.str.split("|").str[0]
    # a second filter must earn its place: it is taken only when it lifts the alpha t of its parent by 0.5 or more
    par = dict(zip(d.name, d.alpha_t)); up = []
    for n, t in zip(e2.name, e2.alpha_t):
        q = n.split("|"); up.append(t - max(par["|".join((q[0], q[1], f, "none", q[4]))] for f in (q[2], q[3])) >= 0.5)
    pick = pd.concat([top, e2[up]] if len(e2) else [top]).sort_values("score", ascending=False).groupby("trigger").head(6).head(40)
    pick = pd.concat([pick, da[eligible(da, 100)].sort_values("score", ascending=False).head(5).assign(trigger="always")])
    meta = dict(market=market, tried=len(a) - len(MUSE), with_30_trades=int(ok.sum()), eligible_stage1=len(e), stage2=len(second), stage2_kept=int(np.sum(up)), reality_check_p=pv, best_alpha_t_like=tb,
                sharpe_daily_mean=float(srs.mean()), sharpe_daily_sd=float(srs.std()), share_positive_alpha=float((d.alpha_t > 0).mean()), picked=pick.name.tolist())
    np.save(f"{panels}/sr_{market}.npy", srs); json.dump(meta, open(f"{OUT}/train_{market}.json", "w"), indent=1)
    print(json.dumps({k: v for k, v in meta.items() if k != "picked"})); print(pick.drop(columns=["stage", "a_first", "a_second"]).to_string(index=False, float_format="%.3g"))

def validate(panels, market):
    meta = json.load(open(f"{OUT}/train_{market}.json")); s = Seg(panels, market, "val"); names = meta["picked"] + list(MUSE); rows = []
    for n in names:
        d, r = measure(s, n); sig, x = signal(s, n); pool = s.down if "|down|" in n else s.valid
        me, ran, pc = random_same_day(s, sig, x, pool); st, _ = measure(s, n, E.STRESS[market])
        rows.append(dict(d, signals=int((sig & np.isfinite(s.matrix(x)[0])).sum()), signal_mean=me, random_mean=ran.mean(), random_pct=pc, stress_mean=st["mean"], stress_alpha_t=st["alpha_t"]))
    v = pd.DataFrame(rows); v["passed"] = (v.trades >= 30) & (v["mean"] > 0) & (v.alpha_y > 0) & (v.random_pct >= 90) & (v.stress_mean > 0) & ~v.name.isin(list(MUSE))
    v.to_csv(f"{OUT}/validation_{market}.csv", index=False, float_format="%.5g"); print(v.drop(columns=["a_first", "a_second"]).to_string(index=False, float_format="%.3g"))

def freeze(market):
    v = pd.read_csv(f"{OUT}/validation_{market}.csv"); c = v[v.passed].copy(); c["trigger"] = c.name.str.split("|").str[0]
    c = c.sort_values("alpha_t", ascending=False).groupby("trigger").head(1).head(3); f = dict(market=market, candidates=c.name.tolist() + ["COMPOSITE"], reference=list(MUSE), index=INDEX[market])
    if not len(c):                                       # nothing passed: the best failure is still run, as a record, and cannot be promoted
        w = v[~v.name.isin(list(MUSE))].sort_values("alpha_t", ascending=False); f["failed_validation"] = w.name.head(1).tolist()
    f["sha256"] = {k: hashlib.sha256(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), k), "rb").read()).hexdigest() for k in ("panel.py", "features.py", "engine.py", "study.py", "search.py", "composite.py", "market_level.py", "oos.py")}
    f["composite"] = json.load(open(f"{OUT}/composite_{market}.json"))
    json.dump(f, open(f"{OUT}/frozen_{market}.json", "w"), indent=1); print(json.dumps(f, indent=1))

if __name__ == "__main__":
    if sys.argv[1] == "freeze": freeze(sys.argv[2])
    else: {"train": train, "validate": validate}[sys.argv[1]](sys.argv[2], sys.argv[3])
