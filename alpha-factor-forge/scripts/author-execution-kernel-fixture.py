#!/usr/bin/env python3
"""Author fixtures/rs-core/execution-kernel-v1.json (P18, docs/execution-kernel-v1.md).

An independent reference for the Rust ledger: exact fractions instead of scaled
integers, and another way to find the affordable quantity. It neither runs nor
reads project code. Prices, fees and taxes are synthetic, not any venue's terms.

Usage (from alpha-factor-forge/):
  python3 -I scripts/author-execution-kernel-fixture.py          # write
  python3 -I scripts/author-execution-kernel-fixture.py --check  # compare
"""
import json
import math
import pathlib
import random
import sys
from fractions import Fraction as F

OUT = pathlib.Path(__file__).resolve().parent.parent / "fixtures/rs-core/execution-kernel-v1.json"


def text(value):
    """The canonical text of an exact number with at most eight decimals."""
    units = value * 10**8
    assert units.denominator == 1, value
    whole, rest = divmod(abs(units.numerator), 10**8)
    return ("-" if units < 0 else "") + str(whole) + (f".{rest:08d}".rstrip("0") if rest else "")


def up(value, step):
    return math.ceil(value / step) * step


def down(value, step):
    return math.floor(value / step) * step


def terms(currency, money, lot, tick, minimum, rate, fee, slip, buy_tax, sell_tax):
    return {
        "currency": currency, "moneyStep": money, "lotSize": lot, "priceStep": tick,
        "minimumNotional": minimum,
        "costs": {
            "version": "synthetic-v1", "commissionRate": rate, "minimumCommission": fee,
            "slippageRate": slip, "buyTaxRate": buy_tax, "sellTaxRate": sell_tax,
        },
    }


CRYPTO = terms("USDT", "0.00000001", "0.00001", "0.01", "5", "0.0005", "0", "0.0002", "0", "0")
US = terms("USD", "0.01", "1", "0.01", "0", "0.0003", "1", "0.0002", "0", "0.00002")
TW = terms("TWD", "1", "1", "0.05", "0", "0.001425", "20", "0.0005", "0", "0.001")
MINIMUM = terms("USD", "0.01", "0.1", "0.01", "10", "0", "0", "0", "0", "0")
FREE = terms("USD", "0.01", "0.1", "0.01", "0", "0", "0", "0", "0", "0")


class Book:
    def __init__(self, t, cash):
        self.t = {k: F(v) for k, v in t.items() if k not in ("currency", "costs")}
        self.c = {k: F(v) for k, v in t["costs"].items() if k != "version"}
        self.opening = self.cash = F(cash)
        self.quantity = self.basis = self.realized = F(0)

    def account(self):
        return {
            "openingCash": text(self.opening), "cash": text(self.cash), "quantity": text(self.quantity),
            "costBasis": text(self.basis), "realized": text(self.realized),
        }

    def charges(self, notional, tax_rate):
        money = self.t["moneyStep"]
        return max(self.c["minimumCommission"], up(notional * self.c["commissionRate"], money)), up(notional * tax_rate, money)

    def lots(self, quantity):
        return quantity > 0 and (quantity / self.t["lotSize"]).denominator == 1

    def buy(self, quantity, observed):
        if not self.lots(quantity):
            return "invalid_quantity"
        if observed <= 0:
            return "invalid_price"
        price = up(observed * (1 + self.c["slippageRate"]), self.t["priceStep"])

        def bill(q):
            notional = up(q * price, self.t["moneyStep"])
            commission, tax = self.charges(notional, self.c["buyTaxRate"])
            return notional, commission, tax, notional + commission + tax

        # Start above the answer, where rounding and the minimum fee are ignored,
        # and walk down one lot at a time.
        lot = self.t["lotSize"]
        ceiling = down(self.cash / price / (1 + self.c["commissionRate"] + self.c["buyTaxRate"]), lot) + lot
        q = min(quantity, ceiling)
        while q > 0 and bill(q)[3] > self.cash:
            q -= lot
        if q <= 0:
            return "insufficient_cash"
        notional, commission, tax, total = bill(q)
        if notional < self.t["minimumNotional"]:
            return "below_minimum"
        self.cash -= total
        self.quantity += q
        self.basis += total
        return self.booking("buy", q, price, notional, commission, tax, -total, F(0))

    def sell(self, quantity, observed):
        if not self.lots(quantity):
            return "invalid_quantity"
        if quantity > self.quantity:
            return "insufficient_holdings"
        price = down(observed * (1 - self.c["slippageRate"]), self.t["priceStep"])
        if observed <= 0 or price <= 0:
            return "invalid_price"
        notional = down(quantity * price, self.t["moneyStep"])
        if notional < self.t["minimumNotional"]:
            return "below_minimum"
        commission, tax = self.charges(notional, self.c["sellTaxRate"])
        received = notional - commission - tax
        if self.cash + received < 0:
            return "insufficient_cash"
        last = quantity == self.quantity
        released = self.basis if last else down(self.basis * quantity / self.quantity, self.t["moneyStep"])
        self.cash += received
        self.quantity -= quantity
        self.basis -= released
        self.realized += received - released
        return self.booking("sell", quantity, price, notional, commission, tax, received, received - released)

    @staticmethod
    def booking(side, quantity, price, notional, commission, tax, delta, realized):
        return {
            "side": side, "quantity": text(quantity), "price": text(price), "notional": text(notional),
            "commission": text(commission), "tax": text(tax), "cashDelta": text(delta), "realized": text(realized),
        }

    def mark(self, price):
        if price <= 0:
            return "invalid_price"
        value = down(self.quantity * price, self.t["moneyStep"])
        return {
            "marketValue": text(value), "equity": text(self.cash + value), "unrealized": text(value - self.basis),
        }


def case(name, t, cash, steps, by_hand=()):
    """`by_hand` holds literals worked out on paper: (step, field, value)."""
    book, out = Book(t, cash), []
    for op, *args in steps:
        result = getattr(book, op)(*map(F, args))
        step = {"op": op, "price": args[-1]}
        if op != "mark":
            step["quantity"] = args[0]
        if isinstance(result, str):
            step["refused"] = result
        elif op == "mark":
            step["valuation"] = result
        else:
            step["booking"] = result
        step["account"] = book.account()
        assert book.cash - book.opening + book.basis == book.realized
        out.append(step)
    for index, field, value in by_hand:
        booking, account = out[index].get("booking", {}), out[index]["account"]
        found = {**booking, **out[index].get("valuation", {}), **account}
        found |= {"booked": booking.get("quantity"), "gain": booking.get("realized")}
        assert found[field] == value, (name, index, field, found[field], value)
    return {"name": name, "terms": t, "openingCash": cash, "steps": out}


def random_case(index):
    rng = random.Random(20261223 + index)
    t, price, cash = [(CRYPTO, 90_000.0, "10000"), (US, 480.0, "10000"), (TW, 188.0, "1000000")][index % 3]
    lot, tick = F(t["lotSize"]), F(t["priceStep"])
    book, steps = Book(t, cash), []
    for _ in range(14):
        price *= math.exp(rng.gauss(0, 0.03))
        observed = text(down(F(price), tick))
        op = rng.choice(["buy", "buy", "sell", "sell", "mark"])
        if op == "sell" and book.quantity > 0:
            quantity = book.quantity if rng.random() < 0.3 else max(lot, down(book.quantity * F(rng.random()), lot))
        else:
            quantity = max(lot, down(book.opening / F(price) * F(rng.random() * 1.3), lot))
        step = (op, observed) if op == "mark" else (op, text(quantity), observed)
        getattr(book, op)(*map(F, step[1:]))
        steps.append(step)
    return case(f"random-{index:02d}", t, cash, steps)


CASES = [
    # 188.65 x 1.0005 = 188.744325 -> 188.75; x 1000 = 188750; x 0.001425 = 268.97 -> 269.
    # Sale: 190 x 0.9995 = 189.905 -> 189.9; x 400 = 75960; fee 108.24 -> 109; tax 75.96 -> 76.
    # Its share of the cost: 189019 x 0.4 = 75607.6 -> 75607.
    case("tw-buy-then-sell-in-two-parts", TW, "1000000",
         [("buy", "1000", "188.65"), ("sell", "400", "190"), ("mark", "191.35"), ("sell", "600", "170")],
         [(0, "price", "188.75"), (0, "commission", "269"), (0, "cash", "810981"), (0, "costBasis", "189019"),
          (1, "price", "189.9"), (1, "commission", "109"), (1, "tax", "76"), (1, "cashDelta", "75775"),
          (1, "gain", "168"), (1, "costBasis", "113412"), (2, "marketValue", "114810"),
          (2, "unrealized", "1398"), (3, "quantity", "0"), (3, "costBasis", "0")]),
    # 10 x 50.05 = 500.5 -> 501; the 0.72 fee is raised to 20.
    case("tw-minimum-commission", TW, "100000", [("buy", "10", "50"), ("sell", "10", "50")],
         [(0, "price", "50.05"), (0, "notional", "501"), (0, "commission", "20"), (0, "cash", "99479"),
          (1, "price", "49.95"), (1, "notional", "499"), (1, "tax", "1"), (1, "cashDelta", "478"),
          (1, "realized", "-43")]),
    # 100000 / 90018 / 1.0005 = 1.110335... lots of 0.00001.
    case("crypto-cut-to-the-cash", CRYPTO, "100000", [("buy", "2", "90000"), ("mark", "90000")],
         [(0, "price", "90018"), (0, "quantity", "1.11033")]),
    case("crypto-minimum-notional", CRYPTO, "10000",
         [("buy", "0.00005", "90000"), ("buy", "0.00006", "90000"), ("sell", "0.00005", "90000"),
          ("sell", "0.00006", "80000"), ("sell", "0.00006", "90000")]),
    case("exactly-the-minimum-is-enough", MINIMUM, "1000",
         [("buy", "0.9", "10"), ("buy", "1", "10"), ("sell", "1", "9.99"), ("sell", "1", "10")],
         [(1, "quantity", "1"), (3, "quantity", "0")]),
    # The open is above what the order was sized for: 21 shares were ordered, 20 are paid for.
    case("us-gap-up-cuts-the-order", US, "10000", [("buy", "21", "480"), ("sell", "20", "480")],
         [(0, "price", "480.1"), (0, "quantity", "20"), (0, "commission", "2.89"), (0, "cash", "395.11")]),
    # One more share would need 1 more unit of money for the minimum commission alone.
    case("us-minimum-commission-decides-the-last-share", US, "101", [("buy", "10", "9.99")],
         [(0, "price", "10"), (0, "quantity", "10"), (0, "cash", "0")]),
    case("us-one-cent-short", US, "100.99", [("buy", "10", "9.99")], [(0, "quantity", "9")]),
    case("not-even-one-lot", US, "10", [("buy", "1", "9.99"), ("buy", "1", "8")]),
    case("lots-are-counted-exactly", FREE, "1000", [("buy", "0.3", "10"), ("sell", "0.1", "10"), ("sell", "0.1", "10"),
         ("sell", "0.1", "10"), ("sell", "0.1", "10")], [(3, "quantity", "0"), (3, "realized", "0")]),
    case("refused-quantities", FREE, "1000",
         [("buy", "0", "10"), ("buy", "-0.1", "10"), ("buy", "0.15", "10"), ("buy", "1", "10"), ("sell", "0", "10"),
          ("sell", "-0.1", "10"), ("sell", "0.15", "10"), ("sell", "1.1", "10")]),
    case("refused-prices", US, "1000",
         [("buy", "1", "0"), ("buy", "1", "-5"), ("buy", "1", "10"), ("sell", "1", "0"), ("sell", "1", "0.01"),
          ("mark", "0"), ("mark", "-1")]),
    # The costs of a sale come out of its proceeds: 9.99 - 1 - 0.01.
    case("sale-with-almost-no-cash", US, "11.02", [("buy", "1", "10"), ("sell", "1", "10"), ("mark", "10")],
         [(0, "cash", "0.01")]),
    # The proceeds do not cover the minimum commission, and nothing may be borrowed.
    case("sale-that-costs-more-than-the-cash", US, "2.02", [("buy", "1", "1"), ("sell", "1", "0.5"), ("mark", "0.5")]),
    # A share of the cost is rounded down; the last sale takes the rest.
    case("cost-remainder-goes-to-the-last-sale", TW, "1000", [("buy", "3", "33.3"), ("sell", "1", "33.3"),
         ("sell", "1", "33.3"), ("sell", "1", "33.3")], [(3, "costBasis", "0"), (3, "quantity", "0")]),
] + [random_case(index) for index in range(24)]

NOTE = "Authored by scripts/author-execution-kernel-fixture.py, not by the kernel. Synthetic terms and prices."


def compact(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False)


def lines(key, items):
    """JSON with one step per line."""
    parts = []
    for item in items:
        rest = compact({k: v for k, v in item.items() if k != "steps"})
        parts.append(rest[:-1] + ',"steps":[\n' + ",\n".join(map(compact, item["steps"])) + "\n]}")
    return f'{{"version":"execution-kernel-v1","note":{compact(NOTE)},"{key}":[\n' + ",\n".join(parts) + "\n]}\n"


if __name__ == "__main__":
    body = lines("cases", CASES)
    if sys.argv[1:] == ["--check"]:
        sys.exit(0 if OUT.read_text(encoding="utf-8") == body else "the fixture differs from this script")
    OUT.write_text(body, encoding="utf-8", newline="\n")
    print(len(CASES), "cases,", sum(len(case["steps"]) for case in CASES), "steps")
