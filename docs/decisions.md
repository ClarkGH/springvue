# Decisions and trade-offs

Every fix and design choice has a cost. This page lists the choices made while hardening the Java backend and planning the Rust one: what was picked, why, and what it costs. The findings they answer (S1–S12) are in the [security review](security-review.md).

## Project decisions

Made 2026-12-05, before any fixes. These shape both backends.

| Decision | Why | Cost |
|----------|-----|------|
| **k6** for load testing (not oha) | Scenarios in JavaScript, mixed workloads, JSON summaries. | Heavier tool to install and learn. |
| **Rust reuses Flyway's schema**; no sqlx migrations | Both backends hit exactly the same tables and indexes, so the comparison is fair. | Rust can't start on a fresh database until the migrations have run, from Java or from `backend/db/migrate.sh`. Only one backend runs at a time. |
| **Login rate limit at a reverse proxy** (S4), not in either app | Both backends stay identical, and benchmarks hit them directly without a "benchmark mode". | Running a backend without the proxy means no rate limit at all. |
| **Cap todos at 1,000 per user** (S6), paginate later | Keeps the API and frontend stable while the benchmarks run. | The list endpoint still returns up to 1,000 rows at once. |
| **Trim Unicode whitespace** in titles | A title of only non-breaking spaces looks blank to a user, so it should count as blank. | Java needs a helper: `trim()`, `strip()` and `isBlank()` all miss U+00A0. |
| **30-minute tokens, no refresh tokens** (S7) | Short window for a stolen token. The frontend already logs in again on reload. | A user is logged out after 30 minutes, even mid-session. |
| **Rust serves the API only** | Benchmarks only cover the API. | Rust can't run the full app on its own; it needs the Vite dev server in front. |

## Java fixes

### Upgrade (S2)

| Decision | Why | Cost |
|----------|-----|------|
| **Spring Boot 4.2**, not the latest 3.5 | 3.5's free support ended 2026-06-30. 4.2 is supported through 2027. | A major-version jump: renamed starters, and Flyway needs `spring-boot-starter-flyway` or migrations silently stop running. |
| **jjwt 0.12.7**, not 0.13.0 | Latest of the line the code was written for; no API changes. | One more upgrade to do later. |
| **Two Jackson versions**: 3 for Spring, 2 for jjwt | Spring Boot 4 uses Jackson 3, but jjwt only ships a Jackson 2 module (`jjwt-jackson`). Spring Boot still sets Jackson 2's version, so it gets patches, and the scan covers it. | One extra JSON library in the app. Drop it once jjwt supports Jackson 3. |
| **Testcontainers** for tests, not the local database | Each run gets a fresh Postgres, so leftover dev data can't change results. | Tests need Docker running, and each test context takes a few seconds to start. |
| **osv-scanner, pinned version, run through Docker** | One tool covers Maven, pnpm and Cargo. A pinned version means results only change when the dependencies do. | Maven has no lockfile, so the scanner only sees `pom.xml`'s direct dependencies. The full Java list is checked separately (see [Dependency scan](security-review.md#dependency-scan)). |

### Secrets (S3)

| Decision | Why | Cost |
|----------|-----|------|
| **No default secrets**; dev values only in `application-dev.yml` | A server that forgets to set a secret fails at startup instead of running with a public one. | A fresh clone run without the `dev` profile won't start until secrets are set. |
| **Refuse the published secrets outside dev** | The dev secret and the example-file secret are on GitHub, so anyone could sign tokens with them. | Only catches those two exact strings. A weak secret of your own still passes if it's long enough. |
| **No startup check on the DB password** | Not part of the planned fix. | A missing password shows up as a Postgres login error, not a clear startup message. |

### 401, not 403 (S8)

| Decision | Why | Cost |
|----------|-----|------|
| **401 from the entry point, through `ProblemWriter`** | A few lines; the frontend can tell "log in again" (401) from "not allowed" (403). | No `WWW-Authenticate: Bearer` header, which the HTTP spec expects on a 401. Rust must match. (The body became a ProblemDetail in the validation step.) |

### Tokens and the auth filter (S7)

| Decision | Why | Cost |
|----------|-----|------|
| **HS512, so secrets must be at least 64 bytes** (up from 32) | HS512 needs a 64-byte key. Before this, the algorithm was picked from the key length, so a 47-byte secret quietly gave HS384. | Secrets must be longer. `openssl rand -base64 64` gives 88 bytes. |
| **Check the algorithm after verifying** | jjwt verifies with whatever HMAC algorithm the token's header names, and a 64-byte key works for all three. | A few lines of code jjwt doesn't do for you. |
| **Fixed issuer and audience** (`springvue`, `springvue-api`) | A token signed with the same secret for anything else is refused. | They're constants, so changing them is a code change in both backends. |
| **Look up the user on every request** | A deleted user's token stops working right away (401), instead of lasting until it expires. | One database query per request. The same in both backends, per the fairness rules. |
| **No clock-skew allowance** (jjwt's default, 0) | Tokens expire exactly when they say. | With several servers, a drifting clock could reject a fresh token. springvue runs one server. |
| **Log rejected tokens at debug level, by exception type only** | A token is a working credential until it expires, so it never goes in a log. | Less detail when debugging a rejection. |
| **Catch only token errors in the filter** | A database outage now returns 500, instead of hiding as a 401 "log in again". | None. |
| **Filter built in `SecurityConfig`**, not a `@Component` | Spring Boot registers every `Filter` component on all paths, which would mean extra user lookups outside `/api`. | The filter isn't picked up automatically; `SecurityConfig` has to wire it. |

### Login timing and password length (S1, S2)

| Decision | Why | Cost |
|----------|-----|------|
| **Check a dummy hash when the user doesn't exist** | Unknown and known usernames now take the same time (about 64 ms each, down from a 4 ms vs. 62 ms gap), so timing no longer reveals which usernames are real. | Every failed login costs a full bcrypt check, so a flood of bad logins uses as much CPU as real ones. The reverse proxy's rate limit is what stops that. |
| **Make the dummy hash at startup with the app's own encoder** | Its cost always matches real hashes, even if the bcrypt cost changes later. | One extra bcrypt run at startup. |
| **Refuse passwords over 72 bytes (400)**, rather than pre-hashing them | bcrypt ignores everything after 72 bytes, so two long passwords with the same start would both work. Refusing is simple and easy to match in Rust. | No passphrases longer than 72 bytes. Pre-hashing (SHA-256, then bcrypt) would allow them, but changes the hash format in both backends. |
| **Count the limit in bytes, not characters** | bcrypt's limit is in bytes. | Non-English passwords hit the limit sooner: 72 ASCII characters, but only 24 Chinese characters. |
| **bcrypt cost 10, set explicitly** | The same as Spring's default, so existing hashes still work, and Rust can match a number written down. | About 60 ms per login on the dev machine. Raising it later means rehashing each password the next time its user logs in. |
| **Timing test allows a 2× difference** | Catches the real leak (it was about 15×) without failing on a busy machine. | Won't catch a small timing difference. |

### Validation and error bodies (S5)

| Decision | Why | Cost |
|----------|-----|------|
| **Records with Bean Validation** for every request body | Rules sit on the fields they check, and a bad request never reaches a controller. | Validation errors all say "Invalid request content.", without naming the field. Rust has to send the same text. |
| **Count title length in code points** (1–255 after trimming) | Postgres's `VARCHAR(255)` counts characters, not Java's UTF-16 units, so 255 emoji fit instead of 127. | Some emoji are several code points (a family emoji is 7), so they use up more of the 255. |
| **Unicode trimming before the length check**, and the trimmed title is what's stored | A title that's only spaces of any kind is blank (400), and stray spaces never reach the database. | A title can't start or end with a deliberate non-breaking space. |
| **Refuse a NUL character** in usernames and titles (400) | Postgres text can't store it, so the query failed with a 500 and a long stack trace in the log. | None. |
| **Refuse half a surrogate pair** in titles (400) | A cut-off emoji was stored as `?` while the response showed the original. | The `detail` text differs from Rust, whose JSON parser refuses it earlier. |
| **Cut `createdAt` to microseconds** before saving | Java's clock has nanoseconds and Postgres keeps microseconds, so the create response and later reads disagreed. | None. |
| **Blank title on PUT is a 400**, no longer silently ignored | The same rule as POST, so a client learns the edit didn't happen. | A client that cleared the title expecting "no change" now gets an error. |
| **A 16 KB body limit in a small filter**, returning 413 | Jackson's own length limit answers 400, and Tomcat's limits only cover form posts. A filter gives the right status for both normal and chunked bodies. | About 100 lines of our own code. Chunked bodies (no `Content-Length`) are read into memory, up to 16 KB, before parsing. |
| **The size limit runs before the token check** | Oversized bodies are refused before any database lookup or parsing. | An unauthenticated oversized request gets 413, not 401. |
| **Error bodies use Spring's default ProblemDetail shape** (`status`, `title`, and `detail` when there is one) | One shape for every error, including the 401 and 413 that Spring Security and the filter send before Spring MVC runs. | No `type` or `instance` (request path) in the body. Rust must send exactly these keys. |
| **Generic 500 for unexpected errors** | Exception messages can contain internal details, so they go to the log only. | The client learns nothing about what failed. |
| **Another user's todo is a 404**, the same as a missing one | Nobody can tell which todo ids exist. | None. |

### Service layer and scoped queries

| Decision | Why | Cost |
|----------|-----|------|
| **`TodoRepository` is a bare Spring Data `Repository`**, not a `JpaRepository` | `JpaRepository` brings `findById`, `deleteById` and `findAll`, which ignore the owner. Without them, an unscoped query can't be written by accident. A test fails if one is added. | Every query the app needs has to be declared by hand. |
| **Every todo query takes the user id**, and the SQL filters on it | Ownership is part of the query, not a check after loading, so forgetting the check isn't possible. | One exception: Hibernate's `UPDATE` filters on the todo's id only. The load just before it, in the same transaction, has already checked the owner. |
| **Delete is one SQL statement** (`DELETE … WHERE id = ? AND user_id = ?`) | Spring's derived `deleteBy…` would load the row first, adding a query. | Hand-written JPQL. |
| **Update loads the todo, then saves it** (two queries) | Partial updates (title or completed or both) are simplest this way, and JPA can't return the updated row from one statement. | Two queries per update, so Rust must do the same to keep the comparison fair. Two edits at the same moment can still overwrite each other (no `@Version` yet). |
| **An edit that loses to a delete is a 404** | The todo is gone by the time the edit saves, so "not found" is the honest answer. It used to be a 500. | If `@Version` is added later, the same exception will also mean "edited by someone else" and needs its own answer (409). |
| **`TodoService` owns the logic** (scoping, trimming, transactions); controllers only translate HTTP | One place to read the rules, and the controllers can't reach the repository. | One more class between the controller and the database. |
| **A missing todo is a `TodoNotFoundException`**, mapped to 404 in the error handler | The service doesn't need to know about HTTP. | The handler needs an explicit mapping, or the catch-all would turn it into a 500. |

### Todo cap (S6)

| Decision | Why | Cost |
|----------|-----|------|
| **1,000 todos per user; the next create gets 409** with "You can have at most 1000 todos." | Stops one account filling the disk or making its list slow to load. 409 (conflict with the current state) fits better than 422, since the request itself is valid. | A heavy user hits a hard wall until they delete something. |
| **Count, then insert** | Simple, and the count uses the existing `user_id` index. | One more query per create (three in all: user lookup, count, insert); Rust must match. Creates at the same moment can all pass at 999, at most one per database connection, so a pool of 10 can end at 1,009. Preventing that would mean locking the user's row on every create, which isn't worth it for a limit like this. |

### Browser headers (S9)

| Decision | Why | Cost |
|----------|-----|------|
| **CSP `default-src 'self'`, with only the YouTube embed allowed as a frame** | Vite's build has no inline scripts or styles, so a strict policy costs nothing. It's the main backstop if an XSS bug gets in. `form-action 'self'` is listed on its own because `default-src` doesn't cover forms. | Any new third-party script, font or image needs a CSP change first, or the browser blocks it. |
| **Headers on pages only, not `/api`** | Rust serves no pages, so API responses stay identical in both backends. | JSON responses don't carry a CSP. Browsers don't render JSON as a page, so the gap is small. They do carry Spring Security's six defaults (`nosniff`, `no-store` and the rest), the 413 and firewall 400 included, and Rust sends the same. |
| **Permissions-Policy turns off only unused features** | The YouTube iframe needs autoplay, fullscreen and others. | Weaker than denying everything. |

### Cleanup (S11, code smells)

| Decision | Why | Cost |
|----------|-----|------|
| **Exclude Boot's in-memory user** | Logins go through `LoginService`; the generated user was unusable, and its password was printed to the log. | If form login or HTTP Basic is ever turned on, it needs its own `UserDetailsService`. |
| **`open-in-view` off** | Database work stays inside `TodoService`'s transactions instead of an open session for the whole request. | Mapping a lazy field after the service returns would fail. Today's entities have none. |
| **SPA paths get 404 when the frontend isn't built** | A jar without the frontend used to answer every page path with 500. | None. |
| **No resource cache for the SPA** (`resourceChain(false)`) | Spring's cache keeps one entry per path it resolves, and the fallback resolves every made-up URL, so it grew without limit. | One classpath lookup per page request. The benchmark only calls `/api`. |
| **No fallback for paths whose last segment has a dot** | A missing `/assets/old.js` or `/robots.txt` gets a 404, not the page with a 200. | A future client route with a dot in its last segment would need its own rule. |
| **The fallback goes through Spring's own lookup** (`super.getResource`) | Keeps Spring's check that a file is inside the static folder, instead of building the path by hand. | None. |

### Frontend (S12)

| Decision | Why | Cost |
|----------|-----|------|
| **A 401 on a request that sent a token logs you out and goes to `/login?expired=1`** | Tokens last 30 minutes; without this, the page just shows errors. A 401 on login itself isn't an expired session, so it stays on the page. | Any unsaved edit is lost when the redirect happens. |
| **Errors show the ProblemDetail `detail` or `title`** | Users saw raw JSON before. | Messages are generic ("Invalid request content."). |
| **`maxlength="255"` on title inputs** | The UI matches the server rule. | The browser counts UTF-16 units, so emoji count double. That's stricter than the server, never looser. Pasted text over the limit is cut off with no message. |
| **`pnpm update` within existing ranges** | Cleared all 49 frontend scan findings with no major-version jumps. | `package.json` minimums rose too, so older installs can't satisfy them. |

### Database roles (S10)

| Decision | Why | Cost |
|----------|-----|------|
| **`springvue_owner` owns the schema and runs Flyway; `springvue_app` only reads and writes rows** | A compromised app can't drop or alter tables. | Two passwords to manage, and new setups need a superuser to run `roles.sql`. |
| **Tests run the real `roles.sql`** | Proves the script and the app's permissions together; the container's superuser would hide gaps. | Tests set connection properties by hand instead of using `@ServiceConnection`. |
| **Default privileges grant on every new table** | New migrations need no grant lines. | They'd also cover `flyway_schema_history`, where editing a row breaks the next startup, so V2 revokes the runtime role's access to it. |

### Reverse proxy (S4)

| Decision | Why | Cost |
|----------|-----|------|
| **nginx, pinned, in Docker** | `limit_req` is built in; no install needed. | Docker is now needed to try the limit. |
| **5 logins a minute per IP, burst of 5** | A few typos go through at once; guessing slows to one try every 12 seconds. | Many IPs together get past it; per-account limits would have to live in the apps. |
| **Host networking** | nginx sees each client's real IP. | Linux only. |
| **429 as ProblemDetail** | The frontend shows "Too Many Requests", same as any other error. | None. |

## Benchmark setup

Made 2026-12-06 while building the bench (Phase 2).

| Decision | Why | Cost |
|----------|-----|------|
| **Results aren't committed** | The numbers depend on the machine, so reviewers make their own runs. | No published numbers to check a run against. |
| **Median of 3 rounds, run in turn** | One bad round (a stall, a busy browser) can't move a result. Running the rounds in turn means slow drift hits every cell evenly. | A full run takes about 72 minutes, not 24. |
| **Backend, Postgres and k6 each pinned to their own cores** | They stop competing for CPU, so a busy backend can't slow down its own load generator. | The default split assumes 16 threads; other machines set three env vars. |
| **Postgres on the host network**, not a published port | A published port sent every query through `docker-proxy`, which used 1.4 CPUs outside the pinned cores. Removing it raised update at 10 VUs from about 3,040 to 3,650 rps. | Linux only, and port 55432 must be free. The container trusts local connections, so the pool skips password checks when it connects (connection setup only, not timed). |
| **An "Other CPU" column**, flagged at 1 CPU | Shows when other programs may have skewed a round. | It measures outside load; it doesn't prevent it. The 1 CPU line is a rule of thumb. |
| **Fixed pool of 10, 200 Tomcat threads, no virtual threads** | Written out in `application-bench.yml` so Rust copies numbers, not Boot's defaults. | Not tuned. A different pool size might be faster for both backends. |
| **Compare flags at 10%, and latency must also move 1 ms** | Small latencies swing by large percentages: at 1 VU, 0.5 ms is 25%. | A real change under 10% goes unflagged. |
| **Path variables named explicitly** (`@PathVariable("id")`) | Spring 7.1.0 looks parameter names up lazily, with a race. The first concurrent calls to a handler could get a 500. | None. |

## Architecture review

Made 2026-12-26, after a review of how the benchmark measures and how parity is checked.

| Decision | Why | Cost |
|----------|-----|------|
| **Flyway's own image applies the migrations** outside Java (`backend/db/migrate.sh`), pinned to the Flyway version Spring Boot ships | One migration tool everywhere: the bench, the parity check, Rust's tests and Rust-only setups no longer start the jar, and V2 (which needs Flyway's history table) runs the same way. Java's own Flyway accepts a database it migrated. | One more pinned image, with 180 scanner findings accepted (it only runs locally; see the [security review](security-review.md#flyway-image-2026-12-26)). Its version has to move with Spring Boot's. |
| **rps counts requests that finish inside the timed window** | k6's own rate also counts setup, when every user logs in, which read up to 8% low at 200 VUs, by an amount that depends on each backend's login speed. Requests still running at the deadline finish but aren't counted: counting them overstated login by about 6%, and cutting them instead left the backend busy with abandoned logins at the start of the next run. | The script keeps its own window from the end of setup. With 200 logins finishing in waves, a 30 s login cell can still move by about 5%; every other scenario by well under 1%. |
| **`create` and `delete` reported as cycles** | Each measured request comes with an unmeasured one that keeps the todo count level, so their rps is the pair's rate. | No per-endpoint throughput for those two; their latency is still per endpoint. |
| **Fixed-rate runs** at 50% and 80% of a Java run's peak | With a fixed number of VUs, a faster backend also gets more load, so p99s aren't compared at the same load. | Extra runs, and the rates come from one Java run, so they're only as good as that run. |
| **CPU ms per iteration, and a ⚠ when Postgres uses 3 of its 4 CPUs** | Postgres has 2 cores; if both backends hit its limit, rps shows a tie. CPU per iteration still compares them. | A rule of thumb, like the k6 flag. |
| **Queries counted by `pg_stat_statements`, without `BEGIN` and `COMMIT`** | Shows in every run that both backends send the same queries. It misses a `COMMIT` sent as a prepared statement (Java's driver does that), so counting transaction lines would favor one driver. | A little overhead in Postgres, the same for both. The transaction lines are checked by the parity check instead. |
| **Login read as a bcrypt comparison** | About 112 rps on 8 CPUs is close to what the CPUs can hash at cost 10. | Login gets its own section in the write-up, outside the framework charts. |
| **A parity check now**, before the Rust auth and todo phases | The fairness rules lived only in prose. Run against Java first, it shows what Rust has to match, and each Rust phase turns more of it green. | 95 cases to keep in step with the contract. |
| **Copy Java only where it matters**: the status, the JSON keys, the text the frontend shows, or the database work per request | The benchmark never hits error paths, so copying more of Spring's formatting only adds code. Everything else goes on the accepted list with a reason. | More entries on the accepted list. The 415 echo and key order already copied stay. |
| **`Allow` compared as a set of methods** | Java sends the same methods in a different order from run to run. | None. |

## Rust backend

Made while building the Rust skeleton (Phase 3). Java's error bodies were checked with curl against the hardened jar on 2026-12-18.

| Decision | Why | Cost |
|----------|-----|------|
| **Error bodies match Java byte for byte**, key order included (`detail`, `status`, `title`) | The frontend and the parity checks see the same responses from both backends. Spring MVC writes `detail` first; Java's hand-written 401 and 413 have no `detail`, so one key order covers both. | JSON clients don't care about key order; this only matters for exact comparisons. |
| **415 and 405 copy Spring's text and headers** (`Accept` on 415, `Allow` on 405) | Same reasons. The 405's `Allow` list is written per route. | Each route's `Allow` list has to be kept in step with its methods by hand. |
| **A bad `{id}` repeats the value**, like Spring (`Failed to convert 'id' with value: 'abc'`) | Matching Java beats a cleaner message. The body is JSON with `nosniff`, so a value like `<script>` isn't run. | Both backends echo part of the request back. Logs escape it, so it can't fake log lines. |
| **Unknown `/api` paths: 404 with no `detail`** | Java's detail ("No static resource api/nope.") names Spring's static file handler, which Rust doesn't have. | One known difference, listed for the parity check. |
| **415 rebuilds Spring's echo of the Content-Type** (lowercased type, `;charset=UTF-8` added, "Could not parse Content-Type." when it can't be read) | Same reasons as the other error bodies. The rules came from sending Java about 30 types, not from reading Spring's code. | About 50 lines of parsing that exist only to copy Spring's formatting. |
| **Bodies are read like Spring reads them** (`ApiJson`): JSON types only, objects only, the last of duplicate keys wins | Actix's own JSON extractor accepted `text/json`, arrays and duplicate-key errors where Spring answers differently. | A small extractor to keep in step with Jackson. |
| **Spring Security's firewall is copied, paths and methods only** (`firewall.rs`, Phase 7): the same 400 for `;`, `//`, encoded `/`, `\` or `.`, dot segments, control characters and unknown methods, after the size check and before auth | Without it, Rust answered those with a 404 or 405 after looking the user up, so the status and the database work differed. It's also the safer default. | About 100 lines of rules to keep in step with Spring Security. Tomcat's own HTML 400s aren't copied (listed below). |
| **Differences nobody's client can cause are accepted, not copied** (Phase 7): half an emoji in a login username (Java 401, Rust 400), a body in Latin-1 or UTF-16 with its charset (Java reads it, Rust 400), an upload cut off mid-body, a request with both `Content-Length` and `Transfer-Encoding` (Tomcat reads it as chunked, actix refuses it), a forged token whose subject is only a non-breaking space, Tomcat's own HTML 400 for `%00` or a broken `%` escape (Rust sends the usual ProblemDetail 400), Tomcat's 501 page for `CONNECT` (Rust 400), Tomcat's old-style 405 body for `TRACE` (same status; Rust sends its usual 405), `OPTIONS` on the login route with a token (Java 200, Rust 404), and an id Spring reads loosely: spaces anywhere, hex like `0x3` or `#3`, or a non-ASCII digit like `３` (Java 200 or 404, Rust 400) | Copying each would mean imitating Java's text encodings, number parsing or Tomcat internals for requests the frontend never sends. Refusing both length headers is also the safe answer to request smuggling. | Each one is listed with its reason in `scripts/parity/accepted.json`. |
| **A broken `.env` logs only the character position**, not dotenvy's message | dotenvy's message quotes the whole broken line, which may be the secret. | Finding the bad line takes a look at the file. |
