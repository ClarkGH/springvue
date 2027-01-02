use actix_web::{
    Error, ResponseError,
    body::{BoxBody, MessageBody},
    dev::{ServiceRequest, ServiceResponse},
    http::Method,
    middleware::Next,
};

use crate::error::AppError;

// Spring Security's StrictHttpFirewall (7.2.1), path and method rules only; see docs/rust.md#errors.
// Checked against the raw path, lowercased, so "%3B" and "%3b" both match.
const RAW_BLOCKLIST: [&str; 11] = [
    ";", "%3b", "%2f", "//", "\\", "%5c", "%25", "%2e", "%00", "%0a", "%0d",
];
// Checked against the decoded path.
const DECODED_BLOCKLIST: [&str; 9] = [
    ";", "//", "\\", "%", "\0", "\n", "\r", "\u{2028}", "\u{2029}",
];

// After the size check and before auth, like Java: a refused path never looks the user up.
pub async fn reject_paths(
    req: ServiceRequest,
    next: Next<impl MessageBody + 'static>,
) -> Result<ServiceResponse<BoxBody>, Error> {
    // Tomcat refuses TRACE itself, before any filter, token or not.
    if req.method() == Method::TRACE {
        let error = AppError::MethodNotAllowed {
            method: "TRACE".into(),
            allow: "DELETE, GET, HEAD, OPTIONS, POST, PUT",
        };
        return Ok(req.into_response(error.error_response()));
    }
    let raw = req.uri().path();
    let refused = !allowed_method(req.method())
        || rejects_raw(raw)
        || percent_decode(raw).is_none_or(|decoded| rejects_decoded(&decoded));
    if refused {
        return Ok(req.into_response(AppError::BadRequest.error_response()));
    }
    next.call(req)
        .await
        .map(ServiceResponse::map_into_boxed_body)
}

// Spring's seven. TRACE never gets here.
fn allowed_method(method: &Method) -> bool {
    [
        Method::DELETE,
        Method::GET,
        Method::HEAD,
        Method::OPTIONS,
        Method::PATCH,
        Method::POST,
        Method::PUT,
    ]
    .contains(method)
}

fn rejects_raw(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    RAW_BLOCKLIST.iter().any(|blocked| lower.contains(blocked))
        || !path.bytes().all(|b| (0x20..=0x7E).contains(&b))
        || has_dot_segment(path)
}

fn rejects_decoded(path: &str) -> bool {
    DECODED_BLOCKLIST
        .iter()
        .any(|blocked| path.contains(blocked))
        || has_dot_segment(path)
}

fn has_dot_segment(path: &str) -> bool {
    path.split('/')
        .any(|segment| segment == "." || segment == "..")
}

// None for a broken escape or bytes that aren't UTF-8, which Tomcat refuses.
fn percent_decode(path: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        if b == b'%' {
            let [high, low] = *tail.first_chunk::<2>()?;
            bytes.push(hex_value(high)? << 4 | hex_value(low)?);
            rest = &tail[2..];
        } else {
            bytes.push(b);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

fn hex_value(digit: u8) -> Option<u8> {
    (digit as char).to_digit(16).map(|value| value as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(path: &str) -> bool {
        rejects_raw(path) || percent_decode(path).is_none_or(|decoded| rejects_decoded(&decoded))
    }

    #[test]
    fn paths_java_refuses_are_refused() {
        for path in [
            "/api/todos;x",
            "/api/todos%3B",
            "/api/todos%3b",
            "/api//todos",
            "/api/todos%2F3",
            "/api/todos%2f3",
            "/api/todos%5C3",
            "/api/todos/%253",
            "/api/todos/%2e",
            "/api/todos/%2E%2E",
            "/api/todos/./3",
            "/api/todos/../todos",
            "/api/todos/.",
            "/api/todos/..",
            "/api/todos/..;/3",
            "/api/todos%0a",
            "/api/todos%0D",
            "/api/todos/%E2%80%A8",
            "/api/todos/%E2%80%A9",
            "/api/%2e%2e/api/todos",
            "/api/todos/%00",
            "/api/todos/\u{e9}",
            "/api/todos/%",
            "/api/todos/%zz",
            "/api/todos/%2",
            "/api/todos/%C3",
        ] {
            assert!(refused(path), "{path} should be refused");
        }
    }

    #[test]
    fn ordinary_paths_pass() {
        for path in [
            "/api/todos",
            "/api/todos/3",
            "/api/todos/%203",
            "/api/todos/%EF%BC%93",
            "/api/auth/%6Cogin",
            "/api/todos/.hidden",
            "/api/todos/3+4",
        ] {
            assert!(!refused(path), "{path} should pass");
        }
    }

    #[test]
    fn unknown_methods_are_refused() {
        assert!(allowed_method(&Method::PATCH));
        assert!(!allowed_method(&Method::CONNECT));
        for name in ["FOO", "PROPFIND", "get"] {
            let method = Method::from_bytes(name.as_bytes()).expect("valid token");
            assert!(!allowed_method(&method), "{name} should be refused");
        }
    }

    #[test]
    fn decoding_follows_tomcat() {
        assert_eq!(percent_decode("/a%20b%2Fc").as_deref(), Some("/a b/c"));
        assert_eq!(percent_decode("/caf%C3%A9").as_deref(), Some("/caf\u{e9}"));
        assert_eq!(percent_decode("/a+b").as_deref(), Some("/a+b"));
        assert_eq!(percent_decode("/%"), None);
        assert_eq!(percent_decode("/%4"), None);
        assert_eq!(percent_decode("/%g0"), None);
        assert_eq!(percent_decode("/%+4"), None);
        assert_eq!(percent_decode("/%FF"), None);
    }
}
