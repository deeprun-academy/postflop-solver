//! Emit a PioSOLVER-style config block (`#Key#Value` lines) from a build
//! request. This is the portable, human-readable config format used in the
//! footer of PioSOLVER `.cfr` files.

use crate::models::{BetSizesDto, BuildGameRequest};

/// Convert a solver bet-size string (`"50%, a"`) back to a PIO size value
/// (`"50"`) plus whether an all-in option was present.
fn solver_sizes_to_pio(s: &str) -> (String, bool) {
    let mut add_allin = false;
    let mut sizes = Vec::new();
    for token in s.split(',') {
        let t = token.trim();
        if t.is_empty() {
            continue;
        }
        if t.eq_ignore_ascii_case("a") || t.eq_ignore_ascii_case("allin") {
            add_allin = true;
        } else {
            sizes.push(t.trim_end_matches('%').to_string());
        }
    }
    (sizes.join(" "), add_allin)
}

/// Write one player's bet config for one street, in PioSOLVER key order.
/// `donk` is only present for OOP turn/river streets.
fn write_player_street(out: &mut String, key: &str, sizes: &BetSizesDto, donk: Option<&String>) {
    let (bet, add_allin) = solver_sizes_to_pio(&sizes.bet);
    let (raise, _) = solver_sizes_to_pio(&sizes.raise);
    out.push_str(&format!("#{key}.BetSize#{bet}\n"));
    out.push_str(&format!("#{key}.RaiseSize#{raise}\n"));
    out.push_str(&format!(
        "#{key}.AddAllin#{}\n",
        if add_allin { "True" } else { "False" }
    ));
    if let Some(d) = donk {
        let (donk_size, _) = solver_sizes_to_pio(d);
        out.push_str(&format!("#{key}.DonkBetSize#{donk_size}\n"));
    }
}

/// Emit a PIO config block from a build request, matching PioSOLVER's exact key
/// set and ordering (all OOP streets, then all IP streets).
///
/// Best-effort: the solver's bet model is richer than PIO's, so exotic sizes
/// (e.g. geometric) may not round-trip exactly.
pub fn to_pio_config(req: &BuildGameRequest) -> String {
    let mut out = String::new();
    out.push_str("#Type#NoLimit\n");
    out.push_str(&format!("#Range0#{}\n", req.oop_range));
    out.push_str(&format!("#Range1#{}\n", req.ip_range));

    // Board: flop is a 6-char string -> three space-separated cards.
    let mut board: Vec<String> = req
        .flop
        .as_bytes()
        .chunks(2)
        .map(|c| String::from_utf8_lossy(c).to_string())
        .collect();
    if let Some(t) = &req.turn {
        board.push(t.clone());
    }
    if let Some(r) = &req.river {
        board.push(r.clone());
    }
    out.push_str(&format!("#Board#{}\n", board.join(" ")));

    out.push_str(&format!("#Pot#{}\n", req.starting_pot));
    out.push_str(&format!("#EffectiveStacks#{}\n", req.effective_stack));
    // PIO's SPR-based "AllinThreshold" has no direct solver equivalent; emit the
    // key (for format fidelity) derived from force_allin_threshold.
    out.push_str(&format!(
        "#AllinThreshold#{}\n",
        (req.force_allin_threshold * 100.0).round() as i64
    ));
    out.push_str(&format!(
        "#AddAllinOnlyIfLessThanThisTimesThePot#{}\n",
        (req.add_allin_threshold * 100.0).round() as i64
    ));
    out.push_str(&format!(
        "#MergeSimilarBets#{}\n",
        if req.merging_threshold > 0.0 {
            "True"
        } else {
            "False"
        }
    ));
    out.push_str(&format!(
        "#MergeSimilarBetsThreshold#{}\n",
        (req.merging_threshold * 100.0).round() as i64
    ));

    // All OOP streets first, then all IP streets (PIO ordering).
    write_player_street(&mut out, "FlopConfig", &req.flop_bet_sizes.oop, None);
    write_player_street(
        &mut out,
        "TurnConfig",
        &req.turn_bet_sizes.oop,
        req.turn_donk_sizes.as_ref(),
    );
    write_player_street(
        &mut out,
        "RiverConfig",
        &req.river_bet_sizes.oop,
        req.river_donk_sizes.as_ref(),
    );
    write_player_street(&mut out, "FlopConfigIP", &req.flop_bet_sizes.ip, None);
    write_player_street(&mut out, "TurnConfigIP", &req.turn_bet_sizes.ip, None);
    write_player_street(&mut out, "RiverConfigIP", &req.river_bet_sizes.ip, None);

    out
}
