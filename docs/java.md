# Design — Java (Spring) Backend

Implementation details for the Spring Boot backend. See [General design](design.md) for scope, data model, API contract, and shared conventions.

---

## Stack

| Layer   | Tech |
|---------|------|
| Backend | Spring Boot 4.2 (Java 17+), Spring Data JPA, Spring Security, Flyway, Bean Validation |
| Database | PostgreSQL |

---

## Schema / Flyway

**Stipulation:** Database schema is managed by **Flyway**, not Hibernate.

- Migrations live under `backend/src/main/resources/db/migration/` (e.g. `V1__create_tables.sql`). Flyway runs them on startup in version order.
- JPA uses `spring.jpa.hibernate.ddl-auto: validate`. Hibernate does **not** create or alter tables; it only checks that entity mappings match the existing schema.
- **Any schema change** (new table, column, index, FK) **must** be done via a new Flyway migration (e.g. `V3__add_foo.sql`). Do not rely on `ddl-auto: update` or hand-edit the DB.
- Keep migrations and JPA entities in sync: migrations define the source of truth, entities must match.

### Querying the database (psql)

Connect with `psql` using the same host, port, database, and credentials Flyway uses (see `application.yml` and, for the dev password, `application-dev.yml`: host `localhost`, port `5432`, database `springvue`, user `springvue_owner`, password `springvue_owner`):

```bash
psql -h localhost -p 5432 -U springvue_owner -d springvue
```

Non-interactively:

```bash
PGPASSWORD=springvue_owner psql -h localhost -p 5432 -U springvue_owner -d springvue
```

Useful commands: `\dt`, `\d users`, `\d todos`, `\q`. Example queries:

- List users: `SELECT id, username, created_at FROM users;`
- List todos with owner: `SELECT t.id, t.title, t.completed, t.created_at, u.username FROM todos t JOIN users u ON t.user_id = u.id ORDER BY t.created_at DESC;`
- One-off: `PGPASSWORD=springvue_owner psql -h localhost -p 5432 -U springvue_owner -d springvue -c "SELECT * FROM users;"`

### Clearing the database

**Wipe data, keep schema** (dev reset):

```bash
PGPASSWORD=springvue_owner psql -h localhost -p 5432 -U springvue_owner -d springvue -c "TRUNCATE todos CASCADE; TRUNCATE users CASCADE;"
```

If truncation fails due to FK order, run `TRUNCATE todos;` then `TRUNCATE users;` in separate `-c` invocations.

**Full reset** (drop and recreate DB): requires superuser, no active connections.

```bash
sudo -u postgres psql -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = 'springvue' AND pid <> pg_backend_pid();"
sudo -u postgres psql -c "DROP DATABASE springvue;"
sudo -u postgres psql -c "CREATE DATABASE springvue OWNER postgres;"
```

Re-run `backend/db/roles.sql` (README → Database). On next app start, Flyway recreates tables.

### Freeing ports

- **Port 8080 (Spring Boot)**: Stop the process (Ctrl+C in `./run.sh` terminal), or `lsof -i :8080` / `ss -tlnp | grep 8080` then `kill <PID>`, or `pkill -f "spring-boot:run"`.
- **Port 5432 (PostgreSQL)**: `systemctl stop postgresql`, `brew services stop postgresql@15`, or `pg_ctl stop` as appropriate.

---

## Entities

JPA entities in `dev.springvue.entity` map to the tables defined by Flyway. Schema is the source of truth.

- **User** (`entity/User.java`): table `users`. Fields: `id` (PK, identity), `username` (unique, non-null), `passwordHash` (non-null), `createdAt` (non-null, updatable = false). `@PrePersist` sets `createdAt` to the current time, cut to microseconds like Postgres stores it.
- **Todo** (`entity/Todo.java`): table `todos`. Fields: `id` (PK, identity), `title` (non-null), `completed` (non-null, default false), `createdAt` (non-null, updatable = false), `userId` (non-null, column `user_id`). `@PrePersist` sets `createdAt` to the current time, cut to microseconds like Postgres stores it.

---

## Repositories

Spring Data JPA repositories in `dev.springvue.repository`. Todo access is always scoped by the authenticated user. `TodoRepository` extends Spring Data's bare `Repository`, so methods like `findById` that ignore the owner don't exist.

- **UserRepository** (`repository/UserRepository.java`): `Optional<User> findByUsername(String username)`. Used by `LoginService` and by `JwtAuthFilter` to resolve the current user.
- **TodoRepository** (`repository/TodoRepository.java`): `findByUserIdOrderByCreatedAtDesc`, `findByIdAndUserId`, `countByUserId`, `save`, and `deleteByIdAndUserId` (one `DELETE` statement). Every query takes the user id.
- **TodoService** (`service/TodoService.java`): all todo logic. Every method takes the user's id; a missing or foreign todo throws `TodoNotFoundException` → 404. Creating past 1,000 todos throws `TodoLimitException` → 409.

---

## Web

REST controllers and DTOs in `dev.springvue.web`. All `/api/**` endpoints are authenticated except `POST /api/auth/login`.

### Controllers

- **AuthController** (`web/AuthController.java`): `@RequestMapping("/api/auth")`. `POST /login` accepts `LoginRequest` (username, password); returns 400 if either is null/blank or the password is over 72 bytes. Checks the password through `LoginService`, which runs bcrypt against a dummy hash when the user doesn't exist, so timing doesn't reveal real usernames; issues JWT via `JwtService`, returns `LoginResponse` (token, username). Returns 401 if user not found or password does not match.
- **TodoController** (`web/TodoController.java`): `@RequestMapping("/api/todos")`. Takes the current user as `@AuthenticationPrincipal AuthUser`, resolved by `JwtAuthFilter`. `GET /` → list todos (newest-first). `POST /` → create from `CreateTodoRequest.title`, 400 if the title is missing, blank, or over 255 characters after trimming Unicode spaces; 409 at 1,000 todos. `GET /{id}`, `PUT /{id}`, `DELETE /{id}` → get/update/delete only if todo belongs to current user; 404 otherwise. Each endpoint is one call to `TodoService`. Uses `TodoDto` for responses.

### DTOs

- **LoginRequest**: `username`, `password`. All DTOs are records; request records use Bean Validation.
- **LoginResponse**: `token`, `username`.
- **CreateTodoRequest**: `title`. Body for `POST /api/todos`.
- **UpdateTodoRequest**: `title`, `completed` (both optional). Body for `PUT /api/todos/{id}`; only non-null fields applied, a blank title is a 400.
- **TodoDto**: `id`, `title`, `completed`, `createdAt`. `TodoDto.from(Todo)` builds from entity.

---

## Security (implementation)

- **SecurityConfig** (`config/SecurityConfig.java`): Two filter chains. (1) `/api/**`: stateless; `POST /api/auth/login` permitted anonymously; all other `/api/**` require authentication; CSRF disabled; `JwtAuthFilter` before `UsernamePasswordAuthenticationFilter`; unauthenticated requests get a 401 ProblemDetail. (2) `/**`: permit all (SPA static and fallback); sends CSP (with `form-action 'self'`), Referrer-Policy and Permissions-Policy. Provides `PasswordEncoder` (BCrypt, cost 10) and registers `BodySizeLimitFilter` on `/api/*`.
- **JwtAuthFilter** (`security/JwtAuthFilter.java`): `OncePerRequestFilter`. Reads `Authorization: Bearer <token>`, validates via `JwtService`, sets `SecurityContextHolder` with `UsernamePasswordAuthenticationToken` (principal = `AuthUser(id, username)`, looked up once per request). Invalid token or deleted user → unauthenticated → 401. Rejected tokens logged at debug level without the token. Built in `SecurityConfig`, not a `@Component`.
- **JwtService** (`security/JwtService.java`): HMAC key from `JwtProperties.secret()`; `generateToken(username)`; `getUsernameFromToken(token)`. HS512; claims `sub`, `iat`, `exp`, `iss` (`springvue`), `aud` (`springvue-api`); rejects tokens with any other algorithm, or with no `exp` or a blank `sub`. Refuses the published dev and example secrets outside the dev profile.
- **JwtProperties** (`config/JwtProperties.java`): `@Validated` record, `@ConfigurationProperties(prefix = "app.jwt")`. Binds `app.jwt.secret` (required, at least 64 bytes for HS512), `app.jwt.expiration-ms` (default 1800000, 30 minutes; 0, negative, blank or non-numeric stops startup, the same as Rust).
- **LoginService** (`security/LoginService.java`): checks a username and password. Always runs bcrypt, against a dummy hash made at startup when the user doesn't exist.

### Errors

- **ApiExceptionHandler** (`web/error/ApiExceptionHandler.java`): `@RestControllerAdvice` that turns every controller error into a ProblemDetail (`{ "status", "title", "detail"? }`): validation, bad JSON, bad ids, 404 (an edit that loses to a delete included), 409. Anything unexpected is a 500 with no details in the body; the details go to the log.
- **ProblemWriter** (`web/error/ProblemWriter.java`): writes the same body for errors sent before Spring MVC runs (Spring Security's 401, the size filter's 413, the firewall's 400), with Spring Security's six default headers, since the 413 and 400 answer before its chain.
- **BodySizeLimitFilter** (`web/error/BodySizeLimitFilter.java`): request bodies over 16 KB on `/api` get 413, including chunked bodies that arrive without a length. Runs before Spring Security.
- **JacksonConfig** (`config/JacksonConfig.java`): wrong JSON types are a 400, not coerced. Jackson would turn `{"title":5}` into `"5"` and `{"completed":"true"}` into `true`; Rust's serde refuses both, so Java does too.
- **Rejected URLs** (`SecurityConfig`): paths with `..`, `;`, `//`, `%2F` or `%5C` get the usual 400 ProblemDetail, without the path. Tomcat passes encoded `/` and `\` through so Spring Security's firewall can reject them. Paths that climb above the root (`/%2e%2e/`) still get Tomcat's plain HTML 400.

---

## Config

- **application.yml**: Datasource URL/user, JPA, server port, `app.jwt.expiration-ms`. Sensitive values come only from env vars (`SPRING_DATASOURCE_*`, `APP_JWT_SECRET`, `APP_JWT_EXPIRATION_MS`); there are no defaults for the DB password or the JWT secret. For local overrides without env vars, copy `application-local.yml.example` to `application-local.yml` and run with `--spring.profiles.active=local`.
- **Dev profile**: dev values (DB password, JWT secret) live in `application-dev.yml`. `DevDataLoader` creates user `user` / password `password` on first run if no user exists. Use for local development only.
- **Bench profile**: `application-bench.yml`, used with `dev` (`dev,bench`) by the benchmark. Writes out the pool (10 connections, fixed, 5 s wait), Tomcat threads (200), platform threads and WARN logging, so Rust copies numbers instead of Boot's defaults. See [benchmarks](benchmarks.md#running-it).

---

## Delivery

`./run.sh` is a dev script and runs with the `dev` profile, because hosting is unplanned. If that changes, deploy a built jar or image with no default profile, so missing secrets stop startup. Pass `-Dspring-boot.run.profiles=...` or set `SPRING_PROFILES_ACTIVE` to use another profile, which then needs `APP_JWT_SECRET` and `SPRING_DATASOURCE_PASSWORD`.

- **Monolith**: `./build.sh`, then `./run.sh`. Spring serves the built Vue app from `/` and the API under `/api`, same origin. Open <http://localhost:8080>. Rebuild when the frontend changes; no hot reload.
- **Two-process**: Backend `./run.sh`, frontend `cd frontend && pnpm dev`. Vite proxies `/api` to backend (`vite.config.ts`). Use Vite URL (e.g. <http://localhost:5173>) for hot reload.

**Tests**: `cd backend && ./mvnw test`. Integration tests start a throwaway Postgres 16 in Docker (Testcontainers) and run with the `test` profile (`src/test/resources/application-test.yml`), so Docker must be running.

**Scripts**: `./run.sh [args]` runs the backend with the `dev` profile. `./proxy.sh` runs nginx in front of the backend with the login rate limit. `./build.sh` runs frontend install + build and copies `frontend/dist/*` into `backend/src/main/resources/static/`. You can also run Maven from `backend/` and build/copy manually. `scripts/bench/run.sh java` runs the benchmark (see [benchmarks](benchmarks.md#running-it)), and `scripts/parity/run.sh java` the parity check. `backend/db/migrate.sh` applies the migrations without starting the app, with Flyway's own image at the version Spring Boot ships.

---

## Architecture (Java)

The browser loads the Vue SPA. The SPA calls the Spring backend under `/api`. Spring handles auth (JWT), talks to Postgres, returns JSON. Spring serves the SPA’s `index.html` and static assets; non-API paths fall back to `index.html`, or 404 if the frontend isn't built (see `SpaConfig`). A missing file (a last path segment with a dot, like `/assets/old.js`) gets a 404 instead of the page.

### Who calls whom

Arrows point from the caller to what it uses. `SecurityConfig` (not shown) builds the two filters and wires them in.

```mermaid
flowchart LR
  subgraph web["web"]
    AuthController
    TodoController
  end
  subgraph validation["web.validation"]
    TodoTitle["@TodoTitle"]
    UnicodeText
  end
  subgraph error["web.error"]
    BodySizeLimitFilter
    ProblemWriter
    ApiExceptionHandler
  end
  subgraph security["security"]
    JwtAuthFilter
    JwtService
    LoginService
  end
  subgraph service["service"]
    TodoService
  end
  subgraph repository["repository"]
    UserRepository
    TodoRepository
  end
  AuthController --> LoginService
  AuthController --> JwtService
  TodoController --> TodoService
  TodoService --> TodoRepository
  TodoService --> UnicodeText
  TodoTitle --> UnicodeText
  LoginService --> UserRepository
  JwtAuthFilter --> JwtService
  JwtAuthFilter --> UserRepository
  BodySizeLimitFilter --> ProblemWriter
```

Controllers never touch a repository: `TodoController` only knows `TodoService`, and `TodoRepository` has no method that skips the owner check.

### What happens to an `/api` request

Every check that can reject a request, in the order it runs. Errors from before Spring MVC are written by `ProblemWriter`; errors from controllers by `ApiExceptionHandler`. Both send the same `{ "status", "title", "detail"? }` body.

```mermaid
flowchart TD
  req["Request to /api/..."] --> size{"BodySizeLimitFilter:<br/>body over 16 KB?"}
  size -- yes --> e413["413"]
  size -- no --> bearer{"JwtAuthFilter:<br/>Authorization: Bearer ...?"}
  bearer -- no --> anon["Anonymous"]
  bearer -- yes --> token{"JwtService: signature, HS512,<br/>iss, aud, exp and sub all OK?"}
  token -- no --> anon
  token -- yes --> user{"UserRepository:<br/>user still exists?"}
  user -- no --> anon
  user -- yes --> authed["AuthUser(id, username)<br/>is the principal"]
  anon --> login{"POST /api/auth/login?"}
  login -- no --> e401["401"]
  login -- yes --> body
  authed --> body{"@Valid body OK?"}
  body -- no --> e400["400"]
  body -- yes --> work["Controller, then TodoService<br/>or LoginService, then Postgres"]
  work -- "TodoNotFoundException" --> e404["404"]
  work -- "TodoLimitException" --> e409["409"]
  work -- "anything unexpected" --> e500["500, details in the log only"]
  work --> ok["200 / 201 / 204"]
```

### Logging in

```mermaid
sequenceDiagram
  participant C as Client
  participant A as AuthController
  participant L as LoginService
  participant U as UserRepository
  participant J as JwtService
  C->>A: POST /api/auth/login
  A->>A: @Valid: not blank, username at most 255, password at most 72 bytes
  A->>L: authenticate(trimmed username, password)
  L->>U: findByUsername
  U-->>L: the user, or nothing
  L->>L: bcrypt against the user's hash, or the startup dummy hash (same cost either way)
  alt password matches
    L-->>A: user
    A->>J: generateToken(username)
    J-->>A: HS512 token with sub, iat, exp (30 min), iss, aud
    A-->>C: 200 with token and username
  else no match, or no such user
    A-->>C: 401
  end
```

### An authenticated request (PUT)

```mermaid
sequenceDiagram
  participant C as Client
  participant F as JwtAuthFilter
  participant U as UserRepository
  participant T as TodoController
  participant S as TodoService
  participant R as TodoRepository
  C->>F: PUT /api/todos/7 with Bearer token
  F->>F: JwtService checks the token
  F->>U: findByUsername (query 1)
  U-->>F: user
  F->>T: request, principal = AuthUser(id, username)
  T->>S: update(userId, 7, title, completed)
  S->>R: findByIdAndUserId(7, userId) (query 2)
  R-->>S: the todo, or nothing (404)
  S->>R: save (query 3, UPDATE)
  S-->>T: updated todo
  T-->>C: 200 with the todo
```

### Queries per request

The user lookup is the same on every authenticated request. Rust must match these counts for the benchmarks to be fair.

| Request | Queries |
|---------|---------|
| Login | 1 (find user), plus bcrypt |
| `GET /api/todos` | 2: user, list |
| `GET /api/todos/{id}` | 2: user, find by id and user |
| `POST /api/todos` | 3: user, count, insert |
| `PUT /api/todos/{id}` | 3: user, find by id and user, update. Only 2 if nothing changes (`{}` or the same values): Hibernate skips the update |
| `DELETE /api/todos/{id}` | 2: user, one `DELETE … WHERE id AND user_id` |

Every todo request also runs in a transaction, which adds a `BEGIN` and a `COMMIT` around its todo queries (`BEGIN READ ONLY` for the two `GET`s). A create refused at the cap ends with `ROLLBACK` instead. The user lookup runs before it, outside the transaction. Rust must do the same, or it would do less database work per request. The [parity check](benchmarks.md#parity-check) records each request's statements from Postgres's log, and the bench counts queries in every run.

### Startup checks

Any of these stops the app with a message naming the problem, so a misconfigured server never runs.

```mermaid
flowchart LR
  start["App starts"] --> c1{"app.jwt.secret set and<br/>at least 64 bytes?<br/>(JwtProperties)"}
  start --> c2{"Not a published secret,<br/>unless the dev profile is on?<br/>(JwtService)"}
  start --> c3{"Tables match the entities?<br/>(Flyway, then Hibernate validate)"}
  c1 -- no --> stop["Startup stops"]
  c2 -- no --> stop
  c3 -- no --> stop
```

---

## Scale (Java-specific)

- **Connection pooling**: HikariCP (default). Tune `maximum-pool-size` so (instances × pool size) &lt; Postgres `max_connections`. Use PgBouncer when many instances share the DB.
- **Virtual threads**: Prefer virtual threads (Java 21+) for higher concurrency per instance before introducing WebFlux. Keep Spring MVC; enable virtual threads and align pool/thread usage. The benchmark baseline uses platform threads; virtual threads are a later variant.
- **Rate limiting**: At a reverse proxy, not in the app (see [decisions](decisions.md#project-decisions)).
- **Input validation**: Bean Validation (JSR 380) on DTOs; `@Valid` on request bodies. Keep limits in sync with the schema: `@TodoTitle` allows 255 code points to match `VARCHAR(255)`. Usernames and titles can't contain a NUL, which Postgres can't store, and titles can't contain half a surrogate pair.
