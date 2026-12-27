use sqlx::PgPool;

use crate::models::User;

pub async fn find_by_username(pool: &PgPool, username: &str) -> Result<Option<User>, sqlx::Error> {
    todo!()
}

// Dev only. True if it created user / password, false if that user already existed.
pub async fn seed_dev_user(pool: &PgPool) -> Result<bool, sqlx::Error> {
    todo!()
}
