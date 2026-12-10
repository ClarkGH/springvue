use std::fmt;
use std::time::Duration;

const MIN_SECRET_BYTES: usize = 64;
const DEFAULT_LIFETIME_MS: u64 = 1_800_000;

// Must match JwtService.PUBLISHED_SECRETS in the Java backend.
const PUBLISHED_SECRETS: [&str; 2] = [
    "springvue-dev-secret-min-256-bits-for-hs256-please-override-in-prod",
    "your-min-32-byte-secret-for-hs256-at-least-256-bits-recommended",
];

pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub jwt_lifetime: Duration,
    pub dev: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
    Missing(&'static str),
    SecretTooShort { bytes: usize },
    PublishedSecret,
    InvalidLifetime,
}

impl Config {
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let dev = get("RUST_ENV").as_deref() == Some("dev");
        let database_url = required(&get, "DATABASE_URL")?;
        let jwt_secret = required(&get, "APP_JWT_SECRET")?;

        // Same order as Java: length is checked before the published list.
        let bytes = jwt_secret.len();
        if bytes < MIN_SECRET_BYTES {
            return Err(ConfigError::SecretTooShort { bytes });
        }
        if !dev && PUBLISHED_SECRETS.contains(&jwt_secret.as_str()) {
            return Err(ConfigError::PublishedSecret);
        }

        let lifetime_ms = match get("APP_JWT_EXPIRATION_MS") {
            None => DEFAULT_LIFETIME_MS,
            Some(raw) => match raw.parse::<u64>() {
                Ok(ms) if ms > 0 => ms,
                _ => return Err(ConfigError::InvalidLifetime),
            },
        };

        Ok(Config {
            database_url,
            jwt_secret,
            jwt_lifetime: Duration::from_millis(lifetime_ms),
            dev,
        })
    }
}

// Blank counts as missing, like Java's @NotBlank. The value itself is kept untrimmed.
fn required(
    get: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<String, ConfigError> {
    match get(name) {
        Some(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(ConfigError::Missing(name)),
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Missing(name) => {
                write!(f, "{name} is missing: set it in the environment or in rust-backend/.env")
            }
            ConfigError::SecretTooShort { bytes } => write!(
                f,
                "APP_JWT_SECRET must be at least {MIN_SECRET_BYTES} bytes (got {bytes})"
            ),
            ConfigError::PublishedSecret => write!(
                f,
                "APP_JWT_SECRET is a published example secret, which is only allowed with \
                 RUST_ENV=dev. Set APP_JWT_SECRET to a new value (openssl rand -base64 64)."
            ),
            ConfigError::InvalidLifetime => write!(
                f,
                "APP_JWT_EXPIRATION_MS must be a whole number of milliseconds above 0"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const DB: &str = "postgres://springvue_app@localhost/springvue";
    const DEV_SECRET: &str = PUBLISHED_SECRETS[0];
    const EXAMPLE_SECRET: &str = PUBLISHED_SECRETS[1];

    fn load(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|key| map.get(key).cloned())
    }

    // Config has no Debug (it holds the secret), so tests can't unwrap the Ok side.
    fn load_ok(vars: &[(&str, &str)]) -> Config {
        match load(vars) {
            Ok(config) => config,
            Err(e) => panic!("expected Ok, got {e}"),
        }
    }

    fn secret(bytes: usize) -> String {
        "x".repeat(bytes)
    }

    #[test]
    fn loads_valid_config_with_default_lifetime() {
        let s = secret(64);
        let config = load_ok(&[("DATABASE_URL", DB), ("APP_JWT_SECRET", &s)]);
        assert_eq!(config.database_url, DB);
        assert_eq!(config.jwt_secret, s);
        assert_eq!(config.jwt_lifetime, Duration::from_millis(1_800_000));
        assert!(!config.dev);
    }

    #[test]
    fn missing_database_url() {
        let s = secret(64);
        assert_eq!(
            load(&[("APP_JWT_SECRET", &s)]).err(),
            Some(ConfigError::Missing("DATABASE_URL"))
        );
    }

    #[test]
    fn missing_or_blank_secret() {
        assert_eq!(
            load(&[("DATABASE_URL", DB)]).err(),
            Some(ConfigError::Missing("APP_JWT_SECRET"))
        );
        assert_eq!(
            load(&[("DATABASE_URL", DB), ("APP_JWT_SECRET", "   ")]).err(),
            Some(ConfigError::Missing("APP_JWT_SECRET"))
        );
    }

    #[test]
    fn secret_of_63_bytes_is_too_short() {
        let s = secret(63);
        assert_eq!(
            load(&[("DATABASE_URL", DB), ("APP_JWT_SECRET", &s)]).err(),
            Some(ConfigError::SecretTooShort { bytes: 63 })
        );
    }

    #[test]
    fn secret_length_counts_bytes_not_characters() {
        let s = "é".repeat(32);
        assert_eq!(s.chars().count(), 32);
        let config = load_ok(&[("DATABASE_URL", DB), ("APP_JWT_SECRET", &s)]);
        assert_eq!(config.jwt_secret.len(), 64);
    }

    #[test]
    fn dev_secret_refused_outside_dev() {
        assert_eq!(
            load(&[("DATABASE_URL", DB), ("APP_JWT_SECRET", DEV_SECRET)]).err(),
            Some(ConfigError::PublishedSecret)
        );
        assert_eq!(
            load(&[("DATABASE_URL", DB), ("APP_JWT_SECRET", DEV_SECRET), ("RUST_ENV", "prod")])
                .err(),
            Some(ConfigError::PublishedSecret)
        );
    }

    #[test]
    fn dev_secret_allowed_in_dev() {
        let config = load_ok(&[
            ("DATABASE_URL", DB),
            ("APP_JWT_SECRET", DEV_SECRET),
            ("RUST_ENV", "dev"),
        ]);
        assert!(config.dev);
    }

    #[test]
    fn rust_env_is_case_sensitive() {
        assert_eq!(
            load(&[("DATABASE_URL", DB), ("APP_JWT_SECRET", DEV_SECRET), ("RUST_ENV", "DEV")])
                .err(),
            Some(ConfigError::PublishedSecret)
        );
    }

    #[test]
    fn example_secret_fails_on_length_even_in_dev() {
        for env in ["dev", "prod"] {
            assert_eq!(
                load(&[
                    ("DATABASE_URL", DB),
                    ("APP_JWT_SECRET", EXAMPLE_SECRET),
                    ("RUST_ENV", env),
                ])
                .err(),
                Some(ConfigError::SecretTooShort { bytes: 63 })
            );
        }
    }

    #[test]
    fn custom_lifetime() {
        let s = secret(64);
        let config = load_ok(&[
            ("DATABASE_URL", DB),
            ("APP_JWT_SECRET", &s),
            ("APP_JWT_EXPIRATION_MS", "60000"),
        ]);
        assert_eq!(config.jwt_lifetime, Duration::from_secs(60));
    }

    #[test]
    fn bad_lifetimes_are_rejected() {
        let s = secret(64);
        for raw in ["0", "-5", "abc", "", "1.5", "99999999999999999999"] {
            assert_eq!(
                load(&[
                    ("DATABASE_URL", DB),
                    ("APP_JWT_SECRET", &s),
                    ("APP_JWT_EXPIRATION_MS", raw),
                ])
                .err(),
                Some(ConfigError::InvalidLifetime),
                "lifetime {raw:?}"
            );
        }
    }

    #[test]
    fn env_example_loads_and_shares_javas_dev_secret() {
        let vars: Vec<(&str, &str)> = include_str!("../.env.example")
            .lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
            .filter_map(|line| line.split_once('='))
            .collect();
        let config = load_ok(&vars);
        assert!(config.dev);
        assert_eq!(config.jwt_secret, DEV_SECRET);

        let without_dev: Vec<_> = vars.into_iter().filter(|(k, _)| *k != "RUST_ENV").collect();
        assert_eq!(load(&without_dev).err(), Some(ConfigError::PublishedSecret));
    }

    #[test]
    fn messages_never_contain_the_secret() {
        let errors = [
            load(&[("DATABASE_URL", DB), ("APP_JWT_SECRET", DEV_SECRET)]),
            load(&[("DATABASE_URL", DB), ("APP_JWT_SECRET", EXAMPLE_SECRET)]),
        ];
        for result in errors {
            let Err(e) = result else { panic!("expected an error") };
            let message = e.to_string();
            assert!(!message.contains(DEV_SECRET), "{message}");
            assert!(!message.contains(EXAMPLE_SECRET), "{message}");
        }
    }
}
