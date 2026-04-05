use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// Application-wide error types.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("sandbox not found: {0}")]
    SandboxNotFound(String),

    #[error("sandbox in invalid state: {current}, expected one of: {expected}")]
    InvalidState { current: String, expected: String },

    #[error("sandbox already exists: {0}")]
    #[allow(dead_code)]
    Conflict(String),

    #[error("bad request: {0}")]
    BadRequest(String),

    #[error("execution error: {0}")]
    ExecutionError(String),

    #[error("file operation error: {0}")]
    FileError(String),

    #[error("interpreter error: {0}")]
    InterpreterError(String),

    #[error("configuration error: {0}")]
    ConfigError(String),

    #[error("timeout: {0}")]
    Timeout(String),

    #[error("internal error: {0}")]
    Internal(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Wire-format error response.
#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub code: String,
    pub message: String,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            AppError::SandboxNotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            AppError::InvalidState { .. } => (StatusCode::CONFLICT, "invalid_state"),
            AppError::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            AppError::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            AppError::ExecutionError(_) => (StatusCode::INTERNAL_SERVER_ERROR, "execution_error"),
            AppError::FileError(_) => (StatusCode::INTERNAL_SERVER_ERROR, "file_error"),
            AppError::InterpreterError(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "interpreter_error")
            }
            AppError::ConfigError(_) => (StatusCode::INTERNAL_SERVER_ERROR, "config_error"),
            AppError::Timeout(_) => (StatusCode::REQUEST_TIMEOUT, "timeout"),
            AppError::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
            AppError::Io(_) => (StatusCode::INTERNAL_SERVER_ERROR, "io_error"),
        };

        let body = ErrorResponse {
            code: code.to_string(),
            message: self.to_string(),
        };

        (status, axum::Json(body)).into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    #[test]
    fn test_sandbox_not_found_status() {
        let err = AppError::SandboxNotFound("abc".to_string());
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn test_invalid_state_status() {
        let err = AppError::InvalidState {
            current: "paused".to_string(),
            expected: "running".to_string(),
        };
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }

    #[test]
    fn test_bad_request_status() {
        let err = AppError::BadRequest("missing field".to_string());
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn test_execution_error_status() {
        let err = AppError::ExecutionError("spawn failed".to_string());
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn test_file_error_status() {
        let err = AppError::FileError("not found".to_string());
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn test_interpreter_error_status() {
        let err = AppError::InterpreterError("python not found".to_string());
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn test_config_error_status() {
        let err = AppError::ConfigError("invalid toml".to_string());
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn test_timeout_status() {
        let err = AppError::Timeout("timed out".to_string());
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    }

    #[test]
    fn test_internal_error_status() {
        let err = AppError::Internal("unknown".to_string());
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn test_io_error_status() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let err = AppError::Io(io_err);
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn test_error_display() {
        let err = AppError::SandboxNotFound("test-id".to_string());
        assert_eq!(err.to_string(), "sandbox not found: test-id");
    }

    #[test]
    fn test_invalid_state_display() {
        let err = AppError::InvalidState {
            current: "paused".to_string(),
            expected: "running".to_string(),
        };
        assert!(err.to_string().contains("paused"));
        assert!(err.to_string().contains("running"));
    }

    #[test]
    fn test_error_response_serialization() {
        let resp = ErrorResponse {
            code: "not_found".to_string(),
            message: "sandbox not found: abc".to_string(),
        };
        let json = serde_json::to_string(&resp).unwrap();
        assert!(json.contains("not_found"));
        assert!(json.contains("sandbox not found"));
    }

    #[test]
    fn test_io_error_conversion() {
        let io_err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "access denied");
        let app_err: AppError = io_err.into();
        assert!(app_err.to_string().contains("access denied"));
    }

    #[test]
    fn test_conflict_status() {
        let err = AppError::Conflict("already exists".to_string());
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }
}
