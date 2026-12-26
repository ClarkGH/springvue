# Benchmarks — Performance Stipulations (Rust vs Java)

Rules and conditions for comparing performance between the [Rust (Actix)](rust.md) and [Java (Spring)](java.md) backends. Use this doc to keep runs fair and comparable.

---

## Purpose

- Compare throughput and latency of the two backends under comparable load.
- Inform tuning and architecture choices (see [design](design.md) Scale section).
- Keep benchmarks reproducible and documented.

---

## Scope

- **In scope**: Same API contract ([design](design.md)), same schema, same Postgres DB (or identical copies). Compare **backend-only** behavior: HTTP API handling, auth, DB access.
- **Out of scope (for now)**: Full-stack (browser → frontend → API), SSR, SEO, or non-API endpoints. Defer client-side or frontend-only benchmarks.

---

## Running it

`scripts/bench/run.sh java` runs the whole benchmark in one command. It takes about 72 minutes and writes a report to `scripts/bench/results/<time>-java/summary.md`. Results aren't committed: the numbers depend on the machine, so run your own.

**Needs:** Linux, Docker, Java 17+, Python 3 and `taskset`, with ports 8080 and 55432 free.

**What it does:**

1. Builds the jar and starts a fresh Postgres 16: Flyway's schema (applied by Flyway's own image, [`backend/db/migrate.sh`](../backend/db/migrate.sh)), then 200 users with 100 todos each.
2. Starts the backend with the `dev,bench` profiles. [`application-bench.yml`](../backend/src/main/resources/application-bench.yml) fixes the thread and pool settings Rust has to copy.
3. For every round, scenario and concurrency level: a 10 s warm-up that's thrown away, then a timed 30 s k6 run while CPU and memory are sampled and Postgres counts the queries (`pg_stat_statements`).
4. Writes `summary.md` and `results.json`. Every number is the median of 3 rounds.

```mermaid
flowchart TD
  build["Build the jar"] --> db["Fresh Postgres: Flyway's image migrates it,<br/>query counting on, 200 users × 100 todos"]
  db --> start["Start the backend on its own cores"]
  start --> cell["Next cell: a round, a scenario,<br/>and a VU count or rate"]
  cell --> warm["10 s warm-up, thrown away"]
  warm --> reset["Reset Postgres's query counts"]
  reset --> timed["Timed 30 s k6 run,<br/>CPU and memory sampled"]
  timed --> save["Save k6's summary, the samples<br/>and the query counts"]
  save --> more{"More cells?"}
  more -- yes --> cell
  more -- no --> report["report.py: medians of 3 rounds<br/>into summary.md and results.json"]
```

| Setting | Default | Env var |
|---|---|---|
| Rounds | 3 | `BENCH_REPEATS` |
| Warm-up / timed run | 10 s / 30 s | `BENCH_WARMUP` / `BENCH_DURATION` |
| Concurrent users (VUs) | 1, 10, 50, 100, 200 | `BENCH_LEVELS` |
| Scenarios | login, list, create, update, delete, mixed | `BENCH_SCENARIOS` |
| Seed | 200 users × 100 todos | `BENCH_USERS` / `BENCH_TODOS` |
| CPUs: backend / Postgres / k6 | `0-3,8-11` / `4,5,12,13` / `6,7,14,15` | `BENCH_BACKEND_CPUS` / `BENCH_PG_CPUS` / `BENCH_K6_CPUS` |
| JVM flags | `-Xmx1g -XX:+UseG1GC` | `BENCH_JVM_FLAGS` |
| Fixed-rate run (see below) | off | `BENCH_RATES_FROM` / `BENCH_RATE_PCTS` (50, 80) |

The default CPU split is for an 8-core, 16-thread CPU where threads n and n+8 share a core. On another CPU, set the three CPU variables so each process gets whole cores (`lscpu -e` shows which threads share one).

```mermaid
flowchart LR
  subgraph k6cpu["Cores 6–7 (threads 6, 7, 14, 15)"]
    k6["k6 load generator"]
  end
  subgraph backendcpu["Cores 0–3 (threads 0–3, 8–11)"]
    backend["Backend under test"]
  end
  subgraph pgcpu["Cores 4–5 (threads 4, 5, 12, 13)"]
    pg["Postgres"]
  end
  k6 -- "HTTP on 127.0.0.1:8080" --> backend
  backend -- "SQL on 127.0.0.1:55432" --> pg
```

Everything uses the host network, so no Docker proxy sits between them and takes CPU outside these cores.

**Scenarios:** each endpoint on its own, plus `mixed`, where every user repeats 7 lists, 1 create, 1 update and 1 delete. `create` deletes each todo it makes, and `delete` first makes the todo it deletes, so no user nears the 1,000 cap; their rps is the rate of that pair, not of one endpoint.

**Reading the report:**

- **rps by round:** the median hides one odd round. If two rounds disagree, rerun that cell.
- **rps** counts the requests that finished inside the timed 30 s, which starts once k6 has logged every user in. k6's own rate divides by the whole run, setup included, and counts requests that finish after the deadline; before 2026-12-26 that read up to 8% low at 200 VUs. Slow requests still in flight at the deadline are allowed to finish but aren't counted, so the backend has nothing left over for the next run.
- **CPU ms / iter:** backend CPU time per iteration. When Postgres is the limit, both backends top out at the same rps, and this still shows which one does the work more cheaply. For login it's roughly one bcrypt hash, so login compares the bcrypt libraries more than the frameworks.
- **SQL / iter:** queries the backend sent per iteration. Both backends should match. It reads a little high where requests are slow (about 1.06 for login at 200 VUs), since requests that finish after the window still send their queries. `BEGIN` and `COMMIT` are left out, because `pg_stat_statements` misses a `COMMIT` sent as a prepared statement, which is how Java's driver sends it; the [parity check](#parity-check) covers those.
- **⚠ in Postgres CPU:** Postgres used 3 of its 4 CPUs or more, so it may have capped that row. Compare CPU ms / iter there, not rps.
- **⚠ in k6 CPU:** the load generator may have been the limit, not the backend.
- **⚠ in Other CPU:** other programs (a browser, say) used a full CPU or more. Check that row's rounds.

What one timed k6 run counts:

```mermaid
flowchart LR
  setup["Setup: log every user in,<br/>fetch todo ids<br/>(not timed)"] --> window["Timed window, 30 s:<br/>requests that finish here count"]
  window --> grace["Graceful stop: requests still running<br/>finish, but don't count"]
```

**Fixed-rate runs:** with a set number of VUs, each one waits for its answer before sending the next request, so a faster backend also gets more load, and p99s at the same VU count aren't measured at the same load. `BENCH_RATES_FROM=<a VU run> scripts/bench/run.sh java` sends fixed rates instead: 50% and 80% of each scenario's peak in that run. Give Rust the same Java run, so both get exactly the same rates. "Dropped" counts iterations k6 couldn't start on time; any at all means the backend fell behind.

Fixed VUs, the default: a faster backend also gets more requests, which is what measures peak throughput.

```mermaid
flowchart LR
  send1["Each VU sends a request"] --> wait1["Waits for the answer"]
  wait1 --> send1
```

Fixed rate: both backends get the same load, which is what compares p99s.

```mermaid
flowchart LR
  tick["k6 starts N iterations<br/>a second, on a clock"] --> free{"A VU free?"}
  free -- yes --> send2["Send the request"]
  free -- no --> drop["Counted as dropped"]
```

**Memory:** Java's RSS mostly shows how far `-Xmx` lets its heap grow (about 1.2 GB under `-Xmx1g`). For a fair memory comparison, also run Java with a smaller heap, such as `BENCH_JVM_FLAGS="-Xmx256m -XX:+UseG1GC"`, and report the smallest heap that keeps the rps.

**Comparing two runs:** `python3 scripts/bench/compare.py <run A> <run B>` marks rows that differ by more than 10%, and lists CPU ms and SQL per iteration side by side. Latency also has to move by at least 1 ms, since at 1 VU a 0.5 ms wobble is already 25%. Two Java runs on the same machine agreed within 5% on 44 of 45 rows.

Those runs were on a developer's desktop with other programs open, so an isolated machine should give steadier numbers. That's good enough for now: Java and Rust get rerun together once the Rust backend is further along.

---

## Parity check

The benchmark is only fair if both backends do the same work, so `scripts/parity/run.sh java` sends one backend 95 requests and records what comes back. It covers every case in the [API contract](design.md#api-contract), the bad tokens and inputs from the [security review](security-review.md), and odd paths and methods.

```bash
scripts/parity/run.sh java     # about a minute; Rust once it's built
python3 scripts/parity/parity.py diff scripts/parity/results/java.json scripts/parity/results/rust.json scripts/parity/accepted.json
```

**Needs:** Linux, Docker, Java 17+ and Python 3, with ports 8080 and 55433 free.

```mermaid
flowchart TD
  db["Fresh Postgres that logs every statement"] --> migrate["Flyway's image applies the migrations"]
  migrate --> seed["seed.sql: alice, bob, and a user at the 1,000 cap"]
  seed --> backend["Start one backend"]
  backend --> run["parity.py run: 95 requests in order,<br/>a log marker after each"]
  run --> snap["Snapshot per backend: status, headers,<br/>body, and that request's statements"]
  snap --> diff["parity.py diff java.json rust.json"]
  accepted["accepted.json:<br/>known differences, each with a reason"] --> diff
  diff --> out{"Anything not accepted?"}
  out -- no --> pass["Parity holds"]
  out -- yes --> fail["Fix Rust, or accept it with a reason"]
```

- Each run gets a fresh Postgres with fixed data ([`seed.sql`](../scripts/parity/seed.sql)), so ids and bodies come out the same every time. Two Java runs give identical results.
- Every case records the status, the headers the contract sets, the body byte for byte (tokens and the time a todo was just created are masked), and the statements the request sent, `BEGIN` and `COMMIT` included, read from Postgres's statement log.
- A status that breaks the contract fails the run. `diff` lists every other difference, except those in [`accepted.json`](../scripts/parity/accepted.json), each with its reason.
- Java's `Allow` header changes order between runs, so it's compared as a set of methods.

---

## Conditions (fair comparison)

1. **Same API**: Both backends implement the same [API contract](design.md#api-contract). Benchmarks use the same requests (paths, headers, bodies).
2. **Same schema and data**: Use the same `users` / `todos` tables. For a given run, seed or load data consistently (e.g. same user count, same todo count per user). Document schema version (e.g. migration) and any seed script.
3. **Same database**: One Postgres instance, one backend at a time. Both use the schema Flyway creates; Rust runs no migrations of its own (see [decisions](decisions.md#project-decisions)).
4. **Isolated runs**: No other heavy processes on the same machine during a run. Same OS, same hardware for both backends when comparing. The bench pins the backend, Postgres and k6 to separate cores and reports how much CPU everything else used.
5. **Documented config**: Record Java version, JVM opts (heap, GC), Rust build (`release`), and any tunables (pool size, threads). Use **release** builds for Rust; use production-like JVM settings for Java (e.g. `-Xmx`, `-XX:+UseG1GC`).
6. **Warm-up**: Exclude warm-up phase from reported metrics (e.g. discard first N seconds or first K requests). Document warm-up policy. The bench throws away a 10 s warm-up before every timed run.

---

## What to measure

- **Throughput**: Requests per second (rps) per endpoint or per mixed workload. Define the workload (e.g. ratio of `GET /api/todos`, `POST /api/todos`, `PUT`, `DELETE`, `POST /api/auth/login`).
- **Latency**: Percentiles (e.g. p50, p95, p99) per endpoint or overall. Report in milliseconds.
- **Resource usage** (optional): CPU, memory, DB connections during a run. Helps explain differences.

---

## Workload

- **Endpoints**: At minimum, cover `POST /api/auth/login`, `GET /api/todos`, `POST /api/todos`, `PUT /api/todos/:id`, `DELETE /api/todos/:id`. Mixed workloads should reflect realistic usage (e.g. more reads than writes).
- **Concurrency**: Run at several concurrency levels (e.g. 1, 10, 50, 100, 200) to see how each backend scales. Document concurrent clients and total request count per run.
- **Auth**: Authenticated requests must send a valid `Authorization: Bearer <token>`. Use a small set of seeded users and obtain JWTs before the benchmark, or use a login step in the workload. Don’t benchmark login-only unless that’s explicitly the goal.
- **Token lifetime**: Tokens expire after 30 minutes. Keep each timed run shorter than that, or fetch fresh tokens between runs, or later requests fail with 401 and skew the results.
- **Todo cap**: Each user can have at most 1,000 todos (409 past that). Seed below the cap, and keep create-heavy runs from filling it.

---

## Tooling

- Use **k6** for both backends (scenarios in JavaScript, mixed workloads, JSON summaries). Document its version and the exact command or script.
- Script runs (e.g. shell or `Makefile` targets) so others can reproduce. Store any benchmark config (k6 script, wrk Lua) in the repo.

---

## Reporting

- **Per run**: Backend (Java vs Rust), config (see Conditions), tool and command, workload, warm-up, results (throughput, latency percentiles). Optionally, CPU/memory.
- **Comparisons**: When comparing Java vs Rust, use identical workload, DB, and machine. State clearly what differs (only the backend under test).

---

## Stipulations

- **No special-case optimizations for the benchmark**: Both backends should behave as in production (same validation, same DB queries and transactions, same auth checks). No “benchmark mode” that skips logic.
- **Connection pooling**: Use production-like pool sizes. Document pool size and Postgres `max_connections` so runs don’t hide pool exhaustion or connection storms.
- **Secrets and config**: Use the same JWT secret and DB credentials for both; avoid config differences that could affect performance (e.g. unnecessarily verbose logging only in one backend).

---

## Optional follow-ups

- **Sweeps**: Vary pool size, thread count, or JVM opts and record impact.
- **Sustained load**: Long-running runs (e.g. 5–10 minutes) to check for degradation or leaks.
- **Rate limiting**: Login is rate-limited at a reverse proxy, not in either backend. Benchmarks hit the backends directly, so the limit never caps throughput.
