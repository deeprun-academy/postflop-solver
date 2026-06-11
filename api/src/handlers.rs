//! HTTP request handlers for every API endpoint.

use actix_web::{web, HttpResponse};
use postflop_solver::*;
use serde::Deserialize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use uuid::Uuid;

use crate::convert::{
    action_to_string, apply_lines, board_to_strings, build_configs, cards_from_mask,
};
use crate::error::{ApiError, ApiResult};
use crate::export::{node_strategy_csv, sanitize_filename};
use crate::models::*;
use crate::state::{lock_ignore_poison, AppState, GameEntry, SharedGame};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn parse_id(raw: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(raw).map_err(|_| ApiError::BadRequest(format!("invalid id: {raw}")))
}

fn game_or_404(state: &AppState, raw: &str) -> ApiResult<SharedGame> {
    let id = parse_id(raw)?;
    state
        .get_game(&id)
        .ok_or_else(|| ApiError::NotFound(format!("game not found: {raw}")))
}

/// Validate a `player` value (0 = OOP, 1 = IP).
fn check_player(player: usize) -> ApiResult<usize> {
    if player > 1 {
        return Err(ApiError::BadRequest(
            "player must be 0 (OOP) or 1 (IP)".into(),
        ));
    }
    Ok(player)
}

#[derive(Debug, Deserialize)]
pub struct PlayerQuery {
    #[serde(default)]
    pub player: usize,
}

// ---------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------

/// Health check.
#[utoipa::path(
    get, path = "/health", tag = "system",
    responses((status = 200, description = "Service is up", body = OkResponse))
)]
pub async fn health() -> HttpResponse {
    HttpResponse::Ok().json(OkResponse { ok: true })
}

// ---------------------------------------------------------------------------
// Validation & build (Part 2)
// ---------------------------------------------------------------------------

/// Validate a range string and report its combo count.
#[utoipa::path(
    post, path = "/api/range/validate", tag = "config",
    request_body = RangeRequest,
    responses(
        (status = 200, description = "Range parsed", body = RangeValidation),
        (status = 400, description = "Invalid range", body = crate::error::ErrorBody),
    )
)]
pub async fn validate_range(body: web::Json<RangeRequest>) -> ApiResult<HttpResponse> {
    let range = body
        .range
        .parse::<Range>()
        .map_err(|e| ApiError::BadRequest(format!("invalid range: {e}")))?;
    let combos: f32 = range.raw_data().iter().sum();
    Ok(HttpResponse::Ok().json(RangeValidation {
        valid: true,
        combos,
    }))
}

/// Build a game tree from card and tree configuration.
#[utoipa::path(
    post, path = "/api/game/build", tag = "config",
    request_body = BuildGameRequest,
    responses(
        (status = 200, description = "Game built", body = BuildGameResponse),
        (status = 400, description = "Invalid configuration", body = crate::error::ErrorBody),
    )
)]
pub async fn build_game(
    state: web::Data<AppState>,
    body: web::Json<BuildGameRequest>,
) -> ApiResult<HttpResponse> {
    let response = build_and_store(&state, body.into_inner())?;
    Ok(HttpResponse::Ok().json(response))
}

/// Build a game from a request, store it, and return the build response.
/// Shared by the build endpoint and the PIO import endpoint.
fn build_and_store(state: &AppState, req: BuildGameRequest) -> ApiResult<BuildGameResponse> {
    let (card_config, tree_config) = build_configs(&req)?;

    let mut action_tree = ActionTree::new(tree_config)
        .map_err(|e| ApiError::BadRequest(format!("invalid tree config: {e}")))?;
    apply_lines(&mut action_tree, &req.added_lines, &req.removed_lines)?;
    let game = PostFlopGame::with_config(card_config, action_tree)
        .map_err(|e| ApiError::BadRequest(format!("failed to build game: {e}")))?;

    let (mem, mem_compressed) = game.memory_usage();
    let oop_num_hands = game.private_cards(0).len();
    let ip_num_hands = game.private_cards(1).len();

    let id = state.insert_game(game, req);

    Ok(BuildGameResponse {
        game_id: id.to_string(),
        memory_usage_bytes: mem,
        memory_usage_compressed_bytes: mem_compressed,
        oop_num_hands,
        ip_num_hands,
    })
}

// ---------------------------------------------------------------------------
// Solve (Part 3)
// ---------------------------------------------------------------------------

/// Start solving a game. Returns a job id to poll for progress.
#[utoipa::path(
    post, path = "/api/game/{id}/solve", tag = "solve",
    params(("id" = String, Path, description = "Game id")),
    request_body = SolveRequest,
    responses(
        (status = 202, description = "Solve started", body = SolveAccepted),
        (status = 404, description = "Game not found", body = crate::error::ErrorBody),
    )
)]
pub async fn solve_game(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<SolveRequest>,
) -> ApiResult<HttpResponse> {
    let game_raw = path.into_inner();
    let shared = game_or_404(&state, &game_raw)?;

    let max_iterations = body.max_iterations;
    let compression = body.compression;

    // Default target = 0.5% of the starting pot. Use `try_lock` so a request
    // that arrives mid-solve fails fast instead of blocking an HTTP worker.
    let target = {
        let entry = match shared.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::WouldBlock) => {
                return Err(ApiError::Conflict(
                    "a solve is already in progress for this game".into(),
                ));
            }
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        };
        if entry.game.is_solved() {
            return Err(ApiError::Conflict(
                "game is already solved; build a new game to solve again".into(),
            ));
        }
        let pot = entry.game.tree_config().starting_pot as f32;
        body.target_exploitability.unwrap_or(pot * 0.005)
    };

    let job_id = Uuid::new_v4();
    let status = JobStatus {
        job_id: job_id.to_string(),
        game_id: game_raw.clone(),
        state: "running".to_string(),
        current_iteration: 0,
        max_iterations,
        exploitability: f32::INFINITY,
        target_exploitability: target,
        error: None,
    };
    let job = state.insert_job(status);

    let game_for_thread = Arc::clone(&shared);
    std::thread::spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(|| {
            run_solve(&game_for_thread, &job, max_iterations, target, compression)
        }));
        if result.is_err() {
            let mut j = lock_ignore_poison(&job);
            j.state = "failed".to_string();
            j.error = Some("solver panicked during execution".to_string());
        }
    });

    Ok(HttpResponse::Accepted().json(SolveAccepted {
        job_id: job_id.to_string(),
        game_id: game_raw,
    }))
}

/// Run the Discounted CFR loop, updating the shared job status as it goes.
fn run_solve(
    shared: &SharedGame,
    job: &crate::state::SharedJob,
    max_iterations: u32,
    target: f32,
    compression: bool,
) {
    let mut entry = lock_ignore_poison(shared);
    let GameEntry {
        game, allocated, ..
    } = &mut *entry;

    // Defensive: if another solve already finished this game (double-spawn race),
    // do not re-run `finalize`, which panics on an already-solved game.
    if game.is_solved() {
        let mut j = lock_ignore_poison(job);
        j.state = "completed".to_string();
        j.exploitability = compute_exploitability(game);
        return;
    }

    if !*allocated {
        game.allocate_memory(compression);
        *allocated = true;
    }

    let mut exploitability = compute_exploitability(game);
    for t in 0..max_iterations {
        if exploitability <= target {
            break;
        }
        solve_step(game, t);
        if (t + 1) % 10 == 0 || t + 1 == max_iterations {
            exploitability = compute_exploitability(game);
        }
        let mut j = lock_ignore_poison(job);
        j.current_iteration = t + 1;
        j.exploitability = exploitability;
    }

    finalize(game);

    let mut j = lock_ignore_poison(job);
    j.state = "completed".to_string();
    j.exploitability = exploitability;
}

/// Get the status of a solve job.
#[utoipa::path(
    get, path = "/api/jobs/{id}", tag = "solve",
    params(("id" = String, Path, description = "Job id")),
    responses(
        (status = 200, description = "Job status", body = JobStatus),
        (status = 404, description = "Job not found", body = crate::error::ErrorBody),
    )
)]
pub async fn job_status(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let id = parse_id(&raw)?;
    let job = state
        .get_job(&id)
        .ok_or_else(|| ApiError::NotFound(format!("job not found: {raw}")))?;
    let status = lock_ignore_poison(&job).clone();
    Ok(HttpResponse::Ok().json(status))
}

/// Delete a game and free its memory.
#[utoipa::path(
    delete, path = "/api/game/{id}", tag = "config",
    params(("id" = String, Path, description = "Game id")),
    responses(
        (status = 200, description = "Game deleted", body = OkResponse),
        (status = 404, description = "Game not found", body = crate::error::ErrorBody),
    )
)]
pub async fn delete_game(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let id = parse_id(&raw)?;
    if state.remove_game(&id) {
        Ok(HttpResponse::Ok().json(OkResponse { ok: true }))
    } else {
        Err(ApiError::NotFound(format!("game not found: {raw}")))
    }
}

/// Delete a finished job record.
#[utoipa::path(
    delete, path = "/api/jobs/{id}", tag = "solve",
    params(("id" = String, Path, description = "Job id")),
    responses(
        (status = 200, description = "Job deleted", body = OkResponse),
        (status = 404, description = "Job not found", body = crate::error::ErrorBody),
    )
)]
pub async fn delete_job(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let id = parse_id(&raw)?;
    if state.remove_job(&id) {
        Ok(HttpResponse::Ok().json(OkResponse { ok: true }))
    } else {
        Err(ApiError::NotFound(format!("job not found: {raw}")))
    }
}

// ---------------------------------------------------------------------------
// Navigation & results (Part 4)
// ---------------------------------------------------------------------------

/// Inspect the current node of a game.
#[utoipa::path(
    get, path = "/api/game/{id}/node", tag = "game",
    params(("id" = String, Path, description = "Game id")),
    responses(
        (status = 200, description = "Current node", body = NodeInfo),
        (status = 404, description = "Game not found", body = crate::error::ErrorBody),
    )
)]
pub async fn node_info(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = game_or_404(&state, &raw)?;
    let entry = lock_ignore_poison(&shared);
    let game = &entry.game;

    let is_terminal = game.is_terminal_node();
    let is_chance = game.is_chance_node();
    let current_player = if is_terminal || is_chance {
        None
    } else {
        Some(game.current_player())
    };

    let available_actions = game
        .available_actions()
        .iter()
        .enumerate()
        .map(|(index, a)| ActionDto {
            index,
            action: action_to_string(a),
        })
        .collect();

    let total_bet_amount = game.total_bet_amount();
    let pot_base = game.tree_config().starting_pot + total_bet_amount.iter().min().unwrap();
    let pot = [
        pot_base + total_bet_amount[0],
        pot_base + total_bet_amount[1],
    ];

    Ok(HttpResponse::Ok().json(NodeInfo {
        game_id: raw,
        is_terminal,
        is_chance,
        current_player,
        board: board_to_strings(&game.current_board()),
        available_actions,
        possible_cards: cards_from_mask(game.possible_cards()),
        history: game.history().to_vec(),
        total_bet_amount,
        pot,
    }))
}

/// Play an action, or deal a card at a chance node.
#[utoipa::path(
    post, path = "/api/game/{id}/play", tag = "game",
    params(("id" = String, Path, description = "Game id")),
    request_body = PlayRequest,
    responses(
        (status = 200, description = "Resulting node", body = NodeInfo),
        (status = 409, description = "Game not allocated/solved yet", body = crate::error::ErrorBody),
    )
)]
pub async fn play_action(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<PlayRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = game_or_404(&state, &raw)?;
    {
        let mut entry = lock_ignore_poison(&shared);
        if !entry.allocated {
            return Err(ApiError::Conflict(
                "memory not allocated; solve the game first".into(),
            ));
        }
        if entry.game.is_terminal_node() {
            return Err(ApiError::Conflict(
                "cannot play from a terminal node".into(),
            ));
        }

        // Validate the index before calling `play`, which would otherwise panic.
        if entry.game.is_chance_node() {
            // At a chance node the action is a card id that must be dealable.
            let dealable =
                body.action < 52 && entry.game.possible_cards() & (1u64 << body.action) != 0;
            if !dealable {
                return Err(ApiError::BadRequest(format!(
                    "card id {} cannot be dealt at this chance node",
                    body.action
                )));
            }
        } else {
            let num_actions = entry.game.available_actions().len();
            if body.action >= num_actions {
                return Err(ApiError::BadRequest(format!(
                    "action index {} out of range (valid: 0..{})",
                    body.action, num_actions
                )));
            }
        }

        entry.game.play(body.action);
    }
    node_info(state, web::Path::from(raw)).await
}

/// Set the full action history from the root.
#[utoipa::path(
    post, path = "/api/game/{id}/history", tag = "game",
    params(("id" = String, Path, description = "Game id")),
    request_body = HistoryRequest,
    responses(
        (status = 200, description = "Resulting node", body = NodeInfo),
        (status = 409, description = "Game not allocated/solved yet", body = crate::error::ErrorBody),
    )
)]
pub async fn apply_history(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<HistoryRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = game_or_404(&state, &raw)?;
    {
        let mut entry = lock_ignore_poison(&shared);
        if !entry.allocated {
            return Err(ApiError::Conflict(
                "memory not allocated; solve the game first".into(),
            ));
        }
        // `apply_history` panics on an invalid path; contain it, reset to a known
        // node, and report a clean error. `catch_unwind` stops the unwind before
        // the guard is dropped, so the mutex is not poisoned.
        let game = &mut entry.game;
        let played = catch_unwind(AssertUnwindSafe(|| game.apply_history(&body.history)));
        if played.is_err() {
            game.back_to_root();
            return Err(ApiError::BadRequest(
                "invalid action history for this game".into(),
            ));
        }
    }
    node_info(state, web::Path::from(raw)).await
}

/// Return to the root node.
#[utoipa::path(
    post, path = "/api/game/{id}/back-to-root", tag = "game",
    params(("id" = String, Path, description = "Game id")),
    responses(
        (status = 200, description = "Root node", body = NodeInfo),
        (status = 404, description = "Game not found", body = crate::error::ErrorBody),
    )
)]
pub async fn back_to_root(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = game_or_404(&state, &raw)?;
    {
        let mut entry = lock_ignore_poison(&shared);
        entry.game.back_to_root();
    }
    node_info(state, web::Path::from(raw)).await
}

/// Get the strategy at the current node.
#[utoipa::path(
    get, path = "/api/game/{id}/strategy", tag = "game",
    params(("id" = String, Path, description = "Game id")),
    responses(
        (status = 200, description = "Strategy", body = StrategyResponse),
        (status = 409, description = "Not available at this node/state", body = crate::error::ErrorBody),
    )
)]
pub async fn strategy(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = game_or_404(&state, &raw)?;
    let entry = lock_ignore_poison(&shared);
    let game = &entry.game;

    if !entry.allocated {
        return Err(ApiError::Conflict(
            "memory not allocated; solve the game first".into(),
        ));
    }
    if game.is_terminal_node() {
        return Err(ApiError::Conflict("no strategy at a terminal node".into()));
    }
    if game.is_chance_node() {
        return Err(ApiError::Conflict("no strategy at a chance node".into()));
    }

    let player = game.current_player();
    let actions = game
        .available_actions()
        .iter()
        .map(action_to_string)
        .collect();
    let hands = holes_to_strings(game.private_cards(player))
        .map_err(|e| ApiError::Internal(format!("failed to format hands: {e}")))?;

    Ok(HttpResponse::Ok().json(StrategyResponse {
        player,
        actions,
        hands,
        strategy: game.strategy(),
    }))
}

/// Get equity and EV results for a player at the current node.
#[utoipa::path(
    get, path = "/api/game/{id}/results", tag = "game",
    params(
        ("id" = String, Path, description = "Game id"),
        ("player" = Option<usize>, Query, description = "0 = OOP (default), 1 = IP"),
    ),
    responses(
        (status = 200, description = "Equity and EV", body = ResultsResponse),
        (status = 409, description = "Game not solved yet", body = crate::error::ErrorBody),
    )
)]
pub async fn results(
    state: web::Data<AppState>,
    path: web::Path<String>,
    query: web::Query<PlayerQuery>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let player = check_player(query.player)?;
    let shared = game_or_404(&state, &raw)?;
    let mut entry = lock_ignore_poison(&shared);

    if !entry.game.is_solved() {
        return Err(ApiError::Conflict("game is not solved yet".into()));
    }

    entry.game.cache_normalized_weights();
    let game = &entry.game;

    let hands = holes_to_strings(game.private_cards(player))
        .map_err(|e| ApiError::Internal(format!("failed to format hands: {e}")))?;
    let equity = game.equity(player);
    let ev = game.expected_values(player);
    let weights = game.normalized_weights(player).to_vec();
    let average_equity = compute_average(&equity, &weights);
    let average_ev = compute_average(&ev, &weights);

    Ok(HttpResponse::Ok().json(ResultsResponse {
        player,
        hands,
        equity,
        ev,
        weights,
        average_equity,
        average_ev,
    }))
}

/// Export the current node's strategy to a local file in PIO-style CSV.
#[utoipa::path(
    post, path = "/api/game/{id}/export", tag = "game",
    params(("id" = String, Path, description = "Game id")),
    request_body = ExportRequest,
    responses(
        (status = 200, description = "File written", body = ExportResponse),
        (status = 409, description = "Game not solved or not at a player node", body = crate::error::ErrorBody),
    )
)]
pub async fn export_node(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<ExportRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = game_or_404(&state, &raw)?;
    let mut entry = lock_ignore_poison(&shared);

    if !entry.game.is_solved() {
        return Err(ApiError::Conflict("game is not solved yet".into()));
    }
    if entry.game.is_terminal_node() || entry.game.is_chance_node() {
        return Err(ApiError::Conflict(
            "navigate to a player node to export its strategy".into(),
        ));
    }

    entry.game.cache_normalized_weights();
    let game = &entry.game;

    let csv =
        node_strategy_csv(game).map_err(|e| ApiError::Internal(format!("export failed: {e}")))?;
    let rows = game.private_cards(game.current_player()).len();

    // Default file name from board, player and line, e.g. "Td9d6h_Qc_p0_h1.csv".
    let filename = match &body.filename {
        Some(name) => {
            if name.ends_with(".csv") {
                name.clone()
            } else {
                format!("{name}.csv")
            }
        }
        None => {
            let board = board_to_strings(&game.current_board()).join("");
            let line = game
                .history()
                .iter()
                .map(|a| a.to_string())
                .collect::<Vec<_>>()
                .join("-");
            let stem = format!("{board}_p{}_{line}", game.current_player());
            format!("{}.csv", sanitize_filename(&stem))
        }
    };

    let full_path = state.output_dir.join(&filename);
    std::fs::write(&full_path, csv)
        .map_err(|e| ApiError::Internal(format!("failed to write file: {e}")))?;

    Ok(HttpResponse::Ok().json(ExportResponse {
        path: full_path.to_string_lossy().to_string(),
        filename,
        format: "csv".to_string(),
        rows,
    }))
}

/// Chance/board report: for each dealable card at the current chance node,
/// aggregate combos, equity, EV, EQR and the next player's average strategy.
#[utoipa::path(
    post, path = "/api/game/{id}/chance-report", tag = "game",
    params(("id" = String, Path, description = "Game id")),
    request_body = ChanceReportRequest,
    responses(
        (status = 200, description = "Per-card report", body = ChanceReportResponse),
        (status = 409, description = "Not solved or not at a chance node", body = crate::error::ErrorBody),
    )
)]
pub async fn chance_report(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<ChanceReportRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = game_or_404(&state, &raw)?;
    let mut entry = lock_ignore_poison(&shared);

    if !entry.game.is_solved() {
        return Err(ApiError::Conflict("game is not solved yet".into()));
    }
    if !entry.game.is_chance_node() {
        return Err(ApiError::Conflict(
            "navigate to a chance node to get a chance report".into(),
        ));
    }

    let game = &mut entry.game;
    let history = game.history().to_vec();
    let possible = game.possible_cards();
    let starting_pot = game.tree_config().starting_pot;

    let trunc = |&w: &f32| if w < 0.0005 { 0.0 } else { w };
    let mut action_labels: Vec<String> = Vec::new();
    let mut cards = Vec::new();

    for card in 0u8..52 {
        if possible & (1u64 << card) == 0 {
            continue;
        }

        game.play(card as usize);
        for &a in &body.append {
            game.play(a);
        }

        let weights = [
            game.weights(0).iter().map(trunc).collect::<Vec<_>>(),
            game.weights(1).iter().map(trunc).collect::<Vec<_>>(),
        ];
        let combos = [
            weights[0].iter().map(|&w| w as f64).sum::<f64>(),
            weights[1].iter().map(|&w| w as f64).sum::<f64>(),
        ];
        let is_empty = [
            weights[0].iter().all(|&w| w == 0.0),
            weights[1].iter().all(|&w| w == 0.0),
        ];

        game.cache_normalized_weights();
        let norm = [
            game.normalized_weights(0).to_vec(),
            game.normalized_weights(1).to_vec(),
        ];

        // Average strategy of the player to act after the card.
        let mut strategy = Vec::new();
        if !game.is_terminal_node() && !game.is_chance_node() {
            let cp = game.current_player();
            if !is_empty[cp] {
                let strat = game.strategy();
                let num_hands = game.private_cards(cp).len();
                let ws: &[f32] = if is_empty[cp ^ 1] {
                    &weights[cp]
                } else {
                    &norm[cp]
                };
                let num_actions = game.available_actions().len();
                for action in 0..num_actions {
                    let slice = &strat[action * num_hands..(action + 1) * num_hands];
                    strategy.push(compute_average(slice, ws) as f64);
                }
                if action_labels.is_empty() {
                    action_labels = game
                        .available_actions()
                        .iter()
                        .map(action_to_string)
                        .collect();
                }
            }
        }

        let card_str = card_to_string(card).unwrap_or_else(|_| card.to_string());

        if is_empty[0] || is_empty[1] {
            cards.push(ChanceReportEntry {
                card: card_str,
                status: "empty".to_string(),
                combos,
                equity: [0.0, 0.0],
                ev: [0.0, 0.0],
                eqr: [0.0, 0.0],
                strategy,
            });
            game.apply_history(&history);
            continue;
        }

        let total_bet = game.total_bet_amount();
        let pot_base = starting_pot + total_bet.iter().min().unwrap();
        let mut equity = [0.0; 2];
        let mut ev = [0.0; 2];
        let mut eqr = [0.0; 2];
        for player in 0..2 {
            let pot = (pot_base + total_bet[player]) as f64;
            let eq = compute_average(&game.equity(player), &norm[player]) as f64;
            let ev_val = compute_average(&game.expected_values(player), &norm[player]) as f64;
            equity[player] = eq;
            ev[player] = ev_val;
            eqr[player] = if eq > 0.0 { ev_val / (pot * eq) } else { 0.0 };
        }

        cards.push(ChanceReportEntry {
            card: card_str,
            status: "not_empty".to_string(),
            combos,
            equity,
            ev,
            eqr,
            strategy,
        });

        game.apply_history(&history);
    }

    Ok(HttpResponse::Ok().json(ChanceReportResponse {
        actions: action_labels,
        cards,
    }))
}

/// Export the game's configuration as a PioSOLVER config block to a local file.
#[utoipa::path(
    post, path = "/api/game/{id}/export-pio", tag = "pio",
    params(("id" = String, Path, description = "Game id")),
    request_body = ExportRequest,
    responses(
        (status = 200, description = "PIO config written", body = ExportResponse),
        (status = 404, description = "Game not found", body = crate::error::ErrorBody),
    )
)]
pub async fn export_pio(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<ExportRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = game_or_404(&state, &raw)?;
    let entry = lock_ignore_poison(&shared);

    let text = crate::pio::to_pio_config(&entry.request);

    let filename = match &body.filename {
        Some(name) => {
            if name.ends_with(".txt") {
                name.clone()
            } else {
                format!("{name}.txt")
            }
        }
        None => format!("{}.txt", sanitize_filename(&entry.request.flop)),
    };

    let full_path = state.output_dir.join(&filename);
    std::fs::write(&full_path, text)
        .map_err(|e| ApiError::Internal(format!("failed to write file: {e}")))?;

    Ok(HttpResponse::Ok().json(ExportResponse {
        path: full_path.to_string_lossy().to_string(),
        filename,
        format: "pio".to_string(),
        rows: 0,
    }))
}
