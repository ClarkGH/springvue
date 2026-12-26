#!/usr/bin/env bash
# Fresh benchmark database: a new Postgres container, Flyway's schema (backend/db/migrate.sh), then seed data.
# Usage: scripts/bench/reseed.sh   (BENCH_USERS and BENCH_TODOS change the seed size)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
source "$ROOT/scripts/bench/env.sh"

USERS="${BENCH_USERS:-200}"
TODOS="${BENCH_TODOS:-100}"
if (( TODOS >= 1000 )); then
    echo "BENCH_TODOS must stay under the 1,000-todo cap, or creates get 409s." >&2
    exit 1
fi

echo "Starting a fresh $BENCH_DB_IMAGE on 127.0.0.1:$BENCH_DB_PORT..."
docker rm -f "$BENCH_DB_CONTAINER" >/dev/null 2>&1 || true
# Host network, not -p: a published port sends every query through docker-proxy, which used 1.4 CPUs on no
# pinned core and added latency to every query. PGPORT sets both the server's port and psql's default.
docker run -d --name "$BENCH_DB_CONTAINER" --cpuset-cpus "$BENCH_PG_CPUS" --network host \
    -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=springvue -e PGPORT="$BENCH_DB_PORT" \
    -v "$ROOT/backend/db/roles.sql:/docker-entrypoint-initdb.d/roles.sql:ro" \
    "$BENCH_DB_IMAGE" -c listen_addresses=127.0.0.1 -c shared_preload_libraries=pg_stat_statements >/dev/null

# The image restarts Postgres once after its init scripts, so wait for a real query over TCP, not just a socket.
ready=false
for _ in $(seq 1 60); do
    if docker exec "$BENCH_DB_CONTAINER" psql -h 127.0.0.1 -U springvue_app -d springvue -c 'select 1' >/dev/null 2>&1; then
        ready=true
        break
    fi
    sleep 1
done
if [[ "$ready" != true ]]; then
    echo "Postgres didn't come up within 60 s; see: docker logs $BENCH_DB_CONTAINER" >&2
    exit 1
fi

echo "Creating the schema..."
"$ROOT/backend/db/migrate.sh" "$BENCH_DB_URL" | tail -1

# After Flyway, which refuses a non-empty schema that has no history table yet. Counts every statement the
# backend sends, so each run shows how many queries a request really costs (sql/ in the run dir).
docker exec "$BENCH_DB_CONTAINER" psql -q -U postgres -d springvue -c "CREATE EXTENSION pg_stat_statements"

echo "Seeding $USERS users with $TODOS todos each..."
docker exec -i "$BENCH_DB_CONTAINER" psql -q -U springvue_owner -d springvue \
    -v users="$USERS" -v todos="$TODOS" < "$ROOT/scripts/bench/seed.sql"

docker exec "$BENCH_DB_CONTAINER" psql -At -U springvue_owner -d springvue \
    -c "select format('%s users, %s todos', (select count(*) from users), (select count(*) from todos))"
