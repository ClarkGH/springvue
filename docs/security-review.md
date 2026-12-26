# Security review

A review of the whole springvue codebase (Java backend, Vue frontend, config, scripts) done on 2026-11-24, before the Rust backend is built. It covers security findings, code smells, and architecture changes for the Java side, then the same lens applied ahead of time to the Rust plan.

A [second review](#second-review-2026-12-06) on 2026-12-06 rechecked everything after the fixes.

springvue is a proof of concept that isn't hosted anywhere. Severities are rated as if it were deployed, because that's the habit worth practicing.

The choices made while fixing these, and what each one costs, are in [decisions.md](decisions.md).

## How this was checked

- Read every Java, TypeScript, Vue, config, and script file.
- Ran the built jar locally (dev profile, port 8089) and probed the API with curl: status codes, token contents, input limits, response headers, path traversal against the SPA handler, and login timing.
- Checked the resolved library versions (`~/.m2`) against published advisories.

The jar was built on 2026-01-27, the same day as the last Java source change; later commits only touched the frontend. Rebuild and rerun the probes after the fixes land.

## Summary

| ID | Finding | Severity | Confirmed by | Status |
|----|---------|----------|--------------|--------|
| S1 | Login timing reveals which usernames exist | High | Probe: ~6 ms unknown user vs. ~90 ms known user | Fixed: ~64 ms either way |
| S2 | Known-vulnerable dependencies (Spring Security, Tomcat) | High | Versions in `~/.m2` vs. advisories | Fixed for Java (Spring Boot 4.2) and the frontend (`pnpm update`); Rust updates pending, see [Dependency scan](#dependency-scan) |
| S3 | Public default JWT secret and DB password used when env vars are missing | High | `application.yml` | Fixed |
| S4 | No rate limit on login; bcrypt makes it a cheap CPU drain | Medium | Code | Fixed at the reverse proxy (`./proxy.sh`) |
| S5 | No input bounds: long titles 500, unbounded request bodies | Medium | Probe: 300-char title → 500; 5 MB body accepted and parsed | Fixed: 400 and 413 |
| S6 | Unbounded list and unlimited todos per user | Medium | Code | Fixed with a 1,000-todo cap; pagination later |
| S7 | Tokens: 24-hour life, no issuer or audience, still accepted after the user is deleted | Medium | Code, probe | Fixed |
| S8 | Unauthenticated requests get 403, not 401 | Medium (contract) | Probe | Fixed |
| S9 | Missing CSP, Referrer-Policy, Permissions-Policy | Low | Probe | Fixed |
| S10 | One database user for both migrations and runtime, with full schema rights | Low | README | Fixed |
| S11 | Spring's generated in-memory user and password logged at startup | Low | Startup log | Fixed |
| S12 | Frontend doesn't handle expired or rejected tokens | Low | Code | Fixed |

Fixes are dated 2026-12-05 and 2026-12-06; what each one traded off is in [decisions.md](decisions.md).

What's already right:

- Every todo query is scoped to the logged-in user. No cross-user access was found.
- SQL goes through JPA with bound parameters. No injection path was found.
- CSRF protection is off, which is correct: the API uses bearer tokens in a header, never cookies.
- The token lives only in Pinia memory, not `localStorage`, so it doesn't survive a page reload where an XSS payload could pick it up later.
- Vue escapes all output. There's no `v-html`.
- No CORS is configured, so cross-origin calls are refused by default (preflight probe → 403).
- jjwt refuses secrets shorter than 32 bytes at startup (probe: `WeakKeyException`). The docs say length isn't enforced; it is.
- Path traversal against the SPA handler is blocked (10 payloads, all 400).
- Spring Security already sends `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, and `Cache-Control: no-store`.

## Java findings and fixes

### S1. Login timing reveals which usernames exist (High)

[AuthController.java:35-41](../backend/src/main/java/dev/springvue/web/AuthController.java#L35-L41) only runs bcrypt when the username exists. Probe: an unknown username answered in ~6 ms, a known username with a wrong password in ~90 ms. Anyone can list valid usernames, which makes guessing passwords much easier.

**Fix:** always run bcrypt. When the user isn't found, check the password against a fixed dummy hash (made once at startup with the same cost) and return 401 either way.

```java
// Made once at startup, same cost as real hashes.
private final String dummyHash;

Optional<User> user = userRepository.findByUsername(username);
String hash = user.map(User::getPasswordHash).orElse(dummyHash);
boolean ok = passwordEncoder.matches(password, hash) && user.isPresent();
```

Note: CVE-2025-22234 broke the same protection inside Spring's own `DaoAuthenticationProvider` in 6.4.4. This app doesn't use that class, so the hand-written check above is what protects it. Add a test that times both cases.

### S2. Known-vulnerable dependencies (High)

Resolved versions: Spring Boot 3.4.1, Spring Security 6.4.2, Tomcat 10.1.34.

- **CVE-2025-22228 (Spring Security < 6.4.4).** `BCryptPasswordEncoder.matches` returns true for any password over 72 characters whose first 72 characters match. This app uses exactly that method. ([advisory](https://spring.io/security/cve-2025-22228))
- **CVE-2025-24813 (Tomcat ≤ 10.1.34).** Critical, but only reachable when the default servlet has writes enabled, which Spring Boot doesn't do by default. Low real risk here; still a reason to upgrade.
- Spring Boot 3.4 is out of open-source support [VERIFY the end-of-support date on spring.io].

**Fix:**

1. Move to a supported Spring Boot line [VERIFY the current version with `./mvnw versions:display-parent-updates`]. Also update jjwt (0.12.5 → latest 0.12.x).
2. Reject passwords over 72 bytes (UTF-8) with 400 before hashing, whatever the library does. Same rule on Rust, so the two behave the same.
3. Add a dependency scanner that runs locally. Done with `osv-scanner`; see [Dependency scan](#dependency-scan).

### S3. Public default secrets (High)

[application.yml](../backend/src/main/resources/application.yml) falls back to a JWT secret and database password that are published on GitHub. If the app runs anywhere without `APP_JWT_SECRET` set, anyone can sign a token for any username and act as that user. Nothing warns that this is happening.

**Fix:**

- Remove the fallbacks from `application.yml`. Put the dev values in an `application-dev.yml` that's only loaded with the `dev` profile.
- Bind `JwtProperties` with `@Validated` (`@NotBlank`, at least 32 bytes) so startup fails with a clear message when the secret is missing.
- Outside the `dev` profile, refuse to start if the secret equals the published dev secret.
- Document making a real secret: `openssl rand -base64 64`.

### S4. No rate limit on login (Medium)

Nothing limits login attempts, so passwords can be guessed without limit. Each attempt also costs ~80 ms of bcrypt CPU time, so a few clients hammering login can tie up every request thread.

**Fix (decision needed, see the plan):**

- **Recommended:** rate-limit at a reverse proxy (Caddy or nginx) in front of whichever backend is running. The two backends stay identical, and the benchmarks can run against the backends directly without a "benchmark mode" (see [benchmarks.md](benchmarks.md#stipulations)).
- Alternative: in-app per-IP limits on `POST /api/auth/login` (Bucket4j in Java, a governor-based limiter in Rust [VERIFY the crate]). Both backends then need the same limits, and login benchmarks would need many client IPs or a raised limit.

### S5. No input bounds (Medium)

- A 300-character title returns **500** (probe). The database's `VARCHAR(255)` rejects it, and the stack trace is logged. The same applies to a PUT.
- Request bodies have no size limit. A 5 MB JSON body was accepted, parsed, and sent to the database (probe).
- Username and password have no length limits.

**Fix:**

- Java records with Bean Validation (`@NotBlank`, `@Size(max = 255)`) on the request DTOs and `@Valid` in the controllers. Add `spring-boot-starter-validation`.
- Count title length in **code points**, not Java's `String.length()`. Postgres counts characters, and `String.length()` counts UTF-16 units, so 200 emoji count as 400 and would be wrongly rejected. Use `title.codePointCount(0, title.length())`. Rust must count the same way (`chars().count()`).
- Cap request bodies at something like 16 KB with 413. Options: a small filter that checks `Content-Length`, or Jackson's `StreamReadConstraints` [VERIFY which Spring knob covers chunked bodies]. The reverse proxy from S4 can enforce it too.
- Limit username to 255 characters and password to 72 bytes (S2).

### S6. Unbounded list, unlimited todos (Medium)

`GET /api/todos` returns every todo the user has, and a user can create as many as they like. One account can fill the disk and make the list endpoint slow and memory-hungry. [design.md](design.md#database) already asks for keyset pagination. It isn't built yet.

**Fix:** cap todos per user (for example 1,000, with 409 or 422 past the cap). Add keyset pagination on `(created_at, id)` with a matching index. Pagination changes the API contract, so it needs a frontend change and a decision on whether it's in scope for the comparison (see the plan).

### S7. Token lifetime and checks (Medium)

[JwtService.java](../backend/src/main/java/dev/springvue/security/JwtService.java):

- Tokens last 24 hours and can't be revoked. Changing a password doesn't end existing sessions (there's no password change yet, but the design should allow for it).
- No `iss` or `aud` claims. A token signed with this secret for anything else would be accepted.
- The algorithm is picked from the key length (HS512 today, confirmed by probe), not set in code. A different secret length silently changes it.
- A token for a deleted user still passes the filter. `GET /api/todos` then returns `[]` with 200, and `POST` returns 400 instead of 401 ([TodoController.java:41](../backend/src/main/java/dev/springvue/web/TodoController.java#L41)).

**Fix:**

- Set the algorithm explicitly: `signWith(key, Jwts.SIG.HS512)`.
- Add `iss` and `aud`, and require them when parsing (`requireIssuer`, `requireAudience`).
- Shorten the lifetime to 15–60 minutes. The frontend already logs in again on reload, so nothing new is lost.
- Resolve the user once in the auth filter, and reject the request with 401 when the user no longer exists (see the architecture section).
- Optional later: a `token_version` column on `users`, put in the token and checked on each request, so a password change or "log out everywhere" can end old tokens.

### S8. 403 instead of 401 (Medium, contract)

The `/api/**` filter chain sets no authentication entry point, so Spring Security answers missing or bad tokens with **403** (probe). The API contract says **401**. The frontend can't tell "log in again" from "not allowed".

**Fix:** in [SecurityConfig.java](../backend/src/main/java/dev/springvue/config/SecurityConfig.java), add
`.exceptionHandling(e -> e.authenticationEntryPoint(new HttpStatusEntryPoint(HttpStatus.UNAUTHORIZED)))`.

### S9. Missing browser security headers (Low)

There's no Content-Security-Policy, Referrer-Policy, or Permissions-Policy. A CSP is the main backstop if an XSS bug ever gets in.

**Fix:** set them in `SecurityConfig` for the SPA chain. A starting CSP: `default-src 'self'; frame-src https://www.youtube-nocookie.com; object-src 'none'; base-uri 'self'; frame-ancestors 'none'`. Checked 2026-12-22: Vite's build output has no inline scripts or styles, so it needs nothing more. The shipped policy also has `form-action 'self'`, since `default-src` doesn't cover forms. Switch the iframe in [UnfunnyView.vue](../frontend/src/views/UnfunnyView.vue) to `youtube-nocookie.com` and add `referrerpolicy="strict-origin-when-cross-origin"`. HSTS only matters once TLS exists; note that TLS belongs at the reverse proxy.

### S10. One all-powerful database user (Low)

The README grants the app user `ALL` on the database and schema, because Flyway needs it. If the app is ever compromised, the attacker can drop tables.

**Fix:** two roles. A migration role owns the schema and runs Flyway (`spring.flyway.user`). The runtime role gets only `SELECT, INSERT, UPDATE, DELETE` on the tables and `USAGE` on the sequences. Rust uses the same runtime role.

### S11. Generated in-memory user logged at startup (Low)

Because there's no `UserDetailsService` bean, Spring Boot creates an in-memory user and prints its password to the log ("Using generated security password"). No login form or HTTP Basic is turned on, so it can't be used, but a password in the logs is a bad habit, and it confuses anyone reading them.

**Fix:** exclude `UserDetailsServiceAutoConfiguration`, or provide a `UserDetailsService` backed by `UserRepository`.

### S12. Frontend token handling (Low)

- [client.ts](../frontend/src/api/client.ts) throws the raw response body as the error message, so users see JSON or `HTTP 403`. On 401 it should clear the token and go to `/login`.
- The inputs have no `maxlength`. Add `maxlength="255"` to the title inputs so the UI matches the server rule (the server still enforces it).
- Run `pnpm audit` alongside the other scanners.

Done with osv-scanner instead of `pnpm audit`: it reads `frontend/pnpm-lock.yaml` along with the other lockfiles (see [How to rerun it](#how-to-rerun-it)).

## Code smells

- **Ownership checks are copied three times** (`findById(...).filter(userId)` in get, update, and delete). One missed copy is a cross-user data leak. Use repository methods that can't skip the check: `findByIdAndUserId`, `deleteByIdAndUserId` (see below).
- **"User not found" means different things in different handlers:** list → `[]` with 200, create → 400, the rest → 401.
- **The auth filter swallows every exception** ([JwtAuthFilter.java:36](../backend/src/main/java/dev/springvue/security/JwtAuthFilter.java#L36)) and logs nothing. Bad tokens leave no trace. Log at debug level (never the token itself) and count failures.
- **The auth scheme check is case-sensitive** (`"Bearer "`). RFC 7235 says it's case-insensitive. Harmless, but Rust should match whatever Java does.
- **Error bodies are inconsistent.** Controller errors have empty bodies; Spring errors have JSON with `timestamp` and `path`. Use one shape everywhere: Spring's built-in RFC 9457 `ProblemDetail` (`spring.mvc.problemdetails.enabled=true`) with a `@RestControllerAdvice`. Rust returns the same shape.
- **A blank title in PUT is ignored silently** and returns 200. Return 400, like POST.
- **Lost updates.** Update reads, changes, then saves, with no `@Version`, so two edits at once can overwrite each other. Add `@Version` (needs a migration) or update in a single SQL statement.
- **`spring.jpa.open-in-view` is on** (warning at startup). Turn it off.
- **The explicit Hibernate dialect** is deprecated (warning at startup). Remove it.
- **The SPA fallback returns `index.html` without checking it exists,** so a jar built without the frontend answers unknown paths with 500 (probe).
- **DTOs are hand-written classes.** On Java 17, records do the same in a few lines.
- **There are no tests.** `spring-boot-starter-test` is in the pom, but `src/test` doesn't exist.

## Architecture changes for Java

These fix whole groups of findings, not just one each.

1. **Resolve the user once, in the auth filter.** The filter checks the token, looks up the user, and stores an `AuthUser(id, username)` principal, or answers 401. Controllers take `@AuthenticationPrincipal AuthUser`. This fixes the deleted-user bug and the inconsistent "user not found" answers. It keeps one user lookup per request, so the benchmark fairness rule ("two queries per request") still holds.
2. **A service layer with ownership built into the queries.** `TodoService` takes the user id on every method and only calls `findByIdAndUserId`, `findByUserId...`, `deleteByIdAndUserId`. Controllers never see an unscoped query, so a cross-user leak can't happen by forgetting a check.
3. **Validate at the edge.** Records plus Bean Validation, plus one `@RestControllerAdvice` that turns validation errors, bad JSON, and type errors into `ProblemDetail` 400s, and anything unexpected into a 500 that's logged but says nothing in the body.
4. **Fail-fast configuration.** `@Validated` `@ConfigurationProperties` for the JWT and database settings. Secrets come only from the environment outside `dev`.
5. **One shared security test matrix.** These cases become both Java integration tests and the cross-backend parity script: no token, bad signature, `alg: none`, expired token, wrong issuer, deleted user, another user's todo, oversized body, 256-character title, 73-byte password, non-breaking-space title, non-numeric and overflowing ids. Java tests can use Testcontainers for Postgres [VERIFY the version that works with the chosen Spring Boot].

## Rust: what to build in from the start

The Rust backend is a hello-world stub, so there's nothing to fix yet. Every Java finding above becomes a requirement here, plus some problems that are specific to Rust and Actix.

### Problems specific to Rust and Actix

- **bcrypt blocks the async runtime.** A bcrypt check takes ~80 ms of CPU. Called directly in an async handler, it stalls that Actix worker and every request queued on it. Run it with `web::block` (or `tokio::task::spawn_blocking`). This also matters for the benchmarks: without it, Rust login numbers would measure a mistake, not the language.
- **The 72-byte bcrypt limit.** The `bcrypt` crate's `hash` and `verify` silently cut longer passwords off at 72 bytes (checked in the 0.18 source; its `non_truncating_*` versions return an error). So reject over 72 bytes with 400 before calling it, same as Java.
- **jsonwebtoken checks.** Build `Validation` with `HS512` only (or whatever both sides agree on), require `exp`, `sub`, `iss`, and `aud`, and set `leeway` to match jjwt's clock-skew allowance (jjwt's default is 0; jsonwebtoken's is 60 s, checked in jsonwebtoken 10.4.0 source). Never decode without checking the signature.
- **Body size and JSON errors.** Set `web::JsonConfig::default().limit(16 * 1024)` (the default is 2 MB, checked in actix-web 4.22.0 source) with an `error_handler` that returns the same `ProblemDetail` 400 as Java.
- **Path parameter errors.** A non-numeric or overflowing `{id}` fails Actix's `Path<i64>` extractor. Actix's default is already 400 (checked in actix-web 4.22.0 source), but the body is plain text, so it still needs a `PathConfig` error handler for Java's ProblemDetail.
- **Unicode trimming differs.** Java's `trim()` removes only characters up to U+0020. `isBlank()` uses `Character.isWhitespace`, which doesn't treat a non-breaking space as whitespace. Rust's `str::trim()` removes all Unicode whitespace, so a title of just U+00A0 is blank in Rust but not in Java. Pick one rule, write it down, and add it to the parity tests.
- **Count characters, not bytes.** `title.len()` is bytes. Use `title.chars().count()` to match Postgres and the Java code-point fix.
- **No panics in handlers.** Ban `unwrap()` and `expect()` outside startup (`#![deny(clippy::unwrap_used)]` with exceptions in `main`). Every error goes through `AppError`.
- **`AppError` must not leak details.** `impl ResponseError` turns sqlx and jsonwebtoken errors into generic bodies and logs the details server-side. Never echo the underlying error text.
- **Security headers aren't automatic.** Actix adds none of Spring Security's default headers. Add `middleware::DefaultHeaders` with the same set as Java, both for safety and so both servers send the same response bytes during benchmarks.
- **Don't add permissive CORS.** Dev goes through the Vite proxy, so no CORS is needed. Never use `Cors::permissive()`.
- **Logging.** If `tracing-actix-web` is added, make sure it never records the `Authorization` header or request bodies [VERIFY its defaults].
- **Pool timeouts.** sqlx's `acquire_timeout` defaults to 30 s (checked in sqlx-core 0.8.6 source). Set it short (and match Hikari's `connectionTimeout`) so overload fails fast in both, instead of piling up.

### Make the safe way the only way

- The `AuthUser` extractor checks the token, looks up the user (401 if missing), and yields a `UserId` newtype.
- Every todo query function requires a `UserId` argument and puts `AND user_id = $2` in its SQL. No function can load a todo by id alone, so the compiler rules out cross-user access.
- Bound parameters only (`query_as(...).bind(...)`). Never build SQL with `format!`.
- Config comes from env vars, has no default secret, refuses the published dev secret outside dev, and requires at least 64 bytes (HS512's key size).
- Dev seed user only when `RUST_ENV=dev`, with a loud log line.
- `cargo audit` or `cargo deny` alongside the other scanners. `Cargo.lock` is already committed, which is right for a binary.

## Effect on the benchmarks

Several fixes change exactly what gets measured. They should land in Java before the baseline runs, or the baseline gets thrown away:

- S1 makes failed logins as slow as successful ones.
- S5 adds validation and a body limit to every write.
- S7 and the auth-filter change move the user lookup and add claim checks.
- S8 and the error-shape change alter response sizes.
- S9 adds response headers.

Rate limiting (S4) should stay out of both backends, at the reverse proxy, so benchmarks hit the backends directly.

## Dependency scan

A scan of every dependency in the repo for published security advisories, run on 2026-12-05 after the Spring Boot 4.2 upgrade (S2). The Java backend is clean. The frontend and Rust findings are in build tooling or in code the app doesn't use, and all of them have a known fix.

### How to rerun it

From the repo root, with Docker. The scanner version is pinned so results only change when the dependencies do.

```bash
docker run --rm -v "$PWD:/src:ro" ghcr.io/google/osv-scanner:v2.7.1 scan source -r /src
```

The scanner reads `frontend/pnpm-lock.yaml` and `rust-backend/Cargo.lock` fully, but only the direct dependencies in `backend/pom.xml`, since Maven has no lockfile. The Java side was checked separately: every library on the resolved runtime classpath (`./mvnw dependency:list -DincludeScope=runtime`, 89 libraries) was looked up in the same database ([OSV](https://osv.dev)). It sends package names and versions to osv.dev, never code.

Rust also gets `cargo audit`, which reads the RustSec database directly and flags unmaintained crates too. Install it once (pinned, like the scanner above), then run it from `rust-backend/`:

```bash
cargo install cargo-audit --version 0.23.0 --locked
cargo audit
```

It downloads the advisory list from GitHub and sends nothing about the project.

The proxy's nginx image (pinned in `proxy.sh`) gets its own scan. The scanner can't reach Docker from inside its container, so save the image to a file first:

```bash
mkdir -p /tmp/nginx-scan && docker save nginx:1.30.9-alpine -o /tmp/nginx-scan/nginx.tar
docker run --rm -v /tmp/nginx-scan:/img:ro ghcr.io/google/osv-scanner:v2.7.1 scan image --archive /img/nginx.tar
```

Flyway's image (pinned in `backend/db/migrate.sh`) is scanned the same way: `docker save flyway/flyway:12.11.0-alpine`, then `scan image` on that file.

Advisories checked and found not to affect us are listed in `rust-backend/.cargo/audit.toml` with their reason, so a clean run means nothing new was found. Recheck that list whenever `Cargo.lock` changes.

### Results

| Area | Found | What it means | Fix |
|------|-------|---------------|-----|
| Java backend | 0 of 89 runtime libraries | Spring Security 7.2.0 and Tomcat 11.0.27 include the S2 fixes. | None needed. |
| Frontend, shipped to the browser | 1 (`@vue/server-renderer` XSS) | Only affects server-side rendering, which this app doesn't do. The package comes with `vue` but isn't in the browser bundle. | `pnpm update` (Vue 3.5.47). |
| Frontend, build and dev tools | 48 advisories in 18 packages (Vite, ESLint, PostCSS, Rollup and their dependencies) | They run on the developer's machine over the project's own files. The Vite dev-server file-read bugs only matter if the dev server is exposed to the network (it binds to localhost by default). Several (cross-spawn, launch-editor) are Windows-only. | `pnpm update` (Vite 7.3.8). A test run of the update cleared every finding. |
| Rust, from `sqlx-cli` | 24 of the 59 advisories (openssl, rsa, libsqlite3-sys, and others) | `sqlx-cli` is a command-line tool listed as a library by mistake. | Removed in Phase 3 of the plan. |
| Rust, from older locked versions | actix-http request smuggling, decompression limits, bytes, time, tokio, url | The lockfile predates the fixes. | `cargo update` (actix-web 4.21, actix-http 3.22). |
| Rust, from actix-web defaults | cookie, h2, and 13 zstd advisories | The app uses no cookies, HTTP/2 or compression. | `actix-web` with `default-features = false, features = ["macros"]`. |

Rescan on 2026-12-06 after `pnpm update`: the frontend has 0 findings. Rust has 61, two more than above, because new advisories were published since; Phase 3 handles them.

Final Phase 1 check on 2026-12-06: the Java runtime classpath has 0 findings in 94 libraries; every case in the [test matrix](#architecture-changes-for-java) has a passing Java test; login takes ~72 ms for known and unknown usernames alike.

### Rust with `cargo audit` (2026-12-18)

After the Phase 3 `Cargo.toml` fixes: 4 advisories and 1 warning. None affects code the server runs.

| Crate | Advisory | Why it's there | Affects us? |
|-------|----------|----------------|-------------|
| `rsa` 0.9.10 | RUSTSEC-2023-0071, timing side channel (Marvin), medium | jsonwebtoken's `rust_crypto` feature turns on RSA, EC and EdDSA together | No: Rust signs and checks tokens with HS512 (HMAC) only; the Phase 5 auth refuses any other algorithm before checking a signature |
| `crypto-bigint` 0.5.5 | RUSTSEC-2026-0387 | the same, through `p256` (EC keys) | No, same reason |
| `curve25519-dalek` 4.1.3 | RUSTSEC-2026-0620, AVX-512 arithmetic bug | the same, through `ed25519-dalek` (EdDSA keys) | No, same reason |
| `libsqlite3-sys` 0.30.1 | RUSTSEC-2026-0459, medium | listed in `Cargo.lock` as sqlx's SQLite driver | No: never compiled (`cargo tree -i libsqlite3-sys` prints nothing) |
| `chrono` 0.4.46 | RUSTSEC-2026-0543, unmaintained (warning, no bug) | `createdAt` timestamps, also used inside sqlx | No known bug. Swapped for the maintained `time` crate the same day, before any code used it |

The jsonwebtoken ones can't be removed with features: `rust_crypto` is one switch for every algorithm, and the other backend (`aws_lc_rs`) needs a C toolchain. The fixed versions need major upgrades of jsonwebtoken's dependencies.

The four advisories are in the ignore list above. After the `time` swap, `cargo audit` exits clean.

**Rerun 2026-12-22**, after adding the test-only `testcontainers` crates: the `chrono` warning is back, because `Cargo.lock` lists it as an optional dependency of `serde_with`. Nothing compiles it (`cargo tree --target all -e all -i chrono` prints nothing). `cargo audit` still exits 0.

### nginx image (2026-12-22)

`nginx:1.30.8-alpine` had 35 advisories, 6 in nginx itself; `1.30.9-alpine` fixes those and the openssl, libxml2 and expat ones. 7 remain, all in the Alpine base layer:

| Package | Advisories | Affects us? |
|---------|-----------|-------------|
| `busybox` 1.37.0 | 6, in its wget, FTP download, awk, shell and httpd | No: nginx doesn't use busybox to serve requests. The image's startup scripts use its shell once, on our own config template. |
| `zlib` 1.3.2 | 1, critical | No: nginx uses zlib only for gzip, which the image's config leaves off. |

Recheck when a newer nginx image is pinned.

### Flyway image (2026-12-26)

`flyway/flyway:12.11.0-alpine` applies the migrations for the bench, the parity check and Rust-only setups. It's pinned to the Flyway version Spring Boot ships, so both write the same migration history. 180 advisories in 41 packages:

| Where | Advisories | Affects us? |
|-------|-----------|-------------|
| Bundled Java libraries: netty, Jackson 2 and 3, Apache HttpClient, Guava, lz4, org.json | 98 | No: Flyway bundles them for features and databases beyond ours. Here it only reads two SQL files and talks to a local Postgres, and it opens no port. |
| Drivers for other databases (MariaDB, SQL Server, Cassandra) | 6 | No: never loaded for a Postgres URL. |
| Alpine base: openssl, expat, sqlite, busybox, gnutls, zlib and 4 more | 76 | No: nothing listens on a port. The container runs for a few seconds on this machine, connects to a local Postgres, and its inputs are our own files. |

Counted per package version, so an advisory that hits two versions of a library counts twice. Accepted while the image only runs locally; recheck when the Flyway version changes with Spring Boot.

### Scanner false positives

`Cargo.lock` lists every optional dependency a crate *could* use, not only the ones that get built. After removing `sqlx-cli`, the scanner still flags `rsa` (sqlx's MySQL driver) and `libsqlite3-sys` (its SQLite driver), but `cargo tree -i rsa` shows neither is compiled. Use `cargo tree -i <crate>` to check before acting on a Rust finding.

## Second review (2026-12-06)

A second pass over the whole codebase after the Phase 1 fixes, before the benchmarks. It covered the code, the frontend, the scripts, the proxy, and the SQL, plus edge-case requests against a running app (bad methods, wrong content types, wrong JSON types, encoded paths).

| # | Finding | Severity | Status |
|---|---------|----------|--------|
| R1 | Title trimming used a regex that slowed down quadratically on long runs of inner spaces: one 16 KB title cost 3.4 s of CPU, so a few logged-in clients could tie up every core | High | Fixed: trimming walks in from both ends; the same request now takes ~8 ms |
| R2 | The dev server and the proxy listened on every network interface, while the dev profile's JWT secret and seeded login are public | Medium | Fixed: the dev profile and the proxy listen on `127.0.0.1` only |
| R3 | JSON types are coerced: `{"title":5}` stores `"5"`, `{"completed":"true"}` sets `true`. Rust's serde rejects these with 400 | Low (parity) | Fixed: wrong types are a 400 with the same body as malformed JSON (`"detail":"Failed to read request"`). |
| R4 | URLs the Spring Security firewall rejects (`%2e%2e`, `;`, `//`) get Boot's old error body, which echoes the path; `%2F` gets Tomcat's HTML page | Low (contract) | Fixed: firewall rejections and encoded `/` or `\` get the usual 400 ProblemDetail, without the path. Paths that climb above the root (`/%2e%2e/`) still get Tomcat's plain HTML 400, which shows no path or version; accepted. |
| R5 | A token's `sub` is the username, so a deleted and re-created username would accept old tokens for 30 minutes. There's no sign-up, so it can't happen today | Low | Open |
| R6 | The frontend's `apiFetch` attaches the token to absolute URLs too. Nothing calls it that way, and the CSP blocks other origins in the built app | Low | Open |
| R7 | Client disconnects are logged as errors with a stack trace, which is noise under load | Low | Open |

Also added for the benchmarks: a `bench` profile that writes out the pool size (10, fixed), connection wait (5 s), Tomcat threads (200), platform threads, and WARN logging, so Rust can copy exact values instead of matching Boot's defaults.

What held up: no cross-user access path; error bodies match across Security, filters and MVC for real API errors (405 and 415 included); token checks (algorithm, issuer, audience, zero skew); equal login timing; the database role split.

## Sources

- [CVE-2025-22228: BCryptPasswordEncoder does not enforce maximum password length](https://spring.io/security/cve-2025-22228)
- [CVE-2025-22234: the 22228 fix broke DaoAuthenticationProvider's timing protection](https://spring.io/security/cve-2025-22234/)
- [CVE-2025-24813 and Spring Boot's default servlet (Broadcom)](https://knowledge.broadcom.com/external/article?articleNumber=391592)
- [Spring Boot release notes for CVE-2025-22235](https://spring.io/blog/2025/04/24/spring-boot-CVE-2025-22235)
