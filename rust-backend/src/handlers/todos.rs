use std::fmt::Write;

use actix_web::{
    HttpRequest, HttpResponse,
    error::PathError,
    http::{Method, header::ALLOW},
    web,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use time::{OffsetDateTime, UtcOffset};

use crate::auth::middleware::AuthUser;
use crate::db::todos as db;
use crate::error::AppError;
use crate::json::ApiJson;
use crate::models::Todo;

const MAX_TODOS: i64 = 1000;
const MAX_TITLE_CHARS: usize = 255;

#[derive(Deserialize)]
pub struct CreateTodoRequest {
    title: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateTodoRequest {
    title: Option<String>,
    completed: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoResponse {
    id: i64,
    title: String,
    completed: bool,
    created_at: String,
}

impl From<Todo> for TodoResponse {
    fn from(todo: Todo) -> Self {
        TodoResponse {
            id: todo.id,
            title: todo.title,
            completed: todo.completed,
            created_at: java_instant(todo.created_at),
        }
    }
}

pub fn routes(cfg: &mut web::ServiceConfig) {
    // A resource per path, not #[get] and friends: a wrong method must be Java's 405 with Allow,
    // and HEAD on the list is a 200 that runs the same queries.
    cfg.service(
        web::resource("/api/todos")
            .route(web::get().to(list))
            .route(web::head().to(list))
            .route(web::post().to(create))
            .route(web::method(Method::OPTIONS).to(list_options))
            .default_service(web::to(list_methods)),
    )
    .service(
        web::resource("/api/todos/{id}")
            .route(web::get().to(get))
            .route(web::head().to(get))
            .route(web::put().to(update))
            .route(web::delete().to(delete))
            .route(web::method(Method::OPTIONS).to(todo_options))
            .default_service(web::to(todo_methods)),
    );
}

pub fn path_config() -> web::PathConfig {
    web::PathConfig::default().error_handler(bad_id)
}

async fn list(pool: web::Data<PgPool>, user: AuthUser) -> Result<HttpResponse, AppError> {
    let mut tx = pool.begin_with("BEGIN READ ONLY").await?;
    let todos = db::list(&mut tx, user.id).await?;
    tx.commit().await?;
    let body: Vec<TodoResponse> = todos.into_iter().map(TodoResponse::from).collect();
    Ok(HttpResponse::Ok().json(body))
}

async fn create(
    pool: web::Data<PgPool>,
    user: AuthUser,
    body: ApiJson<CreateTodoRequest>,
) -> Result<HttpResponse, AppError> {
    let raw = body.0.title.ok_or(AppError::InvalidContent)?;
    let title = clean_title(&raw)?;
    let mut tx = pool.begin().await?;
    // Creates at the same moment can all pass at 999, as in Java: at most one per pooled connection.
    if db::count(&mut tx, user.id).await? >= MAX_TODOS {
        tx.rollback().await?;
        return Err(AppError::TodoLimit);
    }
    let todo = db::insert(&mut tx, user.id, &title).await?;
    tx.commit().await?;
    Ok(HttpResponse::Created().json(TodoResponse::from(todo)))
}

async fn get(
    pool: web::Data<PgPool>,
    user: AuthUser,
    id: web::Path<i64>,
) -> Result<HttpResponse, AppError> {
    let mut tx = pool.begin_with("BEGIN READ ONLY").await?;
    let Some(todo) = db::find(&mut tx, user.id, id.into_inner()).await? else {
        tx.rollback().await?;
        return Err(AppError::NotFound);
    };
    tx.commit().await?;
    Ok(HttpResponse::Ok().json(TodoResponse::from(todo)))
}

async fn update(
    pool: web::Data<PgPool>,
    user: AuthUser,
    id: web::Path<i64>,
    body: ApiJson<UpdateTodoRequest>,
) -> Result<HttpResponse, AppError> {
    let UpdateTodoRequest { title, completed } = body.0;
    let title = title.as_deref().map(clean_title).transpose()?;
    let mut tx = pool.begin().await?;
    let Some(mut todo) = db::find(&mut tx, user.id, id.into_inner()).await? else {
        tx.rollback().await?;
        return Err(AppError::NotFound);
    };
    // Hibernate only sends an UPDATE when a value changed; match it, so both do the same database work.
    let mut changed = false;
    if let Some(title) = title.filter(|title| *title != todo.title) {
        todo.title = title;
        changed = true;
    }
    if let Some(completed) = completed.filter(|&completed| completed != todo.completed) {
        todo.completed = completed;
        changed = true;
    }
    if changed && !db::update(&mut tx, &todo).await? {
        tx.rollback().await?;
        return Err(AppError::NotFound);
    }
    tx.commit().await?;
    Ok(HttpResponse::Ok().json(TodoResponse::from(todo)))
}

async fn delete(
    pool: web::Data<PgPool>,
    user: AuthUser,
    id: web::Path<i64>,
) -> Result<HttpResponse, AppError> {
    let mut tx = pool.begin().await?;
    if !db::delete(&mut tx, user.id, id.into_inner()).await? {
        tx.rollback().await?;
        return Err(AppError::NotFound);
    }
    tx.commit().await?;
    Ok(HttpResponse::NoContent().finish())
}

async fn list_methods(req: HttpRequest) -> Result<HttpResponse, AppError> {
    Err(AppError::MethodNotAllowed {
        method: req.method().to_string(),
        allow: "GET, POST",
    })
}

async fn todo_methods(req: HttpRequest) -> Result<HttpResponse, AppError> {
    Err(AppError::MethodNotAllowed {
        method: req.method().to_string(),
        allow: "DELETE, GET, PUT",
    })
}

// Spring answers OPTIONS itself: 200, no body, its own Allow list (HEAD and OPTIONS included).
async fn list_options() -> HttpResponse {
    HttpResponse::Ok()
        .insert_header((ALLOW, "GET,HEAD,POST,OPTIONS"))
        .finish()
}

async fn todo_options() -> HttpResponse {
    HttpResponse::Ok()
        .insert_header((ALLOW, "PUT,GET,HEAD,DELETE,OPTIONS"))
        .finish()
}

fn bad_id(_err: PathError, req: &HttpRequest) -> actix_web::Error {
    let value = req.match_info().get("id").unwrap_or_default();
    AppError::BadId(value.to_owned()).into()
}

fn clean_title(raw: &str) -> Result<String, AppError> {
    if raw.contains('\0') {
        return Err(AppError::InvalidContent);
    }
    let title = raw.trim();
    let length = title.chars().count();
    if length == 0 || length > MAX_TITLE_CHARS {
        return Err(AppError::InvalidContent);
    }
    Ok(title.to_owned())
}

fn java_instant(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    let mut out = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second()
    );
    // Writing to a String can't fail.
    let _ = match at.nanosecond() {
        0 => Ok(()),
        n if n % 1_000_000 == 0 => write!(out, ".{:03}", n / 1_000_000),
        n if n % 1_000 == 0 => write!(out, ".{:06}", n / 1_000),
        n => write!(out, ".{n:09}"),
    };
    out.push('Z');
    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use actix_web::{
        body::to_bytes,
        http::{
            Method, StatusCode,
            header::{AUTHORIZATION, CONTENT_TYPE},
        },
        test::{self as web_test, TestRequest},
    };
    use sqlx::PgPool;

    use super::*;
    use crate::auth::jwt::JwtKeys;
    use crate::db::test_db::TestDb;
    use crate::handlers::auth::DummyHash;

    const SECRET: &str = "springvue-dev-secret-min-256-bits-for-hs256-please-override-in-prod";
    const NOT_FOUND: &str = r#"{"status":404,"title":"Not Found"}"#;
    const INVALID: &str =
        r#"{"detail":"Invalid request content.","status":400,"title":"Bad Request"}"#;
    const UNREADABLE: &str =
        r#"{"detail":"Failed to read request","status":400,"title":"Bad Request"}"#;
    const UNAUTHORIZED: &str = r#"{"status":401,"title":"Unauthorized"}"#;
    const FIREWALL: &str = r#"{"status":400,"title":"Bad Request"}"#;

    // The parity seed: alice owns todos 1-3, bob owns 4, capped is at the 1,000 cap.
    async fn seed(pool: &PgPool) {
        let sql = include_str!("../../../scripts/parity/seed.sql");
        let sql: String = sql
            .lines()
            .filter(|line| !line.starts_with('\\'))
            .collect::<Vec<_>>()
            .join("\n");
        sqlx::raw_sql(&sql)
            .execute(pool)
            .await
            .expect("seed.sql runs");
    }

    struct Case<'a> {
        name: &'a str,
        user: &'a str,
        method: Method,
        path: &'a str,
        body: Option<&'a str>,
        status: StatusCode,
        want: Option<&'a str>,
        allow: Option<&'a str>,
    }

    impl<'a> Case<'a> {
        fn allow(self, allow: &'a str) -> Self {
            Case {
                allow: Some(allow),
                ..self
            }
        }
    }

    fn case<'a>(
        name: &'a str,
        user: &'a str,
        method: Method,
        path: &'a str,
        body: Option<&'a str>,
        status: StatusCode,
        want: Option<&'a str>,
    ) -> Case<'a> {
        Case {
            name,
            user,
            method,
            path,
            body,
            status,
            want,
            allow: None,
        }
    }

    #[actix_web::test]
    async fn todos_answer_like_java() {
        let db = TestDb::migrated().await;
        let pool = db.app_pool().await;
        seed(&pool).await;
        let keys = JwtKeys::new(SECRET, Duration::from_secs(1800));
        let token = |user: &str| keys.issue(user).expect("token issues");
        let (alice, bob, capped) = (token("alice"), token("bob"), token("capped"));

        let app = web_test::init_service(api_app!(
            web::Data::new(pool.clone()),
            web::Data::new(JwtKeys::new(SECRET, Duration::from_secs(1800))),
            web::Data::new(DummyHash::generate().expect("dummy hash"))
        ))
        .await;

        let emoji_255 = format!(r#"{{"title":"{}"}}"#, "😀".repeat(255));
        let emoji_256 = format!(r#"{{"title":"{}"}}"#, "😀".repeat(256));
        let foo = Method::from_bytes(b"FOO").expect("valid method");
        // Bodies copied from Java's parity results (2026-12-26).
        #[rustfmt::skip]
        let cases = [
            case("list", "alice", Method::GET, "/api/todos", None, StatusCode::OK, Some(r#"[{"id":3,"title":"six digits","completed":false,"createdAt":"2026-01-02T03:04:05.123456Z"},{"id":2,"title":"two digits","completed":true,"createdAt":"2026-01-02T03:04:05.120Z"},{"id":1,"title":"whole second","completed":false,"createdAt":"2026-01-02T03:04:05Z"}]"#)),
            case("head list", "alice", Method::HEAD, "/api/todos", None, StatusCode::OK, None),
            case("get own", "alice", Method::GET, "/api/todos/3", None, StatusCode::OK, Some(r#"{"id":3,"title":"six digits","completed":false,"createdAt":"2026-01-02T03:04:05.123456Z"}"#)),
            case("get another user's", "alice", Method::GET, "/api/todos/4", None, StatusCode::NOT_FOUND, Some(NOT_FOUND)),
            case("head a todo", "alice", Method::HEAD, "/api/todos/3", None, StatusCode::OK, None),
            case("get missing", "alice", Method::GET, "/api/todos/999999", None, StatusCode::NOT_FOUND, Some(NOT_FOUND)),
            case("get, id with a plus", "bob", Method::GET, "/api/todos/+4", None, StatusCode::OK, None),
            case("get, id not a number", "alice", Method::GET, "/api/todos/abc", None, StatusCode::BAD_REQUEST, Some(r#"{"detail":"Failed to convert 'id' with value: 'abc'","status":400,"title":"Bad Request"}"#)),
            case("get, id overflows", "alice", Method::GET, "/api/todos/99999999999999999999", None, StatusCode::BAD_REQUEST, Some(r#"{"detail":"Failed to convert 'id' with value: '99999999999999999999'","status":400,"title":"Bad Request"}"#)),
            case("create, padded with Unicode spaces", "bob", Method::POST, "/api/todos", Some("{\"title\":\"\u{a0} eggs \u{2003}\"}"), StatusCode::CREATED, None),
            case("create, 255 emoji", "bob", Method::POST, "/api/todos", Some(&emoji_255), StatusCode::CREATED, None),
            case("create, 256 emoji", "bob", Method::POST, "/api/todos", Some(&emoji_256), StatusCode::BAD_REQUEST, Some(INVALID)),
            case("create, blank title", "bob", Method::POST, "/api/todos", Some(r#"{"title":"   "}"#), StatusCode::BAD_REQUEST, Some(INVALID)),
            case("create, only non-breaking spaces", "bob", Method::POST, "/api/todos", Some("{\"title\":\"\u{a0}\u{a0}\"}"), StatusCode::BAD_REQUEST, Some(INVALID)),
            case("create, missing title", "bob", Method::POST, "/api/todos", Some("{}"), StatusCode::BAD_REQUEST, Some(INVALID)),
            case("create, null title", "bob", Method::POST, "/api/todos", Some(r#"{"title":null}"#), StatusCode::BAD_REQUEST, Some(INVALID)),
            case("create, number title", "bob", Method::POST, "/api/todos", Some(r#"{"title":5}"#), StatusCode::BAD_REQUEST, Some(UNREADABLE)),
            case("create, NUL in title", "bob", Method::POST, "/api/todos", Some(r#"{"title":"a\u0000b"}"#), StatusCode::BAD_REQUEST, Some(INVALID)),
            case("create, at the cap", "capped", Method::POST, "/api/todos", Some(r#"{"title":"one more"}"#), StatusCode::CONFLICT, Some(r#"{"detail":"You can have at most 1000 todos.","status":409,"title":"Conflict"}"#)),
            case("update title", "alice", Method::PUT, "/api/todos/1", Some(r#"{"title":"oat milk"}"#), StatusCode::OK, Some(r#"{"id":1,"title":"oat milk","completed":false,"createdAt":"2026-01-02T03:04:05Z"}"#)),
            case("update completed", "alice", Method::PUT, "/api/todos/1", Some(r#"{"completed":true}"#), StatusCode::OK, Some(r#"{"id":1,"title":"oat milk","completed":true,"createdAt":"2026-01-02T03:04:05Z"}"#)),
            case("update nothing", "alice", Method::PUT, "/api/todos/1", Some("{}"), StatusCode::OK, Some(r#"{"id":1,"title":"oat milk","completed":true,"createdAt":"2026-01-02T03:04:05Z"}"#)),
            case("update, completed null", "alice", Method::PUT, "/api/todos/1", Some(r#"{"completed":null}"#), StatusCode::OK, Some(r#"{"id":1,"title":"oat milk","completed":true,"createdAt":"2026-01-02T03:04:05Z"}"#)),
            case("update, blank title", "alice", Method::PUT, "/api/todos/1", Some(r#"{"title":" "}"#), StatusCode::BAD_REQUEST, Some(INVALID)),
            case("update, string for completed", "alice", Method::PUT, "/api/todos/1", Some(r#"{"completed":"true"}"#), StatusCode::BAD_REQUEST, Some(UNREADABLE)),
            case("update another user's", "alice", Method::PUT, "/api/todos/4", Some(r#"{"title":"mine now"}"#), StatusCode::NOT_FOUND, Some(NOT_FOUND)),
            case("update missing, bad title", "alice", Method::PUT, "/api/todos/999999", Some(r#"{"title":""}"#), StatusCode::BAD_REQUEST, Some(INVALID)),
            case("update, bad id and bad body", "alice", Method::PUT, "/api/todos/abc", Some("{nope"), StatusCode::BAD_REQUEST, Some(r#"{"detail":"Failed to convert 'id' with value: 'abc'","status":400,"title":"Bad Request"}"#)),
            case("delete another user's", "alice", Method::DELETE, "/api/todos/4", None, StatusCode::NOT_FOUND, Some(NOT_FOUND)),
            case("delete own", "alice", Method::DELETE, "/api/todos/2", None, StatusCode::NO_CONTENT, Some("")),
            case("delete again", "alice", Method::DELETE, "/api/todos/2", None, StatusCode::NOT_FOUND, Some(NOT_FOUND)),
            case("get deleted", "alice", Method::GET, "/api/todos/2", None, StatusCode::NOT_FOUND, Some(NOT_FOUND)),
            case("PATCH a todo", "alice", Method::PATCH, "/api/todos/3", None, StatusCode::METHOD_NOT_ALLOWED, Some(r#"{"detail":"Method 'PATCH' is not supported.","status":405,"title":"Method Not Allowed"}"#)).allow("DELETE, GET, PUT"),
            case("DELETE the list", "alice", Method::DELETE, "/api/todos", None, StatusCode::METHOD_NOT_ALLOWED, Some(r#"{"detail":"Method 'DELETE' is not supported.","status":405,"title":"Method Not Allowed"}"#)).allow("GET, POST"),
            case("unknown path", "alice", Method::GET, "/api/nope", None, StatusCode::NOT_FOUND, Some(NOT_FOUND)),
            case("OPTIONS the list", "alice", Method::OPTIONS, "/api/todos", None, StatusCode::OK, Some("")).allow("GET,HEAD,POST,OPTIONS"),
            case("OPTIONS a todo", "alice", Method::OPTIONS, "/api/todos/3", None, StatusCode::OK, Some("")).allow("PUT,GET,HEAD,DELETE,OPTIONS"),
            case("OPTIONS, no token", "nobody", Method::OPTIONS, "/api/todos/3", None, StatusCode::UNAUTHORIZED, Some(UNAUTHORIZED)),
            case("create, BOM first", "bob", Method::POST, "/api/todos", Some("\u{feff}{\"title\":\"bom\"}"), StatusCode::CREATED, None),
            case("rejected path", "alice", Method::GET, "/api/todos;x", None, StatusCode::BAD_REQUEST, Some(FIREWALL)),
            case("rejected path, no token", "nobody", Method::GET, "/api/todos%2F3", None, StatusCode::BAD_REQUEST, Some(FIREWALL)),
            case("unknown method", "alice", foo.clone(), "/api/todos", None, StatusCode::BAD_REQUEST, Some(FIREWALL)),
            case("unknown method, no token", "nobody", foo, "/api/todos", None, StatusCode::BAD_REQUEST, Some(FIREWALL)),
            case("TRACE, no token", "nobody", Method::TRACE, "/api/todos", None, StatusCode::METHOD_NOT_ALLOWED, Some(r#"{"detail":"Method 'TRACE' is not supported.","status":405,"title":"Method Not Allowed"}"#)).allow("DELETE, GET, HEAD, OPTIONS, POST, PUT"),
            case("login, encoded letter in path", "nobody", Method::POST, "/api/auth/%6Cogin", Some("{nope"), StatusCode::BAD_REQUEST, Some(UNREADABLE)),
        ];

        for c in cases {
            let token = match c.user {
                "alice" => Some(&alice),
                "bob" => Some(&bob),
                "capped" => Some(&capped),
                _ => None,
            };
            let mut req = TestRequest::default().method(c.method.clone()).uri(c.path);
            if let Some(token) = token {
                req = req.insert_header((AUTHORIZATION, format!("Bearer {token}")));
            }
            if let Some(body) = c.body {
                req = req
                    .insert_header((CONTENT_TYPE, "application/json"))
                    .set_payload(body.to_owned());
            }
            let response = web_test::call_service(&app, req.to_request()).await;
            assert_eq!(response.status(), c.status, "{}", c.name);
            let allow = response
                .headers()
                .get("allow")
                .map(|v| v.to_str().expect("ASCII").to_owned());
            let body = to_bytes(response.into_body()).await.expect("body reads");
            if let Some(want) = c.want {
                assert_eq!(body, want, "{}", c.name);
            }
            assert_eq!(allow.as_deref(), c.allow, "{}", c.name);
        }

        let eggs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM todos JOIN users ON users.id = todos.user_id \
             WHERE users.username = 'bob' AND todos.title = 'eggs'",
        )
        .fetch_one(&pool)
        .await
        .expect("count runs");
        assert_eq!(eggs, 1, "the padded title was stored trimmed");

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM todos WHERE user_id = 3")
            .fetch_one(&pool)
            .await
            .expect("count runs");
        assert_eq!(count, 1000, "the refused create rolled back");
    }

    #[test]
    fn titles_follow_javas_rule() {
        assert_eq!(
            clean_title("\u{a0} milk \u{2003}").ok().as_deref(),
            Some("milk")
        );
        assert_eq!(
            clean_title(&"😀".repeat(255))
                .ok()
                .map(|t| t.chars().count()),
            Some(255)
        );
        assert!(
            clean_title(&format!("  {}  ", "a".repeat(255))).is_ok(),
            "counted after trimming"
        );
        for bad in ["", "   ", "\u{a0}", &"a".repeat(256), "a\0b"] {
            assert!(
                matches!(clean_title(bad), Err(AppError::InvalidContent)),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn times_print_like_javas_instant() {
        use time::macros::datetime;
        let cases = [
            (datetime!(2026-01-02 03:04:05 UTC), "2026-01-02T03:04:05Z"),
            (
                datetime!(2026-01-02 03:04:05.12 UTC),
                "2026-01-02T03:04:05.120Z",
            ),
            (
                datetime!(2026-01-02 03:04:05.123456 UTC),
                "2026-01-02T03:04:05.123456Z",
            ),
            (
                datetime!(2026-01-02 03:04:05.1234567 UTC),
                "2026-01-02T03:04:05.123456700Z",
            ),
            (
                datetime!(2026-01-02 22:04:05 -05:00),
                "2026-01-03T03:04:05Z",
            ),
        ];
        for (at, want) in cases {
            assert_eq!(java_instant(at), want);
        }
    }
}
