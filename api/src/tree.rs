//! Action-tree editor endpoints (UI parity with the GUI's TreeEditor).
//!
//! A tree resource lets a client build an action tree from a tree config,
//! navigate it, and edit it (add custom bets, remove nodes/lines). The
//! resulting added/removed lines can then be passed to `POST /api/game/build`
//! to solve the customized tree.

use actix_web::{web, HttpResponse};
use postflop_solver::*;
use uuid::Uuid;

use crate::action_codec::{decode_line, encode_action, encode_line};
use crate::convert::{action_to_string, make_tree_config};
use crate::error::{ApiError, ApiResult};
use crate::models::*;
use crate::state::{lock_ignore_poison, AppState, SharedTree};

fn parse_id(raw: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(raw).map_err(|_| ApiError::BadRequest(format!("invalid id: {raw}")))
}

fn tree_or_404(state: &AppState, raw: &str) -> ApiResult<SharedTree> {
    let id = parse_id(raw)?;
    state
        .get_tree(&id)
        .ok_or_else(|| ApiError::NotFound(format!("tree not found: {raw}")))
}

fn node_info_response(tree_id: String, tree: &ActionTree) -> TreeNodeInfo {
    let available_actions = tree
        .available_actions()
        .iter()
        .enumerate()
        .map(|(index, &a)| TreeActionDto {
            index,
            action: action_to_string(&a),
            token: encode_action(a),
        })
        .collect();
    TreeNodeInfo {
        tree_id,
        is_terminal: tree.is_terminal_node(),
        is_chance: tree.is_chance_node(),
        available_actions,
        total_bet_amount: tree.total_bet_amount(),
    }
}

/// Create an action tree from a tree config.
#[utoipa::path(
    post, path = "/api/tree", tag = "tree",
    request_body = TreeConfigRequest,
    responses(
        (status = 200, description = "Tree created", body = TreeCreatedResponse),
        (status = 400, description = "Invalid config", body = crate::error::ErrorBody),
    )
)]
pub async fn create_tree(
    state: web::Data<AppState>,
    body: web::Json<TreeConfigRequest>,
) -> ApiResult<HttpResponse> {
    let config = make_tree_config(&body)?;
    let tree = ActionTree::new(config)
        .map_err(|e| ApiError::BadRequest(format!("invalid tree config: {e}")))?;
    let id = state.insert_tree(tree);
    Ok(HttpResponse::Ok().json(TreeCreatedResponse {
        tree_id: id.to_string(),
    }))
}

/// Inspect the current tree node.
#[utoipa::path(
    get, path = "/api/tree/{id}/node", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    responses(
        (status = 200, description = "Current node", body = TreeNodeInfo),
        (status = 404, description = "Tree not found", body = crate::error::ErrorBody),
    )
)]
pub async fn tree_node(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = tree_or_404(&state, &raw)?;
    let tree = lock_ignore_poison(&shared);
    Ok(HttpResponse::Ok().json(node_info_response(raw, &tree)))
}

/// Play an action (by index) in the tree.
#[utoipa::path(
    post, path = "/api/tree/{id}/play", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    request_body = PlayRequest,
    responses(
        (status = 200, description = "Resulting node", body = TreeNodeInfo),
        (status = 400, description = "Invalid action index", body = crate::error::ErrorBody),
    )
)]
pub async fn tree_play(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<PlayRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = tree_or_404(&state, &raw)?;
    let mut tree = lock_ignore_poison(&shared);
    let action = *tree.available_actions().get(body.action).ok_or_else(|| {
        ApiError::BadRequest(format!("action index {} out of range", body.action))
    })?;
    tree.play(action)
        .map_err(|e| ApiError::BadRequest(format!("cannot play action: {e}")))?;
    Ok(HttpResponse::Ok().json(node_info_response(raw, &tree)))
}

/// Return to the root of the tree.
#[utoipa::path(
    post, path = "/api/tree/{id}/back-to-root", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    responses((status = 200, description = "Root node", body = TreeNodeInfo))
)]
pub async fn tree_back_to_root(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = tree_or_404(&state, &raw)?;
    let mut tree = lock_ignore_poison(&shared);
    tree.back_to_root();
    Ok(HttpResponse::Ok().json(node_info_response(raw, &tree)))
}

/// Navigate to a node by applying a line of action tokens from the root.
#[utoipa::path(
    post, path = "/api/tree/{id}/history", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    request_body = TreeHistoryRequest,
    responses(
        (status = 200, description = "Resulting node", body = TreeNodeInfo),
        (status = 400, description = "Invalid line", body = crate::error::ErrorBody),
    )
)]
pub async fn tree_apply_history(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<TreeHistoryRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = tree_or_404(&state, &raw)?;
    let line = decode_line(&body.line).map_err(ApiError::BadRequest)?;
    let mut tree = lock_ignore_poison(&shared);
    tree.apply_history(&line)
        .map_err(|e| ApiError::BadRequest(format!("invalid line: {e}")))?;
    Ok(HttpResponse::Ok().json(node_info_response(raw, &tree)))
}

/// Add a custom bet/raise action at the current node.
#[utoipa::path(
    post, path = "/api/tree/{id}/add-bet", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    request_body = AddBetRequest,
    responses(
        (status = 200, description = "Resulting node", body = TreeNodeInfo),
        (status = 400, description = "Cannot add action", body = crate::error::ErrorBody),
    )
)]
pub async fn tree_add_bet(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<AddBetRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = tree_or_404(&state, &raw)?;
    let action = if body.is_raise {
        Action::Raise(body.amount)
    } else {
        Action::Bet(body.amount)
    };
    let mut tree = lock_ignore_poison(&shared);
    tree.add_action(action)
        .map_err(|e| ApiError::BadRequest(format!("cannot add action: {e}")))?;
    Ok(HttpResponse::Ok().json(node_info_response(raw, &tree)))
}

/// Remove the current node (and its subtree) from the tree.
#[utoipa::path(
    post, path = "/api/tree/{id}/remove-node", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    responses(
        (status = 200, description = "Resulting node", body = TreeNodeInfo),
        (status = 400, description = "Cannot remove node", body = crate::error::ErrorBody),
    )
)]
pub async fn tree_remove_node(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = tree_or_404(&state, &raw)?;
    let mut tree = lock_ignore_poison(&shared);
    tree.remove_current_node()
        .map_err(|e| ApiError::BadRequest(format!("cannot remove node: {e}")))?;
    Ok(HttpResponse::Ok().json(node_info_response(raw, &tree)))
}

/// Add an action line to the tree (by explicit token path).
#[utoipa::path(
    post, path = "/api/tree/{id}/add-line", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    request_body = LineRequest,
    responses(
        (status = 200, description = "Updated lines", body = TreeLinesResponse),
        (status = 400, description = "Cannot add line", body = crate::error::ErrorBody),
    )
)]
pub async fn tree_add_line(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<LineRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = tree_or_404(&state, &raw)?;
    let line = decode_line(&body.line).map_err(ApiError::BadRequest)?;
    let mut tree = lock_ignore_poison(&shared);
    tree.add_line(&line)
        .map_err(|e| ApiError::BadRequest(format!("cannot add line: {e}")))?;
    Ok(HttpResponse::Ok().json(lines_response(&tree)))
}

/// Remove an action line from the tree (by explicit token path).
#[utoipa::path(
    post, path = "/api/tree/{id}/remove-line", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    request_body = LineRequest,
    responses(
        (status = 200, description = "Updated lines", body = TreeLinesResponse),
        (status = 400, description = "Cannot remove line", body = crate::error::ErrorBody),
    )
)]
pub async fn tree_remove_line(
    state: web::Data<AppState>,
    path: web::Path<String>,
    body: web::Json<LineRequest>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = tree_or_404(&state, &raw)?;
    let line = decode_line(&body.line).map_err(ApiError::BadRequest)?;
    let mut tree = lock_ignore_poison(&shared);
    tree.remove_line(&line)
        .map_err(|e| ApiError::BadRequest(format!("cannot remove line: {e}")))?;
    Ok(HttpResponse::Ok().json(lines_response(&tree)))
}

fn lines_response(tree: &ActionTree) -> TreeLinesResponse {
    TreeLinesResponse {
        added_lines: tree.added_lines().iter().map(|l| encode_line(l)).collect(),
        removed_lines: tree
            .removed_lines()
            .iter()
            .map(|l| encode_line(l))
            .collect(),
        invalid_terminals: tree
            .invalid_terminals()
            .iter()
            .map(|l| encode_line(l))
            .collect(),
    }
}

/// Get the added/removed lines and invalid terminals. Feed these into
/// `POST /api/game/build` to solve the customized tree.
#[utoipa::path(
    get, path = "/api/tree/{id}/lines", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    responses(
        (status = 200, description = "Tree edit lines", body = TreeLinesResponse),
        (status = 404, description = "Tree not found", body = crate::error::ErrorBody),
    )
)]
pub async fn tree_lines(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let shared = tree_or_404(&state, &raw)?;
    let tree = lock_ignore_poison(&shared);
    Ok(HttpResponse::Ok().json(lines_response(&tree)))
}

/// Delete a tree.
#[utoipa::path(
    delete, path = "/api/tree/{id}", tag = "tree",
    params(("id" = String, Path, description = "Tree id")),
    responses(
        (status = 200, description = "Tree deleted", body = OkResponse),
        (status = 404, description = "Tree not found", body = crate::error::ErrorBody),
    )
)]
pub async fn delete_tree(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> ApiResult<HttpResponse> {
    let raw = path.into_inner();
    let id = parse_id(&raw)?;
    if state.remove_tree(&id) {
        Ok(HttpResponse::Ok().json(OkResponse { ok: true }))
    } else {
        Err(ApiError::NotFound(format!("tree not found: {raw}")))
    }
}
