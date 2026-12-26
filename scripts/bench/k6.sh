#!/usr/bin/env bash
# One k6 scenario against a running backend. Usage: scripts/bench/k6.sh <scenario> <vus> <duration> [summary.json]
# Scenarios: login, list, create, update, delete, mixed. BASE_URL picks the backend (default Java on 8080).
# RATE=<n> starts n iterations a second instead of looping VUs; <vus> is then the most VUs it may use.
# bench.js builds the scenario from these env vars; --vus or --duration would replace it.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
source "$ROOT/scripts/bench/env.sh"

if (( $# < 3 )); then
    echo "Usage: $0 <scenario> <vus> <duration> [summary.json]" >&2
    exit 1
fi
SCENARIO="$1"
VUS="$2"
DURATION="$3"
SUMMARY="${4:-}"
USERS="${BENCH_USERS:-200}"
if (( VUS > USERS )); then
    echo "$VUS VUs but only $USERS seeded users; VUs would share users. Reseed with BENCH_USERS=$VUS." >&2
    exit 1
fi

mounts=(-v "$ROOT/scripts/bench/k6:/scripts:ro")
summary_env=()
load_args=(-e "DURATION=$DURATION")
if [[ -n "${RATE:-}" ]]; then
    load_args+=(-e "RATE=$RATE")
fi
if [[ -n "$SUMMARY" ]]; then
    mkdir -p "$(dirname "$SUMMARY")"
    SUMMARY="$(cd "$(dirname "$SUMMARY")" && pwd)/$(basename "$SUMMARY")"
    mounts+=(-v "$(dirname "$SUMMARY"):/out")
    summary_env=(-e "SUMMARY=/out/$(basename "$SUMMARY")")
fi

# Host network: the backends listen on 127.0.0.1 only, and Docker's bridge would add NAT to every request.
docker rm -f "$BENCH_K6_CONTAINER" >/dev/null 2>&1 || true
docker run --rm --name "$BENCH_K6_CONTAINER" --cpuset-cpus "$BENCH_K6_CPUS" \
    --network host --user "$(id -u):$(id -g)" "${mounts[@]}" \
    -e BASE_URL="${BASE_URL:-http://127.0.0.1:8080}" -e SCENARIO="$SCENARIO" -e VUS="$VUS" -e USERS="$USERS" \
    "${summary_env[@]}" \
    "$BENCH_K6_IMAGE" run --quiet "${load_args[@]}" /scripts/bench.js
