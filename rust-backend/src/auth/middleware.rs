use std::future::{Ready, ready};

use actix_web::{
    Error, FromRequest, HttpRequest,
    body::{BoxBody, MessageBody},
    dev::{Payload, ServiceRequest, ServiceResponse},
    middleware::Next,
    web,
};
use sqlx::PgPool;

use super::jwt::JwtKeys;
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
    todo!()
}

/// Only `POST /api/auth/login`, exact path and case, is open without a token.
fn is_public(req: &ServiceRequest) -> bool {
    todo!()
}

/// The token after `Bearer ` (case-sensitive, like Java). Never log it: it works until it expires.
fn bearer_token(req: &ServiceRequest) -> Option<&str> {
    todo!()
}

/// None if the token is refused or its user no longer exists.
async fn resolve_user(
    pool: &PgPool,
    keys: &JwtKeys,
    token: &str,
) -> Result<Option<AuthUser>, AppError> {
    todo!()
}

impl FromRequest for AuthUser {
    type Error = AppError;
    type Future = Ready<Result<AuthUser, AppError>>;

    fn from_request(req: &HttpRequest, _: &mut Payload) -> Self::Future {
        todo!()
    }
}
