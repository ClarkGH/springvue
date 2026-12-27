use sqlx::PgPool;

use crate::models::User;

pub async fn find_by_username(pool: &PgPool, username: &str) -> Result<Option<User>, sqlx::Error> {
    todo!()
}

pub async fn seed_dev_user(pool: &PgPool) -> Result<bool, sqlx::Error> {
    todo!()
}
