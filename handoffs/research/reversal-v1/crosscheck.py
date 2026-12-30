"""Do this study's engine and AlphaFactorForge's own engine agree trade by trade?   python3 crosscheck.py PANELS WORKDIR
Only rules that Strategy DSL v2 can express, one name at a time, data up to 2022-12-31 (nothing out of sample)."""
import sys, os, json, subprocess, numpy as np
import engine as E, features as X
panels, work = sys.argv[1:3]; here = os.path.dirname(os.path.abspath(__file__)); f = np.load(f"{panels}/CRYPTO.npz"); z = {k: f[k] for k in f.files}; ids = list(z["ids"]); end = int(np.searchsorted(z["dates"], np.datetime64("2022-12-31"), "right"))
names = ["BTCUSDT", "ETHUSDT", "LTCUSDT", "XRPUSDT", "BCHSVUSDT", "LUNAUSDT"]; q = {}; rng = {}
for n in names:
    i = ids.index(n); ok = np.where(np.isfinite(z["c"][:end, i]))[0]; a, b = ok[0], ok[-1]
    if len(ok) != b - a + 1: ok = ok[: np.argmax(np.diff(ok) > 1) + 1]; b = ok[-1]         # up to the first gap
    rng[n] = (i, a, b); q[n] = [dict(t=int(z["dates"][t].astype("datetime64[ms]").astype(np.int64)), **{k: float(z[k][t, i]) for k in "ohlcv"}) for t in range(a, b + 1)]
os.makedirs(work, exist_ok=True); json.dump(dict(fee=0.002, names=q), open(f"{work}/in.json", "w"))
subprocess.run([f"{here}/../../../alpha-factor-forge/node_modules/.bin/esbuild", f"{here}/crosscheck.ts", "--bundle", "--platform=node", "--format=esm", "--log-level=error", f"--outfile={work}/crosscheck.mjs"], check=True)
subprocess.run(["node", f"{work}/crosscheck.mjs", f"{work}/in.json", f"{work}/out.json"], check=True)
out = json.load(open(f"{work}/out.json")); total = bad = 0; worst = 0.0
for n, (i, a, b) in rng.items():
    p = {k: (z[k] if z[k].ndim == 1 else z[k][:, [i]])[a:b + 1] for k in z if k != "ids"}; p["mkt"] = np.ones(b - a + 1); p["member"] = np.ones_like(p["c"], bool)
    _, H = X.build(p, True); c = p["c"]; r5, r1 = H["rsv"] <= 5, H["rsv"] <= 1
    rules = dict(rsv5=r5, rsv1=r1, rsv5_ma60=H["muse_ma60"], rsv5_deduction=H["muse_ded"])
    for k, sig in rules.items():
        eq, ex, tr = E.portfolio(sig, p["o"], c, np.ones_like(sig), np.ones_like(sig), H["rsv80"], np.zeros_like(c), 10 ** 6, True, False, False, .002, .002, 0.0, 1, 0, b - a, 1)
        mine = [(int(t[2]), int(t[3]), t[4]) for t in tr]; o = out[f"{k}|{n}"]; idx = {int(z["dates"][t].astype("datetime64[ms]").astype(np.int64)): t - a for t in range(a, b + 1)}
        theirs = [(idx[t["entryTime"]], idx[t["exitTime"]], t["exitPrice"] * .998 / (t["entryPrice"] * 1.002) - 1, t.get("reason", "")) for t in o["trades"]]
        same = len(mine) == len(theirs) and all(m[0] == t[0] and m[1] == t[1] and abs(m[2] - t[2]) < 1e-9 for m, t in zip(mine, theirs)); d = abs(eq[-1] - o["equity"][-1] / 10000) if o["equity"] else 0
        total += len(mine); bad += not same; worst = max(worst, d); print(f"{k:15s} {n:10s} trades {len(mine):3d} / {len(theirs):3d}  end equity {eq[-1]:.6f} / {o['equity'][-1] / 10000:.6f}  {'same' if same else 'DIFFERENT'}")
        if not same: print("   first difference:", next(((m, t) for m, t in zip(mine, theirs) if m[0] != t[0] or m[1] != t[1] or abs(m[2] - t[2]) >= 1e-9), (mine[-1:], theirs[-1:])))
print("trades", total, "| rule and name pairs that differ", bad, "| largest difference of end equity", worst)
