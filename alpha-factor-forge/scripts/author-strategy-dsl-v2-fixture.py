#!/usr/bin/env python3
"""Author fixtures/rs-core/strategy-dsl-v2.json (DSL-WARMUP-NOT-001).

An independent three-valued reference: it shares no code with the TypeScript
(src/core/strategy-dsl/evaluator.ts) or Rust (src-tauri/src/discovery_core/dsl.rs)
evaluators, so the fixture checks both of them rather than echoing one. Unknown
is None. Each case also records what the same tree gives under v1, where an
unknown comparison is plain false, so the fixture pins exactly what changed.

Usage (from alpha-factor-forge/):
  python3 -I scripts/author-strategy-dsl-v2-fixture.py          # write
  python3 -I scripts/author-strategy-dsl-v2-fixture.py --check  # compare
Design: docs/plans/dsl-warmup-not-v1.md.
"""
import json, math, sys
from pathlib import Path

FIXTURE = Path(__file__).resolve().parent.parent / "fixtures" / "rs-core" / "strategy-dsl-v2.json"

closes = [1, 2, 3, 2, 4, 4, 5, 3, 6, 7]
candles = []
for i, c in enumerate(closes):
    h, l = (c, c) if i == 5 else (c + 0.5, c - 0.5)   # bar 5: doji, HIGH == LOW
    candles.append({"t": i * 60000, "o": c, "h": h, "l": l, "c": c, "v": 100 + i})
N = len(candles)
nan = float("nan")
fin = math.isfinite

def series(name):
    return [{"CLOSE": k["c"], "HIGH": k["h"], "LOW": k["l"], "OPEN": k["o"]}[name] for k in candles]

def sma(xs, n):
    return [nan if i < n - 1 else sum(xs[i - n + 1:i + 1]) / n for i in range(N)]

def AND(a, b):
    if a is False or b is False: return False
    if a is True and b is True: return True
    return None
def OR(a, b):
    if a is True or b is True: return True
    if a is False and b is False: return False
    return None
def NOT(a): return None if a is None else (not a)

UNKNOWN = [None]  # v2: None; v1: False

def cmp(a, b, op):
    if not (fin(a) and fin(b)): return UNKNOWN[0]
    return {"GT": a > b, "LT": a < b, "GTE": a >= b, "LTE": a <= b}[op]

def ev(node):
    if "ind" in node:
        if node["ind"] == "SMA": return ("n", sma(series(node["src"]), node["len"]))
        return ("n", series(node["ind"]))
    op = node["op"]
    if op == "CONST": return ("n", [float(node["v"])] * N)
    args = [ev(a) for a in node.get("args", [])]
    if op in ("SUB", "DIV"):
        a, b = args[0][1], args[1][1]
        out = []
        for x, y in zip(a, b):
            if not (fin(x) and fin(y)) or (op == "DIV" and y == 0): out.append(nan)
            else: out.append(x - y if op == "SUB" else x / y)
        return ("n", out)
    if op in ("GT", "LT", "GTE", "LTE"):
        return ("b", [cmp(x, y, op) for x, y in zip(args[0][1], args[1][1])])
    if op in ("CROSS_UP", "CROSS_DOWN"):
        a, b = args[0][1], args[1][1]
        before, now = ("LTE", "GT") if op == "CROSS_UP" else ("GTE", "LT")
        return ("b", [AND(UNKNOWN[0] if i == 0 else cmp(a[i-1], b[i-1], before), cmp(a[i], b[i], now)) for i in range(N)])
    if op in ("RISING", "FALLING"):
        x, n = args[0][1], node["n"]
        out = []
        for i in range(N):
            if i < n: out.append(UNKNOWN[0]); continue
            w = True
            for k in range(n):
                cur, prev = x[i-k], x[i-k-1]
                pair = (cur > prev if op == "RISING" else cur < prev) if fin(cur) and fin(prev) else UNKNOWN[0]
                w = AND(w, pair)
            out.append(w)
        return ("b", out)
    if op == "SHIFT":
        kind, x = args[0]; n = node["n"]
        if kind == "b": return ("b", [x[i-n] if i >= n else UNKNOWN[0] for i in range(N)])
        return ("n", [x[i-n] if i >= n else nan for i in range(N)])
    if op == "AND": return ("b", [AND(x, y) for x, y in zip(args[0][1], args[1][1])])
    if op == "OR": return ("b", [OR(x, y) for x, y in zip(args[0][1], args[1][1])])
    if op == "NOT": return ("b", [NOT(x) for x in args[0][1]])
    raise ValueError(op)

def fires(node): return [v is True for v in ev(node)[1]]

C = lambda v: {"op": "CONST", "v": v}
CLOSE = {"ind": "CLOSE"}; HIGH = {"ind": "HIGH"}; LOW = {"ind": "LOW"}
SMA3 = {"ind": "SMA", "src": "CLOSE", "len": 3}
SMA2 = {"ind": "SMA", "src": "CLOSE", "len": 2}
def op(name, *args, **kw): return {"op": name, "args": list(args), **kw}

cases = [
 ("not-over-indicator-warmup", "NOT over a comparison whose SMA is still warming up: no signal until SMA(3) exists (v1 fired on bars 0-1).",
  op("NOT", op("GT", CLOSE, SMA3)), op("GT", CLOSE, SMA3)),
 ("not-over-shift-warmup", "The v1 fixture's one-bar-shift-and-trend case under v2: bar 0 has no previous bar, so NOT(SHIFT(...)) is unknown and does not fire.",
  op("NOT", op("SHIFT", op("GT", CLOSE, C(2)), n=1)), op("OR", op("RISING", CLOSE, n=1), op("FALLING", CLOSE, n=1))),
 ("not-over-rising-and-cross-warmup", "NOT over RISING(2) and over a CROSS_UP with SMA(2): warm-up and bar 0 are unknown, not false.",
  op("NOT", op("RISING", CLOSE, n=2)), op("NOT", op("CROSS_UP", CLOSE, SMA2))),
 ("not-over-mid-series-division-by-zero", "Bar 5 has HIGH == LOW, so the range position divides by zero mid-series: unknown, so neither the comparison nor its negation fires there.",
  op("NOT", op("GT", op("DIV", op("SUB", CLOSE, LOW), op("SUB", HIGH, LOW)), C(0.5))),
  op("LTE", op("DIV", op("SUB", CLOSE, LOW), op("SUB", HIGH, LOW)), C(0.5))),
 ("complement-law", "P2: NOT(GT(a, b)) equals LTE(a, b) on every bar, warm-up included.",
  op("NOT", op("GT", CLOSE, SMA3)), op("LTE", CLOSE, SMA3)),
 ("de-morgan", "NOT(A AND B) equals NOT A OR NOT B on every bar under three-valued logic.",
  op("NOT", op("AND", op("GT", CLOSE, SMA3), op("RISING", CLOSE, n=1))),
  op("OR", op("NOT", op("GT", CLOSE, SMA3)), op("NOT", op("RISING", CLOSE, n=1)))),
 ("not-over-rising-with-a-missing-pair", "A RISING/FALLING window whose older pair is missing (SMA(3) not yet formed) is unknown unless another pair already breaks the direction: bar 3's FALLING window is false because 2.33 < 2 fails, so its negation fires.",
  op("NOT", op("RISING", SMA3, n=2)), op("NOT", op("FALLING", SMA3, n=2))),
 ("unknown-does-not-end-the-scan", "The range position is 0.5 on every bar but the doji (bar 5, unknown). Bar 5's RISING(3) window starts with the unknown pair, yet an older finite pair is flat, so the window is false and its negation fires; the scan must not stop at the first unknown.",
  op("NOT", op("RISING", op("DIV", op("SUB", CLOSE, LOW), op("SUB", HIGH, LOW)), n=3)),
  op("NOT", op("FALLING", op("DIV", op("SUB", CLOSE, LOW), op("SUB", HIGH, LOW)), n=3))),
 ("false-beats-unknown", "Kleene: AND(unknown, false) is false, so its negation fires during warm-up; OR(unknown, false) stays unknown, so its negation does not.",
  op("NOT", op("AND", op("GT", CLOSE, SMA3), op("GT", CLOSE, C(5.5)))),
  op("NOT", op("OR", op("GT", CLOSE, SMA3), op("GT", CLOSE, C(5.5))))),
]
def fires_as(node, unknown):
    UNKNOWN[0] = unknown
    try:
        return fires(node)
    finally:
        UNKNOWN[0] = None

def document(cid, entry, exit_):
    return {"version": "strategy-dsl-v2", "name": cid, "params": {}, "entry": entry, "exit": exit_}

def build():
    valid = []
    for cid, why, entry, exit_ in cases:
        expected = {"entry": fires_as(entry, None), "exit": fires_as(exit_, None)}
        legacy = {"entry": fires_as(entry, False), "exit": fires_as(exit_, False)}
        for name, values in [("entry", expected["entry"]), ("exit", expected["exit"])]:
            assert True in values and False in values, (cid, name)
        valid.append({"id": cid, "why": why, "dsl": document(cid, entry, exit_),
                      "expected": expected, "legacyV1": legacy})
    return {
        "fixtureVersion": "strategy-dsl-parity-v2",
        "contractVersion": "strategy-dsl-v2",
        "numericPolicy": "indicator-v1 tolerance; boolean signals exact",
        "provenance": "scripts/author-strategy-dsl-v2-fixture.py, an independent three-valued reference; expected = v2, legacyV1 = the same tree as strategy-dsl-v1",
        "candles": candles,
        "validCases": valid,
    }

def main():
    text = json.dumps(build(), indent=2) + "\n"
    if "--check" in sys.argv[1:]:
        if FIXTURE.read_text(encoding="utf-8") != text:
            sys.exit(f"{FIXTURE} differs from the reference; rerun without --check")
        print("strategy-dsl-v2 fixture matches the reference")
        return
    FIXTURE.write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {FIXTURE} ({len(text.encode())} bytes)")

if __name__ == "__main__":
    main()
