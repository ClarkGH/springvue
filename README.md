# springvue

POC 'Super Monolith' with a Vue 3 SPA.

One Spring and one Actix(WIP) server/API hosting similar CRUD applications.

![Image of todo app](https://github.com/user-attachments/assets/29627667-b850-49ad-acf7-f1431ab38eda)

## Why?

Benchmarking and performance.

Strengthening web architecture skills and reviewing simple CRUD application benchmarking. First benchmarked comparison will be Spring vs Actix.

This means:

- Pretty pictures and diagrams (me no write, me draw!).
- A design document (wowsers!).
- Cobbled together code (hurray!).
- Half awake dad humor (word.).
- Figuring out the trade-offs, myself (head hurty time).

## What?

YAGNI'ing up a spring & vue SPA monolith proof of concept. Doesn't need to be pretty. Just need endpoints to get/post/put/delete to. Not doing server side rendering, SEO is irrelevant.

## Stack?

1. Vite / Vue 3 / Pinia - Frontend
2. Maven / Spring - Backend 1
3. Rust / Actix - Backend 2
4. ???
5. ???
6. PostgreSQL - DB
7. Rust / Typescript / Java / CSS / XML / HTML - Jargon

---

## Design and docs

Rules, architecture, and diagrams live in **[/docs](docs/)**:

- **[docs/design.md](docs/design.md)** — General (scope, API contract, frontend, security, scale)
- **[docs/java.md](docs/java.md)** — Java (Spring) backend
- **[docs/rust.md](docs/rust.md)** — Rust (Actix) backend
- **[docs/benchmarks.md](docs/benchmarks.md)** — Comparing Rust vs Java, and how to run the bench
- **[docs/security-review.md](docs/security-review.md)** — Security findings, their status, and the dependency scan
- **[docs/decisions.md](docs/decisions.md)** — Decisions made along the way, and what each one costs

---

## How to run

**Requirements:** Java 17+, Node 18+, pnpm, PostgreSQL. Docker for the backend tests.

### Database

Create the database, then the two roles: `springvue_owner` owns the schema and runs migrations, and `springvue_app` is what the app logs in as. It can read and write rows but can't change tables.

```bash
sudo -u postgres psql -c "CREATE DATABASE springvue;"
sudo -u postgres psql -d springvue -f backend/db/roles.sql
```

**Set up before the two roles existed** (one `springvue` user that owned everything)? Move your existing database over once, before starting the app. Your data stays; the last two lines remove the old user and are optional.

```bash
sudo -u postgres psql -d springvue -f backend/db/roles.sql
sudo -u postgres psql -d springvue -c "REASSIGN OWNED BY springvue TO springvue_owner;"
sudo -u postgres psql -d springvue -c "DROP OWNED BY springvue;"
sudo -u postgres psql -c "DROP ROLE springvue;"
```

Java creates the tables when it starts. To create them without Java (say, to run only the Rust backend), run `backend/db/migrate.sh`, which uses Flyway's Docker image.

### Config & secrets

`./run.sh` uses the `dev` profile, which holds a dev DB password and JWT secret, since this project is not currently planned to be hosted on a public service. Run Maven directly without a profile and there are no defaults for the DB password or JWT secret: set them via env vars or a local config file.

- **Env vars**:  
  `SPRING_DATASOURCE_URL`, `SPRING_DATASOURCE_USERNAME`, `SPRING_DATASOURCE_PASSWORD`, `SPRING_FLYWAY_USER`, `SPRING_FLYWAY_PASSWORD`, `APP_JWT_SECRET` (at least 64 bytes; make one with `openssl rand -base64 64`), optional `APP_JWT_EXPIRATION_MS` (default 30 minutes).

- **Local file** (gitignored):  
  Copy `backend/src/main/resources/application-local.yml.example` to `application-local.yml`, fill in values, then run with `--spring.profiles.active=local` (e.g. `./run.sh -Dspring-boot.run.profiles=dev,local`).

- **Rust** (gitignored `.env`):  
  Copy `rust-backend/.env.example` to `rust-backend/.env`. It holds dev values only, with the same JWT secret as Java's dev profile so a token from one backend works on the other. Rust refuses that secret unless `RUST_ENV=dev`. Same variables as Java: `DATABASE_URL`, `APP_JWT_SECRET`, optional `APP_JWT_EXPIRATION_MS`.

### Build and run

From the project root:

```bash
./build.sh
./run.sh
```

`build.sh` installs frontend deps, builds the Vue app, and copies it into the backend static folder. `run.sh` starts the Spring Boot server. Open the app at the backend URL (e.g. `http://localhost:8080`) and log in as `user` / `password`.

### Login rate limit (optional)

`./proxy.sh` puts nginx in front of the running backend on <http://localhost:8000> and limits logins to 5 a minute per IP. Needs Docker and Linux. Point it at Rust with `BACKEND_PORT=8081 ./proxy.sh`; check it with `./proxy/check.sh`.

### Test

```bash
cd backend && ./mvnw test
```

Tests run against a throwaway Postgres in Docker (Testcontainers), so your dev database is never touched.

`scripts/parity/run.sh java` sends the backend every case in the API contract and records the answers, so Java and Rust can be diffed. Details: [docs/benchmarks.md](docs/benchmarks.md#parity-check).

### Benchmark

```bash
scripts/bench/run.sh java
```

Takes about 72 minutes, uses its own Postgres in Docker, and writes a report to `scripts/bench/results/`. Details: [docs/benchmarks.md](docs/benchmarks.md#running-it).

The phrase doctor-cool is easy to search-for. Using it for build/run's so I can search for individual command break points.
