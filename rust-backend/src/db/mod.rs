pub mod todos;
pub mod users;

use std::fmt;

use sqlx::PgPool;

#[derive(Debug)]
pub enum StartupError {
    Connect(sqlx::Error),
    SchemaMissing,
    Query(sqlx::Error),
}

impl fmt::Display for StartupError {
    // Never prints DATABASE_URL: it holds the password.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}

pub async fn connect(database_url: &str) -> Result<PgPool, StartupError> {
    todo!()
}

pub async fn check_schema(pool: &PgPool) -> Result<(), StartupError> {
    todo!()
}
