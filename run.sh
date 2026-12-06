#!/usr/bin/env bash
set -e

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"

# Dev script. Defaults to the dev profile (dev DB password and JWT secret): hosting is unplanned.
# If that changes, plan a jar/image deploy with no default profile instead of reusing this.
# Override with SPRING_PROFILES_ACTIVE=... or -Dspring-boot.run.profiles=...
export SPRING_PROFILES_ACTIVE="${SPRING_PROFILES_ACTIVE:-dev}"

(cd backend && ./mvnw spring-boot:run "$@")

echo "Server shut down doctor-cool."