//! Encode/decode a solver [`Action`] to a compact token, matching the encoding
//! used by the wasm-postflop GUI so action lines interoperate with it.
//!
//! Tokens: `F` fold, `X` check, `C` call, `B<amt>` bet, `R<amt>` raise,
//! `A<amt>` all-in. A "line" is an ordered list of these tokens from the root.

use postflop_solver::Action;

/// Encode an action to its token (e.g. `Action::Bet(120)` -> `"B120"`).
pub fn encode_action(action: Action) -> String {
    match action {
        Action::Fold => "F".to_string(),
        Action::Check => "X".to_string(),
        Action::Call => "C".to_string(),
        Action::Bet(amount) => format!("B{amount}"),
        Action::Raise(amount) => format!("R{amount}"),
        Action::AllIn(amount) => format!("A{amount}"),
        // `None` and `Chance` are never part of an editable betting line.
        _ => "?".to_string(),
    }
}

/// Decode a token back to an [`Action`]. Returns `Err` on a malformed token.
pub fn decode_action(token: &str) -> Result<Action, String> {
    match token {
        "F" => Ok(Action::Fold),
        "X" => Ok(Action::Check),
        "C" => Ok(Action::Call),
        _ => {
            let mut chars = token.chars();
            let first = chars
                .next()
                .ok_or_else(|| "empty action token".to_string())?;
            let amount: i32 = chars
                .as_str()
                .parse()
                .map_err(|_| format!("invalid amount in action token '{token}'"))?;
            match first {
                'B' => Ok(Action::Bet(amount)),
                'R' => Ok(Action::Raise(amount)),
                'A' => Ok(Action::AllIn(amount)),
                _ => Err(format!("unknown action token '{token}'")),
            }
        }
    }
}

/// Decode a line (list of tokens) into a vector of actions.
pub fn decode_line(tokens: &[String]) -> Result<Vec<Action>, String> {
    tokens.iter().map(|t| decode_action(t)).collect()
}

/// Encode a line of actions into a list of tokens.
pub fn encode_line(line: &[Action]) -> Vec<String> {
    line.iter().map(|&a| encode_action(a)).collect()
}
