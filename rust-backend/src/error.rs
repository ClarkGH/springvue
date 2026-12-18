use std::fmt;

use actix_web::{http::StatusCode, HttpResponse, ResponseError};
use serde::Serialize;

#[derive(Debug)]
pub enum AppError {
    BadRequest,
    InvalidContent,
    Unreadable,
    Unauthorized,
    NotFound,
    TodoLimit,
    TooLarge,
    Internal(String),
}

#[derive(Serialize)]
struct Problem {
    status: u16,
    title: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<&'static str>,
}

impl AppError {
    // Spring's reason phrases. Not canonical_reason(): Actix says "Payload Too Large" for 413.
    fn title(&self) -> &'static str {
        match self {
            AppError::BadRequest | AppError::InvalidContent | AppError::Unreadable => "Bad Request",
            AppError::Unauthorized => "Unauthorized",
            AppError::NotFound => "Not Found",
            AppError::TodoLimit => "Conflict",
            AppError::TooLarge => "Content Too Large",
            AppError::Internal(_) => "Internal Server Error",
        }
    }

    fn detail(&self) -> Option<&'static str> {
        match self {
            AppError::InvalidContent => Some("Invalid request content."),
            AppError::Unreadable => Some("Failed to read request"),
            AppError::TodoLimit => Some("You can have at most 1000 todos."),
            AppError::BadRequest
            | AppError::Unauthorized
            | AppError::NotFound
            | AppError::TooLarge
            | AppError::Internal(_) => None,
        }
    }
}

// For logs only. The response body never uses this, so Internal's cause can't reach a client.
impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // {:?} escapes newlines, so a cause can't forge extra log lines.
            AppError::Internal(cause) => write!(f, "internal error: {cause:?}"),
            other => match other.detail() {
                Some(detail) => write!(f, "{}: {detail}", other.title()),
                None => f.write_str(other.title()),
            },
        }
    }
}

impl ResponseError for AppError {
    fn status_code(&self) -> StatusCode {
        match self {
            AppError::BadRequest | AppError::InvalidContent | AppError::Unreadable => {
                StatusCode::BAD_REQUEST
            }
            AppError::Unauthorized => StatusCode::UNAUTHORIZED,
            AppError::NotFound => StatusCode::NOT_FOUND,
            AppError::TodoLimit => StatusCode::CONFLICT,
            AppError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        if let AppError::Internal(_) = self {
            log::error!("{self}");
        }
        let status = self.status_code();
        // content_type first: .json() only sets application/json when no type is set yet.
        HttpResponse::build(status)
            .content_type("application/problem+json")
            .json(Problem {
                status: status.as_u16(),
                title: self.title(),
                detail: self.detail(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{body::to_bytes, http::header::CONTENT_TYPE};

    async fn respond(error: AppError) -> (u16, String, String) {
        let response = error.error_response();
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let body = to_bytes(response.into_body()).await.expect("body reads");
        let body = String::from_utf8(body.to_vec()).expect("body is UTF-8");
        (status, content_type, body)
    }

    #[actix_web::test]
    async fn every_variant_matches_java() {
        let cases = [
            (AppError::BadRequest, 400, r#"{"status":400,"title":"Bad Request"}"#),
            (
                AppError::InvalidContent,
                400,
                r#"{"status":400,"title":"Bad Request","detail":"Invalid request content."}"#,
            ),
            (
                AppError::Unreadable,
                400,
                r#"{"status":400,"title":"Bad Request","detail":"Failed to read request"}"#,
            ),
            (AppError::Unauthorized, 401, r#"{"status":401,"title":"Unauthorized"}"#),
            (AppError::NotFound, 404, r#"{"status":404,"title":"Not Found"}"#),
            (
                AppError::TodoLimit,
                409,
                r#"{"status":409,"title":"Conflict","detail":"You can have at most 1000 todos."}"#,
            ),
            (AppError::TooLarge, 413, r#"{"status":413,"title":"Content Too Large"}"#),
            (
                AppError::Internal("x".into()),
                500,
                r#"{"status":500,"title":"Internal Server Error"}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let label = format!("{error:?}");
            let (status, content_type, body) = respond(error).await;
            assert_eq!(status, want_status, "{label}");
            assert_eq!(content_type, "application/problem+json", "{label}");
            assert_eq!(body, want_body, "{label}");
        }
    }

    #[actix_web::test]
    async fn internal_cause_never_reaches_the_body() {
        let cause = r#"password authentication failed for user "springvue_app""#;
        let (_, _, body) = respond(AppError::Internal(cause.into())).await;
        assert!(!body.contains("springvue_app"), "{body}");
        assert!(!body.contains("password"), "{body}");
    }

    #[test]
    fn display_is_for_logs() {
        assert_eq!(AppError::NotFound.to_string(), "Not Found");
        assert_eq!(
            AppError::TodoLimit.to_string(),
            "Conflict: You can have at most 1000 todos."
        );
        assert_eq!(
            AppError::Internal("pool timed out".into()).to_string(),
            r#"internal error: "pool timed out""#
        );
    }

    #[test]
    fn internal_cause_stays_on_one_log_line() {
        let line = AppError::Internal("bad\nFAKE LOG LINE".into()).to_string();
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(line, r#"internal error: "bad\nFAKE LOG LINE""#);
    }
}
