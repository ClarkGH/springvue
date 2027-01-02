#![deny(clippy::unwrap_used)]

use actix_web::{HttpServer, middleware::DefaultHeaders, web};

use auth::jwt::JwtKeys;
use config::Config;
use handlers::auth::DummyHash;

// The app main serves. Tests build it with this too, so they run main's wiring. It sits above the
// mods because a macro is only visible below where it's defined.
macro_rules! api_app {
    ($pool:expr, $jwt:expr, $dummy_hash:expr) => {
        actix_web::App::new()
            .app_data($pool)
            .app_data($jwt)
            .app_data($dummy_hash)
            .app_data(crate::handlers::todos::path_config())
            // The last wrap runs first: headers, the size check, the firewall, then auth.
            .wrap(actix_web::middleware::from_fn(crate::auth::middleware::require_auth))
            .wrap(actix_web::middleware::from_fn(crate::firewall::reject_paths))
            .wrap(actix_web::middleware::from_fn(crate::body_limit::limit_body))
            .wrap(crate::api_headers())
            .service(crate::handlers::auth::login)
            .configure(crate::handlers::todos::routes)
            .default_service(actix_web::web::to(crate::handlers::not_found))
    };
}

mod auth;
mod body_limit;
mod config;
mod db;
mod error;
mod handlers;
mod json;
mod models;
mod firewall;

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

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    init_logging();

    let config = load_config();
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
    HttpServer::new(move || api_app!(pool.clone(), jwt.clone(), dummy_hash.clone()))
    .bind(BIND)?
    .run()
    .await
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use actix_web::{
        body::to_bytes,
        http::{StatusCode, header::CONTENT_TYPE},
        test as web_test,
    };
    use sqlx::postgres::PgPoolOptions;

    use super::*;

    const SECRET: &str = "springvue-dev-secret-min-256-bits-for-hs256-please-override-in-prod";

    async fn body_of(response: actix_web::dev::ServiceResponse) -> String {
        let bytes = to_bytes(response.into_body()).await.expect("body reads");
        String::from_utf8(bytes.to_vec()).expect("body is UTF-8")
    }

    // main's app with a pool that never connects: every request here is answered before a query.
    macro_rules! app {
        () => {
            web_test::init_service(api_app!(
                web::Data::new(
                    PgPoolOptions::new()
                        .connect_lazy("postgres://127.0.0.1:1/unused")
                        .expect("URL parses")
                ),
                web::Data::new(JwtKeys::new(SECRET, Duration::from_secs(1800))),
                web::Data::new(DummyHash::generate().expect("dummy hash"))
            ))
            .await
        };
    }

    #[actix_web::test]
    async fn json_errors_match_java() {
        let app = app!();
        let big = format!(r#"{{"title":"{}"}}"#, "a".repeat(body_limit::MAX_BODY_BYTES));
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
                .uri("/api/auth/login")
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
                .uri("/api/auth/login")
                .insert_header((CONTENT_TYPE, content_type))
                .set_payload("{}")
                .to_request();
            let response = web_test::call_service(&app, req).await;
            // Read and validated: the missing fields are the 400, not the type.
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{content_type}");
            assert_eq!(
                body_of(response).await,
                r#"{"detail":"Invalid request content.","status":400,"title":"Bad Request"}"#
            );
        }
    }

    #[actix_web::test]
    async fn every_response_gets_javas_api_headers() {
        let app = app!();
        let requests = [
            web_test::TestRequest::post()
                .uri("/api/auth/login")
                .insert_header((CONTENT_TYPE, "application/json"))
                .set_payload("{nope")
                .to_request(),
            web_test::TestRequest::get().uri("/api/todos").to_request(),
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
