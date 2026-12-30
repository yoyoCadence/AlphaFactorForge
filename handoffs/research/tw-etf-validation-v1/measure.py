"""Numbers behind docs/plans/tw-etf-validation-v1.md.
  python3 -I measure.py corr ARCHIVE_DIR     correlation of Taiwan ETFs, 2015-01..2021-04 (archive of the reversal research, already seen data)
  python3 -I measure.py sim 0|a|b|c          0: years and needed skill; a, b, c: how often a rule without skill passes, and with which skill a rule passes 80% of the time
  python3 -I measure.py roll                 what `rollingConsistency` can reach at most
No strategy is chosen here and no price after 2021-04-30 is read."""
import sys, os, numpy as np, pandas as pd
D = 245                                                                     # sessions a year
LISTED = {"0050": 2003.50, "0056": 2007.99, "006208": 2012.54, "00713": 2017.74, "00878": 2020.55}       # listing dates in the app's settings file

def load(root, s):
    x = pd.read_csv(f"{root}/tse_trading_raw_data/{s}.csv", skiprows=2, header=None, dtype=str, names=["date", "v", "o", "h", "l", "c", "ch", "n", "dv"], encoding="utf-8-sig")
    m = x.date.str.extract(r"^(\d+)/(\d+)/(\d+)$").astype(float); x.index = pd.to_datetime(dict(year=m[0] + 1911, month=m[1], day=m[2]), errors="coerce")
    o, c = (pd.to_numeric(x[k], errors="coerce") for k in "oc"); ex = x.ch.fillna("").str.contains("X")
    r = np.log(c / c.shift(1)); r[ex] = np.log(c / o)[ex]                      # an ex-dividend day counts from its open
    return r[r.index.notna()]

def corr(root):
    names = ["0050", "0056", "00713", "00878", "0051", "0052", "0055", "0061", "00636", "00646"]
    r = pd.concat({s: load(root, s) for s in names}, axis=1); h = r.rolling(20, min_periods=20).sum()
    print("correlation of 20-day returns (all common days of each pair)\n", h.corr(min_periods=100).round(2).to_string()); print("of daily returns with 0050:", r.corr(min_periods=100)["0050"].round(2).to_dict())
    print("first day in the archive:", {s: str(r[s].first_valid_index().date()) for s in names}); print("volatility a year:", (r.std() * D ** .5).round(3).to_dict())
    A, B = ["0050", "0056", "00713", "00878"], ["0050", "0055", "0061", "00646"]
    for n, g in (("funds of the app; 006208 follows the index of 0050 and is counted as its copy", ["0050", "0050"] + A[1:]), ("0050, financials, China, US", B), ("0050, 0056, China, US", ["0050", "0056", "0061", "00646"])):
        c = h.corr(min_periods=100).loc[g, g].to_numpy(); k = len(g); rho = (c.sum() - k) / (k * (k - 1)); print(f"{n}: mean correlation {rho:.2f}, {k} funds count as {k / (1 + (k - 1) * rho):.2f}")

def enter(listed, folds, warm=1.0): return next((i for i, f in enumerate(folds[:-1]) if f >= listed + warm), None)      # a fund joins at the start of a fold

def simulate(rho, first, folds, per_year, hold, ir, runs, seed, shifts=400, overlap=0.8):
    """One rule on every fund of `first` ({name: listing year}): the same dates with probability `overlap` (up to 3 sessions apart), else its own.
    `ir`: gain over holding the same share all the time, divided by the spread of that gain, a year. `folds`: the borders, in years. Four p-values a run."""
    g = np.random.default_rng(seed); cut = np.array([int((f - folds[0]) * D) for f in folds]); T = cut[-1]; k = len(first); vol = 0.18 / D ** .5
    slot = max(hold + 6, D // per_year - 1) if per_year * (hold + 6) > D else hold + 6; n = round(per_year * T / D); share = n * hold / T; edge = ir * vol / (share * (1 - share) * D) ** .5
    start = [enter(f, folds) for f in first.values()]; live = np.array([[s is not None and i >= s for s in start] for i in range(len(folds) - 1)]); on = np.repeat(live, np.diff(cut), axis=0); out = []
    for _ in range(runs):
        z = g.standard_t(4, (T, k + 1)) / 2 ** .5; r = vol * (rho ** .5 * z[:, :1] + (1 - rho) ** .5 * z[:, 1:]) + 0.08 / D; pos = np.zeros((T, k), bool)
        base = g.choice(T // slot, n, replace=False) * slot
        for i in range(k):
            for q in np.where(g.random(n) < overlap, base + g.integers(0, 4, n), g.integers(0, T // slot, n) * slot): pos[q:q + hold, i] = True
        pos &= on; r = r + edge * np.where(on, pos - pos.sum(0) / np.maximum(1, on.sum(0)), 0); obs, joint, alone = 0.0, np.zeros(shifts), np.zeros(shifts); d = np.zeros(T)
        for a, b, v in zip(cut[:-1], cut[1:], live):
            p, x = pos[a:b][:, v].astype(float), r[a:b][:, v]; w = b - a
            if not v.any(): continue
            c = np.fft.irfft(np.conj(np.fft.rfft(p, axis=0)) * np.fft.rfft(x, axis=0), w, axis=0); m = v.sum()                    # result of the positions moved by every offset
            obs += c[0].sum(); j = g.integers(0, w, (shifts, m)); joint += c[j[:, 0]].sum(1); alone += c[j, np.arange(m)].sum(1); d[a:b] = ((p - p.mean(0)) * x).sum(1)
        raw = (pos * r).sum(1); tr = lambda y: y.mean() / y.std() * T ** .5
        out.append(((1 + (joint >= obs).sum()) / (1 + shifts), (1 + (alone >= obs).sum()) / (1 + shifts), tr(d), tr(raw), (np.diff(np.vstack([np.zeros(k, bool), pos]).astype(int), axis=0) == 1).sum()))
    return np.array(out)

def rate(x): return (x[:, 0] < .05).mean(), (x[:, 1] < .05).mean(), (x[:, 2] > 1.645).mean(), (x[:, 3] > 1.645).mean(), np.median(x[:, 4])

def sim(which):
    from statistics import NormalDist as N
    first, stop = 2008.5, 2026.92 - 3.0; F = {m: list(np.linspace(first, stop, m + 1)) for m in (5, 8, 15)}; one = {"0050": LISTED["0050"]}; wide = {"0050": 2003.5, "0055": 2007.5, "0061": 2009.6, "00646": 2015.95}; last = 2026.92 - .4 * 23.42
    if which == "0":
        begin = 2004.5; day = np.arange(begin, stop, 1 / D)
        for n, L, rho in (("0050", one, 0.0), ("five funds of the app", LISTED, RHO_A), ("0050 and 0056", {k: LISTED[k] for k in ("0050", "0056")}, 0.83), ("0050, 0056, China, US", {"0050": 2003.5, "0056": 2007.99, "0061": 2009.6, "00646": 2015.95}, RHO_C)):
            k = sum((day >= v + 1).astype(int) for v in L.values()); print(f"{n}, from {begin} to {stop}, each a year after its listing: years by fund {[round(max(0.0, stop - max(begin, v + 1)), 1) for v in L.values()]}, worth {(k / (1 + (k - 1) * rho)).sum() / D:.1f} years of one fund")
        print("\nratio needed to pass 80% of the time, by years and number of candidates (Bonferroni, one-sided 5%)")
        for y in (3, 4.7, 15.4, 19.4, 24, 30): print(f"{y:5.1f} years: " + "  ".join(f"{c} tested {(N().inv_cdf(1 - .05 / c) + N().inv_cdf(.8)) / y ** .5:.2f}" for c in (1, 5, 20, 33, 100)))
        print("\nhidden last 3 years: chance of a gain above zero by ratio", {r: round(N().cdf(r * 3 ** .5), 2) for r in (0, .5, 1.0)})
        return
    cases = [("today: 0050, last fifth", one, 0.0, [last, last + 4.68]), ("0050, 5 folds", one, 0.0, F[5]), ("5 funds of the app, 5 folds", LISTED, RHO_A, F[5]), ("5 funds of the app, 8 folds", LISTED, RHO_A, F[8]), ("4 markets, 5 folds", wide, RHO_B, F[5]), ("4 markets, 8 folds", wide, RHO_B, F[8])]
    n, hold = {"a": (6, 20), "b": (2, 20), "c": (2, 60)}[which]; print(f"\n{n} entries a year, {hold} sessions each. Passing at 5%: all funds moved together | each fund moved alone | daily gain over the same exposure | daily return against zero | median trades")
    for name, f, rho, folds in cases:
        for ir in (0.0, 0.5, 1.0):
            v = rate(simulate(rho, f, folds, n, hold, ir, 2000 if ir == 0 else 500, 7)); print(f"{name:28s} true ratio {ir:.1f}: " + " | ".join(f"{100 * q:5.1f}%" for q in v[:4]) + f" | {v[4]:.0f}", flush=True)

def roll():
    """The highest share of 30-bar windows ending above their start (`rollingConsistency` of the Gate, floor 55%) when EVERY day in the market wins."""
    T, g = D * 5, np.random.default_rng(1)
    for n, h in ((1, 20), (2, 20), (3, 20), (4, 20), (6, 20), (2, 60), (12, 10)):
        v = []
        for _ in range(200):
            k = n * 5; p = np.zeros(T, bool)
            for s in np.sort(g.integers(0, T - k * h + 1, k)) + np.arange(k) * h: p[s:s + h] = True
            e = np.r_[0, np.cumsum(p)]; v.append((e[30:] > e[:-30]).mean())
        print(f"{n} entries a year of {h} sessions, in the market {n * h / D:.0%}: at most {np.mean(v):.0%} of the windows")

RHO_A, RHO_B, RHO_C = 0.71, 0.57, 0.58          # mean correlations printed by `corr`
if __name__ == "__main__": {"corr": corr, "sim": sim, "roll": lambda *_: roll()}[sys.argv[1]](*sys.argv[2:])
