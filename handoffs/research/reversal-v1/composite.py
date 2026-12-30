"""Amendment A2.1: one score from everything Train and Validation say about single factors. python3 composite.py PANELS MARKET"""
import sys, json, numpy as np
import features as X
from study import Seg, daydiff, hac, OUT
def fit(panels, market):
    D = {}
    for seg in ("train", "val"):
        s = Seg(panels, market, seg); R, _ = s.trades(s.valid, None, (0.0, 0.0), H=20)
        for k, f in s.F.items():
            if k in X.MARKET or k in ("placebo_touch", "fib_touch"): continue
            use = s.down & (s.X["has_vol"] if k in X.VOL else s.X["has_hl"] if k in X.HL else True)
            d, _ = daydiff(R[s.a:s.b], (use & f)[s.a:s.b], (use & ~f)[s.a:s.b]); D.setdefault(k, []).append(d)
    out = {}
    for k, d in D.items():
        m, t, n = hac(np.concatenate(d), 20)
        if np.isfinite(t) and abs(t) >= 2: out[k] = dict(weight=round(float(m), 6), t=round(float(t), 2), days=int(n))
    json.dump(out, open(f"{OUT}/composite_{market}.json", "w"), indent=1); print(market, json.dumps(out))
def score_signal(s):
    w = json.load(open(f"{OUT}/composite_{s.market}.json")); z = np.zeros(s.valid.shape)
    for k, v in w.items(): z += v["weight"] * s.F[k]
    z = np.where(s.down, np.round(z, 9), np.nan); sig = np.zeros(z.shape, bool)
    for t in range(s.a, s.b):
        v = z[t][np.isfinite(z[t])]
        if len(v) >= 5: sig[t] = (z[t] > 0) & (z[t] >= np.quantile(v, 0.9))
    return sig
if __name__ == "__main__": fit(*sys.argv[1:3])
