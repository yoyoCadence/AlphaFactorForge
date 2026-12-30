"""US small and mid caps that were NOT in the S&P 500 on that day, 2014-2017, from the archived daily crawls of every listed
symbol (names that disappeared after 2015-03-20 are included, because each day's file lists the symbols of that day).
usage: python3 -I panel_small.py PYSTOCK_DIR RAW_DIR OUT_DIR"""
import sys, glob, os, tarfile, io, numpy as np, pandas as pd
from concurrent.futures import ProcessPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

def read(f):
    try:
        with tarfile.open(f) as t:
            m = [x for x in t.getmembers() if x.name.endswith("prices.csv")]
            if not m: return None
            d = pd.read_csv(io.BytesIO(t.extractfile(m[0]).read()), dtype={"symbol": str}, keep_default_na=False, na_values=[""], on_bad_lines="skip")
    except (tarfile.TarError, EOFError, OSError, pd.errors.EmptyDataError): return None      # some crawls stored an empty file
    d = d[d.date >= "2014-01-01"]; d["file"] = os.path.basename(f)[:8]
    return d if len(d) else None

if __name__ == "__main__":
    src, raw, out = sys.argv[1:4]; files = sorted(glob.glob(f"{src}/201[567]/*.tar.gz"))
    with ProcessPoolExecutor(4) as e: fr = [x for x in e.map(read, files, chunksize=4) if x is not None]
    d = pd.concat(fr, ignore_index=True)
    for k in ("open", "high", "low", "close", "volume", "adj_close"): d[k] = pd.to_numeric(d[k], errors="coerce")
    d = d[(d.close > 0) & (d.adj_close > 0) & d.symbol.notna()]; d["date"] = pd.to_datetime(d.date, errors="coerce"); d = d.dropna(subset=["date"]).sort_values(["symbol", "file", "date"])
    # every daily file holds two days, so the adjusted return between them is right even across a split; chain those returns
    d["r"] = d.adj_close / d.groupby(["symbol", "file"]).adj_close.shift(1)
    d["gap"] = d.groupby(["symbol", "file"]).date.diff().dt.days
    ret = d[d.r.notna() & (d.gap <= 5)].drop_duplicates(["symbol", "date"], keep="last")[["symbol", "date", "r"]]
    bar = d.drop_duplicates(["symbol", "date"], keep="last")[["symbol", "date", "open", "high", "low", "close", "volume"]]
    x = bar.merge(ret, how="left", on=["symbol", "date"]).sort_values(["symbol", "date"])
    x["r"] = x.r.fillna(x.close / x.groupby("symbol").close.shift(1)).fillna(1.0)
    odd = (x.r > 5) | (x.r < 0.1)                        # a 5-fold or tenfold day is a broken record or a missed split: the name is dropped, up or down alike
    bad = set(x[odd].symbol); x = x[~x.symbol.isin(bad)]
    x["c"] = x.groupby("symbol").r.cumprod(); f = x.c / x.close
    x = x.assign(o=x.open * f, h=x.high * f, l=x.low * f, v=x.volume, dv=x.close * x.volume, id=x.symbol)
    import duckdb, panel
    P, M = f"'{raw}/us_prices.parquet'", f"'{raw}/us_membership_intervals.parquet'"; con = duckdb.connect()
    mk = con.sql(f"select date, adj_close c, open*adj_close/close o from {P} where ticker='SPY' and date between '2014-01-01' and '2017-03-31' order by date").df()
    iv = con.sql(f"""select split_part(ticker,'-',1) t, start, "end" from {M} where start <= '2017-03-31' and ("end" is null or "end" >= '2014-01-01')""").df()
    dates = pd.DatetimeIndex(mk.date); x = x[x.date.isin(dates)]
    p, ids = panel.pack(x, dates); raw_close = panel.pivot(x.assign(q=x.close), "q", dates, ids)
    med = pd.DataFrame(p["dv"]).rolling(60, min_periods=50).median().to_numpy()
    large = np.zeros(p["c"].shape, bool); at = {k: i for i, k in enumerate(ids)}      # in the S&P 500 on that day; who joins later is still a small cap here
    for t, a, b in iv.itertuples(index=False):
        if t in at: large[(dates >= a) & (pd.isna(b) | (dates < b)), at[t]] = True
    p["member"] = np.isfinite(p["c"]) & (med >= 1e6) & (raw_close >= 3) & ~large
    p["mkt"], p["mkto"] = mk.c.to_numpy(), mk.o.to_numpy(); os.makedirs(out, exist_ok=True); np.savez(f"{out}/SMALL.npz", **p)
    n = p["member"].sum(1); last = pd.Series(x.date.to_numpy()).groupby(x.symbol.to_numpy()).max()
    print("SMALL", p["c"].shape, p["dates"][0], p["dates"][-1], "members min/median/max", n[260:].min(), int(np.median(n[260:])), n.max(), "| dropped as broken", len(bad), "| ended before 2017-03", int((last < "2017-03-01").sum()), "| days with under 1000 members", int((n[310:] < 1000).sum()))
