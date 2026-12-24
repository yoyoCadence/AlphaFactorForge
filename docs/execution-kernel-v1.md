# Execution kernel (`execution-kernel-v1`)

Status: slice S1 of P18 (numbers, costs, buying and selling). Design:
[`plans/execution-kernel-v1.md`](plans/execution-kernel-v1.md). Code: `src-tauri/src/discovery_core/execution_kernel/`.

**Nothing uses it yet.** Every existing run keeps [`backtest-execution-v1`](backtest-execution-contract.md). Orders,
time rules, dividends, splits and a driver for historical bars follow in S2 to S4.

## Boundary

- Pure Rust: an account and an input go in, a new account and a booking come out. A refusal changes nothing.
- One account, one currency, one instrument. No borrowing and no short selling.
- The caller supplies every unit, step and cost. There are no defaults, and the kernel does not judge whether a cost
  profile was confirmed.

## Numbers

`Amount` is a whole number of 0.00000001, between −100,000,000,000 and 100,000,000,000. In JSON it is a string with one
allowed form: `"0.1"`, never `"0.10"`, `".1"` or `0.1`. Equal numbers therefore have equal text.

Each booked number is rounded once, against the account:

| Number | Rounded to | Direction |
| --- | --- | --- |
| Fill price (observed price ± slippage) | `priceStep` | up when buying, down when selling |
| Value of the fill (quantity × fill price) | `moneyStep` | up when buying, down when selling |
| Commission: the larger of `minimumCommission` and value × rate | `moneyStep` | up |
| Tax (value × rate of that side) | `moneyStep` | up |
| Market value (quantity × raw price) | `moneyStep` | down |

## Buying

1. The quantity must be a positive whole number of lots.
2. If the cash cannot pay for all of it, costs included, the purchase shrinks to the largest number of lots that it can
   pay for. If that is zero: `insufficient_cash`.
3. The value of what is bought must reach `minimumNotional`; exactly the minimum is enough.
4. The cost basis grows by everything that was paid, commission and tax included.

## Selling

1. The quantity must be a positive whole number of lots and not more than the account holds.
2. The value must reach `minimumNotional`. A remainder below it stays in the account, as on a real venue.
3. Costs come out of the proceeds. If they are larger, the cash pays; if it cannot: `insufficient_cash`.
4. The sold part takes its share of the cost basis, rounded down. The last sale takes all that is left.
5. `realized` is what the sale brought in after costs, minus that share.

## The books

After every booking, without a tolerance:

- cash = opening cash + the sum of all `cashDelta`;
- equity = cash + market value;
- equity − opening cash = `realized` + `unrealized`.

## Refusals

`invalid_step`, `invalid_minimum`, `invalid_rate`, `missing_cost_version`, `invalid_opening_cash`, `invalid_quantity`,
`invalid_price`, `insufficient_cash`, `insufficient_holdings`, `below_minimum`, `out_of_range`.

## Verification

`fixtures/rs-core/execution-kernel-v1.json` holds the expected result of every step. An independent Python script writes
it with exact fractions and another way to find the affordable quantity, and checks literals that were worked out by
hand:

```bash
cd alpha-factor-forge && python3 -I scripts/author-execution-kernel-fixture.py --check
```

All prices, fees and taxes in it are invented. They are not the terms of any venue or broker.
