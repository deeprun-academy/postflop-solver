# Automation Report: Batch-Solving Scenarios

One command solves a whole scenario of poker spots through the API and verifies
every result against the library (the same engine the CLI and GUI use).

## Run it

```sh
make automate 1     # scenario 1
make automate 2     # scenario 2   (1..5; defaults to 1)
```

Each run builds the API and the oracle, starts the server, solves every spot in
the scenario, diffs each against the library, and writes one JSON file per spot.

## Scenarios

Five distinct, poker-meaningful scenarios:

| # | Name | What it covers | Spots |
|---|------|----------------|-------|
| 1 | flop_cbet_single | SRP flop c-bet, single 50% size | 20 flops |
| 2 | flop_multisize_raise | Flop with two sizes (33%/75%) + 3x raise | 10 flops |
| 3 | turn_barrel | 20 turn cards on Td9d6h, with donk sizing | 20 turns |
| 4 | river_overbet_allin | River polarized 75% + all-in, low SPR | 20 rivers |
| 5 | 3bet_deep | 3-bet pot, deep stacks, two sizes + 2.5x raise | 8 flops |

They vary the street (flop/turn/river), bet structure (single, multi-size,
raises, donk, all-in), stack depth and ranges - exercising different parts of
the engine.

## Output

Per scenario, in `solutions/scenario_<N>/`:

| File | Content |
|------|---------|
| `solution_01.json` ... | One solved + verified spot each |
| `summary.json` | All spots, runtime, and the match verdict |

## How it works

The script ([scripts/automate.py](../scripts/automate.py)) drives the REST API
and cross-checks each result against the oracle - it adds no solver logic.

```text
make automate <N>
   |
   v
scripts/automate.py <N>
   |  start target/release/postflop-api  (subprocess)
   |  for each spot in scenario N:
   |     API   : build -> solve -> poll -> node/strategy/results
   |     oracle: target/release/examples/solve_oracle  (solves the same spot
   |             directly via the library)
   |     diff  : compare exploitability, equity, EV, strategy
   |     write solutions/scenario_N/solution_NN.json (+ verification block)
   |  write summary.json with the verdict
   |  stop the server
   v
N verified JSON files
```

The oracle ([examples/solve_oracle.rs](../examples/solve_oracle.rs)) is a thin
wrapper that solves one spot with the library and prints the result as JSON.
Because the API, CLI and GUI all share the `postflop-solver` engine and CFR is
deterministic, the two paths must produce identical numbers - the diff proves
the API does not distort anything.

## Output JSON schema

```json
{
  "scenario": 4,
  "scenario_name": "river_overbet_allin",
  "id": 1,
  "board": "Td 9d 6h Qc 2c",
  "config": { "oop_range": "...", "ip_range": "...", "starting_pot": 200, "effective_stack": 300, "flop_bet": "75%, a", "turn_bet": "75%, a", "river_bet": "75%, a", "raise": null },
  "solve": { "max_iterations": 100, "iterations_run": 90, "exploitability": 1.49, "state": "completed" },
  "root": { "player": 0, "actions": ["Check", "Bet(150)", "AllIn(300)"], "strategy_avg": { "Check": 0.7929, "Bet(150)": 0.1581, "AllIn(300)": 0.049 } },
  "results": { "oop": { "avg_equity": 0.5, "avg_ev": 100.0 }, "ip": { "avg_equity": 0.5, "avg_ev": 100.0 } },
  "verification": { "oracle": "library (solve_oracle)", "matches": true, "diffs": [] }
}
```

## Verification results

Every spot in every scenario matched the library exactly (within JSON rounding).

| Scenario | Spots | Matches | Verdict | Time |
|----------|-------|---------|---------|------|
| 1 flop_cbet_single | 20 | 20/20 | ALL MATCH | 51.1s |
| 2 flop_multisize_raise | 10 | 10/10 | ALL MATCH | 224.0s |
| 3 turn_barrel | 20 | 20/20 | ALL MATCH | 5.6s |
| 4 river_overbet_allin | 20 | 20/20 | ALL MATCH | 4.5s |
| 5 3bet_deep | 8 | 8/8 | ALL MATCH | 52.5s |

Total: 78 spots solved through the API, 78/78 identical to the library - no
drift. (Runtime is higher for multi-size + raise trees because each spot is
solved twice: once via the API and once via the oracle.)

The strategies also make poker sense: dry/monotone flops check ~100%, connected
flops bet more, and the low-SPR river scenario mixes in the all-in.

## Customize

Edit `SCENARIOS` at the top of [scripts/automate.py](../scripts/automate.py) -
ranges, pot/stack, bet sizing, iterations, and the board list per scenario.
