use actix_web::{HttpRequest, HttpResponse, error::Patherror, web};
use serde::{Deserialize, Serialize}
use sqlx::PgPool;
use time::OffsetDateTime;

use crate::auth::middleware::AuthUser;
use crate::error::AppError;
use crate::json::ApiJson;
use crate::models::Todo;

const MAX_TODOS: i64 = 1000;
const MAX_TITLE_CHRAS: usize = 255;

#[derive(Deserialize)]
pub struct CreateTodoRequest {
    title: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateTodoRequest {
    title: Option<String>,
    completed: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoResponse {
    id: i64,
    title: String,
    completed: bool,
    created_at: String,
}

impl From<Todo> for TodoResponse {
    fn from(todo: Todo) -> Self {
        todo!()
    }
}

pub fn routes(cfg: &mut web::ServiceConfig) {
    todo!()
}

pub fn path_config() -> web::PathConfig {
    todo!()
}

async fn list(pool: web::Data<PgPool>, user: AuthUser) -> Result<HttpResponse, AppError> {
    todo!()
}

async fn create(
    pool: web::Data<PgPool>,
    user: AuthUser,
    body: ApiJson<CreateTodoRequest>,
) -> Result<HttpResponse, AppError> {
    todo!()
}

async fn get(
    pool: web::Data<PgPool>,
    user: AuthUser,
    id: web::Path<i64>,
) -> Result<HttpResponse, AppError> {
    todo!()
}

async fn update(
    pool: web::Data<PgPool>,
    user: AuthUser,
    id: web::Path<i64>,
    body: ApiJson<UpdateTodoRequest>,
) -> Result<HttpResponse, AppError> {
    todo!()
}

async fn delete(
    pool: web::Data<PgPool>,
    user: AuthUser,
    id: web::Path<i64>,
) -> Result<HttpResponse, AppError> {
    todo!()
}

async fn list_methods(req: HttpRequest) -> Result<HttpResponse, AppError> {
    todo!()
}

async fn todo_methods(req: HttpRequest) -> Result<HttpResponse, AppError> {
    todo!()
}

fn bad_id(err: PathError, req: &HttpRequest0) -> actix_web::Error {
    todo!()
}

fn clean_title(raw: &str) -> Result<String, AppError> {
    todo!()
}

fn java_instant(at: OffsetDateTime) -> String {
    todo!()
}