#!/usr/bin/env bash
# Exercise the command operators copy from the installation guide.
set -euo pipefail
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
awk '/^## Back-up, upgrade en herstel$/ { section = 1 }
     section && /^   ```sh$/ { block = 1; next }
     block && /^   ```$/ { exit }
     block { print }' INSTALLATIE.md > "$tmp/backup.sh"
test -s "$tmp/backup.sh"

export LABPILOT_STATE="$tmp/state"
mkdir -p "$LABPILOT_STATE/data"
for name in database database-wal database-shm .hidden; do
    echo "$name" > "$LABPILOT_STATE/data/$name"
done

reject() {
    if sh "$tmp/backup.sh" 2>"$tmp/error"; then
        echo "Unexpected backup success: ${backup-<unset>}" >&2
        exit 1
    fi
    test -s "$tmp/error"
}

# Prevent any accidental writes to /data even if the empty-value guard regresses.
mkdir "$tmp/guards"
for tool in mkdir cp; do
    printf '#!/bin/sh\ntouch "$LABPILOT_STATE/unexpected-write"\nexit 1\n' > "$tmp/guards/$tool"
    chmod +x "$tmp/guards/$tool"
done
(
    export PATH="$tmp/guards:$PATH"
    unset backup
    reject
    export backup=''
    reject
    test ! -e "$LABPILOT_STATE/unexpected-write"
)

export backup="$tmp/private backup"
reject
test ! -e "$backup"
mkdir -m 0755 "$backup"
reject
test ! -e "$backup/data"

chmod 0700 "$backup"
ln -s "$tmp/missing" "$backup/data"
reject
test -L "$backup/data"
unlink "$backup/data"

sh "$tmp/backup.sh"
diff -r "$LABPILOT_STATE/data" "$backup/data"
echo changed > "$LABPILOT_STATE/data/database"
reject
test "$(cat "$backup/data/database")" = database
test ! -e "$backup/data/data"
