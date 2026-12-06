#!/usr/bin/env bash
set -e

# Dev script: nginx in front of a running backend, adding the login rate limit (S4).
# Host networking so nginx sees each client's real IP; Docker's port publishing would make every
# local client look like one address. Linux only.
# Usage: ./proxy.sh                  (Java on 8080)
#        BACKEND_PORT=8081 ./proxy.sh (Rust)

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

PROXY_PORT="${PROXY_PORT:-8000}"
BACKEND_PORT="${BACKEND_PORT:-8080}"

echo "Proxy on http://localhost:${PROXY_PORT} -> backend on ${BACKEND_PORT}. Ctrl+C to stop."
exec docker run --rm --name springvue-proxy --network host \
  -e PROXY_PORT="$PROXY_PORT" \
  -e BACKEND_PORT="$BACKEND_PORT" \
  -e NGINX_ENVSUBST_FILTER='^(PROXY_PORT|BACKEND_PORT)$' \
  -v "$ROOT/proxy/templates:/etc/nginx/templates:ro" \
  nginx:1.30.8-alpine
