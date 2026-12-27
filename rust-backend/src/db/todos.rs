use sqlx::PgConnection;

use crate::models::{Todo, UserId};

// Every query filters on user_id in SQL; none loads a todo by id alone. Handlers pass &mut *tx,
// so BEGIN and COMMIT stay with the handler, like Java's @Transactional.

pub async fn list(conn: &mut PgConnection, owner: UserId) -> Result<Vec<Todo>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, title, completed, created_at, user_id FROM todos WHERE user_id = $1 \
         ORDER BY created_at DESC",
    )
    .bind(owner.0)
    .fetch_all(conn)
    .await
}

pub async fn count(conn: &mut PgConnection, owner: UserId) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM todos WHERE user_id = $1")
        .bind(owner.0)
        .fetch_one(conn)
        .await
}

pub async fn insert(
    conn: &mut PgConnection,
    owner: UserId,
    title: &str,
) -> Result<Todo, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO todos (title, completed, created_at, user_id) VALUES ($1, false, now(), $2) \
         RETURNING id, title, completed, created_at, user_id",
    )
    .bind(title)
    .bind(owner.0)
    .fetch_one(conn)
    .await
}

pub async fn find(
    conn: &mut PgConnection,
    owner: UserId,
    id: i64,
) -> Result<Option<Todo>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, title, completed, created_at, user_id FROM todos WHERE id = $1 AND user_id = $2",
    )
        .bind(id)
        .bind(owner.0)
        .fetch_optional(conn)
        .await
}

// False if no row matched: the todo was deleted after it was loaded (a 404, like Java).
pub async fn update(conn: &mut PgConnection, todo: &Todo) -> Result<bool, sqlx::Error> {
    let result =
        sqlx::query("UPDATE todos SET title = $1, completed = $2 WHERE id = $3 AND user_id = $4")
            .bind(&todo.title)
            .bind(todo.completed)
            .bind(todo.id)
            .bind(todo.user_id)
            .execute(conn)
            .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn delete(conn: &mut PgConnection, owner: UserId, id: i64) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("DELETE FROM todos WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(owner.0)
        .execute(conn)
        .await?;
    Ok(result.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    use sqlx::PgPool;

    use super::*;
    use crate::db::test_db::TestDb;

    async fn add_user(pool: &PgPool, name: &str) -> UserId {
        let id = sqlx::query_scalar(
            "INSERT INTO users (username, password_hash, created_at) VALUES ($1, 'x', now()) RETURNING id",
        )
        .bind(name)
        .fetch_one(pool)
        .await
        .expect("user inserts");
        UserId(id)
    }

    #[actix_web::test]
    async fn todos_are_only_reachable_through_their_owner() {
        let db = TestDb::migrated().await;
        let pool = db.app_pool().await;
        let alice = add_user(&pool, "alice").await;
        let bob = add_user(&pool, "bob").await;

        let mut tx = pool.begin().await.expect("begin");
        insert(&mut tx, alice, "never saved")
            .await
            .expect("insert runs");
        tx.rollback().await.expect("rollback");

        let mut conn = pool.acquire().await.expect("connection");
        assert_eq!(
            count(&mut conn, alice).await.expect("count runs"),
            0,
            "rolled back with the handler's transaction"
        );

        let first = insert(&mut conn, alice, "first")
            .await
            .expect("insert runs");
        assert_eq!(
            (first.title.as_str(), first.completed, first.user_id),
            ("first", false, alice.0)
        );
        let second = insert(&mut conn, alice, "second")
            .await
            .expect("insert runs");
        let bobs = insert(&mut conn, bob, "bob's").await.expect("insert runs");

        assert_eq!(count(&mut conn, alice).await.expect("count runs"), 2);
        let ids: Vec<i64> = list(&mut conn, alice)
            .await
            .expect("list runs")
            .iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(ids, [second.id, first.id], "newest first, only alice's");

        let found = find(&mut conn, alice, first.id)
            .await
            .expect("find runs")
            .expect("own todo");
        assert_eq!(
            found.created_at, first.created_at,
            "read back exactly as inserted"
        );
        assert!(
            find(&mut conn, alice, bobs.id)
                .await
                .expect("find runs")
                .is_none()
        );
        assert!(
            find(&mut conn, alice, i64::MAX)
                .await
                .expect("find runs")
                .is_none()
        );

        let mut changed = found.clone();
        changed.title = "renamed".into();
        changed.completed = true;
        assert!(update(&mut conn, &changed).await.expect("update runs"));
        let reread = find(&mut conn, alice, first.id)
            .await
            .expect("find runs")
            .expect("still there");
        assert_eq!((reread.title.as_str(), reread.completed), ("renamed", true));

        let mut stolen = bobs.clone();
        stolen.user_id = alice.0;
        assert!(
            !update(&mut conn, &stolen).await.expect("update runs"),
            "owner must match"
        );

        assert!(
            !delete(&mut conn, alice, bobs.id)
                .await
                .expect("delete runs")
        );
        assert!(
            delete(&mut conn, alice, first.id)
                .await
                .expect("delete runs")
        );
        assert!(
            !delete(&mut conn, alice, first.id)
                .await
                .expect("delete runs")
        );
        assert!(
            !update(&mut conn, &changed).await.expect("update runs"),
            "deleted after loading"
        );
        assert_eq!(count(&mut conn, bob).await.expect("count runs"), 1);
    }
}
