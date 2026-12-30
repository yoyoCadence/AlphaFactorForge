"""Two evaluators that share one exit rule: every signal on its own (trade_matrix) and one shared account (portfolio).

Decisions use the close of day t. Orders fill on day t+1 at fill[t+1]. An entry that cannot fill is cancelled, an exit
that cannot fill waits. A name whose data ends is closed at its last close, less `haircut`. No intraday stop is assumed:
stops are judged on closes and filled the next day like any other order.
"""
import numpy as np
from numba import njit, prange

@njit(cache=True)
def leave(held, x, peak, entry, stop, trail, H, sig):
    return held >= H or sig or (stop > 0 and x <= entry * (1 - stop)) or (trail > 0 and x <= peak * (1 - trail))

@njit(parallel=True, cache=True)
def trade_matrix(want, fill, c, buyok, sellok, exsig, width, H, use_sig, use_stop, use_trail, cb, cs, haircut, end):
    """Net return and holding time of the trade that a signal at (t, i) would open; NaN where want is False or no fill."""
    T, N = c.shape; R = np.full((T, N), np.nan); L = np.zeros((T, N), np.int32)
    for i in prange(N):
        last = -1
        for t in range(end, -1, -1):
            if np.isfinite(c[t, i]): last = t; break
        for t in range(end):
            if not want[t, i]: continue
            e = t + 1
            if e > last or not buyok[e, i] or not np.isfinite(fill[e, i]): continue
            pin = fill[e, i] * (1 + cb); peak = c[e, i]; w = width[t, i]; out = np.nan; pend = False; s = e
            while True:
                if s > e and pend and sellok[s, i] and np.isfinite(fill[s, i]): out = fill[s, i] * (1 - cs); break
                if s >= last:
                    out = c[last, i] * (1 - cs) * ((1 - haircut) if last < end else 1.0); s = last; break
                if np.isfinite(c[s, i]):
                    peak = max(peak, c[s, i])
                    if leave(s - e + 1, c[s, i], peak, fill[e, i], w if use_stop else 0.0, w if use_trail else 0.0, H, use_sig and exsig[s, i]): pend = True
                s += 1
            R[t, i] = out / pin - 1; L[t, i] = s - e + 1
    return R, L

@njit(cache=True)
def portfolio(sig, fill, c, buyok, sellok, exsig, width, H, use_sig, use_stop, use_trail, cb, cs, haircut, slots, a, b, seed):
    """One account from the close of day a to the close of day b, at most `slots` positions of equity/slots each."""
    T, N = c.shape; M = 400000
    eq = np.ones(b - a + 1); ex = np.zeros(b - a + 1)
    tr = np.zeros((M, 6)); nt = 0
    qty = np.zeros(N); ent = np.zeros(N); peak = np.zeros(N); w = np.zeros(N); tin = np.zeros(N, np.int64); tsig = np.zeros(N, np.int64)
    pend = np.zeros(N, np.bool_); mark = np.zeros(N); held = np.zeros(N, np.int64) - 1; nh = 0
    want = np.zeros(slots, np.int64); nw = 0; cash = 1.0; last = np.full(N, -1)
    rng = np.uint64(seed * 2654435761 + 12345)
    for i in range(N):
        for t in range(b, a - 1, -1):
            if np.isfinite(c[t, i]): last[i] = t; break
    hl = np.zeros(slots, np.int64)
    for t in range(a, b + 1):
        if t > a:
            prev = eq[t - 1 - a]
            for k in range(nw):                       # buys first: a sale of today does not fund a buy of today
                i = want[k]
                if buyok[t, i] and np.isfinite(fill[t, i]):
                    spend = min(prev / slots, cash)
                    if spend > 1e-9:
                        qty[i] = spend / (fill[t, i] * (1 + cb)); cash -= spend; ent[i] = fill[t, i]; peak[i] = c[t, i]
                        tin[i] = t; tsig[i] = t - 1; w[i] = width[t - 1, i]; pend[i] = False; mark[i] = c[t, i]; hl[nh] = i; nh += 1
            k = 0
            while k < nh:
                i = hl[k]; px = np.nan
                if tin[i] < t and pend[i] and sellok[t, i] and np.isfinite(fill[t, i]): px = fill[t, i] * (1 - cs)
                elif t >= last[i]: px = c[last[i], i] * (1 - cs) * ((1 - haircut) if last[i] < b else 1.0)
                if np.isfinite(px):
                    cash += qty[i] * px
                    if nt < M:
                        tr[nt, 0] = i; tr[nt, 1] = tsig[i]; tr[nt, 2] = tin[i]; tr[nt, 3] = t; tr[nt, 4] = px / (ent[i] * (1 + cb)) - 1; tr[nt, 5] = qty[i] * (px - ent[i] * (1 + cb)); nt += 1
                    qty[i] = 0.0; nh -= 1; hl[k] = hl[nh]
                else:
                    if np.isfinite(c[t, i]): mark[i] = c[t, i]
                    k += 1
        val = 0.0
        for k in range(nh): val += qty[hl[k]] * mark[hl[k]]
        eq[t - a] = cash + val; ex[t - a] = val / (cash + val) if cash + val > 0 else 0.0
        if t == b: break
        for k in range(nh):
            i = hl[k]
            if np.isfinite(c[t, i]):
                peak[i] = max(peak[i], c[t, i])
                if leave(t - tin[i] + 1, c[t, i], peak[i], ent[i], w[i] if use_stop else 0.0, w[i] if use_trail else 0.0, H, use_sig and exsig[t, i]): pend[i] = True
        free = slots - nh; nw = 0; seen = 0
        if free > 0:                                  # more signals than room: a fair draw, never a ranking on hindsight
            for i in range(N):
                if sig[t, i] and qty[i] == 0.0 and last[i] > t:
                    seen += 1
                    if nw < free: want[nw] = i; nw += 1
                    else:
                        rng = rng * np.uint64(6364136223846793005) + np.uint64(1442695040888963407)
                        j = int((rng >> np.uint64(33)) % np.uint64(seen))
                        if j < free: want[j] = i
    return eq, ex, tr[:nt]

# exit rules: (max bars, use exit signal name, stop, trailing stop)
EXITS = {"T5": (5, None, 0, 0), "T10": (10, None, 0, 0), "T20": (20, None, 0, 0), "T60": (60, None, 0, 0),
         "R80": (60, "rsv80", 0, 0), "M20": (60, "ma_loss", 0, 0), "TR": (60, None, 0, 1),
         "T5s": (5, None, 1, 0), "T10s": (10, None, 1, 0), "T20s": (20, None, 1, 0), "T60s": (60, None, 1, 0),
         "R80s": (60, "rsv80", 1, 0), "M20s": (60, "ma_loss", 1, 0)}
# cost per side as a fraction: (buy, sell); stress = twice the slippage part and above
COST = {"US": (0.0010, 0.0010), "CRYPTO": (0.0020, 0.0020), "TW": (0.001425 + 0.001, 0.001425 + 0.003 + 0.001)}
STRESS = {"US": (0.0025, 0.0025), "CRYPTO": (0.0040, 0.0040), "TW": (0.001425 + 0.003, 0.001425 + 0.003 + 0.003)}
