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
    local deadline=$((SECONDS + 30)) response
    until systemctl is-active --quiet "$service" &&
        response=$(curl -fs --max-time 2 "${url%/}/health") &&
        [[ $response == '{"status":"ok"}' ]] &&
        curl -fs --max-time 2 "${url%/}/" | cmp -s "$web/index.html" -; do
        (( SECONDS < deadline )) || return 1
        sleep 1
    done
}

check_database_files() {
    local file
    for file in "$data/labpilot.db"{,-wal,-shm,-journal}; do
        sudo test ! -L "$file" && [[ $(sudo realpath -m -- "$file") == "$file" ]] ||
            die "SQLite-pad valt buiten de ondersteunde vaste installatie: $file"
    done
}

check_service_config() {
    local env item database_found=false key_found=false property value
    # Extra environment sources or filesystem mappings can override the URL
    # or change what its absolute path denotes at the next service start.
    for property in EnvironmentFiles UnsetEnvironment PAMName RootDirectory RootImage \
        MountImages ExtensionImages ExtensionDirectories BindPaths BindReadOnlyPaths TemporaryFileSystem; do
        value=$(systemctl show --value -p "$property" "$service") || return 1
        [[ -z $value ]] || die "Niet-ondersteunde systemd-instelling: $property"
    done
    value=$(systemctl show --value -p ExecStart "$service") || return 1
    [[ $value == "{ path=$server ; argv[]=$server ; "* ]] ||
        die "De unit start de native backend niet rechtstreeks."
    env=$(systemctl show --value -p Environment "$service") || return 1
    local -a settings
    read -ra settings <<< "$env"
    for item in "${settings[@]}"; do
        [[ $item =~ ^[a-zA-Z_][a-zA-Z0-9_]*=[a-zA-Z0-9_./:=+-]*$ ]] ||
            die "Kan de systemd-omgeving niet eenduidig controleren."
        if [[ $item == LABPILOT_DATABASE_URL=* ]]; then
            [[ $item == "LABPILOT_DATABASE_URL=sqlite://$data/labpilot.db" ]] ||
                die "De service gebruikt een niet-ondersteund databasepad."
            database_found=true
        elif [[ $item == LABPILOT_MASTER_KEY_FILE=* ]]; then
            [[ $item == "LABPILOT_MASTER_KEY_FILE=$key" ]] ||
                die "De service gebruikt een niet-ondersteund sleutelpad."
            key_found=true
        fi
    done
    $key_found || die "Het vaste sleutelpad ontbreekt in de service."
    $database_found || die "Het vaste databasepad ontbreekt in de service."
}

check_running_service() {
    local pid
    check_service_config
    check_database_files
    pid=$(systemctl show --value -p MainPID "$service")
    [[ $pid =~ ^[1-9][0-9]*$ ]] || die "Geen actief backendproces."
    # The running process may predate a drop-in change. Its SQLite pool can
    # also be idle with no open database descriptor.
    sudo grep -Fzxq -- "LABPILOT_DATABASE_URL=sqlite://$data/labpilot.db" "/proc/$pid/environ" &&
        sudo test "/proc/$pid/root$data/labpilot.db" -ef "$data/labpilot.db" ||
        die "De actieve backend gebruikt een andere database."
    sudo grep -Fzxq -- "LABPILOT_MASTER_KEY_FILE=$key" "/proc/$pid/environ" &&
        sudo test "/proc/$pid/root$key" -ef "$key" ||
        die "De actieve backend gebruikt een andere sleutel."
    [[ $(systemctl show --value -p NeedDaemonReload "$service") == no ]] ||
        die "De systemd-configuratie is gewijzigd."
}

check_recovery_mounts() {
    local dependencies mount_unit where
    # RequiresMountsFor is resolved by systemd into dependencies on actual
    # mount units, including mounts above the configured path.
    dependencies=$(systemctl list-dependencies --all --plain --no-legend --no-pager "$service") ||
        die "Kan de mountafhankelijkheden van de service niet controleren."
    while IFS= read -r mount_unit; do
        [[ $mount_unit == *.mount ]] || continue
        where=$(systemctl show --value -p Where -- "$mount_unit") &&
            [[ $where == /* ]] || die "Kan het mountpad van $mount_unit niet bepalen."
        if [[ $data/labpilot.db != "$where" && $data/labpilot.db != "${where%/}"/* &&
              $key != "$where" && $key != "${where%/}"/* ]]; then
            continue
        fi
        [[ $(systemctl show --value -p ActiveState -- "$mount_unit") == active ]] ||
            die "Vereiste mount is niet actief: $mount_unit"
    done <<< "$dependencies"
}

recover_missing_key() {
    local dir=${key%/*} reply state property value
    echo "Controleer eerst de sleutelback-ups. Typ GEEN SLEUTEL om te bevestigen dat er geen bestaande sleutel beschikbaar is."
    IFS= read -r reply && [[ $reply == 'GEEN SLEUTEL' ]] || die "Herstel afgebroken."
    check_service_config
    # Startup hooks can replace the inspected database before the backend opens it.
    for property in ExecCondition ExecStartPre; do
        value=$(systemctl show --value -p "$property" "$service") ||
            die "Kan systemd-instelling niet controleren: $property"
        [[ -z $value ]] || die "Niet-ondersteunde systemd-instelling: $property"
    done
    [[ $(systemctl show --value -p NeedDaemonReload "$service") == no &&
       $(systemctl show --value -p User "$service") == labpilot &&
       $(systemctl show --value -p Group "$service") == labpilot ]] ||
        die "De geladen serviceconfiguratie wijkt af van de native installatie."
    [[ $(systemctl show --value -p ActiveState "$service") == inactive ]] ||
        die "Stop eerst de backend met sudo systemctl stop labpilot."
    check_recovery_mounts
    check_database_files
    sudo test -f "$data/labpilot.db" || die "De bestaande SQLite-database ontbreekt."
    [[ $(sudo realpath -m -- "$dir") == "$dir" ]] &&
        sudo test ! -L "$key" && sudo test ! -e "$key" ||
        die "Bestaand sleutelbestand of symlink. Controleer de oorspronkelijke sleutelback-up."

    state=$(sudo -u labpilot python3 -I - "$data/labpilot.db" <<'PYSQL'
from pathlib import Path
import sqlite3
import sys

with sqlite3.connect(Path(sys.argv[1]).as_uri() + "?mode=ro", uri=True) as db:
    tables, linked, credentials = db.execute("""
        SELECT (SELECT count(*) FROM main.sqlite_master WHERE type = 'table'
                AND name IN ('credential_key', 'provider_credentials')),
               EXISTS(SELECT 1 FROM main.credential_key),
               EXISTS(SELECT 1 FROM main.provider_credentials)
    """).fetchone()
    print("empty" if (tables, linked, credentials) == (2, 0, 0) else "unsafe")
PYSQL
    ) || die "Kan de sleuteltabellen niet alleen-lezen controleren."
    [[ $state == empty ]] || die "Geen twee lege sleuteltabellen. Herstel de oorspronkelijke sleutel uit de back-up."
    if sudo test ! -d "$dir"; then
        sudo install -d -m 0700 -o labpilot -g labpilot "$dir"
    fi
    [[ $(sudo stat -c '%U:%G:%a' -- "$dir") == labpilot:labpilot:700 ]] ||
        die "Verwacht een privésleutelmap van labpilot:labpilot met rechten 0700."
    sudo -u labpilot sh -s -- "$dir" < deploy/generate-master-key.sh
    sudo test -f "$key" && sudo test ! -L "$key" &&
        [[ $(sudo stat -c '%U:%G:%a:%s' -- "$key") == labpilot:labpilot:600:32 ]] ||
        die "Controle van eigenaar, rechten of sleutellengte mislukt."
    echo "Sleutel aangemaakt. Bewaar een afzonderlijke, beveiligde sleutelback-up."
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
        restore_path "$backup/server" "$server" || return 1
        restore_path "$backup/web" "$web" || return 1
        restore_path "$backup/unit" "$unit" || return 1
        sudo systemctl daemon-reload || return 1
        if systemctl is-failed --quiet "$service"; then
            sudo systemctl reset-failed "$service" || return 1
        fi
    fi
    (check_service_config && check_database_files) || return 1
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
    if [[ $phase == starting ]]; then
        echo "Start of verificatie mislukt. De actuele database is behouden. Beoordeel handmatig herstel uit $backup." >&2
    fi
    [[ -z $binary ]] || sudo rm -f -- "$binary"
    [[ -z $staging ]] || sudo rm -rf -- "$staging"
    exit "$status"
}

main() {
    (( EUID != 0 )) || die "Voer ./update.sh uit als gewone gebruiker."
    cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
    for tool in git flock sudo; do
        command -v "$tool" >/dev/null || die "Vereiste ontbreekt: $tool"
    done
    sudo install -d -m 0755 "$backups"
    exec 9<"$backups"
    flock -n 9 || die "Een andere update is actief."
    if [[ $# == 1 && $1 == --herstel-master-key ]]; then
        recover_missing_key
        return
    fi
    (( $# == 0 )) || die "Onbekende argumenten."
    [[ $(git branch --show-current) == main ]] || die "Gebruik de lokale main."
    local changes
    changes=$(git status --porcelain --untracked-files=all)
    [[ -z $changes ]] || die "De werkmap bevat lokale wijzigingen."
    git fetch origin refs/heads/main:refs/remotes/origin/main
    git merge-base --is-ancestor HEAD origin/main || die "Lokale commits verhinderen de update."
    git merge --ff-only --no-overwrite-ignore origin/main

    # Load the selected release in a fresh shell, inheriting the locked fd 9.
    exec bash -ec 'source ./update.sh; deploy_selected_release'
}

deploy_selected_release() {
    local tool path
    for tool in sudo systemctl npm node cc curl cmp; do
        command -v "$tool" >/dev/null || die "Vereiste ontbreekt: $tool"
    done
    for path in "$data" "$server" "$web" "$unit"; do
        sudo test ! -L "$path" || die "Onverwachte symlink: $path"
    done
    sudo test -d "$data" || die "Datamap ontbreekt of is geen map: $data"
    sudo test -f "$data/labpilot.db" || die "SQLite-database ontbreekt of is geen regulier bestand: $data/labpilot.db"
    sudo test -x "$server" || die "Server ontbreekt of is niet uitvoerbaar: $server"
    sudo test -f "$unit" || die "Systemd-unit ontbreekt of is geen regulier bestand: $unit"
    sudo test ! -L "$key" || die "Symlink op het sleutelpad. Controleer de oorspronkelijke sleutelback-up."
    sudo test -e "$key" || die "Sleutel ontbreekt: $key. Zie deploy/INSTALLATIE.md en start zo nodig afzonderlijk ./update.sh --herstel-master-key."
    sudo test -s "$key" || die "Sleutelbestand ontbreekt of is leeg: $key"
    healthy || die "De huidige installatie is niet bereikbaar via het ingestelde Caddy-adres."

    "${CARGO_HOME:-$HOME/.cargo}/bin/cargo" build --release --locked -p labpilot-server --target-dir target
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

    check_running_service
    backup=$(sudo mktemp -d "$backups/update.XXXXXXXX")
    echo "Back-upmap: $backup"
    phase=backup
    sudo systemctl stop "$service"
    check_database_files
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
    check_service_config
    check_database_files
    # Even a failed or interrupted start request may already have admitted writes.
    phase=starting
    sudo systemctl start "$service"
    healthy || die "Gezondheidscontrole mislukt."
    cmp -s frontend/build/index.html "$web/index.html" &&
        curl -fs --max-time 5 "${url%/}/$asset" | cmp -s "$entry" - ||
        die "Caddy levert niet de nieuwe frontend."
    phase=done
    echo "Update geslaagd. Back-up: $backup"
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi
