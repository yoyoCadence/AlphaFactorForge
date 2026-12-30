# Numbers for the Taiwan ETF validation proposal

`measure.py` produces every number of [`docs/plans/tw-etf-validation-v1.md`](../../../docs/plans/tw-etf-validation-v1.md); `results.txt` is its output (2026-12-30).

```bash
python3 -I measure.py corr ARCHIVE_DIR
```

```bash
python3 -I measure.py roll
```

```bash
python3 -I measure.py sim 0
```

Then `sim a`, `sim b` and `sim c`, about a minute each; they can run at the same time.

- `ARCHIVE_DIR` is the public `tw_stock_exchange_crawler` archive that [`reversal-v1`](../reversal-v1/README.md) names with its commit. It ends in April 2021 and is not in this repository.
- `sim`: one rule on several funds, with the measured correlation. "All funds moved together" is the proposed test, "each fund moved alone" treats every trade as independent.
- No strategy is chosen here and no price after 2021-04-30 is read.
