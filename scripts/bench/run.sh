#!/usr/bin/env bash
# The whole benchmark in one command: a fresh database, the backend on its own cores, then every scenario at
# every concurrency level (a discarded warm-up, then a timed run), repeated. Results land in scripts/bench/results/.
# Usage: scripts/bench/run.sh java
# Env: BENCH_WARMUP (s, default 10), BENCH_DURATION (s, default 30), BENCH_REPEATS (default 3), BENCH_LEVELS,
# BENCH_SCENARIOS
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
source "$ROOT/scripts/bench/env.sh"
BENCH="$ROOT/scripts/bench"

BACKEND="${1:-}"
case "$BACKEND" in
    java) PORT=8080 ;;
    rust) echo "The Rust backend isn't built yet (Phases 3–6)." >&2; exit 1 ;;
    *) echo "Usage: $0 java" >&2; exit 1 ;;
esac

WARMUP="${BENCH_WARMUP:-10}"
DURATION="${BENCH_DURATION:-30}"
REPEATS="${BENCH_REPEATS:-3}"
LEVELS="${BENCH_LEVELS:-1 10 50 100 200}"
SCENARIOS="${BENCH_SCENARIOS:-login list create update delete mixed}"
# Heap capped but not preallocated, so RSS shows what Java actually uses. G1 is the JDK 21 default, named anyway.
JVM_FLAGS="-Xmx1g -XX:+UseG1GC"

if ss -ltn | grep -q "127.0.0.1:$PORT "; then
    echo "Something is already listening on 127.0.0.1:$PORT; stop it first." >&2
    exit 1
fi

STAMP="$(date +%Y-%m-%dT%H%M%S)"
RUN_DIR="$BENCH/results/$STAMP-$BACKEND"
mkdir -p "$RUN_DIR/raw" "$RUN_DIR/samples"

BACKEND_PID=""
SAMPLER_PID=""
cleanup() {
    [[ -n "$SAMPLER_PID" ]] && kill "$SAMPLER_PID" 2>/dev/null || true
    [[ -n "$BACKEND_PID" ]] && kill "$BACKEND_PID" 2>/dev/null || true
    docker rm -f "$BENCH_K6_CONTAINER" "$BENCH_DB_CONTAINER" >/dev/null 2>&1 || true
}
trap cleanup EXIT

cells=$(( $(wc -w <<< "$SCENARIOS") * $(wc -w <<< "$LEVELS") * REPEATS ))
echo "$cells runs of ${WARMUP}s + ${DURATION}s each: about $(( cells * (WARMUP + DURATION + 8) / 60 )) minutes."

"$BENCH/reseed.sh"

echo "Starting $BACKEND on CPUs $BENCH_BACKEND_CPUS..."
# shellcheck disable=SC2086 # JVM_FLAGS is several words on purpose.
taskset -c "$BENCH_BACKEND_CPUS" java $JVM_FLAGS -jar "$BENCH_JAR" \
    --spring.profiles.active=dev,bench \
    --spring.datasource.url="$BENCH_DB_URL" > "$RUN_DIR/backend.log" 2>&1 &
BACKEND_PID=$!
for _ in $(seq 1 60); do
    curl -s -o /dev/null "http://127.0.0.1:$PORT/api/todos" && break
    sleep 0.5
done
curl -s -o /dev/null "http://127.0.0.1:$PORT/api/todos" || { echo "Backend didn't start; see $RUN_DIR/backend.log" >&2; exit 1; }

BACKEND="$BACKEND" STAMP="$STAMP" WARMUP="$WARMUP" DURATION="$DURATION" REPEATS="$REPEATS" LEVELS="$LEVELS" SCENARIOS="$SCENARIOS" \
JVM_FLAGS="$JVM_FLAGS" JAVA_VERSION="$(java -version 2>&1 | head -1)" \
K6_VERSION="$(docker run --rm "$BENCH_K6_IMAGE" version | head -1)" \
PG_VERSION="$(docker exec "$BENCH_DB_CONTAINER" psql -At -U springvue_owner -d springvue -c 'show server_version')" \
PG_MAX_CONNECTIONS="$(docker exec "$BENCH_DB_CONTAINER" psql -At -U springvue_owner -d springvue -c 'show max_connections')" \
CPU_MODEL="$(lscpu | sed -n 's/^Model name: *//p')" \
GOVERNOR="$(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor 2>/dev/null || echo unknown)" \
MEM_GB="$(free -g | awk '/^Mem:/ {print $2}')" KERNEL="$(uname -r)" \
BENCH_PROFILE="$(cat "$ROOT/backend/src/main/resources/application-bench.yml")" \
BENCH_USERS="${BENCH_USERS:-200}" BENCH_TODOS="${BENCH_TODOS:-100}" \
BENCH_BACKEND_CPUS="$BENCH_BACKEND_CPUS" BENCH_PG_CPUS="$BENCH_PG_CPUS" BENCH_K6_CPUS="$BENCH_K6_CPUS" \
BENCH_DB_IMAGE="$BENCH_DB_IMAGE" \
python3 - > "$RUN_DIR/config.json" <<'EOF'
import json, os
e = os.environ
config = {
    "backend": e["BACKEND"],
    "startedAt": e["STAMP"],
    "run": {
        "warmupSeconds": int(e["WARMUP"]),
        "durationSeconds": int(e["DURATION"]),
        "repeats": int(e["REPEATS"]),
        "levels": [int(v) for v in e["LEVELS"].split()],
        "scenarios": e["SCENARIOS"].split(),
        "seed": {"users": int(e["BENCH_USERS"]), "todosPerUser": int(e["BENCH_TODOS"])},
    },
    "java": {"version": e["JAVA_VERSION"], "jvmFlags": e["JVM_FLAGS"], "benchProfile": e["BENCH_PROFILE"]},
    "postgres": {"image": e["BENCH_DB_IMAGE"], "version": e["PG_VERSION"], "maxConnections": int(e["PG_MAX_CONNECTIONS"])},
    "k6": e["K6_VERSION"],
    "machine": {"cpu": e["CPU_MODEL"], "memoryGb": int(e["MEM_GB"]), "kernel": e["KERNEL"], "governor": e["GOVERNOR"]},
    "cpus": {"backend": e["BENCH_BACKEND_CPUS"], "postgres": e["BENCH_PG_CPUS"], "k6": e["BENCH_K6_CPUS"]},
}
config["summary"] = {
    "Backend": f"{e['BACKEND']}: {e['JAVA_VERSION']}, {e['JVM_FLAGS']}, profiles dev,bench",
    "Database": f"Postgres {e['PG_VERSION']} ({e['BENCH_DB_IMAGE']}), max_connections {e['PG_MAX_CONNECTIONS']}",
    "Load": f"{e['K6_VERSION']}; {e['WARMUP']} s warm-up discarded, {e['DURATION']} s timed, median of {e['REPEATS']} rounds; VUs {e['LEVELS']}",
    "Seed": f"{e['BENCH_USERS']} users × {e['BENCH_TODOS']} todos",
    "Machine": f"{e['CPU_MODEL']}, {e['MEM_GB']} GB, kernel {e['KERNEL']}, governor {e['GOVERNOR']}",
    "CPUs": f"backend {e['BENCH_BACKEND_CPUS']}, Postgres {e['BENCH_PG_CPUS']}, k6 {e['BENCH_K6_CPUS']}",
}
print(json.dumps(config, indent=2))
EOF

# Whole rounds rather than back-to-back repeats, so a slow minute on the machine hits one repeat of a cell, not all.
for round in $(seq 1 "$REPEATS"); do
for scenario in $SCENARIOS; do
    for vus in $LEVELS; do
        cell="$scenario-$(printf '%03d' "$vus")-r$round"
        echo "== round $round/$REPEATS: $scenario at $vus VUs"
        "$BENCH/k6.sh" "$scenario" "$vus" "${WARMUP}s" > /dev/null
        python3 "$BENCH/sample.py" "$RUN_DIR/samples/$cell.csv" "$BACKEND_PID" "$BENCH_DB_CONTAINER" "$BENCH_K6_CONTAINER" &
        SAMPLER_PID=$!
        "$BENCH/k6.sh" "$scenario" "$vus" "${DURATION}s" "$RUN_DIR/raw/$cell.json" | sed -n '2,$p'
        kill "$SAMPLER_PID"
        wait "$SAMPLER_PID" || true
        SAMPLER_PID=""
        kill -0 "$BACKEND_PID" 2>/dev/null || { echo "The backend died; see $RUN_DIR/backend.log" >&2; exit 1; }
    done
done
done

python3 "$BENCH/report.py" "$RUN_DIR"
