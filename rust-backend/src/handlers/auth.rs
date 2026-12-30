use actix_web::{post, web};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::auth::jwt::JwtKeys;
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
    pub fn generate() -> DummyHash {
        todo!()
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
    todo!()
}

/// Java's Bean Validation rules: not blank, username at most 255 UTF-16 units and no NUL,
/// password at most 72 bytes. Returns the username trimmed.
fn validate(request: LoginRequest) -> Result<Credentials, AppError> {
    todo!()
}

/// Java's String.trim(): strips characters up to U+0020 only, not non-breaking spaces.
fn java_trim(s: &str) -> &str {
    todo!()
}

/// bcrypt on actix's blocking pool, so a slow hash doesn't hold up a worker.
async fn password_matches(password: String, hash: String) -> Result<bool, AppError> {
    todo!()
}
