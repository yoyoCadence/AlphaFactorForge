"""Checks made for the review of the proposal (2026-12-30). Simulated prices only.
  python3 -I review.py shift            does a test pass rules without skill that enter after wild days? (R1)
  python3 -I review.py calibrate BARS wild|random   false alarms of the block bootstrap of statistics-v2 at small levels
  python3 -I review.py levels           the same against a plain t-test, and what small levels cost
  python3 -I review.py runs             how many runs the acceptance rule of the bootstrap needs
  python3 -I review.py choose           choosing again every year against fixed candidates (R2, R4)
  python3 -I review.py gate HOLD        the whole set of rules on 15 yearly folds, 2009 to 2023, 0050 and 0056
  python3 -I review.py adjust           do signals from adjusted prices see the future? (R5)"""
import sys, numpy as np
from numba import njit
D, VOL, DRIFT, COST = 243, 0.19, 0.10, 0.005
pc = lambda v: f"{100 * np.mean(v):5.1f}%"

@njit(cache=False)
def garch(z, a, b, sd):                                     # z has mean square 1; the variance starts at its average
    r = np.empty(len(z)); v = 1.0
    for i in range(len(z)): r[i] = v ** .5 * z[i]; v = 1 - a - b + a * r[i] ** 2 + b * v
    return r * sd
def prices(g, n, burn=500): return garch(g.standard_t(5, n + burn) * (3 / 5) ** .5, .10, .89, VOL / D ** .5)[burn:]
@njit(cache=False)
def hold_after(flag, h):                                    # flag known at the close of day t, in the market for the h days after it
    p = np.zeros(len(flag)); starts = []; t = 0
    while t < len(flag) - h - 1:
        if flag[t]: p[t + 1:t + 1 + h] = 1; starts.append(t + 1); t += h
        else: t += 1
    return p, np.array(starts)
def wild(r, h, q=.85):
    c = np.r_[0, np.cumsum(r)]; c2 = np.r_[0, np.cumsum(r * r)]; v = np.full(len(r), np.nan); v[19:] = (c2[20:] - c2[:-20]) / 20 - ((c[20:] - c[:-20]) / 20) ** 2
    return hold_after(np.nan_to_num(v) > np.nanquantile(v, q), h)
def at_random(g, n, k, h): s = np.sort(g.integers(0, n - k * h + 1, k)) + np.arange(k) * h; p = np.zeros(n); p[(s[:, None] + np.arange(h)).ravel()] = 1; return p, s
@njit(cache=False)
def bootstrap(x, L, B, seed):                               # p-value of research-confirmation-statistics-v2: circular blocks, stretched when longer blocks vary more
    np.random.seed(seed); n = len(x); c = np.empty(2 * n + 1); c[0] = 0
    for i in range(2 * n): c[i + 1] = c[i] + x[i % n]
    S = c[n]; m = S / n; b = np.zeros(2)
    for j, l in enumerate((L, 2 * L)):
        for t in range(n): b[j] += (c[t + l] - c[t] - l * m) ** 2
        b[j] /= n * l
    F = 2 * b[1] - b[0]; k = (F / b[0]) ** .5 if b[0] > 0 and F > b[0] else 1.0; q, rest = n // L, n % L; hit = 0
    for _ in range(B):
        s = 0.0
        for _ in range(q): t = np.random.randint(0, n); s += c[t + L] - c[t]
        if rest: t = np.random.randint(0, n); s += c[t + rest] - c[t]
        hit += k * (s - S) >= S
    return (hit + 1) / (B + 1)
@njit(cache=False)
def shifted(p, r, cut, B, seed):                            # the first draft: turn the positions of every fold by a random number of days
    np.random.seed(seed); own = (p * r).sum(); hit = 0
    for _ in range(B):
        s = 0.0
        for f in range(len(cut) - 1):
            a, b = cut[f], cut[f + 1]; n = b - a; k = np.random.randint(0, n)
            for i in range(n): s += p[a + (i + k) % n] * r[a + i]
        hit += s >= own
    return (hit + 1) / (B + 1)
@njit(cache=False)
def entry_v2(starts, h, r, B, seed):                        # random-entry-v2 for trades of equal length: share of random placements that are beaten
    np.random.seed(seed); n = len(r); c = np.zeros(n + 1)
    for i in range(n): c[i + 1] = c[i] + r[i]
    k = len(starts); free = n - k * h; own = 0.0; hit = 0
    for s in starts: own += c[min(n, s + h)] - c[s]
    for _ in range(B):
        o = np.sort(np.random.randint(0, free + 1, k)); s = 0.0
        for i in range(k): s += c[o[i] + (i + 1) * h] - c[o[i] + i * h]
        hit += own > s
    return hit / B
R3 = lambda n: round(n ** (1 / 3))
def folds(n, k): return np.linspace(0, n, k + 1).astype(int)

def shift(runs=2000, B=999):
    n = 15 * D; print("no skill, no costs, 15 years. Passing at 5%: turned inside 5 folds | inside 15 folds | random-entry-v2 | the same on the last 4.7 years only | daily timing gain, block bootstrap || trades | runs with entries in 10 or more, 8 or more of the 15 years")
    for h in (5, 20):
        for name in ("after wild days", "at random"):
            g = np.random.default_rng(21); out = []; k = 0; years = []
            for i in range(runs):
                r = prices(g, n) + DRIFT / D; p, s = wild(r, h); k += len(s)
                if name == "at random": p, s = at_random(g, n, max(1, len(s)), h)
                y = len(set(s // D)); years.append((y >= 10, y >= 8)); x = (p - p.mean()) * r; last = n - int(4.7 * D); z = s[s >= last] - last
                out.append((shifted(p, r, folds(n, 5), B, i) <= .05, shifted(p, r, folds(n, 15), B, i) <= .05, entry_v2(s, h, r, B, i) >= .95, len(z) > 0 and entry_v2(z, h, r[last:], B, i) >= .95, bootstrap(x, R3(n), B, i) <= .05))
            print(f"hold {h:2d}, {name:15s}: " + " | ".join(pc(v) for v in np.array(out).T) + f" || {k / runs:.0f} | " + " | ".join(pc(v) for v in np.array(years).T), flush=True)

LEVELS = (.05, .025, .0125, .00625, .003125)
def calibrate(bars, name, runs=20000, B=3199):
    n, name = int(bars), {"wild": "after wild days", "random": "at random"}[name]; print(f"{n} bars, no skill, {runs} runs of {B} resamples, blocks of {R3(n)}. False alarms at " + " | ".join(f"{100 * a:g}%" for a in LEVELS) + "; the upper 95% Wilson bound divided by the level behind each")
    for h, k in ((5, 40), (20, 40), (60, 20)):
        g = np.random.default_rng(22); q = np.empty(runs)
        for i in range(runs):
            r = prices(g, n) + DRIFT / D; p = wild(r, h)[0] if name == "after wild days" else at_random(g, n, k, h)[0]; q[i] = bootstrap((p - p.mean()) * r, R3(n), B, i)
        print(f"hold {h:2d}, {name:15s}: " + " | ".join(f"{100 * (q <= a).mean():6.3f}% ({wilson((q <= a).sum(), runs) / a:4.2f})" for a in LEVELS), flush=True)
def levels(runs=5000, B=3199):
    n = 15 * D; from statistics import NormalDist as N
    print(f"{n} bars, {runs} runs, passing at " + " | ".join(f"{100 * a:g}%" for a in LEVELS) + ". `t`: mean divided by its block spread, compared with the normal curve. Entries at random, 40 x 20 sessions")
    for name in ("normal returns", "volatility in waves, fat tails"):
        for ir in (0.0, .7, 1.0):
            g = np.random.default_rng(26); q = np.empty((runs, 2))
            for i in range(runs):
                r = prices(g, n) if name[0] == "v" else g.normal(size=n) * VOL / D ** .5
                p, _ = at_random(g, n, 40, 20); s = p.mean(); x = (p - s) * (r + DRIFT / D + ir * VOL / ((s * (1 - s)) ** .5 * D) * (p - s)); L = R3(n); c = np.r_[0, np.cumsum(np.r_[x, x[:L]])]; b = c[L:L + n] - c[:n]
                q[i] = bootstrap(x, L, B, i), 1 - N().cdf(x.sum() / (((b - L * x.mean()) ** 2).sum() / L) ** .5)
            for j, m in enumerate(("bootstrap", "t")): print(f"{name:30s} ratio {ir:.1f} {m:9s}: " + " | ".join(f"{100 * (q[:, j] <= a).mean():6.2f}%" for a in LEVELS), flush=True)
def wilson(k, n, z=1.959964): p = k / n; return (p + z * z / 2 / n + z * (p * (1 - p) / n + z * z / 4 / n / n) ** .5) / (1 + z * z / n)
def runs():
    from scipy.stats import binom
    print("runs needed so that a test with this true rate is accepted 90% of the time (upper 95% Wilson bound at most 1.2 times the level)")
    for a in LEVELS:
        row = []
        for true in (1.0, .9):
            n = 500
            while True:
                k = np.arange(0, int(1.3 * a * n) + 2); ok = k[wilson(k, n) <= 1.2 * a]
                if len(ok) and binom.cdf(ok.max(), n, true * a) >= .9: break
                n = int(n * 1.05)
            row.append(n)
        print(f"level {100 * a:g}%: true rate equal to the level {row[0]:,} runs | true rate 0.9 of it {row[1]:,} runs")

def choose(n=40000):
    """Yearly timing gains with spread 1. Training starts in 2005, folds are 2009 to 2023, fixed candidates may use 2005 to 2023."""
    from statistics import NormalDist as N
    g = np.random.default_rng(23); crit = lambda a: N().inv_cdf(1 - a); tr, F = 4, 15; Y = tr + F
    print("chance to pass AND to end with a rule that has skill (false alarms where nobody has skill)\nK candidates, correlation of their gains, who has skill | A: fixed, 19 years, level/K | B: fixed, 19 years, largest gain of all with its true correlation | C: chosen every year, 15 years, whole level | D: as C, level/K | C and chosen in 3 of the last 6 folds | C passes, but the final rule has no skill | the same after `3 of the last 6`")
    for level in (.025, .0125):
        print(f"level {100 * level:g}%")
        for K in (5, 20, 60):
            for rho, share in ((0.0, "one"), (0.7, "one"), (0.7, "half")):
                null = np.quantile((rho ** .5 * g.normal(size=(200000, 1)) + (1 - rho) ** .5 * g.normal(size=(200000, K))).max(1), 1 - level)
                for ir in (0.0, .5, .7, 1.0):
                    if ir == 0 and share == "half": continue
                    x = np.zeros((n, F)); w = np.zeros((n, 6), int); mu = np.zeros(K); mu[:1 if share == "one" else K // 2] = ir; tot = np.zeros((n, K), np.float32)
                    for y in range(Y):
                        v = (rho ** .5 * g.normal(size=(n, 1)) + (1 - rho) ** .5 * g.normal(size=(n, K)) + mu).astype(np.float32)
                        if y >= tr:
                            b = tot.argmax(1); x[:, y - tr] = v[np.arange(n), b]
                            if y >= Y - 6: w[:, y - Y + 6] = b
                        tot += v
                    top = tot.argmax(1); z = tot.max(1) / Y ** .5; c = x.sum(1) / F ** .5; good = (mu[top] > 0) | (ir == 0); C = c >= crit(level); seen = (w == top[:, None]).sum(1) >= 3
                    print(f"{K:3d}, {rho:.1f}, {share:4s} {ir:.1f}: " + " | ".join(pc(v) for v in ((z >= crit(level / K)) & good, (z >= null) & good, C & good, (c >= crit(level / K)) & good, C & good & seen, C & ~good, C & ~good & seen)), flush=True)

@njit(cache=False)
def benchmarks(r):                                          # positions of smaCross 50/200, rsiReversion 14 30/70, bollingerReversion 20 x 2; decided at the close, held from the next day
    n = len(r); c = np.exp(np.cumsum(r)); P = np.zeros((3, n)); s = np.zeros(n + 1); q = np.zeros(n + 1); up = dn = 0.0
    for i in range(n): s[i + 1] = s[i] + c[i]; q[i + 1] = q[i] + c[i] ** 2
    for t in range(1, n - 1):
        u = max(c[t] - c[t - 1], 0.); d = max(c[t - 1] - c[t], 0.); up += (u - up) / 14; dn += (d - dn) / 14; P[:, t + 1] = P[:, t]
        if t < 200: P[:, t + 1] = 0; continue
        P[0, t + 1] = (s[t + 1] - s[t - 49]) / 50 > (s[t + 1] - s[t - 199]) / 200; rsi = 100 * up / (up + dn)
        if rsi < 30: P[1, t + 1] = 1
        elif rsi > 70: P[1, t + 1] = 0
        m = (s[t + 1] - s[t - 19]) / 20; sd = max((q[t + 1] - q[t - 19]) / 20 - m * m, 0.) ** .5
        if c[t] <= m - 2 * sd: P[2, t + 1] = 1
        elif c[t] >= m + 2 * sd: P[2, t + 1] = 0
    return P
def gate(hold, level=.0125, count=2, runs=1500):
    h = int(hold); w0 = 260; n = 15 * D; cut = folds(n, 15); names = ["30 events", "8 folds with entries", f"main {100 * float(level):g}%", "55% of the folds", "55% of the folds with entries", "no fold over half", "average trade", "drawdown 35%", "month 40%", "trade 25%", "random entry 95%", "Sharpe of buy and hold", "Sharpe of all four", "return of buy and hold"]
    print(f"0050 and 0056, 2009 to 2023, entries of {h} sessions\n" + " | ".join(names) + " || events, main, folds with entries, half, average, drawdown, month, trade | + random entry | + Sharpe of all four: `timing skill` | + return of buy and hold: `can replace it`")
    for f in ((2, 3) if h == 60 else (2, 6)):
        for ir in (0.0, .5, .7, 1.0):
            g = np.random.default_rng(24); out = []; k = f * 15; share = k * h / n
            for i in range(runs):
                a, b = prices(g, n + w0), np.stack([prices(g, n + w0) for _ in range(count)], 1); r = .83 ** .5 * a[:, None] + .17 ** .5 * b + DRIFT / D; p0, s0 = at_random(g, n - 6, k, h); p = np.zeros((n, count)); T = []
                for j in range(count):
                    s = s0 + (g.integers(0, 4, k) if j else 0); s = s[np.r_[True, np.diff(s) >= h]]; p[(s[:, None] + np.arange(h)).ravel(), j] = 1; T.append(s)
                e = ir * VOL / ((share * (1 - share)) ** .5 * D) + COST * k / (n * share * (1 - share)); r[w0:] += e * (p - p.mean(0)); x = r[w0:]; up = np.zeros((n, count))
                for j in range(count): up[T[j], j] = 1
                d = ((p - p.mean(0)) * x - up * COST).mean(1); G = np.add.reduceat(d, cut[:-1]); own = (p * x - up * COST).mean(1); own_e = np.exp(np.cumsum(own)); bh = x.mean(1); ev = np.flatnonzero(up.any(1)); m, last = 0, -10 ** 9
                for y in ev:
                    if y - last >= 20: m += 1; last = y
                has = np.array([up[u:v].any() for u, v in zip(cut[:-1], cut[1:])]); tr = [(x[s[:, None] + np.arange(h), j]).sum(1) - COST for j, s in enumerate(T)]; end = np.concatenate(T) + h; pnl = np.concatenate([np.diff(np.exp(np.r_[0, np.cumsum(t)])) for t in tr]); month = np.bincount(end // 20, pnl); tot = pnl.sum(); sh = lambda v: v.mean() / v.std() if v.std() > 0 else 0.0
                B = np.stack([benchmarks(r[:, j]) for j in range(count)], 2)[:, w0:]; tech = [sh((q * x - np.maximum(np.diff(q, axis=0, prepend=0 * q[:1]), 0) * COST).mean(1)) for q in B]
                rnd = np.mean([entry_v2(T[j], h, x[:, j], 300, i) for j in range(count)])
                v = [m >= 30, has.sum() >= 8, bootstrap(d, R3(n), 1999, i) <= float(level), (G > 0).sum() >= 9, (G[has] > 0).mean() >= .55, G.sum() > 0 and G.max() <= .5 * G.sum(), np.expm1(np.concatenate(tr)).mean() > 0, (1 - own_e / np.maximum.accumulate(np.r_[1, own_e])[1:]).max() <= .35, tot > 0 and month.max() <= .4 * tot, tot > 0 and pnl.max() <= .25 * tot, rnd >= .95, sh(own) >= sh(bh), sh(own) >= max([sh(bh)] + tech), own.sum() > bh.sum()]
                core = v[0] and v[1] and v[2] and v[4] and all(v[5:10]); out.append(v + [core, core and v[10], core and v[12], core and v[12] and v[13]])
            print(f"{f} a year, ratio {ir:.1f}: " + " | ".join(pc(q) for q in np.array(out).T[:14]) + " || " + " | ".join(pc(q) for q in np.array(out).T[14:]), flush=True)

def adjust():
    """A fund with a payout every year. Signals from three adjusted series: as it would have been computed on each day, from today's vendor series, and anchored at the first day."""
    g = np.random.default_rng(25); n = 10 * D; r = prices(g, n) + DRIFT / D; div = np.zeros(n); div[120::D] = .045; raw = 50 * np.exp(np.cumsum(r)) * np.cumprod(1 - div); f = np.cumprod(1 / (1 - div)); first = raw * f; today = first / f[-1]
    def sig(c):
        lo, hi = c[-9:].min(), c[-9:].max(); d = np.diff(c[-15:]); m = c[-20:].mean()
        return (c[-1] - lo) / (hi - lo) < .1, c[-1] > c[-60:].mean(), d.clip(0).sum() / abs(d).sum() < .3, c[-1] < m - 2 * c[-20:].std(), c[-1] > 60
    X = {k: np.array([sig(v(t)) for t in range(60, n)]) for k, v in {"on the day": lambda t: first[:t + 1] / f[t], "today's series": lambda t: today[:t + 1], "anchored at the first day": lambda t: first[:t + 1], "raw prices": lambda t: raw[:t + 1]}.items()}
    print(f"{n - 60} days with a payout of 4.5% a year. Days with another answer than the series as it was on the day: RSV below 10 | above the 60-day mean | RSI below 30 | below the band | close above 60")
    for k in list(X)[1:]: print(f"{k:26s}: " + " | ".join(str(int(q)) for q in (X[k] != X["on the day"]).sum(0)))

if __name__ == "__main__": {"shift": shift, "calibrate": calibrate, "runs": runs, "levels": levels, "choose": choose, "gate": gate, "adjust": adjust}[sys.argv[1]](*sys.argv[2:])
