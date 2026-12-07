# Shared by the bench scripts. Pinned versions are part of every recorded result; change them on purpose.
BENCH_DB_IMAGE="postgres:16-alpine"
BENCH_DB_CONTAINER="springvue-bench-db"
BENCH_DB_PORT="${BENCH_DB_PORT:-55432}"
BENCH_DB_URL="jdbc:postgresql://127.0.0.1:$BENCH_DB_PORT/springvue"
BENCH_K6_IMAGE="grafana/k6:2.4.0"
BENCH_K6_CONTAINER="springvue-bench-k6"
BENCH_JAR="$ROOT/backend/target/backend-0.0.1-SNAPSHOT.jar"

# Each process gets whole physical cores so they never compete for one (Ryzen 3700X: CPU n and n+8 share a
# core). The backend gets one 4-core half of the chip; Postgres and k6 split the other half.
BENCH_BACKEND_CPUS="${BENCH_BACKEND_CPUS:-0-3,8-11}"
BENCH_PG_CPUS="${BENCH_PG_CPUS:-4,5,12,13}"
BENCH_K6_CPUS="${BENCH_K6_CPUS:-6,7,14,15}"
