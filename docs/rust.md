# Design — Rust (Actix) Backend

Implementation details for the Actix-web backend. See [General design](design.md) for scope, data model, API contract, and shared conventions.

---

## Stack

| Concern       | Crate           | Notes                                  |
|---------------|-----------------|----------------------------------------|
| HTTP server   | **actix-web**   | Extractor-based handlers, middleware   |
| Async runtime | tokio, through actix-web | Actix starts its own runtime; no direct `tokio` dependency |
| DB            | **sqlx**        | Async Postgres; runtime `query_as` to start, so builds need no live DB |
| Migrations    | none            | Flyway (Java) owns the schema          |
| JSON          | **serde**, **serde_json** | DTOs, request/response bodies |
| Timestamps    | **time**        | `createdAt` as `OffsetDateTime`; picked over `chrono`, which RustSec lists as unmaintained |
| JWT           | **jsonwebtoken**| HS512 sign/verify                      |
| Passwords     | **bcrypt**      | Hash (seed), verify (login)            |
| Config        | **dotenvy**     | Load `.env`                            |
| Logging       | **log**, **env_logger** | `RUST_LOG` sets the level; `info` by default |

---

## Schema

Rust uses the same `springvue` database and the tables Flyway creates (`backend/src/main/resources/db/migration/`). It runs no migrations, so the two backends can't drift apart. The migrations must have run before Rust starts: start Java once, or run `backend/db/migrate.sh`, which applies them with Flyway's own image. At startup Rust checks that the tables exist and exits with a clear message if they don't.

**Database role**: log in as `springvue_app`, the runtime role from `backend/db/roles.sql`, never the schema owner. Keep credentials in `.env`.

---

## Project layout (WIP)

```text
rust-backend/
├── Cargo.toml
├── .env.example
└── src/
    ├── main.rs          # Startup, and api_app!: the one app wiring main and tests share
    ├── config.rs        # DB URL, JWT secret, etc. from env
    ├── error.rs         # AppError → ProblemDetail responses
    ├── body_limit.rs    # 413 for bodies over 16 KB, before auth
    ├── firewall.rs      # 400 for the paths and methods Spring Security's firewall refuses
    ├── json.rs          # ApiJson: reads request bodies the way Spring does
    ├── auth/
    │   ├── mod.rs
    │   ├── jwt.rs       # Generate / validate JWT
    │   └── middleware.rs # Auth check before routing; AuthUser extractor for handlers
    ├── db/
    │   ├── mod.rs       # Pool, schema check
    │   ├── users.rs     # User lookup, dev seed
    │   ├── todos.rs     # Todo queries, each filtered by owner
    │   └── test_db.rs   # Tests only: throwaway Postgres with roles and migrations
    ├── handlers/
    │   ├── mod.rs
    │   ├── auth.rs      # POST /api/auth/login, with its DTOs
    │   └── todos.rs     # CRUD /api/todos, with its DTOs
    └── models.rs        # User, Todo, UserId: database rows
```

---

## Models and DTOs

- **User**: `id`, `username`, `password_hash`, `created_at`. Use `sqlx::FromRow` for DB mapping. No `Debug`, so a log line can't print the hash.
- **Todo**: `id`, `title`, `completed`, `created_at`, `user_id`. Same.
- **UserId**: the owner's id as its own type, so a todo id can't be passed where the owner belongs.
- **DTOs** (next to their handlers): Request/response structs with `serde::Serialize` / `Deserialize`. Use `#[serde(rename_all = "camelCase")]` (e.g. `createdAt`) so JSON matches the [API contract](design.md#api-contract). `LoginRequest` / `LoginResponse`, `CreateTodoRequest`, `UpdateTodoRequest` (`title`, `completed` optional), and a todo response DTO.

---

## DB layer

- Create a `PgPool` from `DATABASE_URL` with the same pool size and acquire timeout as Java's Hikari settings (`application-bench.yml`: 10 connections, all opened at startup, 5 s wait), check the schema exists, and inject the pool via `web::Data`. sqlx's ping before every acquire is off: Hikari skips its check for connections used in the last 500 ms, so under load Java never pays that round trip.
- **User**: “Find by username” query; used at login and, once per request, by the auth extractor.
- **Todos**: every query takes the user id and filters on it in SQL (`AND user_id = $2`); no query loads a todo by id alone. Bound parameters only, never `format!`. Same query count as Java: create = count + insert, update = select + update, delete = one `DELETE … WHERE id = $1 AND user_id = $2`. An update that changes nothing skips the `UPDATE`, like Hibernate; an `UPDATE` that hits 0 rows means the todo was just deleted, so 404.
- **Transactions**: the same as Java, so both do the same database work: `BEGIN`/`COMMIT` around every request's todo queries, read-only for list and get, with the user lookup outside. Read-only ones start with `pool.begin_with("BEGIN READ ONLY")` (in sqlx 0.8.6). sqlx waits for Postgres to answer `BEGIN` before it sends the first query, so that's one extra round trip per request; Java's driver is believed to send the two together [VERIFY before the comparison runs].
- **Dev seed**: Only when `RUST_ENV=dev`: if no user `user` exists, insert one with a cost-10 bcrypt hash of `password` in Java's `$2a$` format, so it logs in on both backends, and log that it did.
- **Timestamps**: `created_at` comes from Postgres's `now()` in the insert; Java sets it in the app. Either way it's stored to the microsecond.
- **Tests**: the db tests start a throwaway `postgres:16-alpine` with testcontainers, run `roles.sql` and `backend/db/migrate.sh`, and connect as `springvue_app`, so `cargo test` needs Docker. One container per test; each is removed when the test ends.

---

## Auth

- **Login** (`POST /api/auth/login`): Parse `{ username, password }`. 400 if missing/blank, the username is over 255 characters or contains a NUL, or the password is over 72 bytes. Match Java's username rules: trim and check for blank with `trim_matches(|c| c <= ' ')`, not `str::trim()`, which also strips non-breaking spaces; count the 255 before trimming with `encode_utf16().count()`. Look up the user; `bcrypt::verify` against the user's hash, or a dummy hash made at startup if the user doesn't exist, inside `web::block`; 401 if not found or mismatch. Issue JWT (`sub` = username, `iat`, `exp`, `iss` = `springvue`, `aud` = `springvue-api`) via `jsonwebtoken`, return `{ token, username }` with the stored username. A stored hash bcrypt can't read is a 401, like Java's `matches`.
- **Token shape**: the same as jjwt 0.12.7's (checked 2026-12-29): header `{"alg":"HS512"}` only, `aud` as a one-item array. Either backend accepts the other's tokens.
- **JWT**: HS512 only, same claims as Java `JwtService`. Use `APP_JWT_SECRET` (min 64 bytes), `APP_JWT_EXPIRATION_MS` (default 1800000), `leeway = 0`, `validate_nbf = true` (off by default; Java refuses a future `nbf`); require `exp`, `sub`, `iss`, `aud`. Always fail startup if the secret is missing or short, and outside `RUST_ENV=dev` if it's one of the published secrets.
- **Auth check** (`require_auth`, middleware): runs before routing, like Java's security chain, so without a token an unknown path or a wrong method is a 401, not a 404 or 405. Reads `Authorization: Bearer <token>` (case-sensitive `Bearer`, like Java), validates the JWT and looks up the user, on the login route too, as Java does. Only `POST /api/auth/login` passes without a user. Handlers take an `AuthUser` argument for the user id and never see the token. Never log the `Authorization` header or request bodies.

---

## Handlers

- **Auth**: `POST /api/auth/login` only (see Auth above). Match that exact path, case-sensitive: no trailing-slash or case normalization (no `NormalizePath`). The proxy's rate limit covers only that path, and Java treats `/api/auth/login/` as an unknown path (401 without a token). Checked through the proxy on 2027-01-01 with 32 spellings: none reached login on either backend without being rate limited.
- **Todos**: All require auth. Scope by current user’s id.
  - `GET /api/todos` → list for user, newest-first; 401 if unauthenticated.
  - `POST /api/todos` → 201 with the created todo; 400 if the title is missing, blank, or over 255 characters; 409 at 1,000 todos.
  - `GET /api/todos/:id` → 404 if not found or not owner.
  - `PUT /api/todos/:id` → body `{ title?, completed? }`; apply only provided fields; 400 if `title` is given but blank; 404 if not found or not owner.
  - `DELETE /api/todos/:id` → 204; 404 if not found or not owner.
- **Titles**: trim with `str::trim()` (Unicode whitespace, same as Java's `UnicodeText`), then count `chars()` (code points), not `len()` (bytes). 400 if the title contains a NUL (`'\0'`), which Postgres can't store. Half a surrogate pair (`\ud800`) is a 400 "Invalid request content.", like Java: serde can't read it, so `ApiJson` turns that one parse error into the validation answer.
- **`createdAt`**: printed like Java's `Instant`: UTC with a `Z`, and the fraction in groups of three digits, or none (`05Z`, `05.120Z`, `05.123456Z`). The time comes from Postgres's `now()`, so it's already cut to microseconds.
- **Order of checks**: the id first, then the body, then whether the todo exists. `PUT /api/todos/abc` with a broken body reports the id; a bad title on a missing todo is a 400, not a 404.
- **Bad ids**: a non-numeric or overflowing `{id}` is a 400 with `"detail":"Failed to convert 'id' with value: '<value>'"`, like Java. Actix already answers 400 for a failed `Path<i64>` (`PathError`), but with a plain-text body, so Rust needs a `PathConfig` error handler for the ProblemDetail (checked in actix-web 4.22.0 source). Java reads ids more loosely (spaces anywhere, hex like `0x3`, digits like `３`); Rust takes plain decimal only, an accepted difference.
- **Body limit**: 16 KB → 413, checked in middleware before auth, like Java's `BodySizeLimitFilter`, so a big body without a token is a 413. A declared length over the limit is refused at once; a chunked body is read up to the limit and then handed on.
- **Methods**: a wrong method on a todo path is a 405 with `Allow` (`GET, POST` on the list, `DELETE, GET, PUT` on one todo). `HEAD` is a 200 wherever `GET` is, like Java. `OPTIONS` is a 200 with no body and Spring's own `Allow`, which adds `HEAD` and `OPTIONS` (`GET,HEAD,POST,OPTIONS` on the list). A method Spring doesn't know, like `FOO`, is the firewall's 400. `TRACE` is a 405 before auth, because Tomcat refuses it before Spring sees it.
- **Unreadable bodies**: A body serde can't parse, wrong types included, is a 400 with `"detail":"Failed to read request"`. Bean Validation failures say "Invalid request content." Rust has to tell the two apart. Every body goes through `ApiJson` (`json.rs`), which matches Jackson: anything but a JSON object (an array, `null`, a string) is "Failed to read request", and with a duplicate key the last one wins (serde's derive would refuse it). A UTF-8 byte order mark before the JSON is skipped, like Jackson.

## Errors

Errors are ProblemDetail bodies with exactly Java's keys, key order and text (`{ "detail"?, "status", "title" }`, `application/problem+json`): 400, 401, 404, 405 (with `Allow`), 409, 413 and 415 (with `Accept`) as in the [API contract](design.md#api-contract), and a generic 500 that never echoes error text. Unknown `/api` paths get a 404 without Java's Spring-specific detail. Java's `Allow` order changes between runs, so only the methods have to match. See [decisions](decisions.md#rust-backend), and [what's worth copying](decisions.md#architecture-review) before copying more of Spring.

**Headers on every response.** Java's API responses all carry Spring Security's defaults, so Rust sends the same six on every response, errors included (actix's `DefaultHeaders` middleware). It adds a header only if the response doesn't have it yet. Handler and extractor errors pass through it as responses, but an error *returned* by a middleware inside it skips it, so auth and size checks must answer with a response, not an `Err` (checked in actix-web 4.22.0 source). No CSP, Referrer-Policy or Permissions-Policy: those are for pages, and Rust serves none.

| Header | Value |
|---|---|
| `Cache-Control` | `no-cache, no-store, max-age=0, must-revalidate` |
| `Pragma` | `no-cache` |
| `Expires` | `0` |
| `X-Content-Type-Options` | `nosniff` |
| `X-Frame-Options` | `DENY` |
| `X-XSS-Protection` | `0` |

**Firewall.** Java's Spring Security refuses odd URLs and unknown methods with `{"status":400,"title":"Bad Request"}`. Actix doesn't, so `firewall.rs` copies those rules, read from Spring Security 7.2.1: `;`, `//`, `\`, encoded `/`, `\`, `%` or `.`, `.` and `..` segments, control characters and non-ASCII. It runs after the size check and before auth, like Java, so a refused path never looks the user up. Auth compares the decoded path, so `/api/auth/%6Cogin` logs in on both.

**Wrong Content-Type (415).** Spring echoes the type back in its own format, so Rust rebuilds it (`spring_content_type` in `json.rs`). Rules found by sending Java about 30 types on 2026-12-18:

| Request's `Content-Type` | Echoed as |
|---|---|
| missing, empty or blank | `application/octet-stream` (nothing added) |
| `TEXT/PLAIN` | `text/plain;charset=UTF-8`: type lowercased, `;charset=UTF-8` added when there's no charset |
| `text/plain; Charset=Latin1; q=1` | `text/plain;Charset=Latin1;q=1`: parameters keep their case and order, spaces dropped |
| `garbage`, `text/`, `a/b/c`, a space in the type, a parameter without `=` or value, an unclosed quote, non-ASCII | not echoed: `"detail":"Could not parse Content-Type."` |

Both kinds of 415 carry `Accept: application/json, application/*+json`. Accepted as JSON: `application/json` and `application/*+json`, any parameters. `ApiJson` uses the same rule, so `text/json` is a 415 on both.

---

## Config

- **dotenvy**: Load `.env`. Use `DATABASE_URL`, `APP_JWT_SECRET`, `APP_JWT_EXPIRATION_MS`, optional `RUST_ENV=dev`. Provide `.env.example` with dev values, clearly marked as dev only, and document it in README.
- **Startup**: a missing `.env` is fine (real env vars win). A broken `.env`, or any config error, logs one line and exits with code 1. The `.env` error leaves out the line's text, since that line may hold the secret.
- **Bind**: `127.0.0.1:8081`, so Rust runs next to Java's 8080 and only this machine can connect.

---

## Delivery

- **Run**: `cargo run` from `rust-backend/`. Server binds to port **8081**, so it can run next to Spring on 8080. API only: Rust doesn't serve the Vue app.
- **With frontend**: Same Postgres DB as Java. For dev, run Vue via `cd frontend && pnpm dev` and point the Vite proxy at `http://localhost:8081`. The proxy keeps everything on one origin, so no CORS is needed; never add a permissive CORS layer.
- **Tests**: handler tests build the app with `api_app!`, the macro `main` serves, so a missing route setting or a reordered middleware fails a test, not just the parity run.
- **Lint**: `cargo clippy --all-targets`, with the rules in `Cargo.toml`'s `[lints]` table; format with rustfmt's defaults. `unwrap` is denied because a panic drops the request; tests may use `expect`.
- **Smoke-test**: Log in, list todos, create/update/delete via the Vue app to validate the API contract and config.
- **Parity**: once the todo handlers exist, `scripts/parity/run.sh rust`, then diff against Java's results ([benchmarks](benchmarks.md#parity-check)). It also checks each request sends the same statements as Java, `BEGIN` and `COMMIT` included; for example, a create refused at the cap ends with `ROLLBACK`.

---

## Scale (Rust-specific)

- **Connection pooling**: sqlx pool (default). Tune pool size so (instances × pool size) &lt; Postgres `max_connections`. Use PgBouncer when many instances share the DB.
- **Stateless + horizontal scale**: JWT and stateless auth; no session affinity.
- **Caching**: Cache “username → userId” or embed `userId` in JWT to avoid a DB lookup per request. Use Redis (or similar) when multiple instances share cache. Not now: Java looks the user up on every request, and Rust must match.
- **Rate limiting**: At a reverse proxy, not in the app, the same as Java (see [decisions](decisions.md#project-decisions)).
- **bcrypt**: run it inside `web::block` so an ~60 ms hash doesn't stall an async worker.
- **Observability**: Add `tracing` + `tracing-actix-web` and metrics when operating under load.
