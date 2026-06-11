//! Export a solved node to a PIO-style strategy file written to local disk.
//!
//! FORMAT (provisional — confirm exact spec with Nicky before relying on it).
//! This mirrors the most common PioSOLVER strategy export: one row per hand of
//! the acting player, one column per available action holding that action's
//! frequency, followed by the hand's EV (chips), equity (0-1) and normalized
//! weight. The acting player and board are written as header comment lines.
//!
//! To switch to a different layout (e.g. action-major like PioSOLVER's
//! `show_strategy`, or percentages instead of fractions), change only
//! `node_strategy_csv` below — nothing else depends on the file shape.

use postflop_solver::*;

/// Build a PIO-style CSV string for the current (player) node of a solved game.
///
/// Requires the game to be solved and positioned at a non-terminal, non-chance
/// node. The caller must have already cached normalized weights.
pub fn node_strategy_csv(game: &PostFlopGame) -> Result<String, String> {
    let player = game.current_player();

    let hands = holes_to_strings(game.private_cards(player))?;
    let actions: Vec<String> = game
        .available_actions()
        .iter()
        .map(|a| format!("{a:?}"))
        .collect();

    let num_hands = hands.len();
    let strategy = game.strategy(); // action-major: strategy[a * num_hands + h]
    let equity = game.equity(player);
    let ev = game.expected_values(player);
    let weights = game.normalized_weights(player);

    let board: Vec<String> = game
        .current_board()
        .iter()
        .filter_map(|&c| card_to_string(c).ok())
        .collect();

    let mut out = String::new();
    // Metadata header lines (prefixed with '#', skipped by CSV readers).
    out.push_str(&format!("# board: {}\n", board.join(" ")));
    out.push_str(&format!(
        "# player: {} ({})\n",
        player,
        if player == 0 { "OOP" } else { "IP" }
    ));

    // Column header.
    out.push_str("Hand");
    for a in &actions {
        out.push(',');
        out.push_str(a);
    }
    out.push_str(",EV,Equity,Weight\n");

    // One row per hand.
    for (h, hand) in hands.iter().enumerate() {
        out.push_str(hand);
        for a in 0..actions.len() {
            out.push_str(&format!(",{:.6}", strategy[a * num_hands + h]));
        }
        out.push_str(&format!(
            ",{:.4},{:.6},{:.6}\n",
            ev[h], equity[h], weights[h]
        ));
    }

    Ok(out)
}

/// Sanitize a string so it is safe to use as a file name.
pub fn sanitize_filename(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}
