#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
umask 077
state=$(mktemp -d)
export LABPILOT_STATE="$state" LABPILOT_UID="$(id -u)" LABPILOT_GID="$(id -g)"
export LABPILOT_WEB_PORT=0 LABPILOT_SECURE_COOKIE=false
project=${state##*.}
compose=(docker compose --env-file /dev/null -f compose.yaml -p "labpilot-test-${project,,}")
cleanup() {
    if (( $? != 0 )); then
        "${compose[@]}" logs --no-color || true
    fi
    "${compose[@]}" down -v --remove-orphans
    rm -rf "$state"
}
trap cleanup EXIT
mkdir "$state/data" "$state/keys"
sh deploy/generate-master-key.sh "$state/keys"

probe() {
    local url="http://$("${compose[@]}" port web 8081)"
    curl -fsS "$url/" | grep -q '_app/'
    curl -fsS "$url/health" | jq -e '.status == "ok"'
    curl -fsS "$url/api/v1/version" | jq -e '.version | length > 0'
}

"${compose[@]}" up --build --wait --wait-timeout 90
probe
# De migratietijd is uniek voor deze installatie en blijft bij een herstart gelijk.
migration_time() {
    python3 - "$state/data/labpilot.db" <<'PY'
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    print(db.execute("SELECT installed_on FROM _sqlx_migrations WHERE success ORDER BY version LIMIT 1").fetchone()[0])
PY
}
first=$(migration_time)
"${compose[@]}" stop
"${compose[@]}" logs backend | grep 'Server afgesloten'
"${compose[@]}" down
"${compose[@]}" up --wait --wait-timeout 90
probe
test "$(migration_time)" = "$first"
