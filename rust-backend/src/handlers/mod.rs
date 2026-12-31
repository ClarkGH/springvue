pub mod auth;
pub mod todos;

use actix_web::HttpResponse;

use crate::error::AppError;

pub async fn not_found() -> Result<HttpResponse, AppError> {
    Err(AppError::NotFound)
}
