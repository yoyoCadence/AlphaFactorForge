"""Build point-in-time daily panels from the raw downloads. No vendor data is committed.

usage: python3 -I panel.py RAW_DIR OUT_DIR MARKET      MARKET = US_F | US_B | CRYPTO | TW
Every panel is a dict of [time x name] matrices:
  o h l c  prices adjusted for splits and dividends (US, TW) or as traded (crypto)
  v        volume, dv = traded value in the quote currency
  member   the name belonged to the universe on that day, known on that day
  buyok/sellok  the bar can be traded (exists, and is not locked at a price limit against us)
  mkt      close of the market reference (SPY, BTCUSDT, 0050); mkto = its open
"""
import sys, re, glob, os
import numpy as np, pandas as pd

def pivot(d, col, dates, ids):
    m = np.full((len(dates), len(ids)), np.nan)
    m[dates.get_indexer(d.date), ids.get_indexer(d.id)] = d[col].to_numpy(float)
    return m

def pack(d, dates, extra=None):
    ids = pd.Index(sorted(d.id.unique()))
    p = {k: pivot(d, k, dates, ids) for k in ("o", "h", "l", "c", "v", "dv")}
    p["dates"] = dates.to_numpy("datetime64[D]"); p["ids"] = ids.to_numpy(str)
    bar = np.isfinite(p["c"])
    p["buyok"] = bar.copy(); p["sellok"] = bar.copy()
    return p, ids

def us(raw, first, last, close_only):
    import duckdb
    con = duckdb.connect()
    P = f"'{raw}/us_prices.parquet'"; M = f"'{raw}/us_membership_intervals.parquet'"
    iv = con.sql(f"select * from {M}").df()
    iv = iv[(iv.start <= last) & (iv.end.isna() | (iv.end > first))]
    d = con.sql(f"""select date, ticker id, open o, high h, low l, close c, volume v, adj_close a, source
        from {P} where date between '{first}' and '{last}' and source <> 'carried-patch'
        and ticker in (select distinct ticker from {M})""").df()
    d = d[d.id.isin(iv.ticker.unique()) & (d.c > 0) & (d.a > 0)]
    f = d.a / d.c
    d["dv"] = d.c * d.v
    for k in "ohlc": d[k] = d[k] * f
    mk = con.sql(f"select date, ticker, open*adj_close/close o, adj_close c from {P} where ticker in ('SPY','QQQ','IWM') and date between '{first}' and '{last}'").df()
    dates = pd.DatetimeIndex(sorted(mk[mk.ticker == "SPY"].date))
    d = d[d.date.isin(dates)]
    p, ids = pack(d, dates)
    member = np.zeros(p["c"].shape, bool); ix = {k: i for i, k in enumerate(ids)}
    for t, a, b in iv.itertuples(index=False):
        if t in ix:
            member[dates.searchsorted(a):(len(dates) if pd.isna(b) else dates.searchsorted(b)), ix[t]] = True
    p["member"] = member & np.isfinite(p["c"])
    if close_only:                       # names that later disappeared have no open/high/low before 2008
        p["o"] = p["h"] = p["l"] = p["c"].copy(); p["v"][:] = np.nan; p["dv"][:] = np.nan
    for t in ("SPY", "QQQ", "IWM"):
        s = mk[mk.ticker == t].set_index("date").reindex(dates)
        p[t] = s.c.to_numpy(float); p[t + "_o"] = s.o.to_numpy(float)
    p["mkt"], p["mkto"] = p["SPY"], p["SPY_o"]
    return p

STABLE = set("USDC BUSD TUSD PAX USDP USDS USDSB DAI FDUSD UST USTC SUSD EUR EURI AEUR GBP AUD XUSD USD1 USDE BFUSD RWUSD RLUSD U KGST BKRW IDRT BIDR TRY RUB UAH NGN ZAR BRL PLN RON ARS JPY MXN CZK COP PAXG XAUT WBTC WBETH BNSOL BETH WETH".split())
LEV = re.compile(r"^(BTC|ETH|BNB|XRP|EOS|ADA|LINK|XTZ|TRX|DOT|LTC|UNI|SXP|FIL|YFI|BCH|AAVE|SUSHI|XLM|1INCH)?(UP|DOWN|BULL|BEAR)$")

def crypto(raw, first, last, top=60, min_dv=1e6):
    d = pd.read_parquet(f"{raw}/binance_1d.parquet")
    d = d[(d.date >= first) & (d.date <= last)]
    base = d.symbol.str[:-4]
    fst = d.groupby("symbol").date.transform("min")
    token_stock = base.str.endswith("B") & (fst >= "2025-12-01")   # tokenised shares (AAPLB, QQQB ...) are not crypto assets
    d = d[~base.isin(STABLE) & ~base.str.match(LEV) & ~token_stock & (d.close > 0) & (d.volume > 0)].copy()
    d = d.sort_values(["symbol", "date"])
    # A break in the daily series is a new instrument: redenominations (SUN, COCOS, BNX, STRAX ...) and
    # LUNA -> LUNA 2.0 all follow a trading halt. The holder of the old one is closed at its last price.
    gap = d.groupby("symbol").date.diff().dt.days.gt(1).astype(int)
    k = gap.groupby(d.symbol).cumsum()
    d["id"] = d.symbol + np.where(k > 0, "#" + k.astype(str), "")
    d = d.rename(columns={"open": "o", "high": "h", "low": "l", "close": "c", "volume": "v", "quote": "dv"})
    dates = pd.date_range(d.date.min(), d.date.max())
    p, ids = pack(d, dates)
    med = pd.DataFrame(p["dv"]).rolling(30, min_periods=30).median().to_numpy()
    rank = pd.DataFrame(np.where(np.isfinite(p["c"]), med, np.nan)).rank(axis=1, ascending=False).to_numpy()
    p["member"] = (rank <= top) & (med >= min_dv)
    b = list(ids).index("BTCUSDT"); p["mkt"], p["mkto"] = p["c"][:, b].copy(), p["o"][:, b].copy()
    p["ETH"] = p["c"][:, list(ids).index("ETHUSDT")].copy()
    return p

def tw_adjust(d):
    """Neutralise the overnight move of every ex-day (the exchange marks it with X). The reference price itself
    is not in the archive, so the overnight return of that day is taken as zero."""
    prev = d.c.shift(1)
    f = np.where(d.x & (prev > 0) & (d.o > 0), d.o / prev, 1.0)
    adj = np.cumprod(f[::-1])[::-1]              # product of the factors of LATER ex-days
    adj = np.append(adj[1:], 1.0)
    for k in "ohlc": d[k] = d[k] * adj
    return d

def tw(raw, first, last):
    fr = []
    num = lambda s: pd.to_numeric(s, errors="coerce")
    for f in sorted(glob.glob(f"{raw}/tse_trading_raw_data/*.csv")):
        code = os.path.basename(f)[:-4]
        if not (code == "0050" or (re.fullmatch(r"\d{4}", code) and code >= "1101" and not code.startswith("91"))): continue
        x = pd.read_csv(f, skiprows=2, header=None, dtype=str, names=["date", "v", "o", "h", "l", "c", "ch", "n", "dv"], on_bad_lines="skip", encoding="utf-8-sig")
        m = x.date.str.extract(r"^(\d+)/(\d+)/(\d+)$").astype(float)
        x["date"] = pd.to_datetime(dict(year=m[0] + 1911, month=m[1], day=m[2]), errors="coerce")
        for k in ("v", "o", "h", "l", "c", "dv"): x[k] = num(x[k])
        x["x"] = x.ch.fillna("").str.contains("X")
        x = x.dropna(subset=["date"]).drop_duplicates("date", keep="last").sort_values("date")
        x = x[(x.c > 0) & (x.o > 0)].reset_index(drop=True)
        x["raw_c"] = x.c
        if len(x): fr.append(tw_adjust(x).assign(id=code))
    d = pd.concat(fr, ignore_index=True)
    d = d[(d.date >= first) & (d.date <= last)]
    mk = d[d.id == "0050"].set_index("date"); d = d[d.id != "0050"]
    dates = pd.DatetimeIndex(mk.index); d = d[d.date.isin(dates)]
    p, ids = pack(d, dates)
    med = pd.DataFrame(p["dv"]).rolling(60, min_periods=50).median().to_numpy()
    p["member"] = np.isfinite(p["c"]) & (med >= 2e7)      # NT$20m a day: a NT$150k order is under 1% of it
    pc = np.vstack([np.full((1, len(ids)), np.nan), p["c"][:-1]])
    locked = p["h"] == p["l"]
    p["buyok"] &= ~(locked & (p["c"] / pc > 1.09)); p["sellok"] &= ~(locked & (p["c"] / pc < 0.91))
    p["mkt"], p["mkto"] = mk.c.to_numpy(float), mk.o.to_numpy(float)
    return p

SPEC = {"US_F": lambda r: us(r, "2006-06-01", "2026-12-28", False), "US_B": lambda r: us(r, "1995-06-01", "2009-12-31", True),
        "CRYPTO": lambda r: crypto(r, "2017-08-17", "2026-11-30"), "TW": lambda r: tw(r, "2015-01-01", "2021-04-30")}

if __name__ == "__main__":
    raw, out, m = sys.argv[1:4]
    p = SPEC[m](raw)
    os.makedirs(out, exist_ok=True); np.savez(f"{out}/{m}.npz", **p)
    n = p["member"].sum(1)
    print(m, p["c"].shape, p["dates"][0], p["dates"][-1], "members/day min/median/max", n[260:].min(), int(np.median(n[260:])), n.max())
