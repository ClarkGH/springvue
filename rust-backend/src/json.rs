use std::{
    future::{Future, ready},
    pin::Pin,
};

use actix_web::{FromRequest, HttpRequest, dev::Payload, http::header::CONTENT_TYPE, web::Bytes};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::error::AppError;

pub struct ApiJson<T>(pub T);

impl<T: DeserializeOwned + 'static> FromRequest for ApiJson<T> {
    type Error = AppError;
    type Future = Pin<Box<dyn Future<Output = Result<Self, AppError>>>>;

    fn from_request(req: &HttpRequest, payload: &mut Payload) -> Self::Future {
        if let Err(e) = check_content_type(req) {
            return Box::pin(ready(Err(e)));
        }
        let body = Bytes::from_request(req, payload);
        Box::pin(async move {
            let body = body.await.map_err(|_| AppError::Unreadable)?;
            parse(&body).map(ApiJson)
        })
    }
}

// Spring's JSON types
fn check_content_type(req: &HttpRequest) -> Result<(), AppError> {
    let raw = req
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok());
    let Some(content_type) = raw.and_then(crate::spring_content_type) else {
        return Err(crate::unsupported_media_type(req));
    };
    let essence = content_type.split(';').next().unwrap_or_default();
    let subtype = essence.strip_prefix("application/").unwrap_or_default();
    if subtype == "json" || subtype.ends_with("+json") {
        Ok(())
    } else {
        Err(crate::unsupported_media_type(req))
    }
}

// Only JSON object (similar to Jackson reading records)
fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, AppError> {
    let starts_as_object = body
        .iter()
        .find(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
        .is_some_and(|&b| b == b'{');
    if !starts_as_object {
        return Err(AppError::Unreadable);
    }
    match serde_json::from_slice(body) {
        Ok(value) => Ok(value),
        // Jackson keeps the last of duplicate keys; serde's derive refuses them. A Map keeps the last.
        Err(e) if e.to_string().starts_with("duplicate field") => {
            let map: Map<String, Value> = serde_json::from_slice(body).map_err(to_app_error)?;
            serde_json::from_value(Value::Object(map)).map_err(to_app_error)
        }
        Err(e) => Err(to_app_error(e)),
    }
}

// Jackson reads half an emoji ("\ud800") and Java's title check refuses it as invalid content;
// serde can't read it at all.
fn to_app_error(e: serde_json::Error) -> AppError {
    let message = e.to_string();
    // serde_json 1.0.157's two messages for a surrogate without its other half.
    if message.starts_with("lone leading surrogate")
        || message.starts_with("unexpected end of hex escape")
    {
        AppError::InvalidContent
    } else {
        AppError::Unreadable
    }
}

#[cfg(test)]
mod tests {
    use actix_web::{
        App, HttpResponse,
        body::to_bytes,
        http::StatusCode,
        test::{self as web_test, TestRequest},
        web,
    };
    use serde::Deserialize;

    use super::*;

    const UNREADABLE: &str =
        r#"{"detail":"Failed to read request","status":400,"title":"Bad Request"}"#;
    const INVALID: &str =
        r#"{"detail":"Invalid request content.","status":400,"title":"Bad Request"}"#;

    #[derive(Deserialize)]
    struct Probe {
        title: Option<String>,
    }

    async fn echo(body: ApiJson<Probe>) -> HttpResponse {
        HttpResponse::Ok().body(body.0.title.unwrap_or_else(|| "<none>".into()))
    }

    // Every row was sent to Java (2026-12-30) and this is what it answered.
    #[actix_web::test]
    async fn bodies_are_read_like_spring_reads_them() {
        let app = web_test::init_service(App::new().route("/echo", web::post().to(echo))).await;
        let cases: [(&str, Option<&str>, &str, StatusCode, &str); 17] = [
            (
                "object",
                Some("application/json"),
                r#"{"title":"milk"}"#,
                StatusCode::OK,
                "milk",
            ),
            (
                "spaces first",
                Some("application/json"),
                " \n\t{\"title\":\"milk\"}",
                StatusCode::OK,
                "milk",
            ),
            (
                "duplicate key, last wins",
                Some("application/json"),
                r#"{"title":"first","title":"second"}"#,
                StatusCode::OK,
                "second",
            ),
            (
                "unknown field",
                Some("application/json"),
                r#"{"title":"milk","x":1}"#,
                StatusCode::OK,
                "milk",
            ),
            (
                "an emoji",
                Some("application/json"),
                r#"{"title":"\ud83d\ude00"}"#,
                StatusCode::OK,
                "😀",
            ),
            (
                "+json type",
                Some("application/foo+json"),
                r#"{"title":"milk"}"#,
                StatusCode::OK,
                "milk",
            ),
            (
                "array",
                Some("application/json"),
                r#"["milk"]"#,
                StatusCode::BAD_REQUEST,
                UNREADABLE,
            ),
            (
                "null",
                Some("application/json"),
                "null",
                StatusCode::BAD_REQUEST,
                UNREADABLE,
            ),
            (
                "string",
                Some("application/json"),
                r#""milk""#,
                StatusCode::BAD_REQUEST,
                UNREADABLE,
            ),
            (
                "empty",
                Some("application/json"),
                "",
                StatusCode::BAD_REQUEST,
                UNREADABLE,
            ),
            (
                "junk after",
                Some("application/json"),
                r#"{"title":"x"} junk"#,
                StatusCode::BAD_REQUEST,
                UNREADABLE,
            ),
            (
                "wrong type",
                Some("application/json"),
                r#"{"title":true}"#,
                StatusCode::BAD_REQUEST,
                UNREADABLE,
            ),
            (
                "half an emoji",
                Some("application/json"),
                r#"{"title":"\ud800"}"#,
                StatusCode::BAD_REQUEST,
                INVALID,
            ),
            (
                "the other half",
                Some("application/json"),
                r#"{"title":"\udc00"}"#,
                StatusCode::BAD_REQUEST,
                INVALID,
            ),
            (
                "text/json",
                Some("text/json"),
                r#"{"title":"milk"}"#,
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                r#"{"detail":"Content-Type 'text/json;charset=UTF-8' is not supported.","status":415,"title":"Unsupported Media Type"}"#,
            ),
            (
                "no content type",
                None,
                r#"{"title":"milk"}"#,
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                r#"{"detail":"Content-Type 'application/octet-stream' is not supported.","status":415,"title":"Unsupported Media Type"}"#,
            ),
            (
                "JSON with a broken parameter",
                Some("application/json; charset"),
                r#"{"title":"milk"}"#,
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                r#"{"detail":"Could not parse Content-Type.","status":415,"title":"Unsupported Media Type"}"#,
            ),
        ];
        for (name, content_type, body, want_status, want_body) in cases {
            let mut req = TestRequest::post()
                .uri("/echo")
                .set_payload(body.to_owned());
            if let Some(content_type) = content_type {
                req = req.insert_header((CONTENT_TYPE, content_type));
            }
            let response = web_test::call_service(&app, req.to_request()).await;
            assert_eq!(response.status(), want_status, "{name}");
            let bytes = to_bytes(response.into_body()).await.expect("body reads");
            assert_eq!(bytes, want_body, "{name}");
        }
    }
}
