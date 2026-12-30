"""Amendment A1.2: buy the index itself when the market is in panic. python3 market_level.py PANELS MARKET SEGMENT"""
import sys, numpy as np, pandas as pd
import engine as E, features as X
from study import Seg, alpha, OUT
def states(s):
    b = np.nan_to_num(s.X["breadth"]); m = s.p["mkt"]; r = lambda x, n: pd.Series(x.astype(float)).rolling(n, min_periods=1).max().to_numpy() > 0
    up = s.F["mkt_up200"][:, 0]; fall = s.F["mkt_fall"][:, 0]; ma5 = pd.Series(m).rolling(5).mean().to_numpy(); p8 = b >= 0.8
    return {"panic80": p8, "panic90": b >= 0.9, "panic80_over": np.append(False, p8[:-1]) & ~p8, "panic80_up200": p8 & up, "panic80_dn200": p8 & ~up, "fall": fall, "fall_turn": r(fall, 10) & (m > ma5)}
def run(s, name, H, cost=None):
    cb, cs = cost or E.COST[s.market]; T = len(s.dates); c = s.p["mkt"][:, None]; o = c if s.cfg["fill"] == "close" else s.p["mkto"][:, None]; ok = np.isfinite(c)
    if s.market == "TW" and cost is None: cs = 0.001425 + 0.001 + 0.001        # an ETF pays 0.1% tax, a share 0.3%
    sig = np.zeros((T, 1), bool); sig[s.a:s.b, 0] = states(s)[name][s.a:s.b]
    eq, ex, tr = E.portfolio(sig, o, c, ok, ok, ~ok, c * 0, H, False, False, False, cb, cs, 0.0, 1, s.a, s.b, 1)
    r = np.append(0.0, eq[1:] / eq[:-1] - 1); a, t, b = alpha(r, s.mret) if len(tr) else (0, np.nan, 0); h = len(r) // 2; y = s.per_year; q = tr[:, 4] if len(tr) else np.array([np.nan])
    f = lambda z, w: alpha(z, w)[0] if z.any() else 0.0
    return dict(name=f"INDEX|{name}|T{H}", trades=len(tr), total=eq[-1] - 1, cagr=eq[-1] ** (y / len(r)) - 1, sharpe=r.mean() / r.std() * np.sqrt(y) if r.std() > 0 else 0, mdd=float((eq / np.maximum.accumulate(eq) - 1).min()), exposure=ex.mean(),
                mean=q.mean(), median=np.median(q), win=(q > 0).mean(), worst=q.min(), alpha_y=a * y, alpha_t=t, beta=b, a_first=f(r[:h], s.mret[:h]) * y, a_second=f(r[h:], s.mret[h:]) * y), r
if __name__ == "__main__":
    s = Seg(*sys.argv[1:4]); d = pd.DataFrame([run(s, n, H)[0] for n in states(s) for H in (5, 10, 20, 60)])
    d["eligible"] = (d.trades >= 8) & (d["mean"] > 0) & (d.a_first > 0) & (d.a_second > 0) & (d.mdd > -.5)
    d.to_csv(f"{OUT}/index_{s.market}_{s.seg}.csv", index=False, float_format="%.5g")
    m = np.cumprod(1 + s.mret); print(s.market, s.seg, "buy and hold: total %.3f  mdd %.3f  sharpe %.2f" % (m[-1] - 1, (m / np.maximum.accumulate(m) - 1).min(), s.mret.mean() / s.mret.std() * np.sqrt(s.per_year)))
    print(d.sort_values("alpha_t", ascending=False).head(9).to_string(index=False, float_format="%.3g"))
