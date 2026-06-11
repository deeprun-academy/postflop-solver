//! Actix-web backend API for the postflop-solver engine.
//!
//! Exposes the operations the GUI performs (configure ranges and bet trees,
//! build a game, solve it, then read strategy/EV/equity) as a REST API with an
//! interactive Swagger UI at `/swagger-ui/`.

mod convert;
mod error;
mod export;
mod handlers;
mod models;
mod state;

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
    )),
    tags(
        (name = "system", description = "Health and diagnostics"),
        (name = "config", description = "Range validation and game building"),
        (name = "solve", description = "Solve jobs and progress"),
        (name = "game", description = "Tree navigation and results"),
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
                .route("/game/{id}/export", web::post().to(handlers::export_node)),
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
