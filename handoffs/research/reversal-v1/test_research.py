"""python3 test_research.py PANEL_DIR [PANEL ...]  -- checks that must hold before any result is read."""
import sys, numpy as np
import engine as E, features as X
rng = np.random.default_rng(7)

def load(d, m, rows=None, cols=None):
    z = np.load(f"{d}/{m}.npz"); p = {k: z[k] for k in z.files}
    if cols is not None:
        for k in ("o", "h", "l", "c", "v", "dv", "member", "buyok", "sellok"): p[k] = p[k][:, cols]
        p["ids"] = p["ids"][cols]
    return cut(p, rows) if rows else p

def cut(p, n): return {k: (x if k == "ids" else x[:n]) for k, x in p.items()}

def test_causality(d):
    """A factor computed with the future deleted equals the factor computed with the future present."""
    for m in (sys.argv[2:] or ("US_F", "US_B", "CRYPTO", "TW", "SMALL")):
        T, N = np.load(f"{d}/{m}.npz")["c"].shape
        p = load(d, m, cols=np.sort(rng.choice(N, 150, replace=False)))
        F, H = X.build(p, m == "CRYPTO", m == "US_B")
        for t0 in rng.integers(500, T - 5, 3):
            f, h = X.build(cut(p, t0), m == "CRYPTO", m == "US_B")
            for full, part in ((F, f), (H, h)):
                for k in part: assert np.array_equal(full[k][:t0][-40:], part[k][-40:], equal_nan=part[k].dtype.kind == "f"), (m, k, t0)
        # split and dividend factors rescale a whole history: the factors must not care
        # (powers of two multiply without rounding, so not one cell may differ)
        s = rng.choice([.125, .25, .5, 2., 4., 8.], p["c"].shape[1]); q = dict(p)
        for k in "ohlc": q[k] = p[k] * s
        g, _ = X.build(q, m == "CRYPTO", m == "US_B")
        bad = {k: int((F[k] != g[k]).sum()) for k in F if (F[k] != g[k]).any()}
        assert not bad, (m, F["zz_up"].size, bad)
        print("  causal and scale-free:", m, len(F), "factors")

def slow(sig, fill, c, buyok, sellok, exsig, width, H, us, st, tl, cb, cs, hc, end):
    """The exit rules written a second time, in plain Python and in another shape, as the reference."""
    out = {}
    for i in range(c.shape[1]):
        bars = [t for t in range(end + 1) if np.isfinite(c[t, i])]
        for t in range(end):
            if not sig[t, i] or t + 1 > (bars[-1] if bars else -1) or not buyok[t + 1, i] or np.isnan(fill[t + 1, i]): continue
            paid = fill[t + 1, i] * (1 + cb); closes = []; due = None
            for s in range(t + 1, bars[-1] + 1):
                if due is not None and sellok[s, i] and np.isfinite(fill[s, i]): out[t, i] = fill[s, i] * (1 - cs) / paid - 1; break
                if s == bars[-1]: out[t, i] = c[s, i] * (1 - cs) * (1 if s == end else 1 - hc) / paid - 1; break
                if np.isfinite(c[s, i]):
                    closes.append(c[s, i]); n = s - t
                    if n >= H or (us and exsig[s, i]) or (st and width[t, i] > 0 and c[s, i] <= fill[t + 1, i] * (1 - width[t, i])) or (tl and width[t, i] > 0 and c[s, i] <= max(closes) * (1 - width[t, i])): due = s
    return out

def test_engine():
    for trial in range(40):
        T, N = 90, 5
        c = 100 * np.exp(np.cumsum(rng.normal(0, .04, (T, N)), 0)); o = c * np.exp(rng.normal(0, .01, (T, N)))
        c[rng.random((T, N)) < .03] = np.nan; o[np.isnan(c)] = np.nan
        if trial % 2: c[60:, 0] = o[60:, 0] = np.nan          # a delisted name
        ok = np.isfinite(c); so = ok & (rng.random((T, N)) > .1); bo = ok & (rng.random((T, N)) > .1)
        sig = rng.random((T, N)) < .15; ex = rng.random((T, N)) < .1; w = np.full((T, N), .06)
        H = int(rng.integers(1, 15)); us, st, tl = (bool(x) for x in rng.integers(0, 2, 3))
        a = (sig, o, c, bo, so, ex, w, H, us, st, tl, .001, .002, .1)
        R, L = E.trade_matrix(*a, T - 1); ref = slow(*a, T - 1)
        assert set(zip(*np.where(np.isfinite(R)))) == set(ref)
        for k, x in ref.items(): assert abs(R[k] - x) < 1e-12, (k, R[k], x)
        # one shared account: each of its trades is one of the stand-alone trades, and the cash adds up
        eq, exp, tr = E.portfolio(*a, 3, 0, T - 1, trial)
        assert eq[0] == 1 and np.isfinite(eq).all() and (exp <= 1 + 1e-9).all()
        for i, ts, ti, to, r, pnl in tr: assert abs(R[int(ts), int(i)] - r) < 1e-12 and ti == ts + 1 and to > ts
        done = int((tr[:, 3] == T - 1).sum())
        assert abs(1 + tr[:, 5].sum() - eq[-1]) < 1e-9, (tr[:, 5].sum(), eq[-1], done)
    print("  engine equals the slow reference; the account adds up")

def test_switch():
    """The index benchmarks trade like the strategies: decided at the close of t, filled at o[t+1], in cash and shares."""
    from oos import switch
    for trial in range(20):
        T = 60; c = 100 * np.exp(np.cumsum(rng.normal(0, .03, T))); o = c if trial % 2 else c * np.exp(rng.normal(0, .02, T)); on = (rng.random(T) < .5).astype(float)
        cash, q, eq = 1.0, 0.0, [1.0]; a, b = 5, 55
        for t in range(a + 1, b + 1):
            if on[t - 1] and not q: q, cash = cash * (1 - .002) / o[t], 0.0
            elif not on[t - 1] and q: cash, q = q * o[t] * (1 - .003), 0.0
            eq.append(cash + q * c[t])
        assert np.abs(np.cumprod(1 + switch(on, c, o, a, b, .002, .003)) - eq).max() < 1e-12
    print("  index benchmarks fill like the strategies")

def test_zigzag():
    c = np.array([100, 90, 80, 70, 75, 80, 85, 80, 74, 78, 84, 90, 96.])[:, None]
    P, typ, up, dn = X.zigzag(c, np.full(c.shape, .10))
    assert list(np.where(dn[:, 0])[0]) == [1, 8] and list(np.where(up[:, 0])[0]) == [5, 10]   # low 70 is known at 80 (>= 77), not at 70
    assert P[0, 5, 0] == 70 and P[0, 8, 0] == 85 and P[0, 10, 0] == 74 and P[1, 10, 0] == 85
    print("  a pivot is known only on the bar that confirms it")

def test_planted():
    """A planted edge is found and pure noise is not: guards the measurement itself."""
    T, N = 1500, 80; z = rng.normal(0, .02, (T, N)); s = rng.random((T, N)) < .03
    z[1:] += .01 * s[:-1]; c = 100 * np.exp(np.cumsum(z, 0)); ok = np.ones((T, N), bool)
    for q, lo, hi in ((s, .007, .013), (rng.random((T, N)) < .03, -.002, .002)):
        R, _ = E.trade_matrix(q, np.vstack([c[:1], c[:-1]]), c, ok, ok, ok, c * 0, 1, False, False, False, 0., 0., 0., T - 1)
        assert lo < np.nanmean(R) < hi, np.nanmean(R)
    print("  planted edge measured, noise near zero")

if __name__ == "__main__":
    test_zigzag(); test_switch(); test_engine(); test_planted(); test_causality(sys.argv[1]); print("all passed")
