//! Actix-web backend API for the postflop-solver engine.
//!
//! Exposes the operations the GUI performs (configure ranges and bet trees,
//! build a game, solve it, then read strategy/EV/equity) as a REST API with an
//! interactive Swagger UI at `/swagger-ui/`.

mod action_codec;
mod convert;
mod error;
mod export;
mod handlers;
mod models;
mod pio;
mod state;
mod tree;

use actix_cors::Cors;
use actix_web::{web, App, HttpServer};
use std::path::PathBuf;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use state::AppState;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Postflop Solver API",
        version = "0.1.0",
        description = "REST API that replicates the postflop-solver GUI workflow."
    ),
    paths(
        handlers::health,
        handlers::validate_range,
        handlers::build_game,
        handlers::delete_game,
        handlers::solve_game,
        handlers::job_status,
        handlers::delete_job,
        handlers::node_info,
        handlers::play_action,
        handlers::apply_history,
        handlers::back_to_root,
        handlers::strategy,
        handlers::results,
        handlers::export_node,
        handlers::chance_report,
        handlers::export_pio,
        tree::create_tree,
        tree::tree_node,
        tree::tree_play,
        tree::tree_back_to_root,
        tree::tree_apply_history,
        tree::tree_add_bet,
        tree::tree_remove_node,
        tree::tree_add_line,
        tree::tree_remove_line,
        tree::tree_lines,
        tree::delete_tree,
    ),
    components(schemas(
        error::ErrorBody,
        models::OkResponse,
        models::RangeRequest,
        models::RangeValidation,
        models::BetSizesDto,
        models::StreetBetSizes,
        models::BuildGameRequest,
        models::BuildGameResponse,
        models::SolveRequest,
        models::SolveAccepted,
        models::JobStatus,
        models::ActionDto,
        models::NodeInfo,
        models::PlayRequest,
        models::HistoryRequest,
        models::StrategyResponse,
        models::ResultsResponse,
        models::ExportRequest,
        models::ExportResponse,
        models::TreeConfigRequest,
        models::TreeCreatedResponse,
        models::TreeActionDto,
        models::TreeNodeInfo,
        models::AddBetRequest,
        models::LineRequest,
        models::TreeHistoryRequest,
        models::TreeLinesResponse,
        models::ChanceReportRequest,
        models::ChanceReportEntry,
        models::ChanceReportResponse,
    )),
    tags(
        (name = "system", description = "Health and diagnostics"),
        (name = "config", description = "Range validation and game building"),
        (name = "solve", description = "Solve jobs and progress"),
        (name = "game", description = "Tree navigation and results"),
        (name = "tree", description = "Action-tree editor (UI parity)"),
        (name = "pio", description = "PioSOLVER config import/export"),
    )
)]
struct ApiDoc;

fn configure(cfg: &mut web::ServiceConfig) {
    cfg.route("/health", web::get().to(handlers::health))
        .service(
            web::scope("/api")
                .route("/range/validate", web::post().to(handlers::validate_range))
                .route("/game/build", web::post().to(handlers::build_game))
                .route("/game/{id}", web::delete().to(handlers::delete_game))
                .route("/game/{id}/solve", web::post().to(handlers::solve_game))
                .route("/jobs/{id}", web::get().to(handlers::job_status))
                .route("/jobs/{id}", web::delete().to(handlers::delete_job))
                .route("/game/{id}/node", web::get().to(handlers::node_info))
                .route("/game/{id}/play", web::post().to(handlers::play_action))
                .route(
                    "/game/{id}/history",
                    web::post().to(handlers::apply_history),
                )
                .route(
                    "/game/{id}/back-to-root",
                    web::post().to(handlers::back_to_root),
                )
                .route("/game/{id}/strategy", web::get().to(handlers::strategy))
                .route("/game/{id}/results", web::get().to(handlers::results))
                .route("/game/{id}/export", web::post().to(handlers::export_node))
                .route(
                    "/game/{id}/export-pio",
                    web::post().to(handlers::export_pio),
                )
                .route(
                    "/game/{id}/chance-report",
                    web::post().to(handlers::chance_report),
                )
                .route("/tree", web::post().to(tree::create_tree))
                .route("/tree/{id}", web::delete().to(tree::delete_tree))
                .route("/tree/{id}/node", web::get().to(tree::tree_node))
                .route("/tree/{id}/play", web::post().to(tree::tree_play))
                .route(
                    "/tree/{id}/back-to-root",
                    web::post().to(tree::tree_back_to_root),
                )
                .route(
                    "/tree/{id}/history",
                    web::post().to(tree::tree_apply_history),
                )
                .route("/tree/{id}/add-bet", web::post().to(tree::tree_add_bet))
                .route(
                    "/tree/{id}/remove-node",
                    web::post().to(tree::tree_remove_node),
                )
                .route("/tree/{id}/add-line", web::post().to(tree::tree_add_line))
                .route(
                    "/tree/{id}/remove-line",
                    web::post().to(tree::tree_remove_line),
                )
                .route("/tree/{id}/lines", web::get().to(tree::tree_lines)),
        );
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let host = std::env::var("API_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = std::env::var("API_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let output_dir =
        PathBuf::from(std::env::var("API_OUTPUT_DIR").unwrap_or_else(|_| "output".to_string()));
    std::fs::create_dir_all(&output_dir).ok();

    let app_state = web::Data::new(AppState::new(output_dir));

    log::info!("Starting Postflop Solver API on http://{host}:{port}");
    log::info!("Swagger UI available at http://{host}:{port}/swagger-ui/");

    let openapi = ApiDoc::openapi();

    HttpServer::new(move || {
        let cors = Cors::default()
            .allow_any_origin()
            .allow_any_method()
            .allow_any_header();

        App::new()
            .app_data(app_state.clone())
            .wrap(cors)
            .wrap(actix_web::middleware::Logger::default())
            .configure(configure)
            .service(
                SwaggerUi::new("/swagger-ui/{_:.*}").url("/api-docs/openapi.json", openapi.clone()),
            )
    })
    .bind((host, port))?
    .run()
    .await
}
