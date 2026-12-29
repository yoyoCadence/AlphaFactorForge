#!/usr/bin/env python3
"""Author fixtures/rs-core/execution-kernel-v1.json and execution-kernel-events-v1.json
(P18, docs/execution-kernel-v1.md).

An independent reference for the Rust ledger: exact fractions instead of scaled
integers, and another way to find the affordable quantity. It neither runs nor
reads project code. Prices, fees and taxes are synthetic, not any venue's terms.

Usage (from alpha-factor-forge/):
  python3 -I scripts/author-execution-kernel-fixture.py          # write
  python3 -I scripts/author-execution-kernel-fixture.py --check  # compare
"""
import hashlib
import json
import math
import pathlib
import random
import re
import sys
from fractions import Fraction as F

FIXTURES = pathlib.Path(__file__).resolve().parent.parent / "fixtures/rs-core"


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
        self.quantity = self.basis = self.realized = self.dividends = F(0)

    def account(self):
        return {
            "openingCash": text(self.opening), "cash": text(self.cash), "quantity": text(self.quantity),
            "costBasis": text(self.basis), "realized": text(self.realized), "dividends": text(self.dividends),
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
            "marketValue": text(value), "receivable": "0", "equity": text(self.cash + value), "unrealized": text(value - self.basis),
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

# --- Events ---------------------------------------------------------------------------

MINUTE = 60_000
START = 1_766_000_040_000


def compact(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False)


def sha256(*parts):
    return hashlib.sha256("".join(parts).encode()).hexdigest()


class Refused(Exception):
    pass


def need(ok, code):
    if not ok:
        raise Refused(code)


class Machine:
    """The rules of docs/execution-kernel-v1.md, "Events", on top of Book."""

    def __init__(self, t, cash, same_instant=False):
        self.t, self.same_instant = t, same_instant
        self.book = Book(t, cash)
        self.seq, self.chain, self.previous = 0, "", None
        self.observed = self.market = START
        self.reduce_only, self.order, self.levels, self.last = False, None, None, None
        self.receivables, self.last_fill, self.last_split, self.open_count, self.actions = [], None, None, None, []
        self.chain = sha256(compact(self.state()))

    def state(self):
        return {
            "version": "execution-kernel-v1", "terms": self.t, "sameInstantFill": self.same_instant,
            "account": self.book.account(), "seq": self.seq, "chain": self.chain, "previousChain": self.previous,
            "observedAtMs": self.observed, "marketAtMs": self.market, "reduceOnly": self.reduce_only,
            "order": self.order, "levels": self.levels, "lastPrice": self.last, "receivables": self.receivables,
            "lastFillAtMs": self.last_fill, "lastSplitAtMs": self.last_split, "openCountAtMs": self.open_count,
            "actions": self.actions,
        }

    def apply(self, event):
        """The entries, or "repeated"; raises Refused and then changes nothing."""
        kept = {**self.__dict__, "book": Book.__new__(Book)}
        kept["book"].__dict__ = dict(self.book.__dict__)
        try:
            return self._apply(event)
        except Refused:
            self.__dict__ = kept
            raise

    def _apply(self, event):
        seq, observed, action = event["seq"], event["observedAtMs"], event["action"]
        if seq == self.seq and self.previous is not None:
            need(sha256(self.previous, compact(event)) == self.chain, "conflicting_event")
            return "repeated"
        need(seq > self.seq, "old_event")
        need(seq == self.seq + 1, "missing_event")
        need(observed >= self.observed, "invalid_time")
        self.previous, self.chain = self.chain, sha256(self.chain, compact(event))
        self.seq, self.observed = seq, observed
        return getattr(self, action["type"])(**{k: v for k, v in action.items() if k != "type"})

    def end(self, end, unfilled=None):
        order, self.order = self.order, None
        return {"type": "orderEnded", "order": order["order"], "end": end, "unfilled": unfilled or order["quantity"]}

    def submitOrder(self, side, quantity, decidedAtMs, targetOpenMs, stopLossRate, takeProfitRate):
        need(decidedAtMs <= self.observed, "invalid_time")
        need(self.order is None, "order_open")
        need(self.book.lots(F(quantity)), "invalid_quantity")
        need(targetOpenMs > self.observed or (self.same_instant and targetOpenMs == self.observed), "invalid_time")
        if side == "buy":
            need(not self.reduce_only, "reduce_only")
            need(stopLossRate is None or 0 < F(stopLossRate) < 1, "invalid_level")
            need(takeProfitRate is None or F(takeProfitRate) > 0, "invalid_level")
        else:
            need(stopLossRate is None and takeProfitRate is None, "invalid_level")
            need(F(quantity) <= self.book.quantity, "insufficient_holdings")
        self.order = {
            "order": self.seq, "side": side, "quantity": quantity, "submittedAtMs": self.observed,
            "targetOpenMs": targetOpenMs, "stopLossRate": stopLossRate, "takeProfitRate": takeProfitRate,
        }
        return []

    def fill(self, order, atMs, price):
        need(self.order is not None and self.order["order"] == order, "unknown_order")
        placed = self.order
        need(atMs == placed["targetOpenMs"], "wrong_open")
        need(self.market <= atMs <= self.observed, "invalid_time")
        self.market, self.last, self.last_fill = atMs, price, atMs
        result = getattr(self.book, placed["side"])(F(placed["quantity"]), F(price))
        if result == "insufficient_cash":
            return [self.end("cash")]
        if result == "below_minimum":
            return [self.end("belowMinimum")]
        need(isinstance(result, dict), result)
        tick = F(self.t["priceStep"])
        if placed["side"] == "buy":
            stop, target = placed["stopLossRate"], placed["takeProfitRate"]
            self.levels = {
                "stopLoss": stop and text(max(tick, down(F(result["price"]) * (1 - F(stop)), tick))),
                "takeProfit": target and text(up(F(result["price"]) * (1 + F(target)), tick)),
            } if stop or target else None
        elif self.book.quantity == 0:
            self.levels = None
        rest = F(placed["quantity"]) - F(result["quantity"])
        return [{"type": "traded", "cause": "order", "atMs": atMs, "booking": result},
                self.end("cash" if rest else "filled", text(rest))]

    def closeOrder(self, order, reason):
        need(self.order is not None and self.order["order"] == order, "unknown_order")
        need((self.observed >= self.order["targetOpenMs"]) == (reason == "expired"), "invalid_time")
        return [self.end(reason)]

    def bar(self, openAtMs, closeAtMs, open, high, low, close):
        o, h, l, c = map(F, (open, high, low, close))
        need(0 < l <= min(o, c) and max(o, c) <= h and openAtMs < closeAtMs, "invalid_bar")
        need(openAtMs >= self.market, "invalid_time")
        need(self.order is None or self.order["targetOpenMs"] >= closeAtMs, "order_due")
        need(closeAtMs <= self.observed, "invalid_time")
        self.market, self.last = closeAtMs, close
        stop, target = (self.levels[k] and F(self.levels[k]) for k in ("stopLoss", "takeProfit")) if self.levels else (None, None)
        if stop and l <= stop:
            cause, price = "stopLoss", min(o, stop)
        elif target and h >= target:
            cause, price = "takeProfit", max(o, target)
        else:
            return []
        result = self.book.sell(self.book.quantity, price)
        if isinstance(result, str):
            return [{"type": "exitFailed", "cause": cause, "reason": result}]
        self.levels = None
        entries = [{"type": "traded", "cause": cause, "atMs": closeAtMs, "booking": result}]
        if self.order and self.order["side"] == "sell":
            entries.append(self.end("positionClosed"))
        return entries

    def before_the_opening(self, name, at):
        need(re.fullmatch(r"[A-Za-z0-9._:-]{1,64}", name), "invalid_action_id")
        need(name not in self.actions, "duplicate_action")
        self.actions = self.actions + [name]
        need(self.last_fill != at, "late_action")
        need(self.order is None or self.order["targetOpenMs"] >= at, "order_due")
        need(self.market <= at <= self.observed, "invalid_time")
        self.market = at

    def dividend(self, actionId, atMs, amountPerShare, payableAtMs, counted):
        each = F(amountPerShare)
        need(each > 0 and (self.last is None or each < F(self.last)), "invalid_dividend")
        need(payableAtMs is None or payableAtMs >= atMs, "invalid_dividend")
        self.before_the_opening(actionId, atMs)
        need((self.last_split == atMs) == (counted == "afterSplit"), "ambiguous_dividend")
        if counted is None:
            self.open_count = atMs
        amount = down(self.book.quantity * each, F(self.t["moneyStep"]))
        if amount:
            self.book.dividends += amount
            self.receivables = self.receivables + [
                {"dividend": self.seq, "exAtMs": atMs, "payableAtMs": payableAtMs, "amount": text(amount)}]
        if self.last is not None:
            self.last = text(F(self.last) - each)
        if self.levels and self.levels["stopLoss"]:
            tick = F(self.t["priceStep"])
            self.levels = {**self.levels, "stopLoss": text(max(tick, down(F(self.levels["stopLoss"]) - each, tick)))}
        return [{"type": "dividendAccrued", "dividend": self.seq, "amount": text(amount)}]

    def payDividend(self, dividend, atMs):
        found = [r for r in self.receivables if r["dividend"] == dividend]
        need(found, "unknown_dividend")
        need(found[0]["payableAtMs"] in (None, atMs), "invalid_time")
        need(self.market <= atMs <= self.observed, "invalid_time")
        self.market = atMs
        self.receivables = [r for r in self.receivables if r["dividend"] != dividend]
        self.book.cash += F(found[0]["amount"])
        return [{"type": "dividendPaid", "dividend": dividend, "amount": found[0]["amount"]}]

    def split(self, actionId, atMs, newShares, oldShares, fractionPrice):
        need(newShares > 0 and oldShares > 0, "invalid_split")
        need(fractionPrice is None or F(fractionPrice) > 0, "invalid_price")
        self.before_the_opening(actionId, atMs)
        need(self.open_count != atMs, "ambiguous_dividend")
        self.last_split = atMs
        book, ratio, unit = self.book, F(newShares, oldShares), F(1, 10**8)
        lot, tick, money = (F(self.t[k]) for k in ("lotSize", "priceStep", "moneyStep"))
        before = book.quantity
        entitled = down(before * ratio, unit)
        book.quantity = down(entitled, lot)
        received = gain = F(0)
        if entitled != book.quantity:
            need(fractionPrice is not None, "missing_fraction_price")
            part = entitled - book.quantity
            received = down(part * F(fractionPrice), money)
            released = down(book.basis * part / entitled, money)
            gain = received - released
            book.cash += received
            book.basis -= released
            book.realized += gain
        if self.last is not None:
            price = down(F(self.last) / ratio, unit)
            need(price > 0, "invalid_split")
            self.last = text(price)
        if not book.quantity:
            self.levels = None
        if self.levels:
            stop, target = self.levels["stopLoss"], self.levels["takeProfit"]
            self.levels = {"stopLoss": stop and text(max(tick, down(F(stop) / ratio, tick))),
                           "takeProfit": target and text(max(tick, up(F(target) / ratio, tick)))}
        entries = [{"type": "split", "quantityBefore": text(before), "quantityAfter": text(book.quantity),
                    "cashDelta": text(received), "realized": text(gain)}]
        if self.order:
            ordered = down(F(self.order["quantity"]) * ratio, lot)
            if ordered:
                self.order = {**self.order, "quantity": text(ordered)}
            else:
                entries.append(self.end("belowMinimum"))
        return entries

    def reduceOnly(self):
        self.reduce_only = True
        return [self.end("reduceOnly")] if self.order and self.order["side"] == "buy" else []


def order(side, quantity, target, stop=None, profit=None, decided=0):
    return {"type": "submitOrder", "side": side, "quantity": quantity, "decidedAtMs": START + decided,
            "targetOpenMs": START + target, "stopLossRate": stop, "takeProfitRate": profit}


def fill(number, at, price):
    return {"type": "fill", "order": number, "atMs": START + at, "price": price}


def close(number, reason):
    return {"type": "closeOrder", "order": number, "reason": reason}


def bar(at, *prices, length=MINUTE):
    return {"type": "bar", "openAtMs": START + at, "closeAtMs": START + at + length,
            **dict(zip(("open", "high", "low", "close"), prices))}


def dividend(at, each, payable=None, counted=None, name=None):
    return {"type": "dividend", "actionId": name or f"div-{at}-{each}", "atMs": START + at, "amountPerShare": each,
            "payableAtMs": payable and START + payable, "counted": counted}


def pay(number, at):
    return {"type": "payDividend", "dividend": number, "atMs": START + at}


def split(at, new, old, fraction=None, name=None):
    return {"type": "split", "actionId": name or f"split-{at}", "atMs": START + at, "newShares": new, "oldShares": old, "fractionPrice": fraction}


REDUCE_ONLY = {"type": "reduceOnly"}


class Stream:
    def __init__(self, name, t, cash, same_instant=False):
        self.name, self.cash, self.machine, self.steps = name, cash, Machine(t, cash, same_instant), []
        self.opened = sha256(compact(self.machine.state()))

    def send(self, observed, action, seq=None):
        """`observed` counts from START; `seq` is the next number unless given."""
        event = {"seq": self.machine.seq + 1 if seq is None else seq, "observedAtMs": START + observed, "action": action}
        try:
            result = {"result": self.machine.apply(event)}
        except Refused as refusal:
            result = {"refused": str(refusal)}
        if result.get("result") == "repeated":
            result = {"repeated": True}
        state = self.machine.state()
        self.steps.append({
            "event": event, **({"entries": result["result"]} if "result" in result else result),
            "account": state["account"], "order": state["order"] and state["order"]["order"], "levels": state["levels"],
            "checkpoint": sha256(compact(state)),
        })
        return self.steps[-1]

    def expect(self, observed, action, *found, seq=None):
        """`found`: a refusal code, "repeated", or (path, literal) pairs worked out by hand."""
        step = self.send(observed, action, seq)
        for item in found:
            if isinstance(item, str):
                assert item == step.get("refused", "repeated" if "repeated" in step else None), (self.name, len(self.steps), item, step)
                continue
            path, literal = item
            value = step
            for key in path.split("."):
                value = value[int(key) if isinstance(value, list) else key]
            assert value == literal, (self.name, len(self.steps), path, value, literal)
        if not any(isinstance(item, str) for item in found):
            assert "entries" in step, (self.name, len(self.steps), step)

    def document(self):
        return {"name": self.name, "terms": self.machine.t, "openingCash": self.cash,
                "sameInstantFill": self.machine.same_instant, "openedAtMs": START, "opened": self.opened, "steps": self.steps}


def authored_streams():
    M, out = MINUTE, []

    def stream(*args, **kwargs):
        out.append(Stream(*args, **kwargs))
        return out[-1].expect

    # 100 x 1.0002 = 100.02; stop 100.02 x 0.95 = 95.019 -> 95.01; target 100.02 x 1.1 = 110.022 -> 110.03.
    e = stream("stop-inside-the-bar", US, "10000")
    e(500, order("buy", "10", M, "0.05", "0.1"), ("order", 1))
    e(M + 800, fill(1, M, "100"), ("entries.0.booking.price", "100.02"), ("entries.1.end", "filled"),
      ("levels.stopLoss", "95.01"), ("levels.takeProfit", "110.03"), ("order", None))
    e(2 * M, bar(M, "100", "101", "95.02", "96"), ("entries", []))
    # 95.01 x 0.9998 = 94.990998 -> 94.99.
    e(3 * M, bar(2 * M, "96", "97", "95.01", "96"), ("entries.0.cause", "stopLoss"), ("entries.0.booking.price", "94.99"),
      ("account.quantity", "0"), ("levels", None))
    e(4 * M, bar(3 * M, "50", "200", "40", "50"), ("entries", []))

    e = stream("the-entry-bar-can-hit-the-stop", US, "10000")
    e(0, order("buy", "10", M, "0.05", "0.1"))
    e(M, fill(1, M, "100"))
    e(2 * M, bar(M, "100", "100", "90", "99"), ("entries.0.cause", "stopLoss"), ("entries.0.booking.price", "94.99"))

    e = stream("a-gap-below-the-stop-gets-the-open", US, "10000")
    e(0, order("buy", "10", M, "0.05"))
    e(M, fill(1, M, "100"), ("levels.takeProfit", None))
    e(3 * M, bar(2 * M, "80", "99", "79", "98"), ("entries.0.booking.price", "79.98"))

    e = stream("a-gap-above-the-target-gets-the-open", US, "10000")
    e(0, order("buy", "10", M, None, "0.1"))
    e(M, fill(1, M, "100"), ("levels.stopLoss", None))
    e(3 * M, bar(2 * M, "120", "121", "60", "61"), ("entries.0.cause", "takeProfit"), ("entries.0.booking.price", "119.97"))

    e = stream("both-levels-in-one-bar-means-the-stop", US, "10000")
    e(0, order("buy", "10", M, "0.05", "0.1"))
    e(M, fill(1, M, "100"))
    e(2 * M, bar(M, "100", "110.03", "95.01", "100"), ("entries.0.cause", "stopLoss"))

    e = stream("the-target-itself-is-enough", US, "10000")
    e(0, order("buy", "10", M, "0.05", "0.1"))
    e(M, fill(1, M, "100"))
    e(2 * M, bar(M, "100", "110.02", "99", "100"), ("entries", []))
    # 110.03 x 0.9998 = 110.007994 -> 110.
    e(3 * M, bar(2 * M, "100", "110.03", "99", "100"), ("entries.0.cause", "takeProfit"), ("entries.0.booking.price", "110"))

    e = stream("a-stop-ends-the-waiting-sale", US, "10000")
    e(0, order("buy", "10", M, "0.05"))
    e(M, fill(1, M, "100"))
    e(M + 5, order("sell", "4", 2 * M), ("order", 3))
    e(2 * M, bar(M, "100", "100", "90", "91"), ("entries.0.cause", "stopLoss"), ("entries.1.end", "positionClosed"),
      ("entries.1.unfilled", "4"), ("order", None))
    e(2 * M, fill(3, 2 * M, "91"), "unknown_order")

    e = stream("part-sale-keeps-and-new-purchase-replaces-the-levels", US, "10000")
    e(0, order("buy", "10", M, "0.05", "0.1"))
    e(M, fill(1, M, "100"))
    e(M, order("sell", "4", 2 * M))
    e(2 * M, fill(3, 2 * M, "104"), ("account.quantity", "6"), ("levels.stopLoss", "95.01"))
    e(2 * M, order("buy", "2", 3 * M, "0.5"))
    e(3 * M, fill(5, 3 * M, "104"), ("account.quantity", "8"), ("levels.stopLoss", "52.01"), ("levels.takeProfit", None))
    e(3 * M, order("buy", "1", 4 * M))
    e(4 * M, fill(7, 4 * M, "104"), ("levels", None))

    e = stream("the-cash-decides", US, "1000")
    e(0, order("buy", "10", M))
    e(M, fill(1, M, "100"), ("entries.0.booking.quantity", "9"), ("entries.1.end", "cash"), ("entries.1.unfilled", "1"))
    e(M, order("buy", "1", 2 * M))
    e(2 * M, fill(3, 2 * M, "100"), ("entries.0.end", "cash"), ("entries.0.unfilled", "1"), ("account.quantity", "9"))

    e = stream("the-minimum-decides", CRYPTO, "10000")
    e(0, order("buy", "0.00005", M))
    e(M, fill(1, M, "90000"), ("entries.0.end", "belowMinimum"), ("account.cash", "10000"))
    e(M, order("buy", "0.00006", 2 * M, "0.1"))
    e(2 * M, fill(3, 2 * M, "90000"), ("account.quantity", "0.00006"))
    # 0.00006 x 80000 = 4.8, below the minimum of 5: nobody buys it, and the levels stay.
    e(3 * M, bar(2 * M, "80000", "80000", "80000", "80000"), ("entries.0.type", "exitFailed"),
      ("entries.0.reason", "below_minimum"), ("levels.stopLoss", "81016.2"))
    e(3 * M, order("sell", "0.00006", 4 * M))
    e(4 * M, fill(6, 4 * M, "80000"), ("entries.0.end", "belowMinimum"), ("account.quantity", "0.00006"))
    e(4 * M, order("sell", "0.00006", 5 * M))
    e(5 * M, bar(4 * M, "80000", "84000", "80000", "84000"), ("entries.0.reason", "below_minimum"), ("order", 8))
    e(5 * M, fill(8, 5 * M, "84000"), ("account.quantity", "0"), ("levels", None))

    e = stream("ends-of-an-order", US, "10000")
    e(0, order("buy", "1", M))
    e(1, order("buy", "1", M), "order_open")
    e(1, close(2, "cancelled"), "unknown_order")
    e(1, close(1, "expired"), "invalid_time")
    e(M - 1, close(1, "cancelled"), ("entries.0.end", "cancelled"))
    e(M - 1, close(1, "cancelled"), "unknown_order", seq=3)
    e(M, order("buy", "1", 2 * M))
    e(2 * M, close(3, "cancelled"), "invalid_time")
    e(2 * M, close(3, "expired"), ("entries.0.end", "expired"), ("entries.0.unfilled", "1"))
    e(2 * M, fill(3, 2 * M, "100"), "unknown_order")

    e = stream("only-selling", US, "10000")
    e(0, order("buy", "5", M))
    e(M, fill(1, M, "100"))
    e(M, order("buy", "5", 2 * M))
    e(M + 1, REDUCE_ONLY, ("entries.0.end", "reduceOnly"), ("order", None))
    e(M + 2, order("buy", "5", 2 * M), "reduce_only")
    e(M + 2, order("sell", "2", 2 * M))
    e(M + 3, REDUCE_ONLY, ("entries", []), ("order", 5))
    e(2 * M, fill(5, 2 * M, "100"), ("account.quantity", "3"))

    e = stream("one-price-for-one-order", US, "10000")
    e(1000, order("buy", "1", 1000), "invalid_time")
    e(1000, order("buy", "1", 999), "invalid_time")
    e(1000, order("buy", "1", 1001, decided=1001), "invalid_time")
    e(1000, order("buy", "1", M, decided=1000), ("order", 1))
    e(M - 1, fill(1, M, "100"), "invalid_time")
    e(2 * M, fill(1, 2 * M, "100"), "wrong_open")
    e(2 * M, fill(1, M - 1, "100"), "wrong_open")
    e(2 * M, fill(1, M, "0"), "invalid_price")
    e(2 * M, fill(9, M, "100"), "unknown_order")
    # Learned late, but it is the price of the time the order was for.
    e(9 * M, fill(1, M, "100"), ("entries.1.end", "filled"))
    e(9 * M - 1, order("buy", "1", 10 * M), "invalid_time")

    e = stream("historical-bars-may-fill-at-once", US, "10000", same_instant=True)
    e(1000, order("buy", "1", 999), "invalid_time")
    e(1000, order("buy", "1", 1000, decided=1000))
    e(1000, fill(1, 1000, "100"), ("entries.1.end", "filled"))

    e = stream("bars-in-order", US, "10000")
    e(M, bar(0, "100", "101", "99", "100"), ("entries", []))
    e(M, bar(0, "100", "101", "99", "100"), "invalid_time")
    e(2 * M, bar(M - 1, "100", "101", "99", "100"), "invalid_time")
    e(2 * M - 1, bar(M, "100", "101", "99", "100"), "invalid_time")
    for prices in (("100", "99", "98", "99"), ("100", "101", "100.5", "101"), ("100", "101", "99", "102"),
                   ("100", "101", "99", "98"), ("1", "1", "0", "1")):
        e(2 * M, bar(M, *prices), "invalid_bar")
    e(2 * M, bar(M, "100", "101", "99", "100", length=0), "invalid_bar")
    e(2 * M, order("buy", "1", 3 * M))
    e(4 * M, bar(2 * M, "100", "101", "99", "100", length=M + 1), "order_due")
    e(4 * M, bar(2 * M, "100", "101", "99", "100"), ("order", 2))
    e(4 * M, bar(3 * M, "100", "101", "99", "100"), "order_due")
    e(4 * M, fill(2, 3 * M, "100"), ("order", None))
    e(4 * M, bar(3 * M, "100", "101", "99", "100"), ("entries", []))

    e = stream("sent-again", US, "10000")
    e(0, REDUCE_ONLY, "old_event", seq=0)
    e(0, order("buy", "1", M), "missing_event", seq=2)
    e(0, order("buy", "1", M))
    e(0, order("buy", "1", M), "repeated", seq=1)
    e(0, order("buy", "2", M), "conflicting_event", seq=1)
    e(1, order("buy", "1", M), "conflicting_event", seq=1)
    e(M, fill(1, M, "100"))
    e(M, fill(1, M, "100"), "repeated", seq=2)
    e(0, order("buy", "1", M), "old_event", seq=1)
    e(M, REDUCE_ONLY, "missing_event", seq=4)

    e = stream("a-dividend-is-owed-before-it-is-paid", US, "10000")
    e(0, order("buy", "10", M, "0.05", "0.1"))
    e(M, fill(1, M, "100"), ("levels.stopLoss", "95.01"), ("account.cash", "8998.8"))
    e(2 * M, dividend(2 * M, "1.234", 5 * M), ("entries.0.amount", "12.34"), ("account.cash", "8998.8"),
      ("account.dividends", "12.34"), ("levels.stopLoss", "93.77"), ("levels.takeProfit", "110.03"))
    e(2 * M, order("sell", "10", 3 * M))
    e(3 * M, fill(4, 3 * M, "98"), ("account.quantity", "0"))
    e(4 * M, dividend(4 * M, "1", 5 * M), ("entries.0.amount", "0"))
    e(5 * M, pay(6, 5 * M), "unknown_dividend")
    e(5 * M, pay(3, 4 * M), "invalid_time")
    e(6 * M, pay(3, 6 * M), "invalid_time")
    # Sold before the payment, and still paid. 8998.8 + 979.8 - 1 - 0.02 + 12.34.
    e(6 * M, pay(3, 5 * M), ("account.cash", "9989.92"))
    e(6 * M, pay(3, 5 * M), "repeated", seq=7)
    e(6 * M, pay(3, 5 * M), "unknown_dividend")

    e = stream("dividends-that-make-no-sense", US, "10000")
    e(0, order("buy", "10", M))
    e(2 * M, dividend(2 * M, "1"), "order_due")
    e(2 * M, fill(1, M, "100"))
    e(2 * M, dividend(M, "1"), "late_action")
    e(2 * M, dividend(M - 1, "1"), "invalid_time")
    e(2 * M, dividend(2 * M + 1, "1"), "invalid_time")
    for each in ("0", "-1", "100"):
        e(2 * M, dividend(2 * M, each), "invalid_dividend")
    e(2 * M, dividend(2 * M, "1", 2 * M - 1), "invalid_dividend")
    e(2 * M, dividend(2 * M, "1", None, "afterSplit"), "ambiguous_dividend")
    for name in ("a b", "x" * 65, "é", '"'):
        e(2 * M, dividend(2 * M, "1", name=name), "invalid_action_id")
    e(2 * M, dividend(2 * M, "99.99"))
    # The same dividend again, as a new event.
    e(2 * M, dividend(2 * M, "0.005", name="div-120000-99.99"), "duplicate_action")
    # The day of the payment was unknown; the money itself says when.
    e(3 * M, pay(3, 3 * M), ("entries.0.amount", "999.9"))

    e = stream("four-for-one", US, "10000")
    e(0, order("buy", "10", M, "0.05", "0.1"))
    e(M, fill(1, M, "100"), ("account.costBasis", "1001.2"))
    e(M, order("sell", "3", 2 * M))
    # 95.01 / 4 = 23.7525 -> 23.75; 110.03 / 4 = 27.5075 -> 27.51.
    e(2 * M, split(2 * M, 4, 1), ("entries.0.quantityBefore", "10"), ("entries.0.quantityAfter", "40"),
      ("entries.0.cashDelta", "0"), ("account.costBasis", "1001.2"), ("levels.stopLoss", "23.75"), ("levels.takeProfit", "27.51"))
    e(2 * M, fill(3, 2 * M, "25"), ("entries.0.booking.quantity", "12"), ("account.quantity", "28"))
    e(2 * M, split(2 * M, 4, 1), "duplicate_action")
    e(2 * M, split(2 * M, 4, 1, name="other"), "late_action")
    e(3 * M, bar(2 * M, "25", "25", "24", "25"), ("entries", []))

    e = stream("one-for-four-pays-the-fraction", US, "10000")
    e(0, order("buy", "10", M, "0.05"))
    e(M, fill(1, M, "100"))
    e(M, order("buy", "3", 2 * M))
    e(2 * M, split(2 * M, 1, 4), "missing_fraction_price")
    e(2 * M, split(2 * M, 1, 4, "0"), "invalid_price")
    e(2 * M, split(2 * M, 0, 4, "400"), "invalid_split")
    e(2 * M, split(2 * M, 4, 0, "400"), "invalid_split")
    # 2.5 new shares: 2 stay, half a share brings 200 and takes a fifth of 1001.2 with it.
    e(2 * M, split(2 * M, 1, 4, "400"), ("account.quantity", "2"), ("entries.0.cashDelta", "200"), ("entries.0.realized", "-0.24"),
      ("account.costBasis", "800.96"), ("levels.stopLoss", "380.04"), ("entries.1.end", "belowMinimum"), ("entries.1.unfilled", "3"))
    e(3 * M, split(3 * M, 1, 3, "1200.555"), ("account.quantity", "0"), ("account.costBasis", "0"), ("levels", None),
      ("entries.0.cashDelta", "800.36"))

    e = stream("no-price-falls-to-zero", US, "10000")
    e(0, order("buy", "100", M, "0.9", "0.1"))
    # Filled at 1.01: 1.01 * 0.1 = 0.101 and 1.01 * 1.1 = 1.111.
    e(M, fill(1, M, "1"), ("levels.stopLoss", "0.1"))
    e(2 * M, dividend(2 * M, "0.5"), ("levels.stopLoss", "0.01"), ("levels.takeProfit", "1.12"))
    # 0.5 / 100,000,000 is less than the smallest amount.
    e(3 * M, split(3 * M, 100_000_000, 1), "invalid_split")
    e(3 * M, split(3 * M, 50_000_000, 1), ("levels.stopLoss", "0.01"), ("levels.takeProfit", "0.01"),
      ("account.quantity", "5000000000"))

    e = stream("dividend-and-split-at-the-same-moment", US, "10000")
    e(0, order("buy", "10", M))
    e(M, fill(1, M, "100"))
    e(2 * M, dividend(2 * M, "1"), ("entries.0.amount", "10"))
    e(2 * M, split(2 * M, 4, 1), "ambiguous_dividend")
    e(3 * M, dividend(3 * M, "1", None, "beforeSplit"), ("entries.0.amount", "10"))
    e(3 * M, split(3 * M, 4, 1), ("account.quantity", "40"))
    e(3 * M, dividend(3 * M, "0.25"), "ambiguous_dividend")
    e(3 * M, dividend(3 * M, "0.25", None, "beforeSplit"), "ambiguous_dividend")
    e(3 * M, dividend(3 * M, "0.25", None, "afterSplit"), ("entries.0.amount", "10"))

    e = stream("orders-that-make-no-sense", FREE, "1000")
    e(0, order("buy", "0", M), "invalid_quantity")
    e(0, order("buy", "-1", M), "invalid_quantity")
    e(0, order("buy", "0.15", M), "invalid_quantity")
    e(0, order("sell", "0.1", M), "insufficient_holdings")
    e(0, order("buy", "1", M, "0"), "invalid_level")
    e(0, order("buy", "1", M, "1"), "invalid_level")
    e(0, order("buy", "1", M, None, "0"), "invalid_level")
    e(0, order("buy", "1", M, "0.999", "5"))
    e(M, fill(1, M, "0.01"), ("levels.stopLoss", "0.01"), ("levels.takeProfit", "0.06"))
    e(M, order("sell", "1", 2 * M, "0.1"), "invalid_level")
    e(M, order("sell", "1", 2 * M, None, "0.1"), "invalid_level")
    e(M, order("sell", "1.1", 2 * M), "insufficient_holdings")
    return out


def random_stream(index):
    """Bars of one minute, a trader who acts at random, and a messenger who makes mistakes."""
    rng = random.Random(18_000 + index)
    t, price, cash = [(CRYPTO, 90_000.0, "10000"), (US, 480.0, "10000"), (TW, 188.0, "1000000"), (FREE, 20.0, "500")][index % 4]
    lot, tick = F(t["lotSize"]), F(t["priceStep"])
    s = Stream(f"random-{index:02d}", t, cash)
    m = s.machine
    snap = lambda value: text(max(tick, down(F(value), tick)))
    for minute in range(26):
        now = minute * MINUTE
        actions = []
        if index % 4 in (1, 2) and minute:
            if rng.random() < 0.15:
                each = text(down(F(price) * F(rng.choice([0.002, 0.01, 0.03])), F(1, 1000)))
                price = max(price - float(each), 1.0)
                actions.append(dividend(now, each, rng.choice([None, now + 3 * MINUTE]), rng.choice([None, None, "beforeSplit"])))
            if rng.random() < 0.12:
                new, old = rng.choice([(4, 1), (2, 1), (3, 2), (1, 2), (1, 3)])
                price = price * old / new
                actions.append(split(now, new, old, rng.choice([None, snap(price), snap(price)])))
        opening = snap(price)
        for action in actions:
            s.send(now + 1, action)
        for owed in m.receivables:
            due = owed["payableAtMs"]
            if due == START + now or (due is None and rng.random() < 0.3):
                s.send(now + 2, pay(owed["dividend"], now))
        placed = m.order
        if placed:
            if rng.random() < 0.15:
                s.send(now + 5, bar(now, opening, opening, opening, opening))
            if rng.random() < 0.1:
                s.send(now + 10, close(placed["order"], "expired"))
            else:
                s.send(now + 10, fill(placed["order"], now, opening))
        if rng.random() < 0.1 and m.seq:
            last = [step for step in s.steps if step["event"]["seq"] == m.seq and "entries" in step][-1]["event"]
            s.send(last["observedAtMs"] - START, last["action"], m.seq)
        if m.order is None and rng.random() < 0.6:
            holds = m.book.quantity > 0
            sell = rng.random() < (0.6 if holds else 0.05)
            limit = m.book.quantity if holds and sell else m.book.opening / F(price)
            quantity = max(lot, down(limit * F(rng.choice([0.3, 0.7, 1, 1.1])), lot))
            rate = lambda: rng.choice([None, "0.01", "0.02", "0.035"])
            s.send(now + 20, order("sell" if sell else "buy", text(quantity), now + MINUTE,
                                   None if sell else rate(), None if sell else rate(), decided=now))
            if m.order and rng.random() < 0.08:
                s.send(now + 30, close(m.order["order"], "cancelled"))
        path = [price]
        for _ in range(6):
            path.append(path[-1] * math.exp(rng.gauss(0, 0.006)))
        s.send(now + MINUTE, bar(now, opening, max(opening, *map(snap, path), key=F), min(opening, *map(snap, path), key=F), snap(path[-1])))
        price = path[-1] * (math.exp(rng.gauss(0, 0.03)) if rng.random() < 0.15 else 1)
        if minute == 20 and index % 5 == 0:
            s.send(now + MINUTE, REDUCE_ONLY)
    return s


STREAMS = [s.document() for s in authored_streams() + [random_stream(index) for index in range(12)]]

NOTE = "Authored by scripts/author-execution-kernel-fixture.py, not by the kernel. Synthetic terms and prices."


def lines(key, items):
    """JSON with one step per line."""
    parts = []
    for item in items:
        rest = compact({k: v for k, v in item.items() if k != "steps"})
        parts.append(rest[:-1] + ',"steps":[\n' + ",\n".join(map(compact, item["steps"])) + "\n]}")
    return f'{{"version":"execution-kernel-v1","note":{compact(NOTE)},"{key}":[\n' + ",\n".join(parts) + "\n]}\n"


DOCUMENTS = {
    "execution-kernel-v1.json": lines("cases", CASES),
    "execution-kernel-events-v1.json": lines("streams", STREAMS),
}

if __name__ == "__main__":
    for name, body in DOCUMENTS.items():
        json.loads(body)
        if sys.argv[1:] == ["--check"]:
            if (FIXTURES / name).read_text(encoding="utf-8") != body:
                sys.exit(f"{name} differs from this script")
        else:
            (FIXTURES / name).write_text(body, encoding="utf-8", newline="\n")
    for items in (CASES, STREAMS):
        print(len(items), "cases,", sum(len(item["steps"]) for item in items), "steps")
