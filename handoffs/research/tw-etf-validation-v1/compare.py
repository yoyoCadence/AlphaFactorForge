"""Second implementation of the `fixed-after-falls-*-n3645` cells of yearly-acceptance-v1: own returns, positions, numbers and bootstrap.

    python3 -I compare.py HOLD        5, 20 or 60; about 10 minutes each
    python3 -I compare.py HOLD FALL   another definition of a fall, in standard deviations of 20 sessions. Not part of the acceptance
"""
import json, os, sys
import numpy as np
from numba import njit
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
from review import D, DRIFT, R3, VOL, bootstrap, wilson
REPORT = os.path.join(HERE, "../../../alpha-factor-forge/fixtures/research/yearly-acceptance-v1-output.json")
SESSIONS, RUNS, LOOKBACK = 3645, 100_000, 20

@njit(cache=False)
def returns(z, sd):                                         # the next variance has 0.17 of the squared return after a fall, 0.03 after a rise
    r = np.empty(len(z)); v = 1.0
    for i in range(len(z)): r[i] = v ** .5 * z[i]; v = .01 + (.17 if r[i] < 0 else .03) * r[i] ** 2 + .89 * v
    return r * sd

def hold_after(flag, h):                                    # flag known at the close of day t: held for the next h days, then one day flat
    p = np.zeros(len(flag)); t = 0
    while t < len(flag) - 1:
        if flag[t]: p[t + 1:t + 1 + h] = 1; t += h + 1
        else: t += 1
    return p

h = int(sys.argv[1]); fall = float(sys.argv[2]) if len(sys.argv) > 2 else .70; g = np.random.default_rng(4242); q = np.empty(RUNS); held = 0; sd = VOL / D ** .5
for i in range(RUNS):
    r = returns(g.standard_t(5, SESSIONS + 500) * (3 / 5) ** .5, sd)[500:]
    c = np.r_[0, np.cumsum(r)]; flag = np.zeros(SESSIONS, bool); flag[LOOKBACK - 1:] = c[LOOKBACK:] - c[:-LOOKBACK] <= -fall * sd * LOOKBACK ** .5
    p = hold_after(flag, h); held += p.mean() / RUNS
    q[i] = bootstrap((p - p.mean()) * (r + DRIFT / D), R3(SESSIONS), 3199, i)
cell = next(c for c in json.load(open(REPORT))["cells"] if c["id"] == f"fixed-after-falls-{h}-n{SESSIONS}")
if len(sys.argv) > 2:
    print(f"held {h}, fall {fall:.2f}: in the market {held:.3f} | " + " | ".join(f"at {100 * a:.4f}%: {100 * (q <= a).mean():.3f}% ({wilson((q <= a).sum(), RUNS) / a:.2f})" for a in (.0125, .00625, .003125))); sys.exit()
print(f"held {h}: in the market {held:.3f}, official {cell['meanShareHeld']:.3f}")
for l in cell["levels"]:
    a, b = l["passed"] / cell["simulations"], (q <= l["levelPpm"] / 1e6).mean()
    print(f"  at {l['levelPpm'] / 1e4:.4f}%: {100 * b:.3f}%, official {100 * a:.3f}%, {abs(a - b) / ((a * (1 - a) + b * (1 - b)) / RUNS) ** .5:.1f} standard errors apart")
