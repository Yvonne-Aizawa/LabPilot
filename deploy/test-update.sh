#!/usr/bin/env bash
# Exercise the operator entry point with isolated installation paths and services.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export PATH="$tmp/bin:$PATH" LABPILOT_WEB_ADDRESS=https://test.example
mkdir "$tmp/bin"
cat > "$tmp/bin/git" <<'SH'
#!/bin/sh
case "$*" in
    'branch --show-current') echo main ;;
    'status --porcelain --untracked-files=all'|'fetch origin refs/heads/main:refs/remotes/origin/main'|'merge-base --is-ancestor HEAD origin/main'|'merge --ff-only --no-overwrite-ignore origin/main') ;;
    *) exit 1 ;;
esac
SH
cat > "$tmp/bin/sudo" <<'SH'
#!/bin/bash
if [[ $scenario == backup && $1 == cp && ${!#} == */unit ]]; then exit 1; fi
exec "$@"
SH
cat > "$tmp/bin/systemctl" <<'SH'
#!/bin/bash
set -eu
case "$1" in
    is-active) test -f "$root/active" ;;
    stop) echo stop >> "$root/events"; rm "$root/active" ;;
    start)
        echo start >> "$root/events"
        touch "$root/active"
        if [[ $(cat "$root/usr/local/bin/labpilot-server") == new ]]; then
            python3 - "$root/var/lib/labpilot/labpilot.db" <<'PYTHON'
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    db.execute("ALTER TABLE users ADD COLUMN migrated INTEGER DEFAULT 1")
PYTHON
            echo migrated >> "$root/events"
            touch "$root/var/lib/labpilot/migration"
        fi ;;
    daemon-reload|reset-failed) ;;
    *) exit 1 ;;
esac
SH
cat > "$tmp/bin/curl" <<'SH'
#!/bin/bash
test -f "$root/active" || exit 1
case "${!#}" in
    https://test.example/health)
        if [[ $scenario == health && -e $root/var/lib/labpilot/migration ]]; then exit 1; fi
        echo '{"status":"ok"}' ;;
    https://test.example/_app/immutable/entry/app.new.js)
        if [[ $scenario == stale ]]; then echo old; else cat "$root/srv/labpilot/_app/immutable/entry/app.new.js"; fi ;;
    https://test.example/) cat "$root/srv/labpilot/index.html" ;;
    *) exit 1 ;;
esac
SH
cat > "$tmp/bin/npm" <<'SH'
#!/bin/bash
set -eu
test -f "$root/active"
case "$*" in
    'ci --engine-strict') ;;
    'run build')
        test "$scenario" != build
        test ! -e build/index.html && test ! -e .svelte-kit/stale || exit 1
        if [[ $scenario == empty ]]; then exit 0; fi
        mkdir -p build/_app/immutable/entry
        echo 'import("./_app/immutable/entry/app.new.js")' > build/index.html
        if [[ $scenario != missing ]]; then echo new > build/_app/immutable/entry/app.new.js; fi ;;
    *) exit 1 ;;
esac
SH
chmod +x "$tmp/bin/"*

for scenario in success build empty missing backup health stale; do
    export scenario root="$tmp/$scenario"
    mkdir -p "$root"/{usr/local/bin,var/lib/labpilot,srv/labpilot,var/backups,etc/caddy,etc/labpilot,etc/systemd/system/labpilot.service.d,repo/{.propr,frontend,deploy}}
    repo="$root/repo"
    mkdir -p "$repo/frontend"/{build,.svelte-kit}
    echo old > "$repo/frontend/build/index.html"
    touch "$repo/frontend/.svelte-kit/stale"
    sed -E "s#^((server|web|data|unit|key|backups)=)/#\1$root/#; s/SECONDS \+ 30/SECONDS + 0/" update.sh > "$repo/update.sh"
    # Fail closed if a path substitution misses.
    [[ $(grep -c "^\(server\|web\|data\|unit\|key\|backups\)=$root/" "$repo/update.sh") == 6 ]]
    cat > "$repo/.propr/cargo.sh" <<'SH'
set -eu
test -f "$root/active"
mkdir -p target/release
echo new > target/release/labpilot-server
SH
    cp deploy/labpilot.service "$repo/deploy/"
    data="$root/var/lib/labpilot"
    web="$root/srv/labpilot"
    unit="$root/etc/systemd/system/labpilot.service"
    server="$root/usr/local/bin/labpilot-server"
    python3 - "$data/labpilot.db" <<'PYTHON'
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    db.execute("CREATE TABLE users(name TEXT)")
    db.execute("INSERT INTO users VALUES ('beheerder')")
PYTHON
    cp "$data/labpilot.db" "$root/original.db"
    for file in "$data"/{labpilot.db-wal,labpilot.db-shm,.userdata} "$web"/{index.html,obsolete} "$server" "$unit"; do
        echo old > "$file"
    done
    chmod +x "$server"
    local_files=("$root/etc/labpilot/master.key" "$root/etc/caddy/Caddyfile" "$unit.d/local.conf")
    for file in "${local_files[@]}"; do echo local > "$file"; done
    touch "$root/active"
    chmod +x "$repo/update.sh"
    status=0
    "$repo/update.sh" || status=$?
    test -f "$root/active"
    snapshots=("$root"/var/backups/labpilot/update.*)
    if [[ $scenario == build || $scenario == empty || $scenario == missing ]]; then
        test ! -e "${snapshots[0]}"
    else
        test "$(stat -c %a "${snapshots[0]}")" = 700
        cmp "$root/original.db" "${snapshots[0]}/data/labpilot.db"
        for file in labpilot.db-wal labpilot.db-shm .userdata; do
            test "$(cat "${snapshots[0]}/data/$file")" = old
        done
    fi
    if [[ $scenario == success ]]; then
        test "$status" = 0
        test "$(cat "$server")" = new
        cmp "$repo/frontend/build/index.html" "$web/index.html"
        test "$(cat "$web/_app/immutable/entry/app.new.js")" = new
        test ! -e "$web/obsolete"
        cmp "$unit" "$repo/deploy/labpilot.service"
        python3 - "$data/labpilot.db" <<'PYTHON'
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    assert db.execute("SELECT name, migrated FROM users").fetchall() == [("beheerder", 1)]
PYTHON
        test -f "$data/migration"
    else
        test "$status" != 0
        for file in "$server" "$unit" "$web"/{index.html,obsolete} "$data"/{labpilot.db-wal,labpilot.db-shm,.userdata}; do
            test "$(cat "$file")" = old
        done
        cmp "$root/original.db" "$data/labpilot.db"
        test ! -e "$data/migration"
        case "$scenario" in
            build|empty|missing) test ! -e "$root/events" ;;
            backup) test "$(cat "$root/events")" = $'stop\nstart' ;;
            health|stale) test "$(cat "$root/events")" = $'stop\nstart\nmigrated\nstop\nstart' ;;
        esac
    fi
    for file in "${local_files[@]}"; do test "$(cat "$file")" = local; done
    echo "$scenario geslaagd"
done
