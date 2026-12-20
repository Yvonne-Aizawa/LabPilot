#!/usr/bin/env bash
set -euo pipefail

server=/usr/local/bin/labpilot-server
web=/srv/labpilot
data=/var/lib/labpilot
unit=/etc/systemd/system/labpilot.service
key=/etc/labpilot/master.key
backups=/var/backups/labpilot
url=${LABPILOT_WEB_ADDRESS:-http://127.0.0.1:8081}
service=labpilot.service
phase=build
binary=
staging=
backup=

die() { echo "$*" >&2; exit 1; }

healthy() {
    local deadline=$((SECONDS + 30))
    until systemctl is-active --quiet "$service" &&
        [[ $(curl -fs --max-time 2 "${url%/}/health") == '{"status":"ok"}' ]] &&
        curl -fs --max-time 2 "${url%/}/" | cmp -s "$web/index.html" -; do
        (( SECONDS < deadline )) || return 1
        sleep 1
    done
}

restore_path() {
    local source=$1 destination=$2 reserve
    reserve=$(sudo mktemp -d "$destination-herstel.XXXXXXXX") || return 1
    sudo cp -aT -- "$source" "$reserve/restored" || return 1
    if sudo test -e "$destination"; then
        sudo mv -T -- "$destination" "$reserve/replaced" || return 1
    fi
    sudo mv -T -- "$reserve/restored" "$destination" || return 1
    sudo rm -rf -- "$reserve"
}

recover() {
    if [[ $phase == publish ]]; then
        sudo systemctl stop "$service" || return 1
        restore_path "$backup/data" "$data" || return 1
        restore_path "$backup/server" "$server" || return 1
        restore_path "$backup/web" "$web" || return 1
        restore_path "$backup/unit" "$unit" || return 1
        sudo systemctl daemon-reload || return 1
        if systemctl is-failed --quiet "$service"; then
            sudo systemctl reset-failed "$service" || return 1
        fi
    fi
    sudo systemctl start "$service" && healthy
}

finish() {
    local status=$?
    trap - EXIT
    trap '' HUP INT TERM
    if [[ $phase == backup || $phase == publish ]]; then
        if [[ $phase == backup ]]; then
            echo "Koude back-up afgebroken. Gebruik deze kopie niet voor herstel." >&2
        fi
        if recover; then
            echo "Vorige installatie herstart en gecontroleerd." >&2
        else
            echo "Herstel mislukt. Controleer de installatie en back-up: $backup" >&2
        fi
        status=1
    fi
    [[ -z $binary ]] || sudo rm -f -- "$binary"
    [[ -z $staging ]] || sudo rm -rf -- "$staging"
    exit "$status"
}

main() {
    (( EUID != 0 )) || die "Voer ./update.sh uit als gewone gebruiker."
    cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
    for tool in git flock sudo systemctl npm node cc curl cmp; do
        command -v "$tool" >/dev/null || die "Vereiste ontbreekt: $tool"
    done
    sudo install -d -m 0755 "$backups"
    exec 9<"$backups"
    flock -n 9 || die "Een andere update is actief."
    [[ $(git branch --show-current) == main ]] || die "Gebruik de lokale main."
    local changes
    changes=$(git status --porcelain --untracked-files=all)
    [[ -z $changes ]] || die "De werkmap bevat lokale wijzigingen."
    git fetch origin refs/heads/main:refs/remotes/origin/main
    git merge-base --is-ancestor HEAD origin/main || die "Lokale commits verhinderen de update."
    git merge --ff-only --no-overwrite-ignore origin/main

    for path in "$data" "$server" "$web" "$unit"; do
        sudo test ! -L "$path" || die "Onverwachte symlink: $path"
    done
    sudo test -d "$data" && sudo test -f "$data/labpilot.db" &&
        sudo test -x "$server" && sudo test -f "$unit" && sudo test -s "$key" ||
        die "De bestaande native installatie is onvolledig."
    healthy || die "De huidige installatie is niet bereikbaar via het ingestelde Caddy-adres."

    bash .propr/cargo.sh build --release --locked -p labpilot-server --target-dir target
    [[ ! -L frontend ]] || die "Onverwachte symlink: frontend"
    (
        cd frontend
        rm -rf -- build .svelte-kit
        npm ci --engine-strict
        npm run build
    )
    test -s frontend/build/index.html || die "Nieuwe startpagina ontbreekt."
    local entry asset
    local -a entries=(frontend/build/_app/immutable/entry/app.*.js)
    (( ${#entries[@]} == 1 )) && [[ -s ${entries[0]} ]] ||
        die "Geen eenduidige JavaScript-entry in de nieuwe build."
    entry=${entries[0]}
    asset=${entry#frontend/build/}
    grep -Fq -- "$asset" frontend/build/index.html ||
        die "Nieuwe startpagina verwijst niet naar de gebouwde app."
    trap finish EXIT
    trap 'exit 1' HUP INT TERM
    binary=$(sudo mktemp "$server-nieuw.XXXXXXXX")
    sudo install -m 0755 target/release/labpilot-server "$binary"
    staging=$(sudo mktemp -d "$web-nieuw.XXXXXXXX")
    sudo mkdir "$staging/new"
    sudo cp -R frontend/build/. "$staging/new/"
    sudo chmod -R a+rX "$staging/new"

    backup=$(sudo mktemp -d "$backups/update.XXXXXXXX")
    echo "Back-upmap: $backup"
    phase=backup
    sudo systemctl stop "$service"
    sudo cp -aT "$data" "$backup/data"
    sudo cp -aT "$server" "$backup/server"
    sudo cp -aT "$web" "$backup/web"
    sudo cp -aT "$unit" "$backup/unit"
    sudo touch "$backup/compleet"

    phase=publish
    sudo mv -T "$web" "$staging/old"
    sudo mv -T "$staging/new" "$web"
    sudo mv -T "$binary" "$server"
    sudo install -m 0644 deploy/labpilot.service "$unit"
    sudo systemctl daemon-reload
    sudo systemctl start "$service"
    healthy || die "Gezondheidscontrole mislukt."
    cmp -s frontend/build/index.html "$web/index.html" &&
        curl -fs --max-time 5 "${url%/}/$asset" | cmp -s "$entry" - ||
        die "Caddy levert niet de nieuwe frontend."
    phase=done
    echo "Update geslaagd. Back-up: $backup"
}

main "$@"
