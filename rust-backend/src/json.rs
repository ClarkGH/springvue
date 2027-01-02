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
    let Some(content_type) = raw.and_then(spring_content_type) else {
        return Err(unsupported_media_type(req));
    };
    let essence = content_type.split(';').next().unwrap_or_default();
    let subtype = essence.strip_prefix("application/").unwrap_or_default();
    if subtype == "json" || subtype.ends_with("+json") {
        Ok(())
    } else {
        Err(unsupported_media_type(req))
    }
}

// Only JSON object (similar to Jackson reading records)
fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, AppError> {
    // Jackson skips a UTF-8 byte order mark; serde refuses it.
    let body = body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(body);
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

fn unsupported_media_type(req: &HttpRequest) -> AppError {
    let Some(header) = req.headers().get(CONTENT_TYPE) else {
        return AppError::UnsupportedMediaType("application/octet-stream".into());
    };
    let Ok(raw) = header.to_str() else {
        return AppError::BadContentType;
    };
    if raw.trim().is_empty() {
        return AppError::UnsupportedMediaType("application/octet-stream".into());
    }
    match spring_content_type(raw) {
        Some(content_type) => AppError::UnsupportedMediaType(content_type),
        None => AppError::BadContentType,
    }
}

// Rebuilds how Spring echoes a rejected Content-Type; rules from curl probes, see docs/rust.md#errors.
fn spring_content_type(raw: &str) -> Option<String> {
    let mut parts = split_outside_quotes(raw.trim()).into_iter();
    let (kind, subtype) = parts.next()?.trim().split_once('/')?;
    if !is_token(kind) || !is_token(subtype) {
        return None;
    }
    let mut out = format!("{kind}/{subtype}").to_ascii_lowercase();
    let mut has_charset = false;
    for param in parts.map(str::trim).filter(|p| !p.is_empty()) {
        let (key, value) = param.split_once('=')?;
        let (key, value) = (key.trim(), value.trim());
        if !is_token(key) || !(is_token(value) || is_quoted(value)) {
            return None;
        }
        has_charset |= key.eq_ignore_ascii_case("charset");
        out.push_str(&format!(";{key}={value}"));
    }
    if !has_charset {
        out.push_str(";charset=UTF-8");
    }
    Some(out)
}

fn split_outside_quotes(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    for (i, c) in raw.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => {
                parts.push(&raw[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&raw[start..]);
    parts
}

// RFC 9110 token characters.
fn is_token(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
}

fn is_quoted(s: &str) -> bool {
    s.len() >= 2 && s.starts_with('"') && s.ends_with('"') && !s[1..s.len() - 1].contains('"')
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

    // Every row is a real Content-Type sent to Java (2026-12-18) and the type its 415 echoed.
    #[test]
    fn content_types_match_spring() {
        let cases = [
            ("text/plain", Some("text/plain;charset=UTF-8")),
            ("TEXT/PLAIN", Some("text/plain;charset=UTF-8")),
            ("  text/plain  ", Some("text/plain;charset=UTF-8")),
            ("text/plain;", Some("text/plain;charset=UTF-8")),
            ("text/plain; charset=ISO-8859-1", Some("text/plain;charset=ISO-8859-1")),
            ("text/plain;charset=utf-8", Some("text/plain;charset=utf-8")),
            ("Text/Plain; Charset=Latin1", Some("text/plain;Charset=Latin1")),
            ("text/plain; CHARSET=utf-8", Some("text/plain;CHARSET=utf-8")),
            ("application/xml", Some("application/xml;charset=UTF-8")),
            (
                "multipart/form-data; boundary=abc",
                Some("multipart/form-data;boundary=abc;charset=UTF-8"),
            ),
            ("text/html; charset=utf-8; q=1", Some("text/html;charset=utf-8;q=1")),
            ("text/plain;;a=b", Some("text/plain;a=b;charset=UTF-8")),
            ("text/plain; a = b", Some("text/plain;a=b;charset=UTF-8")),
            (r#"text/plain; a="q;x""#, Some(r#"text/plain;a="q;x";charset=UTF-8"#)),
            ("*/*", Some("*/*;charset=UTF-8")),
            ("text/*", Some("text/*;charset=UTF-8")),
            ("garbage", None),
            ("text/", None),
            ("/plain", None),
            ("text/plain/x", None),
            ("te xt/plain", None),
            ("text/plain; charset", None),
            ("text/plain; a=", None),
            ("text/plain; =b", None),
            ("text/plain; a=b c", None),
            (r#"text/plain; a="unterminated"#, None),
        ];
        for (raw, want) in cases {
            assert_eq!(spring_content_type(raw).as_deref(), want, "{raw:?}");
        }
    }

    fn request_with_content_type(value: Option<&[u8]>) -> HttpRequest {
        let mut req = web_test::TestRequest::default();
        if let Some(value) = value {
            let header = actix_web::http::header::HeaderValue::from_bytes(value)
                .expect("test header is valid");
            req = req.insert_header((CONTENT_TYPE, header));
        }
        req.to_http_request()
    }

    #[test]
    fn missing_or_empty_content_type_is_octet_stream() {
        for value in [None, Some(&b""[..]), Some(&b"   "[..])] {
            let err = unsupported_media_type(&request_with_content_type(value));
            assert_eq!(
                err.to_string(),
                r#"Unsupported Media Type: "Content-Type 'application/octet-stream' is not supported.""#
            );
        }
    }

    #[test]
    fn non_ascii_content_type_cannot_be_parsed() {
        let err = unsupported_media_type(&request_with_content_type(Some("text/pléin".as_bytes())));
        assert!(matches!(err, AppError::BadContentType), "{err:?}");
    }
}
