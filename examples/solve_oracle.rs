//! Oracle: solve a single spot directly via the library and print the result as
//! JSON. Used by `scripts/automate.py` to diff API results against the engine
//! (the same engine the CLI and GUI use).
//!
//! Args (positional):
//!   1 oop_range  2 ip_range  3 board(concatenated cards, 6/8/10 chars)
//!   4 pot  5 stack  6 flop_bet  7 turn_bet  8 river_bet
//!   9 raise ("none" for empty)  10 turn_donk ("none")  11 river_donk ("none")
//!   12 max_iterations  13 add_allin_threshold  14 force_allin_threshold
//!   15 merging_threshold
//!
//! Bet sizes are applied symmetrically to OOP and IP (matching the scenarios).

use postflop_solver::*;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let oop: Range = a[1].parse().unwrap();
    let ip: Range = a[2].parse().unwrap();

    let cards: Vec<u8> = a[3]
        .as_bytes()
        .chunks(2)
        .map(|c| card_from_str(std::str::from_utf8(c).unwrap()).unwrap())
        .collect();
    let (turn, river, state) = match cards.len() {
        3 => (NOT_DEALT, NOT_DEALT, BoardState::Flop),
        4 => (cards[3], NOT_DEALT, BoardState::Turn),
        5 => (cards[3], cards[4], BoardState::River),
        _ => panic!("board must be 3, 4 or 5 cards"),
    };
    let flop = [cards[0], cards[1], cards[2]];

    let pot: i32 = a[4].parse().unwrap();
    let stack: i32 = a[5].parse().unwrap();
    let raise = if a[9] == "none" { "" } else { a[9].as_str() };
    let fb = BetSizeOptions::try_from((a[6].as_str(), raise)).unwrap();
    let tb = BetSizeOptions::try_from((a[7].as_str(), raise)).unwrap();
    let rb = BetSizeOptions::try_from((a[8].as_str(), raise)).unwrap();
    let tdonk = if a[10] == "none" {
        None
    } else {
        Some(DonkSizeOptions::try_from(a[10].as_str()).unwrap())
    };
    let rdonk = if a[11] == "none" {
        None
    } else {
        Some(DonkSizeOptions::try_from(a[11].as_str()).unwrap())
    };
    let iters: u32 = a[12].parse().unwrap();
    let aat: f64 = a[13].parse().unwrap();
    let fat: f64 = a[14].parse().unwrap();
    let mt: f64 = a[15].parse().unwrap();

    let card_config = CardConfig {
        range: [oop, ip],
        flop,
        turn,
        river,
    };
    let tree_config = TreeConfig {
        initial_state: state,
        starting_pot: pot,
        effective_stack: stack,
        rake_rate: 0.0,
        rake_cap: 0.0,
        flop_bet_sizes: [fb.clone(), fb],
        turn_bet_sizes: [tb.clone(), tb],
        river_bet_sizes: [rb.clone(), rb],
        turn_donk_sizes: tdonk,
        river_donk_sizes: rdonk,
        add_allin_threshold: aat,
        force_allin_threshold: fat,
        merging_threshold: mt,
    };

    let action_tree = ActionTree::new(tree_config).unwrap();
    let mut game = PostFlopGame::with_config(card_config, action_tree).unwrap();
    game.allocate_memory(false);
    let expl = solve(&mut game, iters, pot as f32 * 0.005, false);
    game.cache_normalized_weights();

    let eq0 = compute_average(&game.equity(0), game.normalized_weights(0));
    let ev0 = compute_average(&game.expected_values(0), game.normalized_weights(0));
    let eq1 = compute_average(&game.equity(1), game.normalized_weights(1));
    let ev1 = compute_average(&game.expected_values(1), game.normalized_weights(1));

    let actions = game.available_actions();
    let strat = game.strategy();
    let nh = game.private_cards(0).len();
    let mut sv = Vec::new();
    for (i, act) in actions.iter().enumerate() {
        let avg: f32 = strat[i * nh..(i + 1) * nh].iter().sum::<f32>() / nh as f32;
        sv.push(format!("\"{act:?}\":{avg:.4}"));
    }

    println!(
        "{{\"expl\":{expl:.4},\"oop_eq\":{eq0:.4},\"oop_ev\":{ev0:.2},\"ip_eq\":{eq1:.4},\"ip_ev\":{ev1:.2},\"strategy\":{{{}}}}}",
        sv.join(",")
    );
}
