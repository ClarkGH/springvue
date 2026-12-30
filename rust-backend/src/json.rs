use std::{future::Future, pin::Pin};

use actix_web::{FromRequest, HttpRequest, dev::Payload};
use serde::de::DeserializeOwned;

use crate::error::AppError;

pub struct ApiJson<T>(pub T);

impl<T: DeserializeOwned + 'static> FromRequest for ApiJson<T> {
    type Error = AppError;
    type Future = Pin<Box<dyn Future<Output = Result<Self, AppError>>>>;

    fn from_request(req: &HttpRequest, payload: &mut Payload) -> Self::Future {
        todo!()
    }
}

// Spring's JSON types
fn check_content_type(req: &HttpRequest) -> Result<(), AppError> {
    todo!()
}

// Only JSON object (similar to Jackson reading records)
fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, AppError> {
    todo!()
}
