use std::time::Duration;

use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

// Must match JwtService.ISSUER and AUDIENCE in the Java backend, so tokens work on both.
pub const ISSUER: &str = "springvue";
pub const AUDIENCE: &str = "springvue-api";

// Field order and shape copy jjwt's output: {"iss","aud":[...],"sub","iat","exp"}.
#[derive(Serialize)]
struct IssuedClaims<'a> {
    iss: &'a str,
    aud: [&'a str; 1],
    sub: &'a str,
    iat: i64,
    exp: i64,
}

#[derive(Deserialize)]
struct Subject {
    sub: String,
}

pub struct JwtKeys {
    encoding: EncodingKey,
    decoding: DecodingKey,
    validation: Validation,
    lifetime: Duration,
}

impl JwtKeys {
    pub fn new(secret: &str, lifetime: Duration) -> JwtKeys {
        let mut validation = Validation::new(Algorithm::HS512);
        validation.set_issuer(&[ISSUER]);
        validation.set_audience(&[AUDIENCE]);
        validation.set_required_spec_claims(&["exp", "sub", "iss", "aud"]);
        // jsonwebtoken allows 60 s of clock skew and skips nbf by default; Java does neither.
        validation.leeway = 0;
        validation.validate_nbf = true;
        JwtKeys {
            encoding: EncodingKey::from_secret(secret.as_bytes()),
            decoding: DecodingKey::from_secret(secret.as_bytes()),
            validation,
            lifetime,
        }
    }

    pub fn issue(&self, username: &str) -> Result<String, jsonwebtoken::errors::Error> {
        let now_ms = (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64;
        let (iat, exp) = issued_and_expiry(now_ms, self.lifetime.as_millis() as i64);
        let claims = IssuedClaims {
            iss: ISSUER,
            aud: [AUDIENCE],
            sub: username,
            iat,
            exp,
        };
        // jjwt writes only {"alg":"HS512"}.
        let header = Header {
            typ: None,
            ..Header::new(Algorithm::HS512)
        };
        jsonwebtoken::encode(&header, &claims, &self.encoding)
    }

    /// The token's username, or None for any reason a token is refused. Every refusal is the same 401.
    pub fn username_from(&self, token: &str) -> Option<String> {
        match jsonwebtoken::decode::<Subject>(token, &self.decoding, &self.validation) {
            Ok(data) if !data.claims.sub.trim().is_empty() => Some(data.claims.sub),
            Ok(_) => {
                log::debug!("rejected bearer token: blank subject");
                None
            }
            Err(e) => {
                log::debug!("rejected bearer token: {:?}", e.kind());
                None
            }
        }
    }
}

// Java adds the lifetime in milliseconds, then jjwt drops the fraction of a second.
fn issued_and_expiry(now_ms: i64, lifetime_ms: i64) -> (i64, i64) {
    (now_ms / 1000, (now_ms + lifetime_ms) / 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const SECRET: &str = "springvue-dev-secret-min-256-bits-for-hs256-please-override-in-prod";

    fn keys() -> JwtKeys {
        JwtKeys::new(SECRET, Duration::from_secs(1800))
    }

    fn now() -> i64 {
        OffsetDateTime::now_utc().unix_timestamp()
    }

    fn valid_claims() -> Value {
        json!({"iss": ISSUER, "aud": [AUDIENCE], "sub": "alice", "iat": now(), "exp": now() + 600})
    }

    fn sign(alg: Algorithm, claims: &Value, secret: &str) -> String {
        jsonwebtoken::encode(
            &Header::new(alg),
            claims,
            &EncodingKey::from_secret(secret.as_bytes()),
        )
        .expect("test token signs")
    }

    #[test]
    fn issued_token_reads_back_and_looks_like_javas() {
        let keys = keys();
        let token = keys.issue("alice").expect("token issues");
        assert_eq!(keys.username_from(&token).as_deref(), Some("alice"));

        assert!(
            token.starts_with("eyJhbGciOiJIUzUxMiJ9."),
            "header is exactly {{\"alg\":\"HS512\"}}"
        );
        let claims = jsonwebtoken::decode::<Value>(&token, &keys.decoding, &keys.validation)
            .expect("token decodes")
            .claims;
        assert_eq!(claims["iss"], ISSUER);
        assert_eq!(claims["aud"], json!([AUDIENCE]));
        assert_eq!(claims["sub"], "alice");
        let lifetime = claims["exp"].as_i64().expect("exp") - claims["iat"].as_i64().expect("iat");
        assert_eq!(lifetime, 1800);
    }

    // Issued by jjwt 0.12.7 (Java's JwtService code path) with the dev secret on 2026-12-29;
    // sub alice, exp 2100-01-01.
    const JAVA_TOKEN: &str = "eyJhbGciOiJIUzUxMiJ9.eyJpc3MiOiJzcHJpbmd2dWUiLCJhdWQiOlsic3ByaW5ndnVlLWFwaSJdLCJzdWIiOiJhbGljZSIsImlhdCI6MTc5ODUwMjQwMCwiZXhwIjo0MTAyNDQ0ODAwfQ.l9zjUPZo-8kNBttmLQ-ALAoJJU2Zh2YqHdHF1DQC6Dz4Xd7DFQBGDmYfPVkKomeXg_QdUf4AeF-gCXXEBoaSig";

    #[test]
    fn a_token_java_issued_is_accepted() {
        assert_eq!(keys().username_from(JAVA_TOKEN).as_deref(), Some("alice"));
    }

    #[test]
    fn expiry_is_rounded_like_java() {
        let now_ms = 1_798_502_400_700;
        assert_eq!(
            issued_and_expiry(now_ms, 1_800_000),
            (1_798_502_400, 1_798_504_200)
        );
        assert_eq!(
            issued_and_expiry(now_ms, 1_500),
            (1_798_502_400, 1_798_502_402)
        );
        assert_eq!(
            issued_and_expiry(now_ms, 500),
            (1_798_502_400, 1_798_502_401)
        );
    }

    #[test]
    fn a_single_string_audience_is_accepted() {
        let keys = keys();
        let mut single = valid_claims();
        single["aud"] = json!(AUDIENCE);
        assert!(
            keys.username_from(&sign(Algorithm::HS512, &single, SECRET))
                .is_some()
        );
    }

    #[test]
    fn every_refused_token_is_none() {
        let keys = keys();
        let with = |field: &str, value: Value| {
            let mut claims = valid_claims();
            claims[field] = value;
            sign(Algorithm::HS512, &claims, SECRET)
        };
        let without = |field: &str| {
            let mut claims = valid_claims();
            claims.as_object_mut().expect("object").remove(field);
            sign(Algorithm::HS512, &claims, SECRET)
        };
        let good = sign(Algorithm::HS512, &valid_claims(), SECRET);
        let mut tampered = good.clone();
        tampered.pop();
        tampered.push(if good.ends_with('A') { 'B' } else { 'A' });

        let cases = [
            ("expired", with("exp", json!(now() - 1))),
            ("not yet valid", with("nbf", json!(now() + 60))),
            ("wrong issuer", with("iss", json!("someone-else"))),
            ("wrong audience", with("aud", json!(["someone-else"]))),
            ("blank subject", with("sub", json!("   "))),
            ("no exp", without("exp")),
            ("no subject", without("sub")),
            ("no issuer", without("iss")),
            ("no audience", without("aud")),
            ("HS256", sign(Algorithm::HS256, &valid_claims(), SECRET)),
            ("HS384", sign(Algorithm::HS384, &valid_claims(), SECRET)),
            (
                "other secret",
                sign(Algorithm::HS512, &valid_claims(), &SECRET.replace('s', "z")),
            ),
            ("tampered signature", tampered),
            ("garbage", "not.a.token".to_owned()),
            ("empty", String::new()),
        ];
        for (name, token) in cases {
            assert_eq!(keys.username_from(&token), None, "{name}");
        }
    }

    #[test]
    fn alg_none_is_refused() {
        let signed = sign(Algorithm::HS512, &valid_claims(), SECRET);
        let claims = signed.split('.').nth(1).expect("claims part");
        // base64url of {"alg":"none"}, and no signature.
        let token = format!("eyJhbGciOiJub25lIn0.{claims}.");
        assert_eq!(keys().username_from(&token), None);
    }
}
