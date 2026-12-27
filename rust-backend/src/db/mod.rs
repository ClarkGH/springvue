pub mod todos;
pub mod users;

#[cfg(test)]
pub mod test_db;

use std::fmt;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

// Java's Hikari settings (application-bench.yml): a fixed pool of 10, 5 s wait for a connection.
const POOL_SIZE: u32 = 10;
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum StartupError {
    Connect(sqlx::Error),
    SchemaMissing,
    Query(sqlx::Error),
}

impl fmt::Display for StartupError {
    // Never prints DATABASE_URL: it holds the password.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartupError::Connect(e) => write!(f, "could not connect to the database: {e}"),
            StartupError::SchemaMissing => write!(
                f,
                "the database has no users or todos table: run backend/db/migrate.sh or start Java once"
            ),
            StartupError::Query(e) => write!(f, "could not check the database schema: {e}"),
        }
    }
}

pub async fn connect(database_url: &str) -> Result<PgPool, StartupError> {
    PgPoolOptions::new()
        .max_connections(POOL_SIZE)
        .min_connections(POOL_SIZE)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        // sqlx would ping before every acquire; Hikari skips its check for connections used in
        // the last 500 ms, so under load Java never pays that round trip.
        .test_before_acquire(false)
        .connect(database_url)
        .await
        .map_err(StartupError::Connect)
}

pub async fn check_schema(pool: &PgPool) -> Result<(), StartupError> {
    let found: bool = sqlx::query_scalar(
        "SELECT to_regclass('public.users') IS NOT NULL AND to_regclass('public.todos') IS NOT NULL",
    )
    .fetch_one(pool)
    .await
    .map_err(StartupError::Query)?;
    if found {
        Ok(())
    } else {
        Err(StartupError::SchemaMissing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_db::TestDb;

    #[actix_web::test]
    async fn connect_errors_never_print_the_password() {
        for url in [
            "postgres://springvue_app:hunter2-secret@127.0.0.1:1/springvue",
            "postgres://springvue_app:hunter2-secret@127.0.0.1:notaport/springvue",
        ] {
            let err = connect(url).await.expect_err(url);
            assert!(matches!(err, StartupError::Connect(_)), "{err:?}");
            assert!(!err.to_string().contains("hunter2"), "{err}");
        }
    }

    #[actix_web::test]
    async fn schema_check_needs_the_migrations() {
        let db = TestDb::with_roles().await;

        let wrong = db.url("springvue_app", "wrong-secret");
        let err = connect(&wrong).await.expect_err("wrong password");
        assert!(!err.to_string().contains("wrong-secret"), "{err}");

        let pool = db.app_pool().await;
        let err = check_schema(&pool).await.expect_err("no tables yet");
        assert!(matches!(err, StartupError::SchemaMissing), "{err:?}");

        db.migrate();
        check_schema(&pool).await.expect("tables exist");
        assert_eq!(
            pool.size(),
            POOL_SIZE,
            "every connection opens at startup, like Hikari"
        );
    }
}
