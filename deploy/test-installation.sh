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

# Even an executable partial download must never run after curl fails.
block 'https://sh.rustup.rs' > "$tmp/install-rustup"
cat > "$tmp/bin/curl" <<'STUB'
#!/bin/sh
echo 'echo "$*" >> "$log"; exit "$installer_status"'
exit "$download_status"
STUB
chmod +x "$tmp/bin/curl"
mkdir "$tmp/downloads"
for scenario in download installer success; do
    export download_status=0 installer_status=0
    case "$scenario" in
        download) download_status=6 ;;
        installer) installer_status=42 ;;
    esac
    : > "$log"
    status=0
    TMPDIR="$tmp/downloads" sh "$tmp/install-rustup" || status=$?
    if [[ $scenario == download ]]; then
        test "$status" = "$download_status"
        test ! -s "$log"
    else
        test "$status" = "$installer_status"
        test "$(cat "$log")" = '-y --default-toolchain none'
    fi
    test -z "$(ls -A "$tmp/downloads")"
done

# Reuse a release checkout containing old artifacts and fail each build in turn.
block 'cargo build --release --locked -p labpilot-server' > "$tmp/build-install"
mkdir -p "$tmp/checkout"/{target/release,frontend/build}
cd "$tmp/checkout"
touch target/release/labpilot-server frontend/build/index.html
cat > "$tmp/bin/cargo" <<'STUB'
#!/bin/sh
exit "$rust_status"
STUB
cat > "$tmp/bin/npm" <<'STUB'
#!/bin/sh
if [ "$1" = run ]; then exit "$frontend_status"; fi
STUB
chmod +x "$tmp/bin/cargo" "$tmp/bin/npm"
for build in rust frontend; do
    export rust_status=0 frontend_status=0
    if [[ $build == rust ]]; then rust_status=1; else frontend_status=1; fi
    : > "$log"
    if sh "$tmp/build-install"; then exit 1; fi
    test ! -s "$log"
done

# Exercise the documented block with distinguishable backend and frontend releases.
sed -e "s|/srv/labpilot|$tmp/labpilot|g" \
    -e "s|/usr/local/bin/labpilot-server|$tmp/server|g" "$tmp/build-install" > "$tmp/local-install"
cat > "$tmp/bin/sudo" <<'STUB'
#!/bin/sh
case "${failure:-}:$1" in
    backend-copy:install) exit 42 ;;
    backend-publish:mv)
        if [ "$4" = "$HOME/server" ]; then exit 42; fi ;;
    backup-copy:cp)
        if [ "$2" = -aT ]; then exit 42; fi ;;
    backup-rename:mv)
        if [ "$3" = "$HOME/labpilot" ]; then exit 42; fi ;;
    copy:cp) cp frontend/build/index.html "$4/" && exit 42 ;;
    permissions:chmod) exit 42 ;;
    publish:mv)
        if [ "$4" = "$HOME/labpilot" ] && [ -f "$3/_app/immutable/new.js" ]; then
            exit 42
        fi ;;
esac
exec "$@"
STUB
export rust_status=0 frontend_status=0
mkdir -p frontend/build/_app/immutable
printf '#!/bin/sh\necho A\n' > target/release/labpilot-server
echo A > frontend/build/_app/immutable/old.js
status=0
failure=backend-publish sh "$tmp/local-install" || status=$?
test "$status" = 42
test ! -e "$tmp/server"
test ! -e "$tmp/labpilot"
sh "$tmp/local-install"
diff -qr frontend/build "$tmp/labpilot"
cp -R frontend/build "$tmp/release-a"
mv frontend/build/_app/immutable/{old,new}.js
echo B > frontend/build/index.html
printf '#!/bin/sh\necho B\n' > target/release/labpilot-server
for failure in backend-copy copy permissions backup-copy backup-rename publish backend-publish; do
    status=0
    failure="$failure" sh "$tmp/local-install" || status=$?
    test "$status" = 42
    test "$("$tmp/server")" = A
    diff -qr "$tmp/release-a" "$tmp/labpilot"
    for prefix in server labpilot; do
        if compgen -G "$tmp/$prefix-nieuw.*" > /dev/null; then exit 1; fi
    done
done
sh "$tmp/local-install"
diff -qr frontend/build "$tmp/labpilot"
diff -qr "$tmp/release-a" "$tmp"/labpilot-vorige.*/labpilot
test "$("$tmp/server")" = B
backup_web=("$tmp"/labpilot-vorige.*/labpilot)
test "$("${backup_web[0]%/*}/labpilot-server")" = A
# Restore A through the same entry point, including removal of B-only assets.
rm -r frontend/build
cp -R "$tmp/release-a" frontend/build
printf '#!/bin/sh\necho A\n' > target/release/labpilot-server
sh "$tmp/local-install"
cmp target/release/labpilot-server "$tmp/server"
diff -qr frontend/build "$tmp/labpilot"
