use sqlx::PgConnection;

use crate::models::{Todo, UserId};

// Every query filters on user_id in SQL; none loads a todo by id alone. Handlers pass &mut *tx,
// so BEGIN and COMMIT stay with the handler, like Java's @Transactional.

pub async fn list(conn: &mut PgConnection, owner: UserId) -> Result<Vec<Todo>, sqlx::Error> {
    todo!()
}

pub async fn count(conn: &mut PgConnection, owner: UserId) -> Result<i64, sqlx::Error> {
    todo!()
}

pub async fn insert(
    conn: &mut PgConnection,
    owner: UserId,
    title: &str,
) -> Result<Todo, sqlx::Error> {
    todo!()
}

pub async fn find(
    conn: &mut PgConnection,
    owner: UserId,
    id: i64,
) -> Result<Option<Todo>, sqlx::Error> {
    todo!()
}

// False if no row matched: the todo was deleted after it was loaded (a 404, like Java).
pub async fn update(conn: &mut PgConnection, todo: &Todo) -> Result<bool, sqlx::Error> {
    todo!()
}

pub async fn delete(conn: &mut PgConnection, owner: UserId, id: i64) -> Result<bool, sqlx::Error> {
    todo!()
}
