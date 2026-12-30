#![deny(clippy::unwrap_used)]

use actix_web::{
    App, HttpRequest, HttpServer,
    error::JsonPayloadError,
    http::header::CONTENT_TYPE,
    middleware::{DefaultHeaders, from_fn},
    web,
};

use auth::jwt::JwtKeys;
use body_limit::MAX_BODY_BYTES;
use config::Config;
use error::AppError;
use handlers::auth::DummyHash;

mod auth;
mod body_limit;
mod config;
mod db;
mod error;
mod handlers;
mod json;
mod models;

const BIND: (&str, u16) = ("127.0.0.1", 8081);

fn init_logging() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
}

fn load_config() -> Config {
    if let Err(e) = dotenvy::dotenv()
        && !e.not_found()
    {
        // dotenvy's own message quotes the broken line, which may be the secret.
        let reason = match e {
            dotenvy::Error::LineParse(_, index) => format!("parse error at character {index}"),
            other => other.to_string(),
        };
        log::error!("rust-backend/.env could not be read: {reason}");
        std::process::exit(1);
    }
    match Config::from_lookup(|key| std::env::var(key).ok()) {
        Ok(config) => config,
        Err(e) => {
            log::error!("{e}");
            std::process::exit(1);
        }
    }
}

async fn connect_db(database_url: &str) -> sqlx::PgPool {
    let ready = async {
        let pool = db::connect(database_url).await?;
        db::check_schema(&pool).await?;
        Ok::<_, db::StartupError>(pool)
    };
    match ready.await {
        Ok(pool) => pool,
        Err(e) => {
            log::error!("{e}");
            std::process::exit(1);
        }
    }
}

async fn seed_dev(pool: &sqlx::PgPool) {
    match db::users::seed_dev_user(pool).await {
        Ok(true) => log::info!("created the dev user \"user\""),
        Ok(false) => {}
        Err(e) => {
            log::error!("could not create the dev user: {e}");
            std::process::exit(1);
        }
    }
}

// Spring Security's defaults on Java's API responses (checked with curl, 2026-12-18).
fn api_headers() -> DefaultHeaders {
    DefaultHeaders::new()
        .add(("X-Content-Type-Options", "nosniff"))
        .add(("X-XSS-Protection", "0"))
        .add(("Cache-Control", "no-cache, no-store, max-age=0, must-revalidate"))
        .add(("Pragma", "no-cache"))
        .add(("Expires", "0"))
        .add(("X-Frame-Options", "DENY"))
}

fn json_config() -> web::JsonConfig {
    web::JsonConfig::default()
        .limit(MAX_BODY_BYTES)
        .error_handler(json_error)
}

fn json_error(err: JsonPayloadError, req: &HttpRequest) -> actix_web::Error {
    match err {
        JsonPayloadError::OverflowKnownLength { .. } | JsonPayloadError::Overflow { .. } => {
            AppError::TooLarge
        }
        JsonPayloadError::ContentType => unsupported_media_type(req),
        _ => AppError::Unreadable,
    }
    .into()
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

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    init_logging();

    let config = web::Data::new(load_config());
    let pool = connect_db(&config.database_url).await;

    if config.dev {
        seed_dev(&pool).await;
    }

    let pool = web::Data::new(pool);
    let jwt = web::Data::new(JwtKeys::new(&config.jwt_secret, config.jwt_lifetime));
    let dummy_hash = match DummyHash::generate() {
        Ok(hash) => web::Data::new(hash),
        Err(e) => {
            log::error!("could not make the login dummy hash: {e}");
            std::process::exit(1);
        }
    };

    log::info!("listening on http://{}:{}", BIND.0, BIND.1);
    HttpServer::new(move || {
        App::new()
            .app_data(config.clone())
            .app_data(pool.clone())
            .app_data(jwt.clone())
            .app_data(dummy_hash.clone())
            .app_data(json_config())
            .app_data(handlers::todos::path_config())
            // The last wrap runs first: headers, then the size check, then auth.
            .wrap(from_fn(auth::middleware::require_auth))
            .wrap(from_fn(body_limit::limit_body))
            .wrap(api_headers())
            .service(handlers::auth::login)
            .configure(handlers::todos::routes)
            .default_service(web::to(handlers::not_found))
    })
    .bind(BIND)?
    .run()
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{body::to_bytes, http::StatusCode, test as web_test};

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

    async fn body_of(response: actix_web::dev::ServiceResponse) -> String {
        let bytes = to_bytes(response.into_body()).await.expect("body reads");
        String::from_utf8(bytes.to_vec()).expect("body is UTF-8")
    }

    async fn echo(_: web::Json<serde_json::Value>) -> &'static str {
        "ok"
    }

    macro_rules! app {
        () => {
            web_test::init_service(
                App::new()
                    .app_data(json_config())
                    .wrap(api_headers())
                    .route("/echo", web::post().to(echo)),
            )
            .await
        };
    }

    #[actix_web::test]
    async fn json_errors_match_java() {
        let app = app!();
        let big = format!(r#"{{"title":"{}"}}"#, "a".repeat(MAX_BODY_BYTES));
        let cases = [
            (
                "application/json",
                big.as_str(),
                StatusCode::PAYLOAD_TOO_LARGE,
                r#"{"status":413,"title":"Content Too Large"}"#,
            ),
            (
                "application/json",
                "{nope",
                StatusCode::BAD_REQUEST,
                r#"{"detail":"Failed to read request","status":400,"title":"Bad Request"}"#,
            ),
            (
                "text/plain",
                "{}",
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                r#"{"detail":"Content-Type 'text/plain;charset=UTF-8' is not supported.","status":415,"title":"Unsupported Media Type"}"#,
            ),
            (
                "garbage",
                "{}",
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                r#"{"detail":"Could not parse Content-Type.","status":415,"title":"Unsupported Media Type"}"#,
            ),
        ];
        for (content_type, body, want_status, want_body) in cases {
            let req = web_test::TestRequest::post()
                .uri("/echo")
                .insert_header((CONTENT_TYPE, content_type))
                .set_payload(body.to_owned())
                .to_request();
            let response = web_test::call_service(&app, req).await;
            assert_eq!(response.status(), want_status, "{content_type} {want_body}");
            assert_eq!(body_of(response).await, want_body);
        }
    }

    #[actix_web::test]
    async fn json_types_spring_accepts_are_accepted() {
        let app = app!();
        for content_type in ["application/json", "application/json;charset=ISO-8859-1", "application/foo+json"] {
            let req = web_test::TestRequest::post()
                .uri("/echo")
                .insert_header((CONTENT_TYPE, content_type))
                .set_payload("{}")
                .to_request();
            let response = web_test::call_service(&app, req).await;
            assert_eq!(response.status(), StatusCode::OK, "{content_type}");
        }
    }

    #[actix_web::test]
    async fn every_response_gets_javas_api_headers() {
        let app = app!();
        let requests = [
            web_test::TestRequest::post()
                .uri("/echo")
                .insert_header((CONTENT_TYPE, "application/json"))
                .set_payload("{}")
                .to_request(),
            web_test::TestRequest::get().uri("/nope").to_request(),
        ];
        for req in requests {
            let response = web_test::call_service(&app, req).await;
            let headers = response.headers();
            for (name, value) in [
                ("x-content-type-options", "nosniff"),
                ("x-xss-protection", "0"),
                ("cache-control", "no-cache, no-store, max-age=0, must-revalidate"),
                ("pragma", "no-cache"),
                ("expires", "0"),
                ("x-frame-options", "DENY"),
            ] {
                assert_eq!(
                    headers.get(name).and_then(|v| v.to_str().ok()),
                    Some(value),
                    "{name} on {}",
                    response.status()
                );
            }
        }
    }
}
