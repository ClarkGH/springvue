use std::time::Duration;

use jsonwebtoken::{DecodingKey, EncodingKey, Validation};

// Must match JwtService.ISSUER and AUDIENCE in the Java backend, so tokens work on both.
pub const ISSUER: &str = "springvue";
pub const AUDIENCE: &str = "springvue-api";

pub struct JwtKeys {
    encoding: EncodingKey,
    decoding: DecodingKey,
    validation: Validation,
    lifetime: Duration,
}

impl JwtKeys {
    pub fn new(secret: &str, lifetime: Duration) -> JwtKeys {
        todo!()
    }

    pub fn issue(&self, username: &str) -> Result<String, jsonwebtoken::errors::Error> {
        todo!()
    }

    /// The token's username, or None for any reason a token is refused. Every refusal is the same 401.
    pub fn username_from(&self, token: &str) -> Option<String> {
        todo!()
    }
}
