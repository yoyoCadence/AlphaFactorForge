"""Objective, causal factor definitions. Everything at row t uses rows <= t only (test_causality checks it)."""
import warnings
import numpy as np, pandas as pd
from numba import njit, prange

warnings.filterwarnings("ignore", "(Mean of empty|All-NaN|Degrees of freedom)")   # rows before the warm-up

def roll(x, n, how, mp=None):
    r = pd.DataFrame(x).rolling(n, min_periods=mp or n)
    return getattr(r, how)().to_numpy()

def lag(x, n=1):
    y = np.full(x.shape, np.nan) if x.dtype != bool else np.zeros(x.shape, bool)
    y[n:] = x[:-n]
    return y

@njit(parallel=True, cache=True)
def kd(rsv):
    T, N = rsv.shape; K = np.full((T, N), np.nan); D = np.full((T, N), np.nan)
    for i in prange(N):
        k = d = 50.0
        for t in range(T):
            if np.isfinite(rsv[t, i]):
                k = k * 2 / 3 + rsv[t, i] / 3; d = d * 2 / 3 + k / 3; K[t, i] = k; D[t, i] = d
            else: k = d = 50.0
    return K, D

@njit(parallel=True, cache=True)
def rsi(c, n):
    T, N = c.shape; R = np.full((T, N), np.nan)
    for i in prange(N):
        g = l = 0.0; m = 0; prev = np.nan
        for t in range(T):
            x = c[t, i]
            if not np.isfinite(x): continue
            if np.isfinite(prev):
                u = max(x - prev, 0.0); w = max(prev - x, 0.0); m += 1
                if m <= n: g += u / n; l += w / n
                else: g = (g * (n - 1) + u) / n; l = (l * (n - 1) + w) / n
                if m >= n: R[t, i] = 100.0 if l == 0 else 100 - 100 / (1 + g / l)
            prev = x
    return R

@njit(parallel=True, cache=True)
def zigzag(c, theta):
    """Pivots on closing prices, CONFIRMED only when price has moved theta[t] away from the extreme.
    P[k,t,i] is the price of the k-th most recent pivot that was confirmed at or before t (k=0 newest),
    typ = +1 if the newest is a high, -1 if a low; up/dn mark the bar on which a low/high is confirmed."""
    T, N = c.shape
    P = np.full((6, T, N), np.nan); typ = np.zeros((T, N), np.int8); up = np.zeros((T, N), np.bool_); dn = np.zeros((T, N), np.bool_)
    for i in prange(N):
        q = np.full(6, np.nan); d = 0; hi = lo = np.nan
        for t in range(T):
            x = c[t, i]; h = theta[t, i]
            if np.isfinite(x) and np.isfinite(h):
                if d == 0:
                    if not np.isfinite(hi): hi = lo = x
                    hi = max(hi, x); lo = min(lo, x)
                    if x <= hi * (1 - h) * (1 + 1e-9): d = -1; q[1:] = q[:-1].copy(); q[0] = hi; lo = x; dn[t, i] = True
                    elif x >= lo * (1 + h) * (1 - 1e-9): d = 1; q[1:] = q[:-1].copy(); q[0] = lo; hi = x; up[t, i] = True
                elif d == 1:                      # rising leg: looking for a high
                    if x > hi: hi = x
                    elif x <= hi * (1 - h) * (1 + 1e-9): d = -1; q[1:] = q[:-1].copy(); q[0] = hi; lo = x; dn[t, i] = True
                else:                             # falling leg: looking for a low
                    if x < lo: lo = x
                    elif x >= lo * (1 + h) * (1 - 1e-9): d = 1; q[1:] = q[:-1].copy(); q[0] = lo; hi = x; up[t, i] = True
            P[:, t, i] = q; typ[t, i] = -d
    return P, typ, up, dn

@njit(parallel=True, cache=True)
def divergence(c, r, n):
    """New n-day closing low while RSI is above its value at the previous n-day closing low (5..60 bars ago)."""
    T, N = c.shape; out = np.zeros((T, N), np.bool_)
    for i in prange(N):
        lt = -999; lr = np.nan
        for t in range(n, T):
            if not np.isfinite(c[t, i]) or not np.isfinite(r[t, i]): continue
            low = True
            for k in range(1, n):
                if not (c[t - k, i] * (1 + 1e-9) >= c[t, i]): low = False; break
            if low:
                if 5 <= t - lt <= 60 and r[t, i] > lr + 2: out[t, i] = True
                if t - lt >= 5 or not (r[t, i] > lr + 1e-6): lt = t; lr = r[t, i]
    return out

def gt(a, b):
    """a > b with ties decided the same way whatever the rounding (flat prices against a running mean)."""
    return a > b + 1e-9 * np.abs(b)
def cross_up(a, b): return gt(a, b) & ~gt(lag(a), lag(b)) & np.isfinite(lag(a)) & np.isfinite(lag(b))
def recent(x, n): return pd.DataFrame(x.astype(float)).rolling(n, min_periods=1).max().to_numpy() > 0

def build(p, crypto, rsv_close=False):
    """Returns (F, X): F = named boolean factors, X = helper matrices for exits, controls and states."""
    c, o, h, l, v, dv, mem = (p[k] for k in ("c", "o", "h", "l", "v", "dv", "member"))
    with np.errstate(all="ignore"):
        hh, ll = np.where(np.isfinite(h), h, c), np.where(np.isfinite(l), l, c)
        if rsv_close: hh = ll = c
        ret = c / lag(c) - 1
        s20, s120 = roll(ret, 20, "std"), roll(ret, 120, "std")
        hi9, lo9 = roll(hh, 9, "max"), roll(ll, 9, "min")
        rsv = np.where(hi9 > lo9, 100 * (c - lo9) / (hi9 - lo9), 50.0); rsv[~np.isfinite(hi9)] = np.nan
        rsv = np.round(rsv, 9)              # an RSV of exactly 10 (common when prices move in eighths) must not depend on rounding
        K, D = kd(rsv); r2, r14 = rsi(c, 2), rsi(c, 14)
        ma20, ma60 = roll(c, 20, "mean"), roll(c, 60, "mean")
        hi120 = roll(c, 120, "max"); dd = c / hi120 - 1
        theta = np.clip(4 * s20, 0.05, 0.40)
        P, typ, up, dn = zigzag(c, theta)
        F = {}
        F["rsv_le10"] = rsv <= 10
        F["rsv_le1"] = rsv <= 1
        F["rsv_turn"] = (roll(lag(rsv), 3, "min") <= 10) & (rsv >= 20) & (lag(rsv) < 20)
        F["kd_cross"] = cross_up(K, D) & (lag(K) < 20)
        F["rsi2_le5"] = r2 <= 5
        F["rsi14_le30"] = r14 <= 30
        # moving-average deduction: MA20(t+1)-MA20(t) = (C(t+1)-C(t-19))/20, so the prices about to drop out are known today
        F["ma20_up"] = gt(c, lag(c, 20))
        F["ma20_turn"] = cross_up(c, lag(c, 20))
        F["ded20"] = ~gt(c, lag(c, 20)) & gt(c, lag(roll(c, 5, "mean"), 15))
        F["ded60"] = ~gt(c, lag(c, 60)) & gt(c, lag(roll(c, 10, "mean"), 50))
        F["reclaim20"] = cross_up(c, ma20)
        # Fibonacci: last CONFIRMED up-leg (low then high); retracement of that leg now
        r = np.round(np.where((typ == 1), (P[0] - c) / (P[0] - P[1]), np.nan), 9)
        leg = np.where(typ == 1, P[0] / P[1] - 1, np.nan)
        big = leg >= 2 * theta - 1e-9
        F["fib_shallow"] = big & (r >= 0.236) & (r < 0.5)
        F["fib_deep"] = big & (r >= 0.5) & (r <= 0.786)
        near = lambda L: np.any([np.abs(r - x) <= 0.02 + 1e-9 for x in L], axis=0)
        F["fib_touch"] = big & near((0.382, 0.5, 0.618, 0.786))
        F["placebo_touch"] = big & near((0.30, 0.44, 0.56, 0.70))
        hy, ly = roll(hh, 252, "max", 60), roll(ll, 252, "min", 60)
        f618 = hy - (hy - ly) * 0.618
        F["fib618_year"] = (c >= f618 * 0.97) & (c <= f618 * 1.06)
        # wave structure, judged on the bar that CONFIRMS the latest low: P0=L5 P1=H4 P2=L3 P3=H2 P4=L1 P5=H0
        w1, w3, w5 = np.log(P[5] / P[4]), np.log(P[3] / P[2]), np.log(P[1] / P[0])
        F["zz_up"] = up
        F["ew5"] = up & (P[5] > P[3]) & (P[3] > P[1]) & (P[4] > P[2]) & (P[2] > P[0]) & (P[1] < P[4]) & (w3 >= np.minimum(w1, w5))
        F["abc"] = up & (P[3] > P[1]) & (P[2] > P[0]) & (P[0] > P[4]) & (P[3] / P[4] - 1 >= 2 * theta)
        F["w3break"] = (typ == -1) & (P[0] > P[2]) & (c > P[1]) & (lag(c) <= P[1]) & (P[2] <= hi120 * (0.6 if crypto else 0.8))
        v60 = roll(v, 60, "mean", 50)
        F["vol_cap"] = roll(np.where(ret < 0, v, 0.0), 3, "max") >= 2.5 * lag(v60, 3)
        F["vol_dry"] = roll(v, 5, "mean") <= 0.7 * v60
        F["vspike"] = roll(ret, 10, "std") >= 1.5 * s120
        F["vcontract"] = roll(ret, 5, "std") <= 0.6 * s20
        F["hammer"] = (np.round((c - l) / (h - l), 9) >= 0.66) & (np.round((np.minimum(o, c) - l) / (h - l), 9) >= 0.5) & (h > l) & (l <= roll(l, 10, "min"))
        F["div_rsi"] = divergence(c, r14, 10)
        mr20 = p["mkt"] / lag(p["mkt"], 20) - 1
        mc = p["mkt"]; m200 = roll(mc[:, None], 200, "mean")[:, 0]
        ok = mem & np.isfinite(hi120) & np.isfinite(s20)
        br = np.where(ok, c < ma20, np.nan); breadth = np.nanmean(br, axis=1)
        row = lambda x: np.repeat(np.asarray(x)[:, None], c.shape[1], 1)
        F["mkt_panic"] = row(breadth >= 0.8)
        F["mkt_up200"] = row(mc > m200)
        F["mkt_dn200"] = row(mc <= m200)
        F["mkt_fall"] = row(mr20 <= (-0.20 if crypto else -0.08))
        F["idio"] = (c / lag(c, 20) - 1 - mr20[:, None]) <= (-0.25 if crypto else -0.15)
        mom = lag(c, 20) / lag(c, 120) - 1
        F["mom_pos"], F["mom_neg"] = mom > 0, mom <= 0
        med = np.nanmedian(np.where(ok, s20, np.nan), axis=1)
        F["lowvol"] = s20 <= med[:, None]
        mdv = roll(dv, 20, "median", 15)
        F["liquid"] = mdv >= np.nanmedian(np.where(ok, mdv, np.nan), axis=1)[:, None]
    X = dict(valid=ok, down=ok & (dd <= (-0.40 if crypto else -0.20)), rsv=rsv, theta=theta, s20=s20, ma20=ma20, ma60=ma60, dd=dd, mdv=mdv,
             breadth=breadth, ma_loss=cross_up(ma20, c), rsv80=rsv >= 80, r=r, K=K, r2=r2, r14=r14,
             muse_ded=(rsv <= 5) & gt(c, lag(c, 19)), muse_ma60=(rsv <= 5) & gt(c, ma60), has_vol=np.isfinite(v60), has_hl=np.isfinite(h) & np.isfinite(l))
    return F, X

VOL = {"vol_cap", "vol_dry"}; HL = {"hammer"}; MARKET = {"mkt_panic", "mkt_up200", "mkt_dn200", "mkt_fall"}
