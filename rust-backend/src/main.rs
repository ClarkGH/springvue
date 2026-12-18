#![deny(clippy::unwrap_used)]

use actix_web::{
    error::JsonPayloadError, get, middleware::DefaultHeaders, web, App, HttpRequest, HttpServer,
    Responder,
};

use config::Config;
use error::AppError;

mod config;
mod error;

const BIND: (&str, u16) = ("127.0.0.1", 8081);
const MAX_BODY_BYTES: usize = 16 * 1024;

#[get("/")]
async fn hello() -> impl Responder {
    "Why hello there!"
}

fn init_logging() {
    todo!()
}

fn load_config() -> Config {
    todo!()
}

fn api_headers() -> DefaultHeaders {
    todo!()
}

fn json_config() -> web::JsonConfig {
    todo!()
}

fn json_error(err: JsonPayloadError, req: &HttpRequest) -> actix_web::Error {
    todo!()
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    todo!()
}
