//! Request and response data-transfer objects exposed by the HTTP API.
//!
//! Inputs mirror the strings accepted by the solver library (range strings,
//! bet-size strings, card strings) so the API surface matches what the GUI lets
//! a user enter.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

/// A single range string, e.g. `"66+,A8s+,KQo"`.
#[derive(Debug, Deserialize, ToSchema)]
pub struct RangeRequest {
    /// Range in the standard solver string format.
    #[schema(example = "66+,A8s+,A5s-A4s,AJo+,KQo")]
    pub range: String,
}

/// Result of validating a range string.
#[derive(Debug, Serialize, ToSchema)]
pub struct RangeValidation {
    /// Whether the range string parsed successfully.
    pub valid: bool,
    /// Total number of weighted hand combinations in the range.
    pub combos: f32,
}

// ---------------------------------------------------------------------------
// Bet sizes
// ---------------------------------------------------------------------------

/// Bet and raise size options for one player on one street.
///
/// Strings use the solver format, e.g. bet `"60%, e, a"` and raise `"2.5x"`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BetSizesDto {
    /// Bet size options (comma-separated).
    #[schema(example = "60%, e, a")]
    pub bet: String,
    /// Raise size options (comma-separated). Empty string means no raise sizes.
    #[serde(default)]
    #[schema(example = "2.5x")]
    pub raise: String,
}

/// Bet sizes for both players on one street.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StreetBetSizes {
    /// Out-of-position player's bet sizes.
    pub oop: BetSizesDto,
    /// In-position player's bet sizes.
    pub ip: BetSizesDto,
}

// ---------------------------------------------------------------------------
// Build game
// ---------------------------------------------------------------------------

fn default_add_allin_threshold() -> f64 {
    1.5
}
fn default_force_allin_threshold() -> f64 {
    0.15
}
fn default_merging_threshold() -> f64 {
    0.1
}

/// Full configuration to build a game tree. Combines card and tree settings.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BuildGameRequest {
    /// OOP player range string.
    #[schema(example = "66+,A8s+,A5s-A4s,AJo+,K9s+,KQo,QTs+,JTs")]
    pub oop_range: String,
    /// IP player range string.
    #[schema(example = "QQ-22,AQs-A2s,ATo+,K5s+,KJo+,Q8s+,J8s+")]
    pub ip_range: String,
    /// Flop cards as a 6-character string, e.g. `"Td9d6h"`.
    #[schema(example = "Td9d6h")]
    pub flop: String,
    /// Optional turn card, e.g. `"Qc"`. Null if not dealt.
    #[serde(default)]
    #[schema(example = "Qc")]
    pub turn: Option<String>,
    /// Optional river card, e.g. `"7s"`. Null if not dealt.
    #[serde(default)]
    pub river: Option<String>,

    /// Starting pot size. Must be greater than 0.
    #[schema(example = 200)]
    pub starting_pot: i32,
    /// Effective stack size. Must be greater than 0.
    #[schema(example = 900)]
    pub effective_stack: i32,
    /// Rake rate between 0.0 and 1.0.
    #[serde(default)]
    pub rake_rate: f64,
    /// Rake cap (non-negative).
    #[serde(default)]
    pub rake_cap: f64,

    /// Flop bet sizes for both players.
    pub flop_bet_sizes: StreetBetSizes,
    /// Turn bet sizes for both players.
    pub turn_bet_sizes: StreetBetSizes,
    /// River bet sizes for both players.
    pub river_bet_sizes: StreetBetSizes,
    /// Optional turn donk size string, e.g. `"50%"`.
    #[serde(default)]
    pub turn_donk_sizes: Option<String>,
    /// Optional river donk size string, e.g. `"50%"`.
    #[serde(default)]
    pub river_donk_sizes: Option<String>,

    /// Add an all-in action when max bet size <= this multiple of the pot.
    #[serde(default = "default_add_allin_threshold")]
    pub add_allin_threshold: f64,
    /// Force all-in when SPR after a call <= this value.
    #[serde(default = "default_force_allin_threshold")]
    pub force_allin_threshold: f64,
    /// Merge close bet sizes within this threshold.
    #[serde(default = "default_merging_threshold")]
    pub merging_threshold: f64,

    /// Manual tree edits: extra action lines to add, each a list of action
    /// tokens (`F`/`X`/`C`/`B<amt>`/`R<amt>`/`A<amt>`). Usually produced by the
    /// tree editor endpoints.
    #[serde(default)]
    pub added_lines: Vec<Vec<String>>,
    /// Manual tree edits: action lines to remove (same token format).
    #[serde(default)]
    pub removed_lines: Vec<Vec<String>>,
}

/// Result of building a game tree.
#[derive(Debug, Serialize, ToSchema)]
pub struct BuildGameResponse {
    /// Identifier used in subsequent solve/query calls.
    pub game_id: String,
    /// Memory required without compression, in bytes.
    pub memory_usage_bytes: u64,
    /// Memory required with 16-bit compression, in bytes.
    pub memory_usage_compressed_bytes: u64,
    /// Number of OOP private hands.
    pub oop_num_hands: usize,
    /// Number of IP private hands.
    pub ip_num_hands: usize,
}

// ---------------------------------------------------------------------------
// Solve
// ---------------------------------------------------------------------------

fn default_max_iterations() -> u32 {
    1000
}

/// Parameters for starting a solve run.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SolveRequest {
    /// Maximum number of CFR iterations.
    #[serde(default = "default_max_iterations")]
    #[schema(example = 1000)]
    pub max_iterations: u32,
    /// Target exploitability to stop early. Defaults to 0.5% of the starting pot.
    #[serde(default)]
    pub target_exploitability: Option<f32>,
    /// Allocate memory with 16-bit compression to use less RAM.
    #[serde(default)]
    pub compression: bool,
}

/// Response when a solve job is accepted.
#[derive(Debug, Serialize, ToSchema)]
pub struct SolveAccepted {
    /// Identifier to poll for solve progress.
    pub job_id: String,
    /// The game being solved.
    pub game_id: String,
}

/// Current status of a solve job.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct JobStatus {
    pub job_id: String,
    pub game_id: String,
    /// One of `running`, `completed`, `failed`.
    pub state: String,
    pub current_iteration: u32,
    pub max_iterations: u32,
    /// Latest measured exploitability (chips).
    pub exploitability: f32,
    pub target_exploitability: f32,
    /// Error message if the job failed.
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// Navigation & results
// ---------------------------------------------------------------------------

/// A single available action at the current node.
#[derive(Debug, Serialize, ToSchema)]
pub struct ActionDto {
    /// Index to pass to the play endpoint.
    pub index: usize,
    /// Human-readable action, e.g. `"Bet(120)"`.
    pub action: String,
}

/// State of the current node in the game tree.
#[derive(Debug, Serialize, ToSchema)]
pub struct NodeInfo {
    pub game_id: String,
    pub is_terminal: bool,
    pub is_chance: bool,
    /// 0 = OOP, 1 = IP. Null at chance or terminal nodes.
    pub current_player: Option<usize>,
    /// Current board cards, e.g. `["Td","9d","6h","Qc"]`.
    pub board: Vec<String>,
    /// Actions available at this node (empty at chance/terminal nodes).
    pub available_actions: Vec<ActionDto>,
    /// Cards that can be dealt at a chance node, e.g. `["7s"]`.
    pub possible_cards: Vec<String>,
    /// Action history from the root to this node.
    pub history: Vec<usize>,
    /// Total chips each player has put in so far [OOP, IP].
    pub total_bet_amount: [i32; 2],
    /// Pot size from each player's perspective [OOP, IP].
    pub pot: [i32; 2],
}

/// Request to play an action (or deal a card at a chance node).
#[derive(Debug, Deserialize, ToSchema)]
pub struct PlayRequest {
    /// At a normal node: index into available actions. At a chance node: card id (0-51).
    pub action: usize,
}

/// Request to set the full action history from the root.
#[derive(Debug, Deserialize, ToSchema)]
pub struct HistoryRequest {
    pub history: Vec<usize>,
}

/// Strategy at the current node, action-major.
#[derive(Debug, Serialize, ToSchema)]
pub struct StrategyResponse {
    /// Player to act (0 = OOP, 1 = IP).
    pub player: usize,
    /// Action labels in order.
    pub actions: Vec<String>,
    /// Private hands of the acting player, e.g. `["KsJs", ...]`.
    pub hands: Vec<String>,
    /// Probabilities, length = actions.len() * hands.len().
    /// `strategy[a * hands.len() + h]` is the weight of action `a` for hand `h`.
    pub strategy: Vec<f32>,
}

/// Equity and EV results for a player at the current node.
#[derive(Debug, Serialize, ToSchema)]
pub struct ResultsResponse {
    /// Player perspective (0 = OOP, 1 = IP).
    pub player: usize,
    /// Private hands of the player.
    pub hands: Vec<String>,
    /// Per-hand equity (0.0 - 1.0).
    pub equity: Vec<f32>,
    /// Per-hand expected value (chips).
    pub ev: Vec<f32>,
    /// Normalized per-hand weights.
    pub weights: Vec<f32>,
    /// Range-weighted average equity.
    pub average_equity: f32,
    /// Range-weighted average EV.
    pub average_ev: f32,
}

/// Simple acknowledgement response.
#[derive(Debug, Serialize, ToSchema)]
pub struct OkResponse {
    pub ok: bool,
}

/// Request to export the current node to a local file.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ExportRequest {
    /// Optional output file name. Defaults to a name derived from the board,
    /// player and line. A `.csv` extension is added if missing.
    #[serde(default)]
    pub filename: Option<String>,
}

/// Result of an export, pointing at the file written on local disk.
#[derive(Debug, Serialize, ToSchema)]
pub struct ExportResponse {
    /// Absolute path of the written file.
    pub path: String,
    /// File name only.
    pub filename: String,
    /// Output format (currently always `csv`).
    pub format: String,
    /// Number of hand rows written.
    pub rows: usize,
}

// ---------------------------------------------------------------------------
// Tree editor (UI parity)
// ---------------------------------------------------------------------------

/// Tree-only configuration for the action-tree editor (no ranges/cards).
#[derive(Debug, Deserialize, ToSchema)]
pub struct TreeConfigRequest {
    /// Street where action starts: `flop`, `turn`, or `river`.
    #[schema(example = "turn")]
    pub initial_state: String,
    pub starting_pot: i32,
    pub effective_stack: i32,
    #[serde(default)]
    pub rake_rate: f64,
    #[serde(default)]
    pub rake_cap: f64,
    pub flop_bet_sizes: StreetBetSizes,
    pub turn_bet_sizes: StreetBetSizes,
    pub river_bet_sizes: StreetBetSizes,
    #[serde(default)]
    pub turn_donk_sizes: Option<String>,
    #[serde(default)]
    pub river_donk_sizes: Option<String>,
    #[serde(default = "default_add_allin_threshold")]
    pub add_allin_threshold: f64,
    #[serde(default = "default_force_allin_threshold")]
    pub force_allin_threshold: f64,
    #[serde(default = "default_merging_threshold")]
    pub merging_threshold: f64,
}

/// Response when a tree is created.
#[derive(Debug, Serialize, ToSchema)]
pub struct TreeCreatedResponse {
    pub tree_id: String,
}

/// A single available action at a tree node, with both a label and a token.
#[derive(Debug, Serialize, ToSchema)]
pub struct TreeActionDto {
    pub index: usize,
    /// Human-readable label, e.g. `"Bet(120)"`.
    pub action: String,
    /// Compact token used in lines, e.g. `"B120"`.
    pub token: String,
}

/// State of a node in the action tree.
#[derive(Debug, Serialize, ToSchema)]
pub struct TreeNodeInfo {
    pub tree_id: String,
    pub is_terminal: bool,
    pub is_chance: bool,
    pub available_actions: Vec<TreeActionDto>,
    /// Total chips each player has put in so far [OOP, IP].
    pub total_bet_amount: [i32; 2],
}

/// Add a custom bet/raise action at the current tree node.
#[derive(Debug, Deserialize, ToSchema)]
pub struct AddBetRequest {
    /// Bet/raise amount in chips.
    pub amount: i32,
    /// True to add a raise, false to add a bet.
    #[serde(default)]
    pub is_raise: bool,
}

/// A line: an ordered list of action tokens from the root.
#[derive(Debug, Deserialize, ToSchema)]
pub struct LineRequest {
    /// Action tokens, e.g. `["X", "B120"]`.
    pub line: Vec<String>,
}

/// Navigate the tree by applying a line of action tokens from the root.
#[derive(Debug, Deserialize, ToSchema)]
pub struct TreeHistoryRequest {
    /// Action tokens from the root, e.g. `["X", "B120"]`. Empty = root.
    #[serde(default)]
    pub line: Vec<String>,
}

/// Lines that have been manually added/removed, plus invalid terminals.
#[derive(Debug, Serialize, ToSchema)]
pub struct TreeLinesResponse {
    pub added_lines: Vec<Vec<String>>,
    pub removed_lines: Vec<Vec<String>>,
    pub invalid_terminals: Vec<Vec<String>>,
}

// ---------------------------------------------------------------------------
// Chance / board report (UI parity)
// ---------------------------------------------------------------------------

/// Request for a chance report at the current chance node.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ChanceReportRequest {
    /// Optional actions (by index) to play after each dealt card before
    /// measuring. Empty measures the node immediately after the card is dealt.
    #[serde(default)]
    pub append: Vec<usize>,
}

/// Per-card aggregate report at a chance node.
#[derive(Debug, Serialize, ToSchema)]
pub struct ChanceReportEntry {
    /// Card string, e.g. `"7s"`.
    pub card: String,
    /// `empty` if either player has no combos left, else `not_empty`.
    pub status: String,
    /// Remaining combos [OOP, IP].
    pub combos: [f64; 2],
    /// Range-weighted average equity [OOP, IP].
    pub equity: [f64; 2],
    /// Range-weighted average EV in chips [OOP, IP].
    pub ev: [f64; 2],
    /// Equity realization (EV / (pot * equity)) [OOP, IP].
    pub eqr: [f64; 2],
    /// Average strategy frequency per action for the player to act after the
    /// card (length = number of actions; empty if not applicable).
    pub strategy: Vec<f64>,
}

/// Full chance report across all dealable cards.
#[derive(Debug, Serialize, ToSchema)]
pub struct ChanceReportResponse {
    /// Action labels for the strategy frequencies in each entry.
    pub actions: Vec<String>,
    /// One entry per dealable card.
    pub cards: Vec<ChanceReportEntry>,
}
