use sqlx::PgPool;

use crate::models::User;

const DEV_USERNAME: &str = "user";
const DEV_PASSWORD: &str = "password";
// Java's BCryptPasswordEncoder(10) writes $2a$, so hashes made by either backend log in on both.
pub const BCRYPT_COST: u32 = 10;

pub async fn find_by_username(pool: &PgPool, username: &str) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as("SELECT id, username, password_hash, created_at FROM users WHERE username = $1")
        .bind(username)
        .fetch_optional(pool)
        .await
}

// Dev only. True if it created user / password, false if that user already existed.
pub async fn seed_dev_user(pool: &PgPool) -> Result<bool, sqlx::Error> {
    if find_by_username(pool, DEV_USERNAME).await?.is_some() {
        return Ok(false);
    }
    let hash = bcrypt::hash_with_result(DEV_PASSWORD, BCRYPT_COST)
        .map_err(|e| sqlx::Error::Encode(Box::new(e)))?
        .format_for_version(bcrypt::Version::TwoA);
    let created = sqlx::query(
        "INSERT INTO users (username, password_hash, created_at) VALUES ($1, $2, now()) \
         ON CONFLICT (username) DO NOTHING",
    )
    .bind(DEV_USERNAME)
    .bind(hash)
    .execute(pool)
    .await?;
    Ok(created.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_db::TestDb;

    #[actix_web::test]
    async fn dev_user_is_seeded_once_and_found_by_exact_name() {
        let db = TestDb::migrated().await;
        let pool = db.app_pool().await;

        assert!(
            find_by_username(&pool, DEV_USERNAME)
                .await
                .expect("query runs")
                .is_none()
        );
        assert!(seed_dev_user(&pool).await.expect("first seed runs"));
        assert!(!seed_dev_user(&pool).await.expect("second seed runs"));

        let user = find_by_username(&pool, DEV_USERNAME)
            .await
            .expect("query runs")
            .expect("user exists");
        assert_eq!(user.username, DEV_USERNAME);
        assert!(
            user.password_hash.starts_with("$2a$10$"),
            "{}",
            user.password_hash
        );
        assert!(bcrypt::verify(DEV_PASSWORD, &user.password_hash).expect("hash parses"));

        for other in ["User", " user", "user ", ""] {
            let found = find_by_username(&pool, other).await.expect("query runs");
            assert!(found.is_none(), "{other:?}");
        }
    }
}
