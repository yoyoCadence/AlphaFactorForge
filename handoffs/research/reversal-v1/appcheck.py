"""The rules that Strategy DSL v2 can express, judged by AlphaFactorForge's own pipeline: Strategy Discovery with Gate v2.
python3 appcheck.py SERVICE_BINARY WORKSPACE      (a fresh copy of a workspace that holds BTCUSDT and ETHUSDT 1d from `market.fetch`)
Every rule is fixed; nothing is tuned. The program keeps its last 20% of the bars hidden, here too."""
import sys, os, json, subprocess
from study import OUT
exe, ws = sys.argv[1:3]
def call(name, payload):
    r = subprocess.run([exe, "call", name, "--data-dir", ws, "--payload", json.dumps(payload)], capture_output=True, text=True); d = json.loads(r.stdout)
    if r.returncode: sys.exit(f"{name}: {json.dumps(d)[:1500]}")
    return d["result"]
C = lambda v: {"op": "CONST", "v": v}; op = lambda o, *a, **k: {"op": o, "args": list(a), **k}; close = {"ind": "CLOSE"}; sma = lambda n: {"ind": "SMA", "src": "CLOSE", "len": n}
lo, hi = {"ind": "LOWEST", "src": "LOW", "len": 9}, {"ind": "HIGHEST", "src": "HIGH", "len": 9}; rsv = op("DIV", op("SUB", close, lo), op("SUB", hi, lo)); back = lambda x, n: op("SHIFT", x, n=n)
low = lambda v: op("LTE", rsv, C(v)); high = op("GTE", rsv, C(0.8)); rsi2 = {"ind": "RSI", "src": "CLOSE", "len": 2}
ENTRY = {"rsv5": low(.05), "rsv10": low(.1), "rsv10-turn": op("CROSS_UP", rsv, C(.2)), "rsi2": op("LTE", rsi2, C(5)), "rsv5-ma60": op("AND", low(.05), op("GT", close, sma(60))), "rsv5-deduct": op("AND", low(.05), op("GT", close, back(close, 19))),
         "ma20-turn": op("AND", op("RISING", sma(20), n=1), op("FALLING", back(sma(20), 1), n=3)), "deduct20": op("AND", op("FALLING", sma(20), n=1), op("GT", close, back(close, 14))), "down40-rsv10": op("AND", low(.1), op("LTE", close, op("MUL", {"ind": "HIGHEST", "src": "CLOSE", "len": 120}, C(.6)))),
         "reclaim20": op("CROSS_UP", close, sma(20))}
EXIT = {"rsv80": high, "ma20loss": op("CROSS_DOWN", close, sma(20))}
info = {d["symbol"]: d for d in call("dataset.list", {})["datasets"]}; example = json.loads(subprocess.run([exe, "commands", "--json"], capture_output=True, text=True).stdout); example = example.get("commands", example)
base = next(x for x in example if x["name"] == "campaign.start")["examplePayload"]["config"]; rows = []
for sym in ("BTCUSDT", "ETHUSDT"):
    d = info[sym]; cfg = json.loads(json.dumps(base)); cfg.pop("walkForward"); cfg["contracts"].pop("walkForward"); cfg["contracts"].pop("walkForwardEvidence"); cfg["contracts"]["strategyDsl"] = "strategy-dsl-v2"; cfg["envelopeVersion"] = "discovery-config-v2"
    cfg["dataset"] = {"id": d["datasetId"] if "datasetId" in d else d["id"], "contentHash": d["datasetHash"]}
    cfg["bases"] = [dict(id=f"{a}-{b}", presetVersion="discovery-dsl-preset-v1", axes=[], strategy=dict(mode="dsl", dsl=dict(version="strategy-dsl-v2", name=f"{a} {b}", params={}, entry=x, exit=y), direction="long", fillMode="nextOpen", feePct=0.1, slipPct=0.1, sizePct=100, slPct=0, tpPct=0)) for a, x in ENTRY.items() for b, y in EXIT.items()]
    cfg["benchmarkCosts"] = {"feePct": 0.1, "slipPct": 0.1}
    if os.environ.get("SHOW"): print(json.dumps(cfg["bases"][0])); print(json.dumps(call("strategy.validate", {"strategy": cfg["bases"][0]["strategy"]}))[:1500]); break
    run = call("discovery.start", cfg); rows.append((sym, run)); json.dump(run, open(f"{ws}/../app_{sym}.json", "w")); print(sym, json.dumps(run)[:1500])
import csv
with open(f"{OUT}/app_gate.csv", "w", newline="") as f:
    w = csv.writer(f); w.writerow(["pair", "rule", "gate_passed", "failed_checks", "train_trades", "train_return", "validation_trades", "validation_return", "validation_buy_and_hold", "validation_max_drawdown"])
    for a in sorted(call("research.attempt.list", {})["attempts"], key=lambda a: a["id"]):
        r = call("research.attempt.get", {"attemptId": a["id"]})["result"]; d = json.loads(r["record"]["record_json"]); g = d["gate"]; m = {s: call("result.get", {"summaryId": a["outcome"][f"{s}SummaryId"]})["summary"]["metrics"] for s in ("train", "validation")}
        bh = next(b for b in d["benchmark"]["benchmarks"] if b["id"] == "buyHold")["metrics"]["values"]["netReturn"]; sym = next(k for k, v in info.items() if v["datasetHash"] == r["dataset"]["hash"])
        w.writerow([sym, a["inputFingerprint"]["baseId"], g["pass"], " ".join(c["id"] for c in g["criteria"] if not c["pass"]), m["train"]["tradeCount"], round(m["train"]["netReturn"], 4), m["validation"]["tradeCount"], round(m["validation"]["netReturn"], 4), round(bh, 4), round(m["validation"]["maxDrawdown"], 4)])
print(open(f"{OUT}/app_gate.csv").read())
