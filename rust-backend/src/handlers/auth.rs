use actix_web::{post, web};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::auth::jwt::JwtKeys;
use crate::db::users::{self, BCRYPT_COST};
use crate::error::AppError;

// Must match LoginService.MAX_PASSWORD_BYTES and LoginRequest's @Size in the Java backend.
const MAX_PASSWORD_BYTES: usize = 72;
const MAX_USERNAME_UTF16: usize = 255;

// Option, so a missing or null field is Java's 400 "Invalid request content.", not serde's
// "Failed to read request".
#[derive(Deserialize)]
pub struct LoginRequest {
    username: Option<String>,
    password: Option<String>,
}

#[derive(Serialize)]
pub struct LoginResponse {
    token: String,
    username: String,
}

/// Checked when the username doesn't exist, so a wrong username costs the same bcrypt time as a
/// wrong password (S1).
pub struct DummyHash(String);

impl DummyHash {
    pub fn generate() -> Result<DummyHash, bcrypt::BcryptError> {
        // The password never matters: an unknown username is a 401 whether or not it matches.
        bcrypt::hash("springvue-dummy-password", BCRYPT_COST).map(DummyHash)
    }
}

struct Credentials {
    username: String,
    password: String,
}

#[post("/api/auth/login")]
pub async fn login(
    pool: web::Data<PgPool>,
    keys: web::Data<JwtKeys>,
    dummy: web::Data<DummyHash>,
    body: web::Json<LoginRequest>,
) -> Result<web::Json<LoginResponse>, AppError> {
    let credentials = validate(body.into_inner())?;
    let user = users::find_by_username(&pool, &credentials.username).await?;
    let hash = match &user {
        Some(user) => user.password_hash.clone(),
        None => dummy.0.clone(),
    };
    let matches = password_matches(credentials.password, hash).await?;
    match user {
        Some(user) if matches => {
            let token = keys
                .issue(&user.username)
                .map_err(|e| AppError::Internal(e.to_string()))?;
            Ok(web::Json(LoginResponse {
                token,
                username: user.username,
            }))
        }
        _ => Err(AppError::Unauthorized),
    }
}

/// Java's Bean Validation rules: not blank, username at most 255 UTF-16 units and no NUL,
/// password at most 72 bytes. Returns the username trimmed.
fn validate(request: LoginRequest) -> Result<Credentials, AppError> {
    let (Some(username), Some(password)) = (request.username, request.password) else {
        return Err(AppError::InvalidContent);
    };
    let valid = !java_trim(&username).is_empty()
        && username.encode_utf16().count() <= MAX_USERNAME_UTF16
        && !username.contains('\0')
        && !java_trim(&password).is_empty()
        && password.len() <= MAX_PASSWORD_BYTES;
    if !valid {
        return Err(AppError::InvalidContent);
    }
    Ok(Credentials {
        username: java_trim(&username).to_owned(),
        password,
    })
}

/// Java's String.trim(): strips characters up to U+0020 only, not non-breaking spaces.
fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// bcrypt on actix's blocking pool, so a slow hash doesn't hold up a worker.
async fn password_matches(password: String, hash: String) -> Result<bool, AppError> {
    let result = web::block(move || bcrypt::verify(password, &hash))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    // Java's BCryptPasswordEncoder.matches returns false for a stored hash it can't read.
    Ok(result.unwrap_or_else(|e| {
        log::warn!("stored password hash is not bcrypt: {e}");
        false
    }))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use actix_web::{
        App,
        body::to_bytes,
        http::{StatusCode, header::CONTENT_TYPE},
        middleware::from_fn,
        test::{self as web_test, TestRequest},
    };
    use serde_json::{Value, json};

    use super::*;
    use crate::db::test_db::TestDb;

    const SECRET: &str = "springvue-dev-secret-min-256-bits-for-hs256-please-override-in-prod";
    const INVALID: &str =
        r#"{"detail":"Invalid request content.","status":400,"title":"Bad Request"}"#;
    const UNREADABLE: &str =
        r#"{"detail":"Failed to read request","status":400,"title":"Bad Request"}"#;
    const UNAUTHORIZED: &str = r#"{"status":401,"title":"Unauthorized"}"#;

    fn request(username: Option<&str>, password: Option<&str>) -> LoginRequest {
        LoginRequest {
            username: username.map(str::to_owned),
            password: password.map(str::to_owned),
        }
    }

    #[test]
    fn validation_follows_javas_rules() {
        let emoji = |n: usize| "😀".repeat(n);
        let ok = [
            ("  user  ", "password"),
            ("\tuser\n", "password"),
            ("\u{a0}user", "password"),
            (&"a".repeat(255), "password"),
            (&emoji(127), "password"),
            ("user", &"p".repeat(72)),
            ("user", &"é".repeat(36)),
        ];
        for (username, password) in ok {
            assert!(
                validate(request(Some(username), Some(password))).is_ok(),
                "{username:?}"
            );
        }
        let refused = [
            (None, Some("password")),
            (Some("user"), None),
            (Some(""), Some("password")),
            (Some(" \t\n"), Some("password")),
            (Some("user"), Some("   ")),
            (Some(&*"a".repeat(256)), Some("password")),
            (Some(&*emoji(128)), Some("password")),
            (Some("us\0er"), Some("password")),
            (Some("user"), Some(&*"p".repeat(73))),
            (Some("user"), Some(&*format!("{}a", "é".repeat(36)))),
        ];
        for (username, password) in refused {
            let result = validate(request(username, password));
            assert!(
                matches!(result, Err(AppError::InvalidContent)),
                "{username:?} {password:?}"
            );
        }
    }

    #[test]
    fn username_is_trimmed_like_java_and_nbsp_is_kept() {
        let trimmed = |name: &str| {
            validate(request(Some(name), Some("password")))
                .expect("valid")
                .username
        };
        assert_eq!(trimmed("  user\t"), "user");
        assert_eq!(trimmed("\u{a0}user"), "\u{a0}user");
    }

    #[actix_web::test]
    async fn login_answers_like_java() {
        let db = TestDb::migrated().await;
        let pool = db.app_pool().await;
        users::seed_dev_user(&pool).await.expect("seed runs");
        sqlx::query("INSERT INTO users (username, password_hash, created_at) VALUES ('broken', 'not-bcrypt', now())")
            .execute(&pool)
            .await
            .expect("user inserts");

        let app = web_test::init_service(
            App::new()
                .app_data(web::Data::new(pool))
                .app_data(web::Data::new(JwtKeys::new(
                    SECRET,
                    Duration::from_secs(1800),
                )))
                .app_data(web::Data::new(DummyHash::generate().expect("dummy hash")))
                .app_data(crate::json_config())
                .wrap(from_fn(crate::auth::middleware::require_auth))
                .wrap(from_fn(crate::body_limit::limit_body))
                .wrap(crate::api_headers())
                .service(login),
        )
        .await;

        let cases: [(&str, String, StatusCode, Option<&str>); 9] = [
            (
                "wrong password",
                json!({"username": "user", "password": "nope"}).to_string(),
                StatusCode::UNAUTHORIZED,
                Some(UNAUTHORIZED),
            ),
            (
                "unknown user",
                json!({"username": "ghost", "password": "password"}).to_string(),
                StatusCode::UNAUTHORIZED,
                Some(UNAUTHORIZED),
            ),
            (
                "NBSP is part of the name",
                json!({"username": "\u{a0}user", "password": "password"}).to_string(),
                StatusCode::UNAUTHORIZED,
                Some(UNAUTHORIZED),
            ),
            (
                "stored hash isn't bcrypt",
                json!({"username": "broken", "password": "password"}).to_string(),
                StatusCode::UNAUTHORIZED,
                Some(UNAUTHORIZED),
            ),
            (
                "blank username",
                json!({"username": " ", "password": "password"}).to_string(),
                StatusCode::BAD_REQUEST,
                Some(INVALID),
            ),
            (
                "missing password",
                json!({"username": "user"}).to_string(),
                StatusCode::BAD_REQUEST,
                Some(INVALID),
            ),
            (
                "number for username",
                json!({"username": 1, "password": "password"}).to_string(),
                StatusCode::BAD_REQUEST,
                Some(UNREADABLE),
            ),
            (
                "broken JSON",
                "{nope".to_owned(),
                StatusCode::BAD_REQUEST,
                Some(UNREADABLE),
            ),
            (
                "padded username",
                json!({"username": "  user ", "password": "password"}).to_string(),
                StatusCode::OK,
                None,
            ),
        ];
        for (name, body, want_status, want_body) in cases {
            let req = TestRequest::post()
                .uri("/api/auth/login")
                .insert_header((CONTENT_TYPE, "application/json"))
                .set_payload(body)
                .to_request();
            let response = web_test::call_service(&app, req).await;
            assert_eq!(response.status(), want_status, "{name}");
            let body = to_bytes(response.into_body()).await.expect("body reads");
            match want_body {
                Some(want) => assert_eq!(body, want, "{name}"),
                None => {
                    let value: Value = serde_json::from_slice(&body).expect("JSON");
                    assert_eq!(
                        value["username"], "user",
                        "the stored name, not the padded one"
                    );
                    let keys = JwtKeys::new(SECRET, Duration::from_secs(1800));
                    let token = value["token"].as_str().expect("token");
                    assert_eq!(keys.username_from(token).as_deref(), Some("user"));
                    assert!(body.starts_with(br#"{"token":""#), "Java's key order");
                }
            }
        }
    }
}
