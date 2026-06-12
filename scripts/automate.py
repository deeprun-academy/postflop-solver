#!/usr/bin/env python3
"""Batch-solve a scenario of poker spots through the API and verify each result
against the library oracle (the same engine the CLI/GUI use).

Usage:
    make automate <N>        # N = scenario id 1..5 (default 1)
    python3 scripts/automate.py <N>

For the chosen scenario it: starts the API, solves every spot, runs the same
spot through the oracle binary, diffs the two, and writes one JSON file per spot
(including a `verification` block) plus a summary.
"""

import json
import os
import subprocess
import sys
import time
import urllib.request
import urllib.error

HOST = "127.0.0.1"
PORT = int(os.environ.get("AUTOMATE_PORT", "8099"))
BASE = f"http://{HOST}:{PORT}"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BINARY = os.path.join(ROOT, "target", "release", "postflop-api")
ORACLE = os.path.join(ROOT, "target", "release", "examples", "solve_oracle")

RANKS = "23456789TJQK A".replace(" ", "")  # 2..A
SUITS = "cdhs"
ALL_CARDS = [r + s for r in RANKS for s in SUITS]


def deck_excluding(used):
    """Return cards not in `used` (used = list of 2-char card strings)."""
    return [c for c in ALL_CARDS if c not in used]


def flop_spots(flops):
    return list(flops)


def turn_spots(flop, n):
    used = [flop[i:i + 2] for i in range(0, 6, 2)]
    return [flop + t for t in deck_excluding(used)[:n]]


def river_spots(flop_turn, n):
    used = [flop_turn[i:i + 2] for i in range(0, 8, 2)]
    return [flop_turn + r for r in deck_excluding(used)[:n]]


FLOPS = [
    "Td9d6h", "AsKsQs", "7h7d2c", "KhQd5s", "9c8c7d", "Ad7c2h", "JsTs4d",
    "QhJh9s", "6s5h4c", "AcKh7d", "2c2d9h", "KdJc8s", "Th8d3c", "5c4c3h",
    "AhQc6s", "9s9h2d", "KsTd6c", "Jd7s2h", "8h6d4s", "AcAd5c",
]

# Each scenario applies the same bet sizing to OOP and IP.
SCENARIOS = {
    1: {
        "name": "flop_cbet_single", "desc": "SRP flop c-bet, single 50% size",
        "oop": "99+,AJs+,KQs,AQo+", "ip": "TT+,AQs+,AKo",
        "pot": 60, "stack": 500,
        "flop_bet": "50%", "turn_bet": "50%", "river_bet": "50%",
        "raise": "", "turn_donk": None, "river_donk": None,
        "aat": 1.5, "fat": 0.15, "mt": 0.1, "iters": 120,
        "boards": flop_spots(FLOPS),
    },
    2: {
        "name": "flop_multisize_raise", "desc": "Flop with two bet sizes + 3x raise",
        "oop": "99+,AJs+,KQs,AQo+", "ip": "TT+,AQs+,AKo",
        "pot": 50, "stack": 500,
        "flop_bet": "33%, 75%", "turn_bet": "50%", "river_bet": "75%",
        "raise": "3x", "turn_donk": None, "river_donk": None,
        "aat": 1.5, "fat": 0.15, "mt": 0.1, "iters": 100,
        "boards": flop_spots(FLOPS[:10]),
    },
    3: {
        "name": "turn_barrel", "desc": "Turn report: 20 turn cards on Td9d6h, with donk",
        "oop": "88+,ATs+,KQs,AJo+", "ip": "99+,AQs+,AKo,KQs",
        "pot": 120, "stack": 400,
        "flop_bet": "66%", "turn_bet": "66%", "river_bet": "66%",
        "raise": "", "turn_donk": "50%", "river_donk": "50%",
        "aat": 1.5, "fat": 0.15, "mt": 0.1, "iters": 100,
        "boards": turn_spots("Td9d6h", 20),
    },
    4: {
        "name": "river_overbet_allin", "desc": "River polarized 75% + all-in, low SPR",
        "oop": "TT+,AJs+,KQo+", "ip": "JJ+,AQs+,AKo",
        "pot": 200, "stack": 300,
        "flop_bet": "75%, a", "turn_bet": "75%, a", "river_bet": "75%, a",
        "raise": "", "turn_donk": None, "river_donk": None,
        "aat": 1.5, "fat": 0.15, "mt": 0.1, "iters": 100,
        "boards": river_spots("Td9d6hQc", 20),
    },
    5: {
        "name": "3bet_deep", "desc": "3-bet pot, deep stacks, two sizes + 2.5x raise",
        "oop": "QQ+,AKs,AKo,AQs", "ip": "KK+,AKs,AQs",
        "pot": 100, "stack": 600,
        "flop_bet": "33%, 75%", "turn_bet": "60%", "river_bet": "75%",
        "raise": "2.5x", "turn_donk": None, "river_donk": None,
        "aat": 1.5, "fat": 0.15, "mt": 0.1, "iters": 90,
        "boards": flop_spots(FLOPS[:8]),
    },
}

TOL = {"expl": 1.5e-4, "eq": 1.5e-4, "ev": 0.015, "strat": 1.5e-4}


def req(method, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    r = urllib.request.Request(BASE + path, data=data, method=method,
                               headers={"content-type": "application/json"})
    try:
        with urllib.request.urlopen(r) as f:
            return f.status, json.loads(f.read())
    except urllib.error.HTTPError as e:
        try:
            return e.code, json.loads(e.read())
        except Exception:
            return e.code, {}


def wait_healthy(timeout=30):
    for _ in range(timeout * 5):
        try:
            with urllib.request.urlopen(BASE + "/health", timeout=1) as f:
                if f.status == 200:
                    return True
        except Exception:
            time.sleep(0.2)
    return False


def split_board(concat):
    cards = [concat[i:i + 2] for i in range(0, len(concat), 2)]
    flop = "".join(cards[:3])
    turn = cards[3] if len(cards) >= 4 else None
    river = cards[4] if len(cards) >= 5 else None
    return flop, turn, river


def build_payload(sc, concat):
    flop, turn, river = split_board(concat)
    street = {"oop": {"bet": "", "raise": sc["raise"]}, "ip": {"bet": "", "raise": sc["raise"]}}

    def sizes(bet):
        return {"oop": {"bet": bet, "raise": sc["raise"]}, "ip": {"bet": bet, "raise": sc["raise"]}}

    p = {
        "oop_range": sc["oop"], "ip_range": sc["ip"], "flop": flop,
        "starting_pot": sc["pot"], "effective_stack": sc["stack"],
        "flop_bet_sizes": sizes(sc["flop_bet"]),
        "turn_bet_sizes": sizes(sc["turn_bet"]),
        "river_bet_sizes": sizes(sc["river_bet"]),
        "add_allin_threshold": sc["aat"], "force_allin_threshold": sc["fat"],
        "merging_threshold": sc["mt"],
    }
    if turn:
        p["turn"] = turn
    if river:
        p["river"] = river
    if sc["turn_donk"]:
        p["turn_donk_sizes"] = sc["turn_donk"]
    if sc["river_donk"]:
        p["river_donk_sizes"] = sc["river_donk"]
    return p


def oracle_result(sc, concat):
    args = [
        ORACLE, sc["oop"], sc["ip"], concat, str(sc["pot"]), str(sc["stack"]),
        sc["flop_bet"], sc["turn_bet"], sc["river_bet"],
        sc["raise"] if sc["raise"] else "none",
        sc["turn_donk"] or "none", sc["river_donk"] or "none",
        str(sc["iters"]), str(sc["aat"]), str(sc["fat"]), str(sc["mt"]),
    ]
    out = subprocess.check_output(args).decode()
    return json.loads(out)


def diff(api_vals, lib):
    d = []
    if abs(api_vals["expl"] - lib["expl"]) > TOL["expl"]:
        d.append(f"expl {api_vals['expl']} vs {lib['expl']}")
    for k in ("oop_eq", "ip_eq"):
        if abs(api_vals[k] - lib[k]) > TOL["eq"]:
            d.append(f"{k} {api_vals[k]} vs {lib[k]}")
    for k in ("oop_ev", "ip_ev"):
        if abs(api_vals[k] - lib[k]) > TOL["ev"]:
            d.append(f"{k} {api_vals[k]} vs {lib[k]}")
    for k, v in api_vals["strategy"].items():
        if abs(v - lib["strategy"].get(k, -9)) > TOL["strat"]:
            d.append(f"strat[{k}] {v} vs {lib['strategy'].get(k)}")
    return d


def solve_spot(sc, sid, index, concat):
    payload = build_payload(sc, concat)
    s, gb = req("POST", "/api/game/build", payload)
    if s != 200:
        raise RuntimeError(f"build failed for {concat}: {gb}")
    gid = gb["game_id"]
    _, sb = req("POST", f"/api/game/{gid}/solve", {"max_iterations": sc["iters"]})
    jid = sb["job_id"]
    job = {}
    for _ in range(900):
        _, job = req("GET", f"/api/jobs/{jid}")
        if job.get("state") != "running":
            break
        time.sleep(0.2)
    _, node = req("GET", f"/api/game/{gid}/node")
    _, strat = req("GET", f"/api/game/{gid}/strategy")
    _, oop = req("GET", f"/api/game/{gid}/results?player=0")
    _, ip = req("GET", f"/api/game/{gid}/results?player=1")

    actions = strat.get("actions", [])
    hands = strat.get("hands", [])
    flat = strat.get("strategy", [])
    nh = len(hands)
    strategy_avg = {actions[a]: round(sum(flat[a * nh:(a + 1) * nh]) / nh, 4)
                    for a in range(len(actions))} if nh else {}

    api_vals = {
        "expl": round(job.get("exploitability", 0.0), 4),
        "oop_eq": round(oop.get("average_equity", 0.0), 4),
        "oop_ev": round(oop.get("average_ev", 0.0), 2),
        "ip_eq": round(ip.get("average_equity", 0.0), 4),
        "ip_ev": round(ip.get("average_ev", 0.0), 2),
        "strategy": strategy_avg,
    }
    lib = oracle_result(sc, concat)
    diffs = diff(api_vals, lib)

    req("DELETE", f"/api/game/{gid}")

    flop, turn, river = split_board(concat)
    return {
        "scenario": sid, "scenario_name": sc["name"], "id": index,
        "board": " ".join([flop[i:i + 2] for i in range(0, 6, 2)]
                           + ([turn] if turn else []) + ([river] if river else [])),
        "config": {"oop_range": sc["oop"], "ip_range": sc["ip"],
                   "starting_pot": sc["pot"], "effective_stack": sc["stack"],
                   "flop_bet": sc["flop_bet"], "turn_bet": sc["turn_bet"],
                   "river_bet": sc["river_bet"], "raise": sc["raise"] or None},
        "solve": {"max_iterations": sc["iters"],
                  "iterations_run": job.get("current_iteration"),
                  "exploitability": api_vals["expl"], "state": job.get("state")},
        "root": {"player": node.get("current_player"),
                 "actions": [a["action"] for a in node.get("available_actions", [])],
                 "strategy_avg": strategy_avg},
        "results": {"oop": {"avg_equity": api_vals["oop_eq"], "avg_ev": api_vals["oop_ev"]},
                    "ip": {"avg_equity": api_vals["ip_eq"], "avg_ev": api_vals["ip_ev"]}},
        "verification": {"oracle": "library (solve_oracle)",
                         "matches": not diffs, "diffs": diffs},
    }


def main():
    sid = int(sys.argv[1]) if len(sys.argv) > 1 else 1
    if sid not in SCENARIOS:
        print(f"Unknown scenario {sid}. Choose one of {sorted(SCENARIOS)}.")
        sys.exit(1)
    sc = SCENARIOS[sid]

    for path, what in ((BINARY, "make build"), (ORACLE, "cargo build --release --example solve_oracle")):
        if not os.path.exists(path):
            print(f"ERROR: missing {path}\nRun `{what}` first.")
            sys.exit(1)

    out_dir = os.path.join(ROOT, "solutions", f"scenario_{sid}")
    os.makedirs(out_dir, exist_ok=True)

    env = dict(os.environ, API_HOST=HOST, API_PORT=str(PORT), API_OUTPUT_DIR=out_dir)
    server = subprocess.Popen([BINARY], env=env,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        if not wait_healthy():
            print("ERROR: server did not become healthy")
            sys.exit(1)
        print(f"Scenario {sid}: {sc['name']} - {sc['desc']}")
        print(f"Solving {len(sc['boards'])} spots (verifying each vs library)...\n")

        start = time.time()
        summary, n_match = [], 0
        for i, concat in enumerate(sc["boards"], 1):
            sol = solve_spot(sc, sid, i, concat)
            with open(os.path.join(out_dir, f"solution_{i:02d}.json"), "w") as f:
                json.dump(sol, f, indent=2)
            summary.append(sol)
            ok = sol["verification"]["matches"]
            n_match += ok
            tag = "MATCH" if ok else "DIFF " + str(sol["verification"]["diffs"])
            print(f"  [{i:2d}/{len(sc['boards'])}] {sol['board']:14s} "
                  f"expl={sol['solve']['exploitability']:.3f}  "
                  f"OOPeq={sol['results']['oop']['avg_equity']:.3f}  {tag}")

        elapsed = time.time() - start
        verdict = "ALL MATCH (no drift)" if n_match == len(summary) else "DIFFERENCES FOUND"
        with open(os.path.join(out_dir, "summary.json"), "w") as f:
            json.dump({"scenario": sid, "name": sc["name"], "count": len(summary),
                       "matches": n_match, "verdict": verdict,
                       "elapsed_seconds": round(elapsed, 1), "solutions": summary}, f, indent=2)

        print(f"\nScenario {sid}: wrote {len(summary)} JSON files to {out_dir}/ in {elapsed:.1f}s")
        print(f"Verification: {n_match}/{len(summary)} match the library -> {verdict}")
    finally:
        server.terminate()
        try:
            server.wait(timeout=5)
        except Exception:
            server.kill()


if __name__ == "__main__":
    main()
