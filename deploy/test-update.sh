#!/usr/bin/env bash
# Exercise the operator entry point with isolated installation paths and services.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export PATH="$tmp/bin:$PATH"
mkdir "$tmp/bin"
cat > "$tmp/bin/git" <<'SH'
#!/bin/sh
case "$*" in
    'branch --show-current') echo main ;;
    'status --porcelain --untracked-files=all'|'fetch origin refs/heads/main:refs/remotes/origin/main'|'merge-base --is-ancestor HEAD origin/main') ;;
    'merge --ff-only --no-overwrite-ignore origin/main')
        if [ "$scenario" = handoff ]; then
            mv selected.sh update.sh
            mv selected-toolchain.toml rust-toolchain.toml
        fi ;;
    *) exit 1 ;;
esac
SH
cat > "$tmp/bin/sudo" <<'SH'
#!/bin/bash
if [[ ( $scenario == backup || $scenario == recovery-health ) && $1 == cp && ${!#} == */unit ]]; then exit 1; fi
exec "$@"
SH
cat > "$tmp/bin/systemctl" <<'SH'
#!/bin/bash
set -eu
case "$1" in
    show)
        case "$4" in
            Environment)
                db="$root/var/lib/labpilot/labpilot.db"
                if [[ $scenario == external || ( $scenario == reload && -f $root/reloaded && $(cat "$root/etc/systemd/system/labpilot.service") != old ) ]]; then
                    db="$root/external.db"
                fi
                key="$root/etc/labpilot/master.key"
                if [[ $scenario == configured-key || ( $scenario == reload-key && -f $root/reloaded && $(cat "$root/etc/systemd/system/labpilot.service") != old ) ]]; then
                    key="$root/other.key"
                fi
                echo "LABPILOT_DATABASE_URL=sqlite://$db LABPILOT_MASTER_KEY_FILE=$key" ;;
            ExecStart)
                program="$root/usr/local/bin/labpilot-server"
                [[ $scenario != wrapper ]] || program=/usr/bin/env
                echo "{ path=$program ; argv[]=$program ; ignore_errors=no ; }" ;;
            EnvironmentFiles) [[ $scenario != envfile ]] || echo "$root/env" ;;
            MainPID) echo "$backend_pid" ;;
            NeedDaemonReload) echo no ;;
        esac ;;
    is-active) test -f "$root/active" ;;
    stop) echo stop >> "$root/events"; rm -f "$root/active" ;;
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
            [[ $scenario != startfail ]] || exit 1
        fi ;;
    daemon-reload) touch "$root/reloaded" ;;
    reset-failed) ;;
    *) exit 1 ;;
esac
SH
cat > "$tmp/bin/ss" <<'SH'
#!/bin/bash
[[ $* == '-H -ltnp sport = :8081' ]] || exit 1
echo 'LISTEN 0 128 192.168.1.30:8081 0.0.0.0:* users:(("other",pid=30,fd=5))'
echo ss >> "$root/discovery"
if [[ $scenario == scoped ]]; then
    echo 'LISTEN 0 128 [fe80::20%eth0]:8081 [::]:* users:(("caddy",pid=20,fd=5))'
else
    echo 'LISTEN 0 128 192.168.1.20:8081 0.0.0.0:* users:(("caddy",pid=20,fd=5))'
fi
if [[ $scenario == ambiguous ]]; then
    echo 'LISTEN 0 128 192.168.1.21:8081 0.0.0.0:* users:(("caddy",pid=20,fd=6))'
fi
SH
cat > "$tmp/bin/curl" <<'SH'
#!/bin/bash
test -f "$root/active" || exit 1
echo "${!#}" >> "$root/requests"
case "${!#}" in
    "$expected_origin"/health)
        [[ $scenario != ambiguous ]] || exit 1
        if [[ $scenario == health && -e $root/var/lib/labpilot/migration ]]; then exit 1; fi
        echo '{"status":"ok"}'
        case "$scenario" in
            initial-health|scoped-initial-health) exit 18 ;;
            post-health) [[ ! -e $root/var/lib/labpilot/migration ]] || exit 18 ;;
            recovery-health) [[ ! -e $root/events ]] || exit 18 ;;
        esac ;;
    "$expected_origin"/_app/immutable/entry/app.new.js)
        if [[ $scenario == stale ]]; then
            python3 - "$root/var/lib/labpilot/labpilot.db" <<'PYTHON'
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    db.execute("INSERT INTO users(name) VALUES ('client')")
PYTHON
            echo old
        else
            cat "$root/srv/labpilot/_app/immutable/entry/app.new.js"
        fi ;;
    "$expected_origin"/)
        if [[ $scenario == wrong-site ]]; then echo unrelated; else cat "$root/srv/labpilot/index.html"; fi ;;
    *) exit 1 ;;
esac
SH
export real_node
real_node=$(command -v node)
cat > "$tmp/bin/node" <<'SH'
#!/bin/sh
for arg do
    case "$arg" in *user:secret*) echo "Credential in Node argument" >&2; exit 1 ;; esac
done
exec "$real_node" "$@"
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
export CARGO_HOME="$tmp"
# Model the native Rustup Cargo proxy resolving the pin from its working directory.
cat > "$CARGO_HOME/bin/cargo" <<'SH'
#!/bin/bash
set -eu
test -f "$root/active"
test "$PWD" = "$root/repo"
if [[ $scenario == handoff ]]; then
    # The proxy must see the selected pin even though only the old pin is installed.
    grep -Fxq 'channel = "1.86.0"' rust-toolchain.toml
    touch "$root/installed-1.86.0"
fi
test "$*" = "build --release --locked -p labpilot-server --target-dir target"
mkdir -p target/release
echo new > target/release/labpilot-server
SH
chmod +x "$tmp/bin/"*

for scenario in loopback lan scoped scoped-override wrong-site ambiguous override missing-db nonexec-server empty-key handoff configured-key running-key reload-key success build empty missing external envfile wrapper running-external db-link wal-link shm-link journal-link reload backup startfail health initial-health scoped-initial-health post-health recovery-health stale; do
    export scenario root="$tmp/$scenario"
    mkdir -p "$root"/{usr/local/bin,var/lib/labpilot,srv/labpilot,var/backups,etc/caddy,etc/labpilot,etc/systemd/system/labpilot.service.d,repo/{frontend,deploy}}
    export expected_origin=https://test.example
    export LABPILOT_WEB_ADDRESS=$expected_origin
    case "$scenario" in
        scoped) unset LABPILOT_WEB_ADDRESS; expected_origin='http://[fe80::20%25eth0]:8081' ;;
        scoped-override) expected_origin='http://[fe80::20%25eth0]:8081'; LABPILOT_WEB_ADDRESS=$expected_origin ;;
        lan|wrong-site|backup) unset LABPILOT_WEB_ADDRESS; expected_origin=http://192.168.1.20:8081 ;;
        loopback|ambiguous) unset LABPILOT_WEB_ADDRESS; expected_origin=http://127.0.0.1:8081 ;;
        initial-health) LABPILOT_WEB_ADDRESS=https://user:secret@test.example; expected_origin=$LABPILOT_WEB_ADDRESS ;;
        scoped-initial-health) LABPILOT_WEB_ADDRESS='https://user:secret@[fe80::20%25eth0]:8081'; expected_origin=$LABPILOT_WEB_ADDRESS ;;
    esac
    repo="$root/repo"
    mkdir -p "$repo/frontend"/{build,.svelte-kit}
    echo old > "$repo/frontend/build/index.html"
    touch "$repo/frontend/.svelte-kit/stale"
    sed -E "s#^((server|web|data|unit|key|backups)=)/#\1$root/#; s/SECONDS \+ 30/SECONDS + 0/" update.sh > "$repo/update.sh"
    # Fail closed if a path substitution misses.
    [[ $(grep -c "^\(server\|web\|data\|unit\|key\|backups\)=$root/" "$repo/update.sh") == 6 ]]
    cp rust-toolchain.toml "$repo/"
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
    cp "$data/labpilot.db" "$root/external.db"
    case "$scenario" in
        db-link) ln -sf "$root/external.db" "$data/labpilot.db" ;;
        wal-link|shm-link|journal-link)
            sidecar="$data/labpilot.db-${scenario%-link}"
            echo old > "$root/sidecar"
            ln -sf "$root/sidecar" "$sidecar" ;;
    esac
    active_db="$data/labpilot.db"
    if [[ $scenario == running-external ]]; then active_db="$root/external.db"; fi
    active_key="$root/etc/labpilot/master.key"
    if [[ $scenario == running-key ]]; then active_key="$root/other.key"; fi
    if [[ $scenario == handoff ]]; then
        printf '%s\n' '[toolchain]' 'channel = "1.85.0"' > "$repo/rust-toolchain.toml"
        printf '%s\n' '[toolchain]' 'channel = "1.86.0"' > "$repo/selected-toolchain.toml"
        touch "$root/installed-1.85.0"
        cp "$repo/update.sh" "$repo/selected.sh"
        sed -i '/^deploy_selected_release() {/a\    exit 1' "$repo/update.sh"
        # Another open file description must still be excluded during deployment.
        sed -i '/^deploy_selected_release() {/a\    if flock -n "$backups" true; then exit 1; fi' "$repo/selected.sh"
    fi
    db_inode=$(stat -c %i "$data/labpilot.db")
    expected_error=
    case "$scenario" in
        missing-db)
            rm "$data/labpilot.db"
            expected_error="SQLite-database ontbreekt of is geen regulier bestand: $data/labpilot.db" ;;
        nonexec-server)
            chmod -x "$server"
            expected_error="Server ontbreekt of is niet uitvoerbaar: $server" ;;
        empty-key)
            : > "$active_key"
            expected_error="Sleutelbestand ontbreekt of is leeg: $active_key" ;;
    esac
    LABPILOT_MASTER_KEY_FILE="$active_key" LABPILOT_DATABASE_URL="sqlite://$active_db" sleep 60 &
    export backend_pid=$!
    chmod +x "$repo/update.sh"
    status=0
    "$repo/update.sh" 2>"$root/stderr" || status=$?
    cat "$root/stderr" >&2
    kill "$backend_pid"
    wait "$backend_pid" || true
    test -f "$root/active"
    if [[ -n $expected_error ]]; then
        test "$status" != 0
        grep -Fxq -- "$expected_error" "$root/stderr"
        test ! -e "$repo/target"
        test ! -e "$root/events"
        echo "$scenario geslaagd"
        continue
    fi
    if [[ $scenario == handoff ]]; then test -f "$root/installed-1.86.0"; fi
    case "$scenario" in
        loopback|override|scoped-override|initial-health|scoped-initial-health) test ! -e "$root/discovery" ;;
        lan|scoped|wrong-site|backup|ambiguous)
            test "$(cat "$root/discovery")" = ss
            test "$(head -1 "$root/requests")" = http://127.0.0.1:8081/health ;;
    esac
    if [[ $scenario =~ ^(ambiguous|wrong-site|initial-health|scoped-initial-health)$ ]]; then
        grep -Fq "${expected_origin/user:secret@/}" "$root/stderr"
        grep -Fq 'LABPILOT_WEB_ADDRESS=http://' "$root/stderr"
        if grep -Fq secret "$root/stderr"; then exit 1; fi
    fi
    snapshots=("$root"/var/backups/labpilot/update.*)
    if [[ $scenario =~ ^(ambiguous|wrong-site|initial-health|scoped-initial-health|configured-key|running-key|build|empty|missing|external|envfile|wrapper|running-external|.*-link)$ ]]; then
        test ! -e "${snapshots[0]}"
    else
        test "$(stat -c %a "${snapshots[0]}")" = 700
        cmp "$root/original.db" "${snapshots[0]}/data/labpilot.db"
        for file in labpilot.db-wal labpilot.db-shm .userdata; do
            test "$(cat "${snapshots[0]}/data/$file")" = old
        done
    fi
    if [[ $scenario =~ ^(loopback|lan|scoped|scoped-override|override|handoff|success|startfail|health|post-health|stale)$ ]]; then
        if [[ $scenario =~ ^(success|handoff|loopback|lan|scoped|scoped-override|override)$ ]]; then test "$status" = 0; else test "$status" != 0; fi
        test "$(cat "$root/events")" = $'stop\nstart\nmigrated'
        test "$(cat "$server")" = new
        cmp "$repo/frontend/build/index.html" "$web/index.html"
        test "$(cat "$web/_app/immutable/entry/app.new.js")" = new
        test ! -e "$web/obsolete"
        cmp "$unit" "$repo/deploy/labpilot.service"
        python3 - "$data/labpilot.db" <<'PYTHON'
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    import os
    expected = [("beheerder", 1)]
    if os.environ["scenario"] == "stale":
        expected.append(("client", 1))
    assert db.execute("SELECT name, migrated FROM users ORDER BY rowid").fetchall() == expected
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
            ambiguous|wrong-site|initial-health|scoped-initial-health|configured-key|running-key|build|empty|missing|external|envfile|wrapper|running-external|*-link) test ! -e "$root/events" ;;
            recovery-health) grep -Fq "Herstel mislukt." "$root/stderr"
                test "$(cat "$root/events")" = $'stop\nstart' ;;
            backup) grep -Fq "Vorige installatie herstart en gecontroleerd." "$root/stderr"
                test "$(cat "$root/events")" = $'stop\nstart' ;;
            reload|reload-key) test "$(stat -c %i "$data/labpilot.db")" = "$db_inode"
                test "$(cat "$root/events")" = $'stop\nstop\nstart' ;;
        esac
    fi
    for file in "${local_files[@]}"; do test "$(cat "$file")" = local; done
    echo "$scenario geslaagd"
done
