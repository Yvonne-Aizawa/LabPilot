#!/usr/bin/env bash
set -euo pipefail

server=/usr/local/bin/labpilot-server
web=/srv/labpilot
data=/var/lib/labpilot
unit=/etc/systemd/system/labpilot.service
key=/etc/labpilot/master.key
backups=/var/backups/labpilot
url=http://127.0.0.1:8081
curl_route=()
service=labpilot.service
phase=build
binary=
staging=
backup=

die() { echo "$*" >&2; exit 1; }

healthy() {
    local deadline=$((SECONDS + 30)) response
    until systemctl is-active --quiet "$service" &&
        response=$(curl "${curl_route[@]}" -fs --max-time 2 "${url%/}/health") &&
        [[ $response == '{"status":"ok"}' ]] &&
        curl "${curl_route[@]}" -fs --max-time 2 "${url%/}/" | cmp -s "$web/index.html" -; do
        (( SECONDS < deadline )) || return 1
        sleep 1
    done
}

select_web_address() {
    local hint="Gebruik bijvoorbeeld LABPILOT_WEB_ADDRESS=http://192.168.1.10:8081 ./update.sh"
    local display listeners endpoint address
    if [[ -n ${LABPILOT_WEB_ADDRESS+x} ]]; then
        url=$LABPILOT_WEB_ADDRESS
        # Log only the origin, even when the override contains credentials.
        display=$(node -e 'try {
            const raw = process.env.LABPILOT_WEB_ADDRESS;
            // WHATWG URL rejects IPv6 zones. Parse the unscoped origin for display only.
            const scoped = raw.match(/^(https?:\/\/)(?:[^@/?#\\]*@)?\[([a-f\d:.]+)(%25[\w.~-]+)\](:\d+)?(?=[/?#]|$)/i);
            if (scoped) {
                const [, scheme, ip, zone, port = ""] = scoped;
                const origin = new URL(scheme + "[" + ip + "]" + port).origin;
                console.log(origin.replace("]", zone + "]"));
                process.exit(0);
            }
            const u = new URL(raw);
            if (!["http:", "https:"].includes(u.protocol)) process.exit(1);
            console.log(u.origin);
        } catch { process.exit(1); }') || die "Ongeldig LABPILOT_WEB_ADDRESS. $hint"
    else
        curl_route=(--noproxy '*')
        if healthy; then return; fi
        listeners=$(sudo ss -H -ltnp 'sport = :8081') ||
            die "Kan na de controle van $url de lokale listeners niet lezen. $hint"
        endpoint=$(awk '/"caddy",pid=/ {print $4}' <<< "$listeners" | sort -u)
        # Match the entire result: multiple distinct Caddy sockets are ambiguous.
        address=${endpoint%:8081}
        case $address in
            0.0.0.0|127.*|'[::]'|'[::1]') address= ;;
        esac
        if ! [[ $address =~ ^[0-9]+([.][0-9]+){3}$ || $address =~ ^\[[0-9a-fA-F:]+(%[a-zA-Z0-9._~-]+)?\]$ ]]; then
            die "Geen eenduidige lokale Caddy-binding na de controle van $url. $hint"
        fi
        url="http://${address/\%/%25}:8081"
        display=$url
    fi
    healthy || die "Health of startpagina van de huidige installatie klopt niet op $display. $hint"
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
    for property in EnvironmentFiles UnsetEnvironment PAMName RootDirectory RootImage BindPaths BindReadOnlyPaths TemporaryFileSystem; do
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
    sudo test -s "$key" || die "Sleutelbestand ontbreekt of is leeg: $key"
    select_web_address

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
        curl "${curl_route[@]}" -fs --max-time 5 "${url%/}/$asset" | cmp -s "$entry" - ||
        die "Caddy levert niet de nieuwe frontend."
    phase=done
    echo "Update geslaagd. Back-up: $backup"
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi
