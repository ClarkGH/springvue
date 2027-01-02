#!/usr/bin/env bash
# Parity check against one backend: a fresh Postgres that logs every statement, Flyway's schema, the parity
# seed, then every case in parity.py. Writes scripts/parity/results/<backend>.json.
# Usage: scripts/parity/run.sh java|rust     Then: python3 scripts/parity/parity.py diff \
#            scripts/parity/results/java.json scripts/parity/results/rust.json scripts/parity/accepted.json
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PARITY="$ROOT/scripts/parity"
DB_IMAGE="postgres:16-alpine"
DB_CONTAINER="springvue-parity-db"
DB_PORT=55433
DB_URL="jdbc:postgresql://127.0.0.1:$DB_PORT/springvue"

BACKEND="${1:-}"
case "$BACKEND" in
    java) PORT=8080 ;;
    rust) PORT=8081 ;;
    *) echo "Usage: $0 java|rust" >&2; exit 1 ;;
esac

for port in "$PORT" "$DB_PORT"; do
    if ss -ltn | grep -q "127.0.0.1:$port "; then
        echo "Something is already listening on 127.0.0.1:$port; stop it first." >&2
        exit 1
    fi
done

BACKEND_PID=""
cleanup() {
    [[ -n "$BACKEND_PID" ]] && kill "$BACKEND_PID" 2>/dev/null || true
    docker rm -f "$DB_CONTAINER" >/dev/null 2>&1 || true
}
trap cleanup EXIT

mkdir -p "$PARITY/results"
LOG="$PARITY/results/$BACKEND-backend.log"

echo "Building $BACKEND..."
if [[ "$BACKEND" == java ]]; then
    (cd "$ROOT/backend" && ./mvnw -q package -DskipTests)
else
    (cd "$ROOT/rust-backend" && cargo build -q --release)
fi

echo "Starting a fresh $DB_IMAGE on 127.0.0.1:$DB_PORT..."
docker rm -f "$DB_CONTAINER" >/dev/null 2>&1 || true
# Every statement is logged with its role in front, so parity.py can tell which ones each request caused.
docker run -d --name "$DB_CONTAINER" --network host \
    -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=springvue -e PGPORT="$DB_PORT" \
    -v "$ROOT/backend/db/roles.sql:/docker-entrypoint-initdb.d/roles.sql:ro" \
    "$DB_IMAGE" -c listen_addresses=127.0.0.1 -c log_statement=all -c "log_line_prefix=%u " >/dev/null
# The image restarts Postgres once after its init scripts, so wait for a real query over TCP.
ready=false
for _ in $(seq 1 60); do
    if docker exec "$DB_CONTAINER" psql -h 127.0.0.1 -U springvue_app -d springvue -c 'select 1' >/dev/null 2>&1; then
        ready=true
        break
    fi
    sleep 1
done
if [[ "$ready" != true ]]; then
    echo "Postgres didn't come up within 60 s; see: docker logs $DB_CONTAINER" >&2
    exit 1
fi
"$ROOT/backend/db/migrate.sh" "$DB_URL" | tail -1
docker exec -i "$DB_CONTAINER" psql -q -U springvue_owner -d springvue < "$PARITY/seed.sql"

echo "Starting $BACKEND..."
if [[ "$BACKEND" == java ]]; then
    java -jar "$ROOT/backend/target/backend-0.0.1-SNAPSHOT.jar" --spring.profiles.active=dev \
        --spring.datasource.url="$DB_URL" > "$LOG" 2>&1 &
else
    # The same dev secret as Java's dev profile, so tokens match; RUST_ENV=dev allows it.
    RUST_ENV=dev DATABASE_URL="postgres://springvue_app:springvue_app@127.0.0.1:$DB_PORT/springvue" \
        APP_JWT_SECRET=springvue-dev-secret-min-256-bits-for-hs256-please-override-in-prod \
        "$ROOT/rust-backend/target/release/rust-backend" > "$LOG" 2>&1 &
fi
BACKEND_PID=$!
for _ in $(seq 1 60); do
    curl -s -o /dev/null "http://127.0.0.1:$PORT/api/todos" && break
    sleep 0.5
done
curl -s -o /dev/null "http://127.0.0.1:$PORT/api/todos" || { echo "$BACKEND didn't start; see $LOG" >&2; exit 1; }

python3 "$PARITY/parity.py" run "http://127.0.0.1:$PORT" "$PARITY/results/$BACKEND.json" "$DB_CONTAINER"
