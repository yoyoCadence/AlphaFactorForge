"""Every rule of the Gate, today's and the proposed ones, on simulated daily prices. No market data is read.
  python3 -I gate.py today      share of rules that meet each criterion of gate-v2 on the last fifth of 0050's history (4.7 years)
  python3 -I gate.py new GROUP  the proposed rules on 19.4 years, each and together; GROUP is one, five or four
  python3 -I gate.py count      is the proposed test right with few entries?
  python3 -I gate.py select     fixed candidates with a correction against choosing again in every fold
  python3 -I gate.py volatile   rules without skill that enter when prices are wild: does a test still pass 5%?"""
import sys, numpy as np
D, VOL, DRIFT, COST = 245, 0.18, 0.08, 0.005              # sessions a year, volatility, drift, costs of a round trip (commission 0.1425% twice, tax 0.1%, slippage)
RHO = 0.71; IRS = (0.0, 0.5, 1.0, 2.0); FREQ = ((2, 20), (2, 60), (6, 20), (12, 10))
pct = lambda v: f"{100 * np.mean(v):4.0f}%"

def noise(g, T, k=1, rho=RHO):
    z = g.standard_t(4, (T, k + 1)) / 2 ** .5; return VOL / D ** .5 * (rho ** .5 * z[:, :1] + (1 - rho) ** .5 * z[:, 1:]) + DRIFT / D
def place(g, T, n, h): return np.sort(g.integers(0, T - n * h + 1, n)) + np.arange(n) * h             # n trades of h sessions, not overlapping
def edge(ir, n, h, T):                                                                               # daily gain in the market, taken from the time outside, so the market itself earns the same.
    s = n * h / T; return ir * VOL / ((s * (1 - s)) ** .5 * D) + COST * n / (T * s * (1 - s))        # `ratio`: gain AFTER costs over holding the same share all the time, divided by its spread, a year
def t_of(d): return d.mean() / d.std() * len(d) ** .5
def events(days, gap=20):                                                                             # entries within 20 sessions of the first one, in any fund, are one event
    n, last = 0, -10 ** 9
    for x in days:
        if x - last >= gap: n += 1; last = x
    return n
def waves(g, T, sd, a=.97):                                                                          # volatility in waves, mean square 1
    e = g.normal(size=T); lv = np.zeros(T); lv[0] = e[0]
    for i in range(1, T): lv[i] = a * lv[i - 1] + (1 - a * a) ** .5 * e[i]
    return np.exp(sd * lv - sd * sd)

def today(runs=1500):
    T = int(4.68 * D); names = ["minTrades", "avgTradeReturn", "rollingConsistency", "maxDrawdown", "monthlyConcentration", "tradeConcentration", "benchmarkWins*", "randomEntry"]
    print("* only against buy and hold; the real criterion also wants three technical strategies beaten\n" + " " * 34 + " | ".join(names) + " | all | all without minTrades")
    for f, h in FREQ:
        for ir in IRS:
            g = np.random.default_rng(11); n = round(f * T / D); ok = []
            for _ in range(runs):
                r = noise(g, T)[:, 0]; s = place(g, T, n, h); p = np.zeros(T, bool)
                for a in s: p[a:a + h] = True
                r = r + edge(ir, n, h, T) * (p - p.mean()); C = np.r_[0, np.cumsum(r)]; tr = C[s + h] - C[s] - COST; d = np.where(p, r, 0.0); d[s] -= COST; e = np.exp(np.r_[0, np.cumsum(d)]); pnl = np.diff(np.r_[1, np.exp(np.cumsum(tr))]); tot = pnl.sum()
                m = np.bincount((s + h) // 20, pnl); q = np.sort(g.integers(0, T - n * h + 1, (300, n)), axis=1) + np.arange(n) * h; rnd = (C[q + h] - C[q]).sum(1) - n * COST
                ok.append((n >= 30, np.expm1(tr).mean() > 0, (e[30:] > e[:-30]).mean() >= .55, (1 - e / np.maximum.accumulate(e)).max() <= .35, tot > 0 and m.max() / tot <= .4, tot > 0 and pnl.max() / tot <= .25, tr.sum() > C[-1] - COST, (tr.sum() > rnd).mean() >= .95))
            ok = np.array(ok); print(f"{f:2d} a year x {h:2d} sessions, ratio {ir:.1f}: " + " | ".join(pct(ok[:, i]) for i in range(8)) + f" | {pct(ok.all(1))} | {pct(ok[:, 1:].all(1))}", flush=True)

def folds_of(T, k=5): return np.linspace(0, T, k + 1).astype(int)

def new(group, runs=800):
    """Development years mid 2004 to November 2023. A fund counts from one year after its listing. The test: mean over the funds of (position - its own average) x return, day by day, t-value."""
    T = int(19.4 * D); cut = folds_of(T); first, end = 2004.5, 2023.9; listed = [2003.5, 2007.99, 2012.54, 2017.74, 2020.55]; q = [1.645, 2.326, 2.807]
    print("one = 0050, five = the funds of the app, four = 0050, 0056, 0061, 00646. Share of rules that meet: 30 separate events | 5% | 5%/5 | 5%/20 | 3 of 5 parts | 4 of 5 parts | no part over half | Sharpe of buy and hold | costs doubled | drawdown 35% | trade share 25% | everything with 5% | with 5%/5 | with 5%/20")
    for label, lst, rho in ((group, *{"one": (listed[:1], RHO), "five": (listed, RHO), "four": ([2003.5, 2007.99, 2009.6, 2015.95], 0.58)}[group]),):
        k = len(lst); on = np.arange(T)[:, None] >= [max(0, int((x + 1 - first) * D)) for x in lst]; w = 1 / on.sum(1)
        for f, h in ((2, 20), (2, 60), (6, 20)):
            for ir in (0.0, 0.5, 0.75, 1.0):
                g = np.random.default_rng(12); n = round(f * T / D); out = []
                for _ in range(runs):
                    r = (noise(g, T, k, rho) - DRIFT / D) * waves(g, T, .5)[:, None] + DRIFT / D; base = place(g, T - 4, n, h); p = np.zeros((T, k), bool)
                    for i in range(k):
                        s = base + g.integers(0, 4, n) if i else base; s = s[np.r_[True, np.diff(s) >= h]]
                        for a in s: p[a:a + h, i] = True
                    p &= on; r = r + edge(ir, n, h, T) * np.where(on, p - p.sum(0) / on.sum(0), 0); up = np.diff(np.vstack([np.zeros(k, bool), p]).astype(int), axis=0) == 1; episodes = events(np.flatnonzero(up.any(1)))
                    d = (np.where(on, p - p.sum(0) / on.sum(0), 0) * r - up * COST).sum(1) * w; t = t_of(d); G = np.add.reduceat(d, cut[:-1]); net = ((p * r - up * COST) * w[:, None]).sum(1); hold = (r * on * w[:, None]).sum(1); e = np.exp(np.r_[0, np.cumsum(net)])
                    tr = np.array([(p[a:a + h, i] * r[a:a + h, i]).sum() - COST for i in range(k) for a in np.flatnonzero(up[:, i])])
                    v = (episodes >= 30, t > q[0], t > q[1], t > q[2], (G > 0).sum() >= 3, (G > 0).sum() >= 4, G.sum() > 0 and G.max() <= .5 * G.sum(), net.mean() / net.std() >= hold.mean() / hold.std(), tr.mean() > COST, (1 - e / np.maximum.accumulate(e)).max() <= .35, tr.sum() > 0 and tr.max() <= .25 * tr.sum())
                    core = v[0] and v[4] and v[7] and v[8] and v[9] and v[10]; out.append(v + (core and v[1], core and v[2], core and v[3]))
                out = np.array(out); print(f"{label} {f} a year x {h}, ratio {ir:.2f}: " + " | ".join(pct(out[:, i]) for i in range(out.shape[1])), flush=True)

def count(runs=4000):
    """Is the test still right with few entries? Rules without skill, 19.4 years, volatility in waves, entries at random or in the wildest tenth."""
    T = int(19.4 * D); print("no skill, false alarms at 5% and at 0.25% by number of entries of 20 sessions: at random | in the wildest tenth")
    for n in (5, 10, 20, 30, 60):
        g = np.random.default_rng(15); z = np.zeros((runs, 2))
        for j in range(runs):
            s = waves(g, T, .6) if j % 10 == 0 else np.roll(s, g.integers(T)); r = VOL / D ** .5 * s * g.standard_t(4, T) / 2 ** .5 + DRIFT / D; wild = np.flatnonzero(s[:-21] > np.quantile(s, .9))
            for c, a in enumerate((place(g, T, n, 20), g.choice(wild, n, replace=False) + 1)):
                p = np.zeros(T)
                for x in a: p[x:x + 20] = 1
                z[j, c] = t_of((p - p.mean()) * r)
        print(f"{n:3d} entries: " + " | ".join(f"{100 * (z[:, c] > 1.645).mean():.1f}% and {100 * (z[:, c] > 2.807).mean():.2f}%" for c in (0, 1)), flush=True)

def select(runs=40000):
    """Gains are normal with mean `ratio` x years. Five years before the first fold, then five folds of 3.1 years. One candidate of `m` has skill."""
    from statistics import NormalDist; z = NormalDist().inv_cdf; g = np.random.default_rng(13); F = 15.42 / 5
    print("one of m candidates has skill: chance that a test passes AND names it\n m, ratio | fixed, only the folds' 15.4 years, 5%/m | fixed, all 20.4 years, 5%/m | chosen again in every fold, 5% (skilled one chosen in 3 or more folds) | best of all years, no correction")
    for m in (1, 5, 20, 100):
        for ir in IRS[:3]:
            mu = np.zeros(m); mu[0] = ir; early = g.normal(size=(runs, m)) * 5 ** .5 + mu * 5; f = g.normal(size=(5, runs, m)) * F ** .5 + mu * F; tot = f.sum(0); a = tot / 15.42 ** .5; b = (tot + early) / 20.42 ** .5; have = early.copy(); got = np.zeros(runs); hit = np.zeros(runs)
            for q in range(5): c = have.argmax(1); got += f[q][np.arange(runs), c]; hit += c == 0; have += f[q]
            null = ir == 0; n1 = (a > z(1 - .05 / m)); n2 = (b > z(1 - .05 / m)); w = got / 15.42 ** .5 > z(.95); best = b.max(1) > z(.95)
            print(f"{m:3d}, {ir:.1f}{' (false alarms)' if null else ''} | {pct(n1.any(1) if null else n1[:, 0])} | {pct(n2.any(1) if null else n2[:, 0])} | {pct(w if null else w & (hit >= 3))} | {pct(best if null else best & (b.argmax(1) == 0))}")

def volatile(runs=1200, shifts=300):
    print("no skill, one fund. Passing at 5%: random entry of gate-v2 | sum of gains moved in time | the same, divided by its own spread | daily gain, plain t | daily gain, block bootstrap")
    for name, sd, pick in (("calm prices, random entries", 0.0, 0), ("volatility in waves, random entries", 0.6, 0), ("volatility in waves, entries in the wildest tenth", 0.6, 1), ("the same, stronger waves", 0.9, 1)):
        for h, years, k5 in ((20, 15.42, 5), (60, 15.42, 5), (20, 4.68, 1)):
            T = int(years * D); cut = folds_of(T, k5)
            g = np.random.default_rng(14); res = []
            for _ in range(runs):
                s = waves(g, T, sd) if sd else np.ones(T); r = VOL / D ** .5 * s * g.standard_t(6, T) / 1.5 ** .5 + DRIFT / D; p = np.zeros(T); starts = []; i = 0; lim = np.quantile(s, .9)
                if pick:
                    while i < T - h - 1:
                        if s[i] > lim and g.random() < .3: p[i + 1:i + 1 + h] = 1; starts.append(i + 1); i += h + 5
                        else: i += 1
                else:
                    for q in place(g, T, (40 if h == 20 else 30) if k5 == 5 else 12, h): p[q:q + h] = 1; starts.append(q)
                if not starts: continue
                C = np.r_[0, np.cumsum(r)]; n = max(1, len(starts)); st = np.array(starts); own = (C[st + h] - C[st]).sum(); m = np.sort(g.integers(0, T - n * h + 1, (shifts, n)), axis=1) + np.arange(n) * h; gate2 = (own > (C[m + h] - C[m]).sum(1)).mean() >= .95
                S = np.zeros(shifts + 1); V = np.zeros(shifts + 1); d = np.zeros(T)
                for a0, b0 in zip(cut[:-1], cut[1:]):
                    x, y = p[a0:b0] - p[a0:b0].mean(), r[a0:b0]; j = np.r_[0, g.integers(0, b0 - a0, shifts)]; F = np.fft.rfft; S += np.fft.irfft(np.conj(F(x)) * F(y), b0 - a0)[j]; V += np.fft.irfft(np.conj(F(x * x)) * F(y * y), b0 - a0)[j]; d[a0:b0] = x * y
                t = S / V ** .5; B = 16; k = T // B; blocks = np.add.reduceat(d[:k * B] - d[:k * B].mean(), np.arange(0, k * B, B)); bs = blocks[g.integers(0, k, (300, k))].sum(1)
                res.append((gate2, (1 + (S[1:] >= S[0]).sum()) / (shifts + 1) <= .05, (1 + (t[1:] >= t[0]).sum()) / (shifts + 1) <= .05, d.mean() / d.std() * T ** .5 > 1.645, (1 + (bs >= d.sum()).sum()) / 301 <= .05))
            print(f"{name:50s} {h} sessions, {years:4.1f} years: " + " | ".join(f"{100 * q:4.1f}%" for q in np.mean(res, 0)), flush=True)

if __name__ == "__main__": {"today": today, "new": new, "count": count, "select": select, "volatile": volatile}[sys.argv[1]](*sys.argv[2:])
