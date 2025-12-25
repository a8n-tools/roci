//! Common API error types and response helpers.

use actix_web::{HttpResponse, ResponseError};
use serde::Serialize;
use std::fmt;

/// Standard API error response format.
#[derive(Debug, Serialize)]
pub struct ApiError {
    /// Human-readable error message
    pub error: String,
    /// Machine-readable error code
    pub code: String,
    /// Optional additional details
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl ApiError {
    /// Create a new API error.
    pub fn new(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            error: error.into(),
            code: code.into(),
            details: None,
        }
    }

    /// Add details to the error.
    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }

    /// Create a not found error.
    pub fn not_found(resource: &str) -> Self {
        Self::new("NOT_FOUND", format!("{} not found", resource))
    }

    /// Create a bad request error.
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new("BAD_REQUEST", message)
    }

    /// Create a validation error.
    pub fn validation(message: impl Into<String>) -> Self {
        Self::new("VALIDATION_ERROR", message)
    }

    /// Create a conflict error.
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new("CONFLICT", message)
    }

    /// Create an internal server error.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("INTERNAL_ERROR", message)
    }

    /// Create an unauthorized error.
    pub fn unauthorized() -> Self {
        Self::new("UNAUTHORIZED", "Authentication required")
    }

    /// Create a forbidden error.
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new("FORBIDDEN", message)
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.error)
    }
}

impl ResponseError for ApiError {
    fn error_response(&self) -> HttpResponse {
        match self.code.as_str() {
            "NOT_FOUND" => HttpResponse::NotFound().json(self),
            "BAD_REQUEST" | "VALIDATION_ERROR" => HttpResponse::BadRequest().json(self),
            "CONFLICT" => HttpResponse::Conflict().json(self),
            "UNAUTHORIZED" => HttpResponse::Unauthorized().json(self),
            "FORBIDDEN" => HttpResponse::Forbidden().json(self),
            _ => HttpResponse::InternalServerError().json(self),
        }
    }
}

/// Helper trait for converting Results to API responses.
pub trait ApiResult<T> {
    /// Convert to an HTTP response.
    fn to_response(self) -> HttpResponse;
}

impl<T: Serialize> ApiResult<T> for Result<T, ApiError> {
    fn to_response(self) -> HttpResponse {
        match self {
            Ok(data) => HttpResponse::Ok().json(data),
            Err(e) => e.error_response(),
        }
    }
}

/// Success response wrapper for actions that don't return data.
#[derive(Debug, Serialize)]
pub struct SuccessResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl SuccessResponse {
    /// Create a success response.
    pub fn ok() -> Self {
        Self {
            success: true,
            message: None,
        }
    }

    /// Create a success response with a message.
    pub fn with_message(message: impl Into<String>) -> Self {
        Self {
            success: true,
            message: Some(message.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_api_error_serialization() {
        let error = ApiError::not_found("Agent");
        let json = serde_json::to_string(&error).unwrap();
        assert!(json.contains("\"code\":\"NOT_FOUND\""));
        assert!(json.contains("\"error\":\"Agent not found\""));
    }

    #[test]
    fn test_api_error_with_details() {
        let error = ApiError::validation("Invalid input")
            .with_details(serde_json::json!({"field": "name", "reason": "too short"}));
        let json = serde_json::to_string(&error).unwrap();
        assert!(json.contains("\"details\""));
        assert!(json.contains("\"field\":\"name\""));
    }

    #[test]
    fn test_success_response() {
        let response = SuccessResponse::with_message("Agent approved");
        let json = serde_json::to_string(&response).unwrap();
        assert!(json.contains("\"success\":true"));
        assert!(json.contains("\"message\":\"Agent approved\""));
    }
}
