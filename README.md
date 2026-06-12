# Postflop Solver API

A local REST API (with Swagger) around the [postflop-solver] engine. It exposes
everything the GUI does - configure ranges and bet trees, solve, read
strategy/EV/equity, edit the tree, and export results - as HTTP endpoints.

No deployment: it runs on your machine and writes output files locally.

[postflop-solver]: https://github.com/b-inary/postflop-solver

## Prerequisites

Install these once. Each row has a command to confirm it worked.

| Tool | Install                            | Verify            | Expected          |
|------|------------------------------------|-------------------|-------------------|
| Rust | [rustup.rs](https://rustup.rs)     | `cargo --version` | `cargo 1.x.x ...` |
| Git  | [git-scm.com](https://git-scm.com) | `git --version`   | `git version 2.x` |
| make | preinstalled on macOS/Linux        | `make --version`  | `GNU Make 3.x+`   |

The first build downloads dependencies and may take a few minutes.

## Quick start

```sh
git clone https://github.com/deeprun-academy/postflop-solver
cd postflop-solver
make install   # download dependencies and build (first time: a few minutes)
make run       # start the server
```

`make install` gets everything ready; `make run` then starts the server (it also
builds if needed, so you can skip straight to it). You should see:

```text
Starting on http://127.0.0.1:8080  (Swagger: http://127.0.0.1:8080/swagger-ui/)
```

Open <http://127.0.0.1:8080/swagger-ui/> in a browser. You get an interactive page
listing every endpoint where you can fill in inputs and click "Execute".

Stop the server with `Ctrl+C`. Run on another port with `make run PORT=9000`.

## Common commands

| Command | What it does |
|---------|--------------|
| `make install` | Download dependencies and build (first-time setup) |
| `make run` | Build (release) and start the server |
| `make automate <N>` | Batch-solve scenario N (1-5) and verify vs the library |
| `make build` | Build only |
| `make fmt` | Format the code |
| `make lint` | Run clippy |
| `make clean` | Remove build artifacts |
| `make help` | List all commands |

## Run without make

```sh
cargo run --release -p postflop-api
```

Optional environment variables: `API_HOST` (default `127.0.0.1`), `API_PORT`
(default `8080`), `API_OUTPUT_DIR` (default `output`).

## Example: solve a spot end to end

The flow is: build a game, start a solve, poll until done, read results, export.
Below uses `curl`; you can do the same from the Swagger page.

1. Build a game. Returns a `game_id`.

```sh
curl -s http://127.0.0.1:8080/api/game/build -H 'content-type: application/json' -d '{
  "oop_range": "66+,A8s+,AJo+,KQo",
  "ip_range": "QQ-22,AQs-A2s,ATo+,KJo+",
  "flop": "Td9d6h", "turn": "Qc",
  "starting_pot": 200, "effective_stack": 900,
  "flop_bet_sizes": {"oop": {"bet": "60%", "raise": "2.5x"}, "ip": {"bet": "60%", "raise": "2.5x"}},
  "turn_bet_sizes": {"oop": {"bet": "60%", "raise": "2.5x"}, "ip": {"bet": "60%", "raise": "2.5x"}},
  "river_bet_sizes": {"oop": {"bet": "60%", "raise": "2.5x"}, "ip": {"bet": "60%", "raise": "2.5x"}}
}'
```

Result (note the `game_id`):

```json
{"game_id":"<uuid>","memory_usage_bytes":12057768,"oop_num_hands":167,"ip_num_hands":250, ...}
```

2. Start solving. Returns a `job_id`.

```sh
curl -s http://127.0.0.1:8080/api/game/<game_id>/solve -H 'content-type: application/json' -d '{"max_iterations": 200}'
```

Result: `{"job_id":"<uuid>","game_id":"<game_id>"}`

3. Poll the job until `state` is `completed`.

```sh
curl -s http://127.0.0.1:8080/api/jobs/<job_id>
```

Result: `{"state":"completed","current_iteration":100,"exploitability":0.91, ...}`

4. Read results and strategy.

```sh
curl -s "http://127.0.0.1:8080/api/game/<game_id>/results?player=0"
curl -s http://127.0.0.1:8080/api/game/<game_id>/strategy
```

Result: per-hand `equity`, `ev`, `weights` plus averages; strategy frequencies
per action.

5. Export. Files are written under `output/`.

```sh
curl -s http://127.0.0.1:8080/api/game/<game_id>/export -H 'content-type: application/json' -d '{}'
curl -s http://127.0.0.1:8080/api/game/<game_id>/export-pio -H 'content-type: application/json' -d '{}'
```

Result: `{"path":"output/<name>.csv", ...}` - a strategy CSV and a PIO-format
config file in `output/`.

## Batch automation

Solve many spots and write one JSON file each with a single command. Each spot is
also re-solved through the library and the two are diffed, so the output is
self-verifying.

```sh
make automate 1     # scenario 1 (1-5; defaults to 1)
```

Scenarios:

| # | Name | Spots |
|---|------|-------|
| 1 | flop_cbet_single (SRP flop c-bet, 50%) | 20 |
| 2 | flop_multisize_raise (two sizes + 3x raise) | 10 |
| 3 | turn_barrel (20 turn cards + donk) | 20 |
| 4 | river_overbet_allin (75% + all-in) | 20 |
| 5 | 3bet_deep (deep, two sizes + raise) | 8 |

Output goes to `solutions/scenario_<N>/solution_NN.json` plus a `summary.json`
with the match verdict. Each file includes a `verification` block confirming it
matches the library. See [docs/automation-report.md](docs/automation-report.md)
for how it works and the full results.

## API reference

Full schema and a "try it" form live at `/swagger-ui/`. Summary:

| Group | Endpoints |
|-------|-----------|
| system | `GET /health` |
| config | `POST /api/range/validate`, `POST /api/game/build`, `DELETE /api/game/{id}` |
| solve | `POST /api/game/{id}/solve`, `GET /api/jobs/{id}`, `DELETE /api/jobs/{id}` |
| game | `node`, `play`, `history`, `back-to-root`, `strategy`, `results`, `chance-report`, `export`, `export-pio` |
| tree | `POST /api/tree`, plus `node`, `play`, `history`, `back-to-root`, `add-bet`, `remove-node`, `add-line`, `remove-line`, `lines`, `DELETE` |

## Output files

Written to `output/` (override with `API_OUTPUT_DIR`):

| File | From | Format |
|------|------|--------|
| `*.csv` | `export` | Per-hand strategy, EV, equity, weight |
| `*.txt` | `export-pio` | PioSOLVER config block (`#Key#Value`) |

## Troubleshooting

| Problem | Fix |
|---------|-----|
| `cargo: command not found` | Install Rust from <https://rustup.rs>, then reopen the terminal |
| `Address already in use` | Port 8080 is taken; run `make run PORT=9000` |
| Build fails on `bincode` | Run `cargo clean` then `make build` (the version is pinned in `Cargo.toml`) |
| Solve never finishes | Lower `max_iterations`, or raise `target_exploitability` in the solve request |
| Out of memory on big trees | Use smaller ranges/bet sizes, or set `"compression": true` in the solve request |
| `409 memory not allocated` | Solve the game before navigating or reading strategy |

## About

This repository adds a backend API (the `api/` crate) on top of the
open-source [postflop-solver] library. The solver engine and its license
(AGPL-3.0) are unchanged; see [LICENSE](LICENSE).
