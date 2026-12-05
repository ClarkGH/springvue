# springvue plan

Fix the Java backend's security issues, finish the Rust (Actix) backend, and do the Rust vs. Java analysis. Started 2026-11-24.

The analysis is what the project is for. The benchmark setup is built and run against Java before most of the Rust exists, so there's a Java baseline early and Rust plugs into a setup that already works.

The Java security fixes come **before** the baseline. Several of them change exactly what gets measured (login timing, validation, the auth lookup, headers), so a baseline taken first would have to be thrown away. Details: [docs/security-review.md](docs/security-review.md).

This is slow-rolling, piecemeal work. Each phase ends with a check: something you can run that proves the phase is done. Don't start a phase until the one before it passes its check.

## Where we are

- [x] Security review (2026-11-24): [docs/security-review.md](docs/security-review.md)
- [x] Phase 0: decisions (2026-12-05)
- [ ] Phase 1: Java security fixes
- [ ] Phase 2: benchmark setup + Java baseline
- [ ] Phase 3: Rust skeleton
- [ ] Phase 4: Rust database layer
- [ ] Phase 5: Rust auth
- [ ] Phase 6: Rust todos CRUD
- [ ] Phase 7: parity and security check
- [ ] Phase 8: the comparison runs
- [ ] Phase 9: the analysis write-up
- [ ] Phase 10 (optional): caching experiment, in-memory vs. Redis

## Fairness rules

Both backends do the same work, per [docs/benchmarks.md](docs/benchmarks.md). These come from the Java code (confirmed by probing it), plus the Phase 1 changes:

- **JWT: HS512, set explicitly** in both (Java currently gets it from the key length). Same claims: `sub`, `iat`, `exp`, plus `iss` and `aud` after Phase 1. Same lifetime and clock-skew allowance.
- **bcrypt cost 10,** passed explicitly. A dummy-hash check when the user doesn't exist, on both sides. In Rust, bcrypt runs off the async workers (`web::block`).
- **One user lookup per authenticated request, done in the auth layer,** then the scoped todo query. No putting `userId` in the JWT on one side only.
- **Same pool size and acquire timeout,** set explicitly and recorded.
- **Same validation:** title 1–255 characters counted in code points, password at most 72 bytes, the same trimming rule, the same body size limit.
- **Same response shape:** `ProblemDetail` error bodies, the same security headers, POST returns 201.
- **No rate limiting inside either backend.** It lives at a reverse proxy, and benchmarks hit the backends directly.

## Phase 0: decisions

Decided 2026-12-05.

- [x] **Load tool: k6.** Scenarios in JavaScript, mixed workloads, fixed concurrency levels, JSON summaries. Installed in Phase 2.
- [x] **Database: share Flyway's schema.** Rust uses the `springvue` database and runs no migrations, so both backends hit exactly the same schema. Java (Flyway) owns the schema and must have run once before Rust starts. Only one backend runs at a time.
- [x] **Rate limiting (S4): reverse proxy.** Caddy or nginx in front of whichever backend is running. Neither backend has a limiter or a benchmark mode, and benchmarks hit the backends directly.
- [x] **Pagination (S6): cap now, paginate later.** 1,000 todos per user, 409 past the cap, in both backends. Keyset pagination waits until after the comparison, so the API and frontend stay stable while benchmarks run.
- [x] **Trimming rule: Unicode whitespace.** Both backends trim Unicode `White_Space` characters, so a title of only non-breaking spaces is blank (400). Rust: `str::trim()`. Java: a small helper, since `trim()`, `strip()` and `isBlank()` all miss U+00A0 [VERIFY `\p{IsWhite_Space}` in `java.util.regex`].
- [x] **Token lifetime (S7): 30 minutes, no refresh tokens.** The frontend already logs in again on reload.
- [x] **Who writes the Rust: Clark writes the seams, Claude fills in the bodies.** Clark writes signatures, types and module layout, the same split as Smackhem.
- [x] **SPA serving: no.** Rust serves the API only. Dev uses the Vite proxy pointed at 8081.

**Check:** every box above has an answer written next to it.

## Phase 1: Java security fixes

From [docs/security-review.md](docs/security-review.md). Do them in this order, with a test for each.

1. **Upgrade (S2).** Supported Spring Boot line, latest jjwt 0.12.x. Add a dependency scanner (OWASP dependency-check or osv-scanner). Rerun the probes.
2. **Secrets (S3).** No fallback secrets in `application.yml`; dev values only in `application-dev.yml`; `@Validated` config; refuse the published dev secret outside dev.
3. **401, not 403 (S8).** `HttpStatusEntryPoint(UNAUTHORIZED)` on the API chain.
4. **Auth filter resolves the user (S7).** `AuthUser` principal; 401 if the user is gone; explicit HS512; `iss`/`aud`; 30-minute lifetime; log rejected tokens at debug level without the token itself.
5. **Login timing and length (S1, S2).** Dummy-hash check; passwords over 72 bytes → 400.
6. **Validation and errors (S5).** Records with Bean Validation, code-point title length, body size limit, `ProblemDetail` via `@RestControllerAdvice`, blank PUT title → 400.
7. **Service layer.** `TodoService` with `findByIdAndUserId` and `deleteByIdAndUserId`; controllers never see an unscoped query.
8. **Todo cap (S6).** 1,000 per user, 409 past the cap.
9. **Headers (S9).** CSP, Referrer-Policy, Permissions-Policy; `youtube-nocookie.com` iframe.
10. **Cleanup (S11, smells).** Exclude the generated in-memory user, turn off `open-in-view`, remove the dialect setting, check that `index.html` exists in the SPA fallback.
11. **Frontend (S12).** On 401, clear the token and go to `/login`; `maxlength` on title inputs; `pnpm audit`.
12. **Database roles (S10).** A migration role and a runtime role (README update).
13. **Reverse proxy (S4).** A login rate limit in front of the backend, kept out of both apps. nginx has `limit_req` built in; Caddy needs a third-party plugin for it [VERIFY], so nginx is the likely pick.

**Check:** the security test matrix in the review passes against Java (no token, bad signature, `alg: none`, expired token, wrong issuer, deleted user, another user's todo, oversized body, 256-character title, 73-byte password, non-breaking-space title, bad ids). Login timing for unknown and known users is within noise. The scanners report nothing high or critical.

## Phase 2: benchmark setup + Java baseline

Everything lives in `scripts/bench/` and runs from one command.

- Install the load tool; record its version.
- Seed script: N users with M todos each (under the per-user cap), all using one bcrypt cost-10 hash.
- Scenarios, one per endpoint (login, list, create, update, delete), plus a mixed read-heavy workload. Tokens are fetched before the timed part. Login is measured on its own, since bcrypt dominates it.
- A run script that:
  - takes the backend URL, so the same script covers `:8080` (Java) and `:8081` (Rust)
  - records the config for each run: JDK version and JVM flags, Rust `--release`, pool sizes and timeouts, Postgres `max_connections`, machine
  - discards the warm-up
  - samples the backend's CPU and memory during the run
  - writes results to a file that gets committed
- Run it against the hardened Java backend at concurrency 1, 10, 50, 100 and 200.

**Check:** one command reseeds the database, runs every scenario against Java, and leaves a results file with requests per second, p50/p95/p99 and memory. Running it twice gives numbers close to each other.

## Phase 3: Rust skeleton

- Fix [rust-backend/Cargo.toml](rust-backend/Cargo.toml):
  - remove `sqlx-cli`; it's a command-line tool (`cargo install sqlx-cli`), not a library
  - `sqlx` features: `postgres`, `runtime-tokio`, plus `chrono` or `time` for `createdAt`
  - `tokio` features: `macros`, `rt-multi-thread`
  - `serde` feature: `derive`
  - `jsonwebtoken` 10 needs a crypto backend feature [VERIFY: believed to be `aws_lc_rs` or `rust_crypto`]
- `config.rs`: env vars only; no default secret; at least 32 bytes; refuse the published dev secret outside `RUST_ENV=dev`.
- `.env.example` with dev values clearly marked as dev only.
- `error.rs`: `AppError` with `impl ResponseError` → `ProblemDetail` bodies, generic text for 500s, details only in the logs.
- `#![deny(clippy::unwrap_used)]`, with exceptions allowed only in startup code.
- `DefaultHeaders` middleware with the same headers Java sends.
- `JsonConfig` with a 16 KB limit and an `error_handler` that returns the same 400 shape as Java.
- Bind to **8081** so Rust can run next to Spring. No CORS.
- `cargo audit` or `cargo deny` added to the scanners.

**Check:** `cargo run` starts on 8081. A missing or short secret, or the dev secret without `RUST_ENV=dev`, stops startup with a clear message. `curl -I` shows the same security headers as Java.

## Phase 4: Rust database layer

- `PgPool` from `DATABASE_URL` with pool size and `acquire_timeout` matching Hikari, shared through `web::Data`. Uses the runtime role from Phase 1.
- `User` and `Todo` models (`sqlx::FromRow`), DTOs with `#[serde(rename_all = "camelCase")]`.
- Every todo query function takes a `UserId` and has `AND user_id = $2` in its SQL. No query loads a todo by id alone.
- Bound parameters only. Never build SQL with `format!`.
- Runtime `query_as` to start with, so builds don't need a live database.
- No migrations. Flyway's schema is the only one; Rust checks for the tables at startup and exits with a clear message if Java hasn't run yet.
- Dev seed user `user` / `password` at bcrypt cost 10, only when `RUST_ENV=dev`, with a log line saying so.

**Check:** startup connects; the seed user exists only in dev; a `grep` for `format!` near `query` finds nothing.

## Phase 5: Rust auth

- `POST /api/auth/login`: 400 for blank fields or passwords over 72 bytes; dummy-hash check when the user doesn't exist; 401 otherwise; bcrypt inside `web::block`.
- JWT: HS512 only in `Validation`; require `exp`, `sub`, `iss`, `aud`; the same leeway as Java [VERIFY both libraries' defaults].
- `AuthUser` extractor (`FromRequest`): reads `Authorization: Bearer` (the same case rule as Java), checks the token, looks up the user (401 if gone), and yields a `UserId`.
- Never log the `Authorization` header or request bodies.

**Check:** Java-issued tokens work in Rust and the reverse (same secret, issuer, and audience). Login timing for unknown and known users is within noise. Concurrent logins don't stall other requests (a list request during a login flood still answers quickly).

## Phase 6: Rust todos CRUD

All five endpoints from [docs/rust.md](docs/rust.md#handlers), following the fairness rules: code-point title length, Unicode-whitespace trimming, blank PUT title → 400, the 1,000-todo cap (409), and the same status for a bad `{id}` as Java [VERIFY Actix's default for a failed `Path<i64>`].

**Check:** the Vue app works against Rust through the Vite proxy (`pnpm dev`, proxy target switched to 8081): log in, list, add, edit, toggle, delete, and an expired token sends you back to login.

## Phase 7: parity and security check

One script runs every contract case and the full security test matrix from the review against both backends, then diffs status codes, response shapes, and headers.

**Check:** the diff is empty, or every difference is on a list of accepted differences with a reason for each.

## Phase 8: the comparison runs

- Run the Phase 2 setup against Rust (`--release`) with the same seed, machine and concurrency levels.
- Run Java again in the same sitting, so both are measured under the same conditions.
- One backend at a time; nothing else heavy running.
- Optional extra runs: Java with virtual threads (JDK 21 is installed), and a pool size sweep.

**Check:** a results file for each backend at each concurrency level, all from the same seed and config.

## Phase 9: the analysis write-up

A results doc linked from [DESIGN.md](DESIGN.md):

- Charts: requests per second and p99 latency against concurrency, per endpoint and for the mixed workload; memory use; startup time.
- What actually differed between the runs (runtime, JIT warm-up, how each one runs bcrypt), and what was held the same.
- Where the bottleneck is at each level: CPU, bcrypt, database pool, or Postgres itself.
- What the security fixes cost: the Java numbers before and after Phase 1, if a quick before run is cheap enough to keep.
- What the numbers do and don't show. One machine and one small schema don't make a general Rust vs. Java claim.

**Check:** someone else can read the doc, rerun the command it gives, and get roughly the same numbers.

## Phase 10 (optional): caching experiment, in-memory vs. Redis

A side experiment, after the main analysis is written, so it can't hold that up. The question: what does caching the per-request user lookup actually save, and what does sharing the cache through Redis cost compared to keeping it in the process? springvue runs as a single instance, so Redis isn't needed. This phase measures what it would cost if it were.

This phase deliberately breaks the "one user lookup per request" fairness rule, and breaks it the same way in both backends.

**Three variants, each built the same in Java and Rust and switched by config:**

1. **No cache.** The Phase 8 result; no new runs needed.
2. **In-memory cache:** Caffeine in Java, moka in Rust [VERIFY current versions].
3. **Redis (or Valkey) cache:** Spring Data Redis (Lettuce) in Java, the `redis` crate with tokio and a connection manager in Rust [VERIFY features and versions].

**The same rules for every cached variant:**

- Cache-aside on username → user id. Versioned keys (`user:id:v1:{username}`). The same TTL everywhere (60 s, for example).
- **Deleting a user deletes the cache entry,** so a deleted user's token still gets 401 (S7). With an in-memory cache, the TTL is the limit on how stale an entry can get. Add a parity test that deletes a user and checks the next request.
- **When Redis is down,** skip the cache and read the database. Log it, but don't fail the request. Test it by stopping Redis in the middle of a run.
- **Locking Redis down:** bind it to localhost, require a password or ACL user, set `maxmemory` with `allkeys-lru`. It never listens on a public interface.
- Record Redis or Valkey version and config alongside each run, like everything else.

**What to measure:** the Phase 2 scenarios that need a token (list, create, update, delete), mixed workload included, at the same concurrency levels. Also count database queries per request (from `pg_stat_statements` or the pool's metrics [VERIFY which is easier on both]), and the cache hit rate. Login doesn't change, so skip it.

**Write-up:** a section added to the Phase 9 results doc. How much each cache saves per request, how the Redis network hop compares to an in-memory lookup, what happens when Redis is down, and when Redis would actually be worth it (several instances sharing the cache, or user deletes that must take effect everywhere at once).

**Check:** a results file for each variant on each backend, the deleted-user test passes with each cache, and stopping Redis mid-run causes no failed requests.

## Doc fixes noticed along the way

- [docs/rust.md](docs/rust.md): `#[serde(rename = "camelCase")]` should be `rename_all`; HS256 should be HS512.
- [docs/java.md](docs/java.md): says secret length isn't enforced, but jjwt refuses secrets under 32 bytes.
- [docs/design.md](docs/design.md): say that `POST /api/todos` returns 201, and that errors use `ProblemDetail`.
- README: the two database roles (Phase 1, step 12).
