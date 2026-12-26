#!/usr/bin/env bash
# Applies Flyway's migrations without the Java app, using Flyway's own image at the version Spring Boot ships,
# so a database migrated here passes the app's own Flyway check later. Used by the bench, the parity check and
# Rust-only setups.
# Usage: backend/db/migrate.sh [jdbc url]   (default jdbc:postgresql://127.0.0.1:5432/springvue)
# Env: SPRING_FLYWAY_USER (default springvue_owner), SPRING_FLYWAY_PASSWORD (default: the dev password, as in
# application-dev.yml)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# Keep in step with flyway-core in the backend: ./mvnw dependency:list -DincludeGroupIds=org.flywaydb
FLYWAY_IMAGE="flyway/flyway:12.11.0-alpine"

URL="${1:-jdbc:postgresql://127.0.0.1:5432/springvue}"

# Env vars, not flags, so the password doesn't show in `ps`. Host network: the databases listen on 127.0.0.1.
FLYWAY_URL="$URL" \
FLYWAY_USER="${SPRING_FLYWAY_USER:-springvue_owner}" \
FLYWAY_PASSWORD="${SPRING_FLYWAY_PASSWORD:-springvue_owner}" \
docker run --rm --network host \
    -e FLYWAY_URL -e FLYWAY_USER -e FLYWAY_PASSWORD \
    -v "$ROOT/backend/src/main/resources/db/migration:/flyway/sql:ro" \
    "$FLYWAY_IMAGE" -locations=filesystem:/flyway/sql migrate
