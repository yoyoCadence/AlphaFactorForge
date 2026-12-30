# Numbers for the Taiwan ETF validation proposal

`measure.py` and `gate.py` produce every number of [`docs/plans/tw-etf-validation-v1.md`](../../../docs/plans/tw-etf-validation-v1.md); `results.txt` is their output (2026-12-30).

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

```bash
python3 -I gate.py today
```

Then `new one`, `new five`, `new four`, `count`, `select` and `volatile`, each below two minutes. `gate.py` reads no market data.

- `ARCHIVE_DIR` is the public `tw_stock_exchange_crawler` archive that [`reversal-v1`](../reversal-v1/README.md) names with its commit. It ends in April 2021 and is not in this repository.
- `sim`: one rule on several funds, with the measured correlation. "All funds moved together" counts a day once, "each fund moved alone" treats every trade as independent. Costs are left out on both sides.
- `gate.py`: "ratio" is the skill after costs, so 0 means timing that only pays its costs. The first draft of the proposal recommended moving the positions in time; `volatile` shows why that was withdrawn.
- No strategy is chosen here and no price after 2021-04-30 is read.
