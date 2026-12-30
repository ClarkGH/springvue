use actix_web::{
    Error,
    body::{BoxBody, MessageBody},
    dev::{Payload, ServiceRequest, ServiceResponse},
    error::PayloadError,
    middleware::Next,
    web::Bytes,
};

pub const MAX_BODY_BYTES: usize = 16 * 1024;

// Outside auth, like Java's BodySizeLimitFilter: an oversized body gets 413 even without a token.
pub async fn limit_body(
    req: ServiceRequest,
    next: Next<impl MessageBody + 'static>,
) -> Result<ServiceResponse<BoxBody>, Error> {
    todo!()
}

fn declared_length(req: &ServiceRequest) -> Option<u64> {
    todo!()
}

/// A chunked body has no length up front: read at most one byte past the cap. None if it's over.
async fn read_capped(payload: Payload, cap: usize) -> Result<Option<Bytes>, PayloadError> {
    todo!()
}
