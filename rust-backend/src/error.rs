use std::fmt;

use actix_web::{
    http::{
        header::{ACCEPT, ALLOW},
        StatusCode,
    },
    HttpResponse, ResponseError,
};
use serde::Serialize;

// Variants carrying a String echo the request the way Spring does; see docs/decisions.md.
#[derive(Debug)]
pub enum AppError {
    BadRequest,
    BadId(String),
    InvalidContent,
    Unreadable,
    Unauthorized,
    NotFound,
    MethodNotAllowed { method: String, allow: &'static str },
    TodoLimit,
    TooLarge,
    UnsupportedMediaType(String),
    BadContentType,
    Internal(String),
}

// Field order is the JSON key order: Spring MVC writes detail first.
#[derive(Serialize)]
struct Problem {
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    status: u16,
    title: &'static str,
}

impl AppError {
    // Spring's reason phrases. Not canonical_reason(): Actix says "Payload Too Large" for 413.
    fn title(&self) -> &'static str {
        match self {
            AppError::BadRequest
            | AppError::BadId(_)
            | AppError::InvalidContent
            | AppError::Unreadable => "Bad Request",
            AppError::Unauthorized => "Unauthorized",
            AppError::NotFound => "Not Found",
            AppError::MethodNotAllowed { .. } => "Method Not Allowed",
            AppError::TodoLimit => "Conflict",
            AppError::TooLarge => "Content Too Large",
            AppError::UnsupportedMediaType(_) | AppError::BadContentType => "Unsupported Media Type",
            AppError::Internal(_) => "Internal Server Error",
        }
    }

    fn detail(&self) -> Option<String> {
        match self {
            AppError::BadId(value) => Some(format!("Failed to convert 'id' with value: '{value}'")),
            AppError::InvalidContent => Some("Invalid request content.".into()),
            AppError::Unreadable => Some("Failed to read request".into()),
            AppError::MethodNotAllowed { method, .. } => {
                Some(format!("Method '{method}' is not supported."))
            }
            AppError::TodoLimit => Some("You can have at most 1000 todos.".into()),
            AppError::UnsupportedMediaType(content_type) => {
                Some(format!("Content-Type '{content_type}' is not supported."))
            }
            AppError::BadContentType => Some("Could not parse Content-Type.".into()),
            AppError::BadRequest
            | AppError::Unauthorized
            | AppError::NotFound
            | AppError::TooLarge
            | AppError::Internal(_) => None,
        }
    }
}

// For logs only. The response body never uses this, so Internal's cause can't reach a client.
// {:?} escapes newlines, so text from a request or a cause can't forge extra log lines.
impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Internal(cause) => write!(f, "internal error: {cause:?}"),
            other => match other.detail() {
                Some(detail) => write!(f, "{}: {detail:?}", other.title()),
                None => f.write_str(other.title()),
            },
        }
    }
}

impl ResponseError for AppError {
    fn status_code(&self) -> StatusCode {
        match self {
            AppError::BadRequest
            | AppError::BadId(_)
            | AppError::InvalidContent
            | AppError::Unreadable => StatusCode::BAD_REQUEST,
            AppError::Unauthorized => StatusCode::UNAUTHORIZED,
            AppError::NotFound => StatusCode::NOT_FOUND,
            AppError::MethodNotAllowed { .. } => StatusCode::METHOD_NOT_ALLOWED,
            AppError::TodoLimit => StatusCode::CONFLICT,
            AppError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            AppError::UnsupportedMediaType(_) | AppError::BadContentType => {
                StatusCode::UNSUPPORTED_MEDIA_TYPE
            }
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        if let AppError::Internal(_) = self {
            log::error!("{self}");
        }
        let status = self.status_code();
        let mut response = HttpResponse::build(status);
        // content_type first: .json() only sets application/json when no type is set yet.
        response.content_type("application/problem+json");
        match self {
            AppError::MethodNotAllowed { allow, .. } => {
                response.insert_header((ALLOW, *allow));
            }
            AppError::UnsupportedMediaType(_) | AppError::BadContentType => {
                response.insert_header((ACCEPT, "application/json, application/*+json"));
            }
            _ => {}
        }
        response.json(Problem {
            detail: self.detail(),
            status: status.as_u16(),
            title: self.title(),
        })
    }
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        AppError::Internal(e.to_string())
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

    // Bodies copied from Java's responses (curl, 2026-12-18), key order included.
    #[actix_web::test]
    async fn every_variant_matches_java() {
        let cases = [
            (AppError::BadRequest, 400, r#"{"status":400,"title":"Bad Request"}"#),
            (
                AppError::BadId("abc".into()),
                400,
                r#"{"detail":"Failed to convert 'id' with value: 'abc'","status":400,"title":"Bad Request"}"#,
            ),
            (
                AppError::InvalidContent,
                400,
                r#"{"detail":"Invalid request content.","status":400,"title":"Bad Request"}"#,
            ),
            (
                AppError::Unreadable,
                400,
                r#"{"detail":"Failed to read request","status":400,"title":"Bad Request"}"#,
            ),
            (AppError::Unauthorized, 401, r#"{"status":401,"title":"Unauthorized"}"#),
            (AppError::NotFound, 404, r#"{"status":404,"title":"Not Found"}"#),
            (
                AppError::MethodNotAllowed { method: "PATCH".into(), allow: "DELETE, PUT, GET" },
                405,
                r#"{"detail":"Method 'PATCH' is not supported.","status":405,"title":"Method Not Allowed"}"#,
            ),
            (
                AppError::TodoLimit,
                409,
                r#"{"detail":"You can have at most 1000 todos.","status":409,"title":"Conflict"}"#,
            ),
            (AppError::TooLarge, 413, r#"{"status":413,"title":"Content Too Large"}"#),
            (
                AppError::UnsupportedMediaType("text/plain;charset=UTF-8".into()),
                415,
                r#"{"detail":"Content-Type 'text/plain;charset=UTF-8' is not supported.","status":415,"title":"Unsupported Media Type"}"#,
            ),
            (
                AppError::BadContentType,
                415,
                r#"{"detail":"Could not parse Content-Type.","status":415,"title":"Unsupported Media Type"}"#,
            ),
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

    #[test]
    fn method_not_allowed_sends_allow() {
        let response =
            AppError::MethodNotAllowed { method: "DELETE".into(), allow: "GET, POST" }.error_response();
        assert_eq!(response.headers().get(ALLOW).and_then(|v| v.to_str().ok()), Some("GET, POST"));
    }

    #[test]
    fn unsupported_media_type_sends_accept() {
        let response = AppError::UnsupportedMediaType("text/plain".into()).error_response();
        assert_eq!(
            response.headers().get(ACCEPT).and_then(|v| v.to_str().ok()),
            Some("application/json, application/*+json")
        );
    }

    #[test]
    fn other_errors_send_neither_header() {
        let response = AppError::NotFound.error_response();
        assert!(response.headers().get(ALLOW).is_none());
        assert!(response.headers().get(ACCEPT).is_none());
    }

    #[actix_web::test]
    async fn internal_cause_never_reaches_the_body() {
        let cause = r#"password authentication failed for user "springvue_app""#;
        let (_, _, body) = respond(AppError::Internal(cause.into())).await;
        assert!(!body.contains("springvue_app"), "{body}");
        assert!(!body.contains("password"), "{body}");
    }

    #[actix_web::test]
    async fn database_errors_become_a_bare_500() {
        let error = AppError::from(sqlx::Error::RowNotFound);
        assert!(error.to_string().contains("no rows returned"), "{error}");
        let (status, _, body) = respond(error).await;
        assert_eq!(status, 500);
        assert_eq!(body, r#"{"status":500,"title":"Internal Server Error"}"#);
    }

    #[test]
    fn display_is_for_logs() {
        assert_eq!(AppError::NotFound.to_string(), "Not Found");
        assert_eq!(
            AppError::TodoLimit.to_string(),
            r#"Conflict: "You can have at most 1000 todos.""#
        );
        assert_eq!(
            AppError::Internal("pool timed out".into()).to_string(),
            r#"internal error: "pool timed out""#
        );
    }

    #[test]
    fn request_text_stays_on_one_log_line() {
        let errors = [
            AppError::Internal("bad\nFAKE LOG LINE".into()),
            AppError::BadId("1\nFAKE LOG LINE".into()),
            AppError::UnsupportedMediaType("text/plain\nFAKE LOG LINE".into()),
        ];
        for error in errors {
            let line = error.to_string();
            assert!(!line.contains('\n'), "{line}");
            assert!(line.contains(r"\nFAKE LOG LINE"), "{line}");
        }
    }
}
