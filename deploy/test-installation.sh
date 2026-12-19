#!/usr/bin/env bash
# Run the operator's installation blocks with service commands isolated.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export HOME="$tmp" log="$tmp/commands" PATH="$tmp/bin:$PATH"
mkdir "$tmp/bin"
block() {
    awk -v marker="$1" '/^```sh$/ { inside=1; body=""; next }
        inside && /^```$/ { if (index(body,marker)) { printf "%s",body; exit }; inside=0 }
        inside { body=body $0 "\n" }' deploy/INSTALLATIE.md
}

# Route native key generation into the test directory. Record any later step.
cat > "$tmp/bin/sudo" <<'SH'
#!/bin/sh
case "$*" in
    "install -d "*) mkdir -p "$HOME/native" ;;
    "-u labpilot sh -s -- /etc/labpilot") exec sh -s -- "$HOME/native" ;;
    "caddy validate "*) exit "$validation" ;;
    *) echo "$*" >> "$log" ;;
esac
SH
cat > "$tmp/bin/openssl" <<'SH'
#!/bin/sh
head -c "$bytes" /dev/zero
exit "$rand_status"
SH
printf '#!/bin/sh\necho "$*" >> "$log"\n' > "$tmp/bin/docker"
printf '#!/bin/sh\nexit "$active_status"\n' > "$tmp/bin/systemctl"
chmod +x "$tmp/bin/"*

for method in compose native; do
    if [[ $method == compose ]]; then
        block 'docker compose up' > "$tmp/install"
        dir="$HOME/.local/share/labpilot/keys"
    else
        block 'sudo -u labpilot sh -s' > "$tmp/install"
        dir="$HOME/native"
    fi
    for scenario in failed short; do
        export bytes=32 rand_status=1
        if [[ $scenario == short ]]; then export bytes=31 rand_status=0; fi
        if sh "$tmp/install"; then exit 1; fi
        test -z "$(ls -A "$dir")"
        test ! -s "$log"
    done
    export bytes=32 rand_status=0
    sh "$tmp/install"
    test -s "$log"
    if grep -Eq 'systemctl .*restart .*caddy' "$log"; then exit 1; fi
    test "$(stat -c '%s:%a' "$dir/master.key")" = 32:600
    echo original > "$dir/master.key"
    : > "$log"
    if sh "$tmp/install"; then exit 1; fi
    test "$(cat "$dir/master.key")" = original
    test ! -s "$log"
done

# Exercise the backend command from the upgrade procedure independently.
upgrade=$(sed -n '/^3\. Bouw voor een upgrade/{s/.*`\(sudo systemctl daemon-reload[^`]*\)`.*/\1/p;}' deploy/INSTALLATIE.md)
sh -c "$upgrade"
test "$(cat "$log")" = $'systemctl daemon-reload\nsystemctl restart labpilot'
: > "$log"

block 'systemctl is-active' > "$tmp/proxy"
export active_status=0 validation=1
if sh "$tmp/proxy"; then exit 1; fi
test ! -s "$log"
export validation=0
sh "$tmp/proxy"
test "$(cat "$log")" = 'systemctl reload caddy'
: > "$log"
export active_status=3
sh "$tmp/proxy"
test "$(cat "$log")" = 'systemctl start caddy'

# The dedicated Caddyfile disables the admin endpoint used by reload.
block 'sudo systemctl restart caddy' > "$tmp/dedicated"
: > "$log"
export validation=1
if sh "$tmp/dedicated"; then exit 1; fi
test ! -s "$log"
export validation=0
sh "$tmp/dedicated"
test "$(cat "$log")" = 'systemctl restart caddy'

# Reuse a release checkout containing old artifacts and fail each build in turn.
block 'bash .propr/setup.sh' > "$tmp/build-install"
mkdir -p "$tmp/checkout"/{.propr,target/release,frontend/build}
cd "$tmp/checkout"
touch target/release/labpilot-server frontend/build/index.html
echo 'exit 0' > .propr/setup.sh
echo 'exit "$rust_status"' > .propr/cargo.sh
cat > "$tmp/bin/npm" <<'STUB'
#!/bin/sh
if [ "$1" = run ]; then exit "$frontend_status"; fi
STUB
chmod +x "$tmp/bin/npm"
for build in rust frontend; do
    export rust_status=0 frontend_status=0
    if [[ $build == rust ]]; then rust_status=1; else frontend_status=1; fi
    : > "$log"
    if sh "$tmp/build-install"; then exit 1; fi
    test ! -s "$log"
done

# Apply the documented block to two distinct frontend build trees.
sed -e "s|/srv/labpilot|$tmp/labpilot|g" \
    -e "s|/usr/local/bin/labpilot-server|$tmp/server|g" "$tmp/build-install" > "$tmp/local-install"
printf '#!/bin/sh\nexec "$@"\n' > "$tmp/bin/sudo"
export rust_status=0 frontend_status=0
mkdir -p frontend/build/_app/immutable
echo A > frontend/build/_app/immutable/old.js
sh "$tmp/local-install"
diff -qr frontend/build "$tmp/labpilot"
mv frontend/build/_app/immutable/{old,new}.js
echo B > frontend/build/index.html
sh "$tmp/local-install"
diff -qr frontend/build "$tmp/labpilot"
