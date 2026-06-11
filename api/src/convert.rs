//! Translate API request DTOs into solver-library types, and library values
//! back into API-friendly strings.

use crate::action_codec::decode_line;
use crate::error::ApiError;
use crate::models::{BetSizesDto, BuildGameRequest, TreeConfigRequest};
use postflop_solver::*;

/// Parse a bet/raise size pair into [`BetSizeOptions`].
fn parse_bet_sizes(dto: &BetSizesDto) -> Result<BetSizeOptions, ApiError> {
    BetSizeOptions::try_from((dto.bet.as_str(), dto.raise.as_str()))
        .map_err(|e| ApiError::BadRequest(format!("invalid bet sizes: {e}")))
}

/// Build a [`CardConfig`] and [`TreeConfig`] from a build request.
pub fn build_configs(req: &BuildGameRequest) -> Result<(CardConfig, TreeConfig), ApiError> {
    let oop_range = req
        .oop_range
        .parse::<Range>()
        .map_err(|e| ApiError::BadRequest(format!("invalid oop_range: {e}")))?;
    let ip_range = req
        .ip_range
        .parse::<Range>()
        .map_err(|e| ApiError::BadRequest(format!("invalid ip_range: {e}")))?;

    let flop =
        flop_from_str(&req.flop).map_err(|e| ApiError::BadRequest(format!("invalid flop: {e}")))?;

    let turn = match &req.turn {
        Some(s) => {
            card_from_str(s).map_err(|e| ApiError::BadRequest(format!("invalid turn: {e}")))?
        }
        None => NOT_DEALT,
    };
    let river = match &req.river {
        Some(s) => {
            card_from_str(s).map_err(|e| ApiError::BadRequest(format!("invalid river: {e}")))?
        }
        None => NOT_DEALT,
    };

    if river != NOT_DEALT && turn == NOT_DEALT {
        return Err(ApiError::BadRequest(
            "river cannot be set without a turn card".to_string(),
        ));
    }

    let card_config = CardConfig {
        range: [oop_range, ip_range],
        flop,
        turn,
        river,
    };

    // The street where action begins must match the latest dealt card.
    let initial_state = if river != NOT_DEALT {
        BoardState::River
    } else if turn != NOT_DEALT {
        BoardState::Turn
    } else {
        BoardState::Flop
    };

    let flop_oop = parse_bet_sizes(&req.flop_bet_sizes.oop)?;
    let flop_ip = parse_bet_sizes(&req.flop_bet_sizes.ip)?;
    let turn_oop = parse_bet_sizes(&req.turn_bet_sizes.oop)?;
    let turn_ip = parse_bet_sizes(&req.turn_bet_sizes.ip)?;
    let river_oop = parse_bet_sizes(&req.river_bet_sizes.oop)?;
    let river_ip = parse_bet_sizes(&req.river_bet_sizes.ip)?;

    let turn_donk_sizes = match &req.turn_donk_sizes {
        Some(s) => Some(
            DonkSizeOptions::try_from(s.as_str())
                .map_err(|e| ApiError::BadRequest(format!("invalid turn_donk_sizes: {e}")))?,
        ),
        None => None,
    };
    let river_donk_sizes = match &req.river_donk_sizes {
        Some(s) => Some(
            DonkSizeOptions::try_from(s.as_str())
                .map_err(|e| ApiError::BadRequest(format!("invalid river_donk_sizes: {e}")))?,
        ),
        None => None,
    };

    let tree_config = TreeConfig {
        initial_state,
        starting_pot: req.starting_pot,
        effective_stack: req.effective_stack,
        rake_rate: req.rake_rate,
        rake_cap: req.rake_cap,
        flop_bet_sizes: [flop_oop, flop_ip],
        turn_bet_sizes: [turn_oop, turn_ip],
        river_bet_sizes: [river_oop, river_ip],
        turn_donk_sizes,
        river_donk_sizes,
        add_allin_threshold: req.add_allin_threshold,
        force_allin_threshold: req.force_allin_threshold,
        merging_threshold: req.merging_threshold,
    };

    Ok((card_config, tree_config))
}

/// Format an [`Action`] as a short human-readable label.
pub fn action_to_string(action: &Action) -> String {
    format!("{action:?}")
}

/// Convert a card-id bitmask into a list of card strings.
pub fn cards_from_mask(mask: u64) -> Vec<String> {
    let mut out = Vec::new();
    for card in 0u8..52 {
        if mask & (1u64 << card) != 0 {
            if let Ok(s) = card_to_string(card) {
                out.push(s);
            }
        }
    }
    out
}

/// Convert a list of board card ids into card strings.
pub fn board_to_strings(board: &[u8]) -> Vec<String> {
    board
        .iter()
        .filter_map(|&c| card_to_string(c).ok())
        .collect()
}

/// Parse a board state name (`flop`/`turn`/`river`) into [`BoardState`].
fn parse_initial_state(s: &str) -> Result<BoardState, ApiError> {
    match s.to_ascii_lowercase().as_str() {
        "flop" => Ok(BoardState::Flop),
        "turn" => Ok(BoardState::Turn),
        "river" => Ok(BoardState::River),
        other => Err(ApiError::BadRequest(format!(
            "invalid initial_state '{other}' (expected flop/turn/river)"
        ))),
    }
}

/// Build a [`TreeConfig`] from a tree-only request (used by the tree editor).
pub fn make_tree_config(req: &TreeConfigRequest) -> Result<TreeConfig, ApiError> {
    let turn_donk_sizes = match &req.turn_donk_sizes {
        Some(s) => Some(
            DonkSizeOptions::try_from(s.as_str())
                .map_err(|e| ApiError::BadRequest(format!("invalid turn_donk_sizes: {e}")))?,
        ),
        None => None,
    };
    let river_donk_sizes = match &req.river_donk_sizes {
        Some(s) => Some(
            DonkSizeOptions::try_from(s.as_str())
                .map_err(|e| ApiError::BadRequest(format!("invalid river_donk_sizes: {e}")))?,
        ),
        None => None,
    };

    Ok(TreeConfig {
        initial_state: parse_initial_state(&req.initial_state)?,
        starting_pot: req.starting_pot,
        effective_stack: req.effective_stack,
        rake_rate: req.rake_rate,
        rake_cap: req.rake_cap,
        flop_bet_sizes: [
            parse_bet_sizes(&req.flop_bet_sizes.oop)?,
            parse_bet_sizes(&req.flop_bet_sizes.ip)?,
        ],
        turn_bet_sizes: [
            parse_bet_sizes(&req.turn_bet_sizes.oop)?,
            parse_bet_sizes(&req.turn_bet_sizes.ip)?,
        ],
        river_bet_sizes: [
            parse_bet_sizes(&req.river_bet_sizes.oop)?,
            parse_bet_sizes(&req.river_bet_sizes.ip)?,
        ],
        turn_donk_sizes,
        river_donk_sizes,
        add_allin_threshold: req.add_allin_threshold,
        force_allin_threshold: req.force_allin_threshold,
        merging_threshold: req.merging_threshold,
    })
}

/// Apply manual tree edits (added/removed action lines) to an [`ActionTree`].
pub fn apply_lines(
    tree: &mut ActionTree,
    added_lines: &[Vec<String>],
    removed_lines: &[Vec<String>],
) -> Result<(), ApiError> {
    for tokens in added_lines {
        let line = decode_line(tokens).map_err(ApiError::BadRequest)?;
        tree.add_line(&line)
            .map_err(|e| ApiError::BadRequest(format!("failed to add line {tokens:?}: {e}")))?;
    }
    for tokens in removed_lines {
        let line = decode_line(tokens).map_err(ApiError::BadRequest)?;
        tree.remove_line(&line)
            .map_err(|e| ApiError::BadRequest(format!("failed to remove line {tokens:?}: {e}")))?;
    }
    Ok(())
}
