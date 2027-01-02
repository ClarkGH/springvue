use std::future::{Ready, ready};

use actix_web::{
    Error, FromRequest, HttpMessage, HttpRequest, ResponseError,
    body::{BoxBody, MessageBody},
    dev::{Payload, ServiceRequest, ServiceResponse},
    http::{Method, header::AUTHORIZATION},
    middleware::Next,
    web,
};
use sqlx::PgPool;

use super::jwt::JwtKeys;
use crate::db::users;
use crate::error::AppError;
use crate::models::UserId;

#[derive(Debug, Clone, Copy)]
pub struct AuthUser {
    pub id: UserId,
}

// Runs before routing, like Java's security chain: without a token, an unknown path or a wrong
// method is a 401, not a 404 or 405. Answers with a response, never an Err, so DefaultHeaders
// still adds its headers.
pub async fn require_auth(
    pool: web::Data<PgPool>,
    keys: web::Data<JwtKeys>,
    req: ServiceRequest,
    next: Next<impl MessageBody + 'static>,
) -> Result<ServiceResponse<BoxBody>, Error> {
    // Looked up even on the login route, like Java's filter, so both send the same SELECT.
    let user = match bearer_token(&req) {
        Some(token) => match resolve_user(&pool, &keys, token).await {
            Ok(user) => user,
            Err(e) => return Ok(req.into_response(e.error_response())),
        },
        None => None,
    };
    match user {
        Some(user) => {
            req.extensions_mut().insert(user);
        }
        None if !is_public(&req) => {
            return Ok(req.into_response(AppError::Unauthorized.error_response()));
        }
        None => {}
    }
    next.call(req)
        .await
        .map(ServiceResponse::map_into_boxed_body)
}

/// Only `POST /api/auth/login`, exact path and case, is open without a token. The path is the
/// router's decoded one, so `/api/auth/%6Cogin` counts, as it does in Java.
fn is_public(req: &ServiceRequest) -> bool {
    req.method() == Method::POST && req.match_info().as_str() == "/api/auth/login"
}

/// The token after `Bearer ` (case-sensitive, like Java). Never log it: it works until it expires.
fn bearer_token(req: &ServiceRequest) -> Option<&str> {
    req.headers()
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// None if the token is refused or its user no longer exists.
async fn resolve_user(
    pool: &PgPool,
    keys: &JwtKeys,
    token: &str,
) -> Result<Option<AuthUser>, AppError> {
    let Some(username) = keys.username_from(token) else {
        return Ok(None);
    };
    let user = users::find_by_username(pool, &username).await?;
    if user.is_none() {
        log::debug!("rejected bearer token: user no longer exists");
    }
    Ok(user.map(|user| AuthUser { id: user.user_id() }))
}

impl FromRequest for AuthUser {
    type Error = AppError;
    type Future = Ready<Result<AuthUser, AppError>>;

    fn from_request(req: &HttpRequest, _: &mut Payload) -> Self::Future {
        ready(
            req.extensions()
                .get::<AuthUser>()
                .copied()
                .ok_or(AppError::Unauthorized),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use actix_web::{
        App,
        body::to_bytes,
        http::StatusCode,
        middleware::from_fn,
        test::{self as web_test, TestRequest},
    };

    use super::*;
    use crate::db::test_db::TestDb;

    const SECRET: &str = "springvue-dev-secret-min-256-bits-for-hs256-please-override-in-prod";

    async fn whoami(user: AuthUser) -> String {
        user.id.0.to_string()
    }

    #[actix_web::test]
    async fn only_login_is_open_and_tokens_resolve_to_a_live_user() {
        let db = TestDb::migrated().await;
        let pool = db.app_pool().await;
        users::seed_dev_user(&pool).await.expect("seed runs");
        let user_id = users::find_by_username(&pool, "user")
            .await
            .expect("query runs")
            .expect("user exists")
            .id;
        let keys = JwtKeys::new(SECRET, Duration::from_secs(1800));
        let good = keys.issue("user").expect("token issues");
        let ghost = keys.issue("nobody").expect("token issues");

        let app = web_test::init_service(
            App::new()
                .app_data(web::Data::new(pool))
                .app_data(web::Data::new(keys))
                .wrap(from_fn(require_auth))
                .wrap(crate::api_headers())
                .route("/api/auth/login", web::post().to(|| async { "login" }))
                .route("/api/todos", web::get().to(whoami)),
        )
        .await;

        let bearer = |token: &str| format!("Bearer {token}");
        let cases: [(&str, Method, &str, Option<String>, StatusCode); 11] = [
            (
                "no token",
                Method::GET,
                "/api/todos",
                None,
                StatusCode::UNAUTHORIZED,
            ),
            (
                "login",
                Method::POST,
                "/api/auth/login",
                None,
                StatusCode::OK,
            ),
            (
                "login, bad token",
                Method::POST,
                "/api/auth/login",
                Some(bearer("garbage")),
                StatusCode::OK,
            ),
            (
                "login, GET",
                Method::GET,
                "/api/auth/login",
                None,
                StatusCode::UNAUTHORIZED,
            ),
            (
                "login, trailing slash",
                Method::POST,
                "/api/auth/login/",
                None,
                StatusCode::UNAUTHORIZED,
            ),
            (
                "login, upper case",
                Method::POST,
                "/API/auth/login",
                None,
                StatusCode::UNAUTHORIZED,
            ),
            (
                "unknown path",
                Method::GET,
                "/api/nope",
                None,
                StatusCode::UNAUTHORIZED,
            ),
            (
                "unknown path, token",
                Method::GET,
                "/api/nope",
                Some(bearer(&good)),
                StatusCode::NOT_FOUND,
            ),
            (
                "lower-case bearer",
                Method::GET,
                "/api/todos",
                Some(format!("bearer {good}")),
                StatusCode::UNAUTHORIZED,
            ),
            (
                "deleted user",
                Method::GET,
                "/api/todos",
                Some(bearer(&ghost)),
                StatusCode::UNAUTHORIZED,
            ),
            (
                "valid",
                Method::GET,
                "/api/todos",
                Some(bearer(&good)),
                StatusCode::OK,
            ),
        ];
        for (name, method, path, header, want) in cases {
            let mut req = TestRequest::default().method(method).uri(path);
            if let Some(header) = header {
                req = req.insert_header((AUTHORIZATION, header));
            }
            let response = web_test::call_service(&app, req.to_request()).await;
            assert_eq!(response.status(), want, "{name}");
            if want == StatusCode::UNAUTHORIZED {
                assert_eq!(
                    response
                        .headers()
                        .get("x-frame-options")
                        .map(|v| v.as_bytes()),
                    Some(&b"DENY"[..]),
                    "{name}"
                );
                let body = to_bytes(response.into_body()).await.expect("body reads");
                assert_eq!(body, r#"{"status":401,"title":"Unauthorized"}"#, "{name}");
            } else if name == "valid" {
                let body = to_bytes(response.into_body()).await.expect("body reads");
                assert_eq!(
                    body,
                    user_id.to_string(),
                    "the handler sees the token's user"
                );
            }
        }
    }
}
