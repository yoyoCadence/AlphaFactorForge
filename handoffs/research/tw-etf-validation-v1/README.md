# Numbers for the Taiwan ETF validation proposal

`measure.py`, `gate.py` and `review.py` produce every number of [`docs/plans/tw-etf-validation-v1.md`](../../../docs/plans/tw-etf-validation-v1.md); `results.txt` is their output (2026-12-30).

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

```bash
python3 -I review.py shift
```

Then `levels`, `calibrate 3645 wild` (also `random`, and `2940`), `runs`, `choose`, `gate 20`, `gate 60` and `adjust`. These belong to the settled proposal; `gate` and `choose` use its next share, 1.25%. `calibrate` takes about six minutes, `shift` and `gate` about three.

- `ARCHIVE_DIR` is the public `tw_stock_exchange_crawler` archive that [`reversal-v1`](../reversal-v1/README.md) names with its commit. It ends in April 2021 and is not in this repository.
- `sim`: one rule on several funds, with the measured correlation. "All funds moved together" counts a day once, "each fund moved alone" treats every trade as independent. Costs are left out on both sides.
- `gate.py`: "ratio" is the skill after costs, so 0 means timing that only pays its costs. The first draft of the proposal recommended moving the positions in time; `volatile` shows why that was withdrawn. `new` holds the rules of the second draft, `review.py gate` the settled ones.
- `review.py`: prices with GARCH(0.10, 0.89) and t(5) tails, as the review asked. `calibrate` is a trial run in Python, not the acceptance of the statistics.
- No strategy is chosen here and no price after 2021-04-30 is read.

`compare.py` is a second implementation of three cells of the [acceptance of the yearly validation](../../../docs/yearly-validation-core-v1.md#6-acceptance), which it reads from the committed report. A second argument sets a looser definition of a fall; that is not part of the acceptance. `compare.txt` is the output.

```bash
python3 -I compare.py 5
```

Then `20` and `60`, and each of the three with `0.35` and `0`; about ten minutes each.
