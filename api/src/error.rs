use actix_web::{http::StatusCode, HttpResponse, ResponseError};
use serde::Serialize;
use std::fmt;
use utoipa::ToSchema;

/// Error categories returned by the API.
#[derive(Debug)]
pub enum ApiError {
    /// Invalid user input (bad range string, malformed config, etc.).
    BadRequest(String),
    /// A referenced game or job id does not exist.
    NotFound(String),
    /// The operation is not valid for the current game state.
    Conflict(String),
    /// An unexpected internal failure (e.g. solver panic).
    Internal(String),
}

/// JSON body returned for every error response.
#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    /// Machine-readable error category, e.g. `bad_request`.
    pub error: String,
    /// Human-readable description of what went wrong.
    pub message: String,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::BadRequest(m) => write!(f, "{m}"),
            ApiError::NotFound(m) => write!(f, "{m}"),
            ApiError::Conflict(m) => write!(f, "{m}"),
            ApiError::Internal(m) => write!(f, "{m}"),
        }
    }
}

impl ApiError {
    fn code(&self) -> &'static str {
        match self {
            ApiError::BadRequest(_) => "bad_request",
            ApiError::NotFound(_) => "not_found",
            ApiError::Conflict(_) => "conflict",
            ApiError::Internal(_) => "internal",
        }
    }
}

impl ResponseError for ApiError {
    fn status_code(&self) -> StatusCode {
        match self {
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::Conflict(_) => StatusCode::CONFLICT,
            ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        HttpResponse::build(self.status_code()).json(ErrorBody {
            error: self.code().to_string(),
            message: self.to_string(),
        })
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
