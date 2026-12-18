use std::fmt;

use actix_web::{http::StatusCode, HttpResponse, ResponseError};
use serde::Serialize;

#[derive(Debug)]
pub enum AppError {
    BadRequest,
    InvalidContent,
    Unreadable,
    Unauthorized,
    NotFound,
    TodoLimit,
    TooLarge,
    Internal(String),
}

#[derive(Serialize)]
struct Problem {
    status: u16,
    title: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<&'static str>,
}

impl AppError {
    fn title(&self) -> &'static str {
        todo!()
    }

    fn detail(&self) -> Option<&'static str> {
        todo!()
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}

impl ResponseError for AppError {
    fn status_code(&self) -> StatusCode {
        todo!()
    }

    fn error_response(&self) -> HttpResponse {
        todo!()
    }
}
