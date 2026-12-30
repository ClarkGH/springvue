use actix_web::{
    Error, HttpMessage, ResponseError,
    body::{self, BodyStream, BoxBody, MessageBody},
    dev::{Payload, ServiceRequest, ServiceResponse},
    error::PayloadError,
    http::header::{CONTENT_LENGTH, TRANSFER_ENCODING},
    middleware::Next,
    web::Bytes,
};

use crate::error::AppError;

pub const MAX_BODY_BYTES: usize = 16 * 1024;

// Outside auth, like Java's BodySizeLimitFilter: an oversized body gets 413 even without a token.
pub async fn limit_body(
    mut req: ServiceRequest,
    next: Next<impl MessageBody + 'static>,
) -> Result<ServiceResponse<BoxBody>, Error> {
    match declared_length(&req) {
        Some(length) if length > MAX_BODY_BYTES as u64 => {
            return Ok(req.into_response(AppError::TooLarge.error_response()));
        }
        None if req.headers().contains_key(TRANSFER_ENCODING) => {
            match read_capped(req.take_payload(), MAX_BODY_BYTES).await {
                Ok(Some(body)) => req.set_payload(Payload::from(body)),
                Ok(None) => return Ok(req.into_response(AppError::TooLarge.error_response())),
                // The client stopped mid-body. Java's answer is unchecked (PLAN Phase 7).
                Err(_) => return Ok(req.into_response(AppError::Unreadable.error_response())),
            }
        }
        _ => {}
    }
    next.call(req)
        .await
        .map(ServiceResponse::map_into_boxed_body)
}

fn declared_length(req: &ServiceRequest) -> Option<u64> {
    req.headers()
        .get(CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

/// A chunked body has no length up front: stop at the first chunk that would pass the cap. None if
/// it's over.
async fn read_capped(payload: Payload, cap: usize) -> Result<Option<Bytes>, PayloadError> {
    match body::to_bytes_limited(BodyStream::new(payload), cap).await {
        Ok(Ok(bytes)) => Ok(Some(bytes)),
        Ok(Err(e)) => Err(e),
        Err(_limit_exceeded) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use actix_web::{
        App,
        body::to_bytes,
        http::{Method, StatusCode},
        middleware::from_fn,
        test::{self as web_test, TestRequest},
        web,
    };

    use super::*;

    async fn echo_length(body: Bytes) -> String {
        body.len().to_string()
    }

    #[actix_web::test]
    async fn bodies_over_16_kb_get_413_and_the_rest_arrive_whole() {
        let app = web_test::init_service(
            App::new()
                .app_data(web::PayloadConfig::new(1024 * 1024))
                .wrap(from_fn(limit_body))
                .wrap(crate::api_headers())
                .route("/api/todos", web::post().to(echo_length)),
        )
        .await;

        for chunked in [false, true] {
            for (bytes, want) in [
                (0, StatusCode::OK),
                (MAX_BODY_BYTES, StatusCode::OK),
                (MAX_BODY_BYTES + 1, StatusCode::PAYLOAD_TOO_LARGE),
                (MAX_BODY_BYTES * 4, StatusCode::PAYLOAD_TOO_LARGE),
            ] {
                let mut req = TestRequest::default()
                    .method(Method::POST)
                    .uri("/api/todos")
                    .set_payload(vec![b'a'; bytes])
                    .to_request();
                if chunked {
                    req.headers_mut().remove(CONTENT_LENGTH);
                    let value = "chunked".parse().expect("valid header");
                    req.headers_mut().insert(TRANSFER_ENCODING, value);
                }
                let response = web_test::call_service(&app, req).await;
                assert_eq!(response.status(), want, "{bytes} bytes, chunked: {chunked}");
                let has_headers = response.headers().contains_key("x-content-type-options");
                assert!(has_headers, "{bytes} bytes, chunked: {chunked}");
                let body = to_bytes(response.into_body()).await.expect("body reads");
                if want == StatusCode::OK {
                    assert_eq!(body, bytes.to_string(), "the handler gets the whole body");
                } else {
                    assert_eq!(body, r#"{"status":413,"title":"Content Too Large"}"#);
                }
            }
        }
    }
}
