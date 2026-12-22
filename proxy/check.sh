#!/usr/bin/env bash
# Checks the proxy's login rate limit. Needs a backend and ./proxy.sh running.
# Each run uses up the limit: wait a minute before running it again.
# Fails only if the limit never kicks in, the 429 body has the wrong shape, or pages stop working.
set -u

PROXY="${PROXY:-http://localhost:8000}"
status_list=()

for i in $(seq 1 8); do
  status_list+=("$(curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' \
    -d '{"username":"rate-limit-check","password":"wrong"}' "$PROXY/api/auth/login")")
done
echo "login statuses: ${status_list[*]}"

fail=0
[[ " ${status_list[*]} " == *" 429 "* ]] || { echo "FAIL: no 429 after 8 rapid logins"; fail=1; }
[[ "${status_list[0]}" == "401" ]] || { echo "FAIL: first login should reach the backend (401), got ${status_list[0]} (ran again within a minute? wait and retry)"; fail=1; }

headers=$(mktemp)
body=$(curl -s -D "$headers" -H 'Content-Type: application/json' \
  -d '{"username":"rate-limit-check","password":"wrong"}' "$PROXY/api/auth/login")
grep -qi '^content-type: application/problem+json' "$headers" \
  || { echo "FAIL: 429 isn't application/problem+json"; fail=1; }
rm -f "$headers"
[[ "$body" == '{"status":429,"title":"Too Many Requests"}' ]] || { echo "FAIL: 429 body was: $body"; fail=1; }

page=$(curl -s -o /dev/null -w '%{http_code}' "$PROXY/")
[[ "$page" == "200" ]] || { echo "FAIL: GET / through the proxy gave $page"; fail=1; }

((fail == 0)) && echo "OK: rate limit, 429 shape and pages all work through the proxy"
exit "$fail"
