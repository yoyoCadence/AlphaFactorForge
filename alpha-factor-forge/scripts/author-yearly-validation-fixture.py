#!/usr/bin/env python3
"""Author fixtures/rs-core/yearly-validation-v1.json (docs/yearly-validation-core-v1.md).

An independent reference for the Rust functions: exact fractions instead of
floats, sets of dates instead of positions, and accounts valued in money instead
of growth factors. It neither runs nor reads project code. Prices are made up.

Usage (from alpha-factor-forge/):
  python3 -I scripts/author-yearly-validation-fixture.py          # write
  python3 -I scripts/author-yearly-validation-fixture.py --check  # compare
"""
import datetime
import json
import math
import pathlib
import random
import sys
from fractions import Fraction as F

# Seed 28 changes the rule three times, twice while a position of the old rule is open.
OUT = pathlib.Path(__file__).resolve().parent.parent / "fixtures/rs-core/yearly-validation-v1.json"
FIRST_YEAR, LAST_YEAR = 2010, 2014
BUY, SELL = F(1, 1000), F(3, 1000)
LISTED = ["2004-02-29", "2009-01-05"]
# enter after `days` sessions that add up to at most `fall` per 10,000; leave after `hold`
RULES = [(d, f, h) for d, f in ((3, -150), (3, -300), (5, -250), (8, -600)) for h in (2, 5, 12)]


def sessions():
    """Every fourth weekday or so, 2004 to 2014."""
    draw, day, days = random.Random(5), datetime.date(2004, 1, 2), []
    while day.year <= LAST_YEAR:
        if day.weekday() < 5:
            days.append(day)
        day += datetime.timedelta(days=draw.choice((2, 3, 4, 5)))
    return days


def later_year(day):
    """The first calendar date on or after the anniversary; 29 February counts as 1 March."""
    try:
        return day.replace(year=day.year + 1)
    except ValueError:
        return datetime.date(day.year + 1, 3, 1)


def account(days, fund, rule_on):
    """Walk through the dates with cash and shares. `rule_on(day)` is the rule that may enter."""
    cash, shares, owner, since = F(1), F(0), None, None
    price, worth, out = F(100), F(1), {}
    for place, day in enumerate(days):
        if day not in fund:
            continue
        night, daytime = fund[day]
        opening = price * (1 + night)
        history = [fund[d] for d in days[:place] if d in fund]
        bought = False
        if day >= rule_on.start:
            if owner is not None:
                if len(history) - since >= RULES[owner][2]:
                    cash, shares, owner = shares * opening * (1 - SELL), F(0), None
            else:
                rule = rule_on(day)
                if rule is not None:
                    span, fall, _ = RULES[rule]
                    moves = [10000 * ((1 + n) * (1 + d) - 1) for n, d in history[-span:]]
                    if len(moves) == span and sum(moves) <= fall:
                        cash, shares, owner, since = F(0), cash * (1 - BUY) / opening, rule, len(history)
                        bought = True
        price = opening * (1 + daytime)
        value = cash + shares * price
        if day >= rule_on.start:
            out[day] = dict(owner=owner, bought=bought, net=value / worth - 1)
        worth = value
    return out


class On:
    """Which rule may enter on a day, for a fund that may be held from `start`."""

    def __init__(self, start, rule):
        self.start, self.rule = start, rule

    def __call__(self, day):
        return self.rule(day)


def gains(days, funds, books, start, stop):
    """(net, same share held) of every date in [start, stop), averaged over the funds."""
    share = {}
    for name, book in books.items():
        inside = [v for d, v in book.items() if start <= d < stop]
        if inside:
            share[name] = F(sum(v["owner"] is not None for v in inside), len(inside))
    out = []
    for day in days:
        here = [n for n in books if n in share and day in books[n]] if start <= day < stop else []
        if here:
            hold = [(1 + funds[n][day][0]) * (1 + funds[n][day][1]) - 1 for n in here]
            out.append((day, sum(books[n][day]["net"] for n in here) / len(here), sum(share[n] * h for n, h in zip(here, hold)) / len(here)))
    return out, share


def events(days, books, start, stop):
    place = {d: i for i, d in enumerate(days)}
    entries = {place[d] for book in books.values() for d, v in book.items() if v["bought"] and start <= d < stop}
    found = []
    while entries:
        first = min(entries)
        found.append(first)
        entries = {e for e in entries if e >= first + 20}
    return found


def choose(days, funds, alone, stop):
    scores = []
    for books in alone:
        count, t = len(events(days, books, days[0], stop)), None
        if count >= 10:
            x = [n - b for _, n, b in gains(days, funds, books, days[0], stop)[0]]
            mean = sum(x) / len(x)
            spread = sum((v - mean) ** 2 for v in x)
            if spread:
                t = float(mean) / math.sqrt(float(spread / (len(x) - 1) / len(x)))
        scores.append((count, t))
    able = [(-t, i) for i, (_, t) in enumerate(scores) if t is not None]
    return min(able)[1] if able else None, scores


def main():
    days = sessions()
    draw = random.Random(28)
    listed = [datetime.date.fromisoformat(d) for d in LISTED]
    funds, starts = {}, {}
    common = {d: draw.gauss(0, 90) for d in days}
    for name, first in enumerate(listed):
        funds[name] = {d: (F(round(draw.gauss(0, 40)), 10000), F(round(common[d] + draw.gauss(0, 60)), 10000)) for d in days if d >= first}
        starts[name] = min(d for d in days if d >= later_year(first))
    alone = [{n: account(days, funds[n], On(starts[n], lambda _, r=r: r)) for n in funds} for r in range(len(RULES))]
    years = range(FIRST_YEAR, LAST_YEAR + 1)
    begin = {y: min(d for d in days if d.year == y) for y in years}
    picks = {y: choose(days, funds, alone, begin[y]) for y in years}
    books = {n: account(days, funds[n], On(starts[n], lambda d: picks[d.year][0] if d.year in picks else None)) for n in funds}
    after = days[-1] + datetime.timedelta(days=1)
    final = choose(days, funds, alone, after)
    series, share = gains(days, funds, books, begin[FIRST_YEAR], after)
    place = {d: i for i, d in enumerate(days)}
    fixture = {
        "note": "Authored by scripts/author-yearly-validation-fixture.py, not by the Rust functions. Prices are made up.",
        "calendar": [d.isoformat() for d in days],
        "firstYear": FIRST_YEAR,
        "lastYear": LAST_YEAR,
        "costs": [float(BUY), float(SELL)],
        "rules": [list(r) for r in RULES],
        "funds": [{"listed": LISTED[n], "tenThousandths": [[int(a * 10000), int(b * 10000)] for a, b in funds[n].values()]} for n in funds],
        "expected": {
            "joins": [place[starts[n]] for n in funds],
            "folds": [[y, place[begin[y]], max(i for d, i in place.items() if d.year == y) + 1] for y in years],
            "choices": [picks[y][0] for y in years],
            "scores": [[list(s) for s in picks[y][1]] for y in years],
            "finalRule": final[0],
            "holders": [[None if d not in books[n] else books[n][d]["owner"] for d in days] for n in funds],
            "entries": [[place[d] for d, v in books[n].items() if v["bought"]] for n in funds],
            "events": events(days, books, begin[FIRST_YEAR], after),
            "shares": [float(share[n]) for n in funds],
            "net": [float(n) for _, n, _ in series],
            "benchmark": [float(b) for _, _, b in series],
            "foldGains": [float(sum(n - b for d, n, b in series if d.year == y)) for y in years],
        },
    }
    text = json.dumps(fixture, separators=(",", ":")) + "\n"
    if "--check" in sys.argv:
        sys.exit(0 if OUT.read_text() == text else "the fixture differs from its author")
    OUT.write_text(text)
    e = fixture["expected"]
    print(len(days), "sessions", len(text), "bytes; choices", e["choices"], "final", e["finalRule"], "entries", [len(x) for x in e["entries"]], "events", len(e["events"]))


main()
