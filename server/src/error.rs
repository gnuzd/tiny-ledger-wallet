// nexxo-fp: ffe23062
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Invalid(String),
    #[error("sign in to continue")]
    Unauthenticated,
    #[error("not allowed")]
    Forbidden,
    #[error("{0} not found")]
    NotFound(String),
    /// Carries the formatted balance, e.g. "12.50 USD".
    #[error("balance is {0}")]
    InsufficientFunds(String),
    #[error("idempotency key was already used with a different request")]
    IdempotencyConflict,
    #[error("this payment link is no longer open")]
    LinkNotOpen,
    #[error("too many attempts, try again shortly")]
    RateLimited(u64),
    #[error("card payments are not configured on this deployment")]
    StripeNotConfigured,
    #[error("webhook is not configured on this deployment")]
    WebhookDisabled,
    #[error("{0}")]
    Internal(String),
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        Self::Internal(format!("database: {e}"))
    }
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        Self::Internal(format!("http client: {e}"))
    }
}

impl AppError {
    fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "invalid_request",
            Self::Unauthenticated => "unauthenticated",
            Self::Forbidden => "forbidden",
            Self::NotFound(_) => "not_found",
            Self::InsufficientFunds(_) => "insufficient_funds",
            Self::IdempotencyConflict => "idempotency_conflict",
            Self::LinkNotOpen => "link_not_open",
            Self::RateLimited(_) => "rate_limited",
            Self::StripeNotConfigured => "stripe_not_configured",
            Self::WebhookDisabled => "not_found",
            Self::Internal(_) => "internal",
        }
    }

    fn status(&self) -> StatusCode {
        match self {
            Self::Invalid(_) => StatusCode::BAD_REQUEST,
            Self::Unauthenticated => StatusCode::UNAUTHORIZED,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound(_) | Self::WebhookDisabled => StatusCode::NOT_FOUND,
            Self::InsufficientFunds(_) | Self::IdempotencyConflict | Self::LinkNotOpen => {
                StatusCode::CONFLICT
            }
            Self::RateLimited(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::StripeNotConfigured => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        if let Self::Internal(detail) = &self {
            tracing::error!(detail, "internal error");
        }
        let message = match &self {
            Self::Internal(_) => "something went wrong on our side".to_string(),
            other => other.to_string(),
        };
        let mut res = (
            self.status(),
            Json(json!({ "error": { "code": self.code(), "message": message } })),
        )
            .into_response();
        if let Self::RateLimited(seconds) = self {
            res.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                seconds
                    .to_string()
                    .parse()
                    .expect("integer is a header value"),
            );
        }
        res
    }
}

pub type AppResult<T> = Result<T, AppError>;
