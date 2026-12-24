# Execution kernel (`execution-kernel-v1`)

Status: slices S1 (numbers, costs, buying and selling) and S2 (orders, stops, checkpoints) of P18. Design:
[`plans/execution-kernel-v1.md`](plans/execution-kernel-v1.md). Code: `src-tauri/src/discovery_core/execution_kernel/`.

**Nothing uses it yet.** Every existing run keeps [`backtest-execution-v1`](backtest-execution-contract.md). Dividends,
splits and a driver for historical bars follow in S3 and S4.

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

## Events

`State` is the account plus everything that must survive a stop. `State::apply` takes the next event and returns a new
state and what happened. Times are milliseconds since 1970 in UTC.

```json
{"seq":1,"observedAtMs":1766000040500,"action":{"type":"submitOrder","side":"buy","quantity":"10",
 "decidedAtMs":1766000040000,"targetOpenMs":1766000100000,"stopLossRate":"0.05","takeProfitRate":null}}
```

| Action | Effect |
| --- | --- |
| `submitOrder` | Creates the one open order. Its number is the event's `seq`. |
| `fill` | Gives the opening price at the order's target time. The order ends: `filled`, `cash` (the rest was not affordable) or `belowMinimum`. |
| `closeOrder` | Ends the order without a fill: `cancelled` or `expired`. |
| `bar` | A completed bar. It can reach the stop or the target, and its close values the account. |
| `reduceOnly` | From now on only sales. A waiting purchase ends. The kernel never lifts this. |

### Time

- `observedAtMs` is when the program learned of something; `atMs` and the times of a bar are when the market did it. The
  second is never later than the first, and neither runs back.
- An order can only fill at the price of its `targetOpenMs`, which must be later than its submission. An account opened
  with `sameInstantFill` also allows the same moment. That is for historical bars, and the state keeps the mark.
- A price that is learned late still fills the order, because the order existed in time. An order for the past is refused,
  so nothing can be made up after an interruption.
- `cancelled` is only possible before the target time and `expired` only from then on. Otherwise a bad fill could be
  cancelled in hindsight.
- A bar that goes beyond the target time of the waiting order is refused (`order_due`). First the fill, then the bar.

### Size of an order

`affordable_quantity` gives the largest number of lots that an amount pays for at the last completed close. The order keeps
that size. If the fill is more expensive, the purchase shrinks and the rest ends with `cash`.

### Stop and target

- They are part of the purchase, as distances from its fill price, so they work from the first bar on. The stop is rounded
  down to a price step and the target up.
- They hold for the whole position. A sale of a part keeps them; the next purchase replaces both, also with nothing.
- A bar that reaches both counts as the stop. A gap beyond a level trades at the opening price.
- A sale that is not possible (below the venue's minimum, or costs that the cash cannot pay) is reported as `exitFailed`.
  Position and levels stay, and the next bar tries again.

### Sent again, stopped, restored

- `seq` has no gaps. The last event may be sent again: the same content answers `Repeated`, other content is refused.
  Older and missing numbers are refused.
- `chain` is the SHA-256 of the chain before it, followed by the event's JSON text. The first one covers the opened
  account with its terms, so equal chains mean equal histories.
- `checkpoint` gives the state as JSON and `restore` reads it. Going on from there gives the same bytes as never having
  stopped. A checkpoint that does not fit together is refused (`invalid_state`).

## Refusals

`invalid_step`, `invalid_minimum`, `invalid_rate`, `missing_cost_version`, `invalid_opening_cash`, `invalid_quantity`,
`invalid_price`, `insufficient_cash`, `insufficient_holdings`, `below_minimum`, `out_of_range`.

For events also: `invalid_state`, `old_event`, `missing_event`, `conflicting_event`, `invalid_time`, `order_open`,
`unknown_order`, `reduce_only`, `invalid_level`, `wrong_open`, `invalid_bar`, `order_due`.

## Verification

`fixtures/rs-core/execution-kernel-v1.json` holds the expected result of every step,
`execution-kernel-events-v1.json` that of every event, down to the hash of the checkpoint. An independent Python script
writes them with exact fractions and another way to find the affordable quantity, and checks literals that were worked out by
hand:

```bash
cd alpha-factor-forge && python3 -I scripts/author-execution-kernel-fixture.py --check
```

All prices, fees and taxes in them are invented. They are not the terms of any venue or broker.
