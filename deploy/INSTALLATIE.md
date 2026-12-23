# LabPilot lokaal installeren

Beide installaties bieden de frontend op `http://127.0.0.1:8081/`. Caddy stuurt de API, `/health` en `/docs` op dezelfde origin naar de backend. Voer de opdrachten uit vanuit de hoofdmap van één release.

## Docker Compose

Gebruik op Linux Docker Engine met de Compose v2-plugin, OpenSSL en een gewone gebruiker. Onderstaande rechten gelden voor een lokale Docker-daemon zonder UID-remapping. Kies een blijvend projectpad en bewaar de volgende variabelen voor latere Compose-opdrachten in je shellprofiel of in een lokaal Compose-env-bestand. De variabelen bevatten alleen paden en numerieke gebruikers-ID's.

```sh
export LABPILOT_STATE="$HOME/.local/share/labpilot"
export LABPILOT_UID="$(id -u)" LABPILOT_GID="$(id -g)"
(
  set -e
  install -d -m 0700 "$LABPILOT_STATE" "$LABPILOT_STATE/data" "$LABPILOT_STATE/keys"
  sh deploy/generate-master-key.sh "$LABPILOT_STATE/keys"
  docker compose up --build --wait
  docker compose exec backend labpilot-server init-admin beheerder
)
```

Genereer de sleutel uitsluitend bij een nieuwe installatie. Typ het gekozen wachtwoord bij de verborgen prompt. Controleer `docker compose ps`, open de frontend en log in. Alleen de webpoort is gepubliceerd. De backend kan de datamap beschrijven en de apart aangekoppelde sleutel lezen. Met `docker compose stop` krijgt de backend SIGTERM en maximaal 30 seconden om verzoeken af te ronden.

## Native installatie met systemd

Deze stappen zijn voor een Linux-host met systemd, Caddy 2 (pakket inclusief service), OpenSSL, curl, een C-compiler en Node.js volgens `frontend/package.json`. Installeer Rustup eenmalig als gewone gebruiker:

```sh
(
  set -e
  installer=$(mktemp)
  trap 'rm -f -- "$installer"' EXIT
  curl --proto '=https' --tlsv1.2 -fsS https://sh.rustup.rs > "$installer"
  sh "$installer" -y --default-toolchain none
)
```

Laad na een geslaagde installatie de Cargo-omgeving in de huidige shell:

```sh
. "$HOME/.cargo/env"
```

Voer het volgende blok als dezelfde gebruiker uit vanuit de hoofdmap van de release. Rustup leest daar `rust-toolchain.toml`, installeert de opgegeven toolchain indien nodig en gebruikt die voor de build.

```sh
(
  set -e
  cargo build --release --locked -p labpilot-server
  (cd frontend && npm ci --engine-strict && npm run build)
  server=/usr/local/bin/labpilot-server
  web=/srv/labpilot
  binary=$(sudo mktemp "$server-nieuw.XXXXXXXX")
  staging=
  trap 'sudo rm -f -- "$binary"; if [ -n "$staging" ]; then sudo rm -rf -- "$staging"; fi' EXIT
  sudo install -m 0755 target/release/labpilot-server "$binary"
  staging=$(sudo mktemp -d "$web-nieuw.XXXXXXXX")
  sudo cp -R frontend/build/. "$staging/"
  sudo chmod -R a+rX "$staging"

  if [ -e "$server" ] || [ -L "$server" ] || [ -e "$web" ] || [ -L "$web" ]; then
    reserve=$(sudo mktemp -d "$web-vorige.XXXXXXXX")
    echo "Reservemap: $reserve"
  fi
  if [ -e "$server" ] || [ -L "$server" ]; then
    sudo cp -aT "$server" "$reserve/labpilot-server"
  fi
  vorige_webmap=false
  if [ -e "$web" ] || [ -L "$web" ]; then
    sudo mv -T "$web" "$reserve/labpilot"
    vorige_webmap=true
  fi
  if sudo mv -T "$staging" "$web"; then
    # Publiceer de backend als laatste, met één rename op hetzelfde bestandssysteem.
    sudo mv -T "$binary" "$server" && exit 0
    status=$?
    sudo mv -T "$web" "$staging"
  else
    status=$?
  fi
  if "$vorige_webmap"; then sudo mv -T "$reserve/labpilot" "$web"; fi
  exit "$status"
)
```

Ga alleen verder als het volledige blok slaagt. Bij vervanging bevat de gemelde reservemap de vorige binary en webmap. Ruim deze map na controle op. Voer één publicatie tegelijk uit en houd bij upgrade en herstel de backend gestopt tot de controles vóór de herstart slagen. Caddy kan tijdens de twee hernoemingen kort een ontbrekende of nieuwe webmap zien. Na stroomuitval, een afgebroken proces of een fout tijdens het terugzetten is handmatige controle nodig. Houd de service dan gestopt en gebruik de reservemap of de release van de koude back-up om beide onderdelen te herstellen. Gebruik bij reeds uitgevoerde migraties ook de bijbehorende databack-up.

Alleen op een host die uitsluitend LabPilot bedient, installeer je het hele bestand:

```sh
sudo install -m 0644 deploy/Caddyfile /etc/caddy/Caddyfile
```

Voeg op een gedeelde host alleen het siteblok uit `deploy/Caddyfile` toe aan de bestaande Caddy-configuratie. Behoud de globale opties en de andere siteblokken.

Valideer in beide gevallen de uiteindelijke configuratie. Ga pas verder als deze controle slaagt.

```sh
sudo caddy validate --config /etc/caddy/Caddyfile
```

Maak bij de eerste installatie een systeemaccount zonder login en een privésleutel. systemd beheert de persistente map `/var/lib/labpilot`. Alleen het serviceaccount heeft toegang tot de database. De sleutel staat daarbuiten en is binnen de service alleen leesbaar.

```sh
sudo useradd --system --user-group --home-dir /var/lib/labpilot --no-create-home --shell /usr/sbin/nologin labpilot
```

Voer na het aanmaken van het serviceaccount dit blok uit. Bij een mislukte sleutelgeneratie kun je het blok opnieuw uitvoeren.

```sh
(
  set -e
  sudo install -d -m 0700 -o labpilot -g labpilot /etc/labpilot
  sudo -u labpilot sh -s -- /etc/labpilot < deploy/generate-master-key.sh
  sudo install -m 0644 deploy/labpilot.service /etc/systemd/system/
  sudo systemd-analyze verify /etc/systemd/system/labpilot.service
  sudo systemctl daemon-reload
  sudo systemctl enable --now labpilot.service
  sudo -u labpilot sh -c 'cd /var/lib/labpilot && umask 077 && exec /usr/local/bin/labpilot-server init-admin beheerder'
  sudo systemctl enable caddy
)
```

Ga pas verder als dit blok slaagt.

### Caddy-configuratie toepassen

Op een host die uitsluitend LabPilot bedient, schakelt het meegeleverde Caddyfile met `admin off` het beheereindpunt voor reload uit. Valideer na installatie en upgrade de configuratie en herstart Caddy. Dit start ook een inactieve service.

```sh
sudo caddy validate --config /etc/caddy/Caddyfile &&
  sudo systemctl restart caddy
```

Gebruik op een gedeelde host het geconfigureerde herlaadmechanisme. Voor een unit met reload-ondersteuning gebruik je het volgende blok. Vereist de host een herstart, gebruik dan voor een actieve service `sudo systemctl restart caddy` op de plaats van de reload.

```sh
sudo caddy validate --config /etc/caddy/Caddyfile &&
  if systemctl is-active --quiet caddy; then
    sudo systemctl reload caddy
  else
    sudo systemctl start caddy
  fi
```

Controleer na het toepassen de backend via Caddy.

```sh
curl -fsS http://127.0.0.1:8081/health
curl -fsS http://127.0.0.1:8081/api/v1/version
```

Open de frontend en log in. Bekijk de servicelogs met `journalctl -u labpilot -u caddy`. Voor toegang op afstand kun je de loopbackpoort via SSH doorsturen. Gebruik bij publicatie een HTTPS-proxy en stel `LABPILOT_SECURE_COOKIE=true` in voor de backend. Gebruik daarvoor de Compose-variabele of een systemd-drop-in met `Environment=LABPILOT_SECURE_COOKIE=true` onder `[Service]`. Hermaak de Compose-container of herlaad systemd en herstart de service.

## Native installatie bijwerken met ./update.sh

Voer `./update.sh` uit als gewone gebruiker vanuit een schone checkout van `main`, met toegang tot `origin` en sudo. Gebruik de installatiepaden hierboven en de bestaande Rust-toolchain uit `rust-toolchain.toml`. Sluit beheeropdrachten die de database kunnen wijzigen. Zorg voor ruimte voor de build, een volledige back-up en een herstelkopie. Bij een eigen Caddy-adres geef je de bereikbare origin inclusief schema op:

```sh
LABPILOT_WEB_ADDRESS=https://labpilot.example.nl ./update.sh
```

Het script vergrendelt de update voor de hele host, haalt `origin/main` op en werkt de lokale branch via fast-forward bij. De build draait terwijl LabPilot beschikbaar blijft. Het script wist eerst de gegenereerde mappen `frontend/build` en `frontend/.svelte-kit`. Ontbreekt na de build de startpagina of de bijbehorende JavaScript-entry, dan stopt de update voordat de dienst wordt stilgelegd. Het script controleert of het actieve proces de vaste database en sleutel gebruikt en of de systemd-configuratie en SQLite-paden die installatie ondersteunen. Daarna stopt het script de backend en kopieert het de hele datamap, binary, webmap en unit met behoud van rechten. Noteer het getoonde pad onder `/var/backups/labpilot/`. Het bestand `compleet` markeert een voltooide kopie. Bewaar de bijbehorende master.key afzonderlijk op beveiligde opslag.

Het script publiceert de nieuwe webmap, binary en basisunit. Caddy, systemd-drop-ins en de sleutel blijven op hun bestaande pad. Na de start controleert het script via Caddy de healthrespons en vergelijkt het de startpagina met het geïnstalleerde bestand. Bij de nieuwe versie vergelijkt het ook de geïnstalleerde startpagina en de via Caddy opgehaalde JavaScript-entry met de verse build. Een mislukte back-up leidt tot een herstart van de oude installatie. Bij een publicatiefout vóór de startopdracht herstelt het script de binary, webmap en unit met behoud van de onaangeroerde datamap en controleert het de herstart. Vanaf de startopdracht kan de backend schrijfacties hebben bevestigd. Bij een start- of verificatiefout geeft het script een foutcode en bewaart het de actuele database. Beoordeel de logs en bewaar de actuele gegevens voordat je beslist of je de koude kopie terugzet. Controleer na succes ook het inloggen en de bestaande providergegevens.

### Een ontbrekende master.key bij een bestaande native installatie

Zoek eerst de sleutel die bij deze database hoort, ook in de afzonderlijke sleutelback-up. Is die beschikbaar, herstel hem op `/etc/labpilot/master.key` met eigenaar `labpilot:labpilot` en rechten `0600`. Bij een bestaande koppeling of opgeslagen providergegevens is de oorspronkelijke sleutel vereist.

Ontbreekt elke sleutelkopie, sluit dan alle andere databaseschrijvers en stop de backend met `sudo systemctl stop labpilot`. Voer vanuit de checkout als gewone gebruiker `./update.sh --herstel-master-key` uit en bevestig met `GEEN SLEUTEL`. Deze afzonderlijke stap vereist Python 3 met SQLite. Hij controleert de geladen unit, database en sleutellocatie en leest beide sleuteltabellen alleen-lezen. Alleen bij twee lege tabellen maakt het serviceaccount de sleutel aan.

Bewaar na succes een kopie van het 32-byte bestand op afzonderlijke beveiligde opslag en noteer bij welke database de kopie hoort. Start de backend met `sudo systemctl start labpilot`, controleer de gezondheid en voer opnieuw `./update.sh` uit.

### Handmatig herstel uit een updateback-up

Gebruik na een afgebroken update of mislukt automatisch herstel de gemelde complete back-up met de bijbehorende bestaande sleutel. Sluit andere schrijvers en wacht tot het updatescript is afgesloten. Vul het juiste pad in en voer dit blok uit in Bash. De vervangen onderdelen blijven in privémappen naast de oorspronkelijke paden staan.

```bash
(
  set -eu
  backup=/var/backups/labpilot/update.VUL_HIER_IN
  sudo test -f "$backup/compleet"
  sudo systemctl stop labpilot.service
  restore() {
    local reserve
    reserve=$(sudo mktemp -d "$2-herstel.XXXXXXXX")
    sudo cp -aT "$backup/$1" "$reserve/kopie"
    if sudo test -e "$2"; then sudo mv -T "$2" "$reserve/vervangen"; fi
    sudo mv -T "$reserve/kopie" "$2"
  }
  restore data /var/lib/labpilot
  restore server /usr/local/bin/labpilot-server
  restore web /srv/labpilot
  restore unit /etc/systemd/system/labpilot.service
  sudo systemctl daemon-reload
  if systemctl is-failed --quiet labpilot.service; then sudo systemctl reset-failed labpilot.service; fi
  sudo systemctl start labpilot.service
  url=${LABPILOT_WEB_ADDRESS:-http://127.0.0.1:8081}
  curl --retry 5 --retry-connrefused --max-time 3 -fsS "${url%/}/health"
  set -o pipefail
  curl --max-time 3 -fsS "${url%/}/" | cmp /srv/labpilot/index.html -
)
```

Bewaar de back-up bij elke fout. Controleer na herstel het bestaande account en de gebruikersgegevens voordat je tijdelijke herstelmappen opruimt. Voer de gesimuleerde upgrade- en herstelproeven als gewone gebruiker uit met `bash deploy/test-update.sh`.

## Back-up, upgrade en herstel

1. Stop voor een koude back-up alle schrijvers met `docker compose stop` of `sudo systemctl stop labpilot`. Sluit ook eventuele beheeropdrachten. Kopieer de **hele datamap** inclusief eventuele SQLite-WAL- en SHM-bestanden naar een nieuwe privéback-upmap. Kopieer native als root `/var/lib/labpilot` met behoud van rechten.

   Stel voor Compose `backup` in op het pad van de gekozen, bestaande back-upmap. Die map moet van jou zijn en modus 0700 hebben. Voer het volgende blok uit en ga alleen verder als de kopie slaagt.

   ```sh
   (
     : "${backup:?Stel backup in op de gekozen privéback-upmap}"
     : "${LABPILOT_STATE:?Stel LABPILOT_STATE in op de Compose-datamap}"
     if [ ! -d "$backup" ] || [ "$(stat -Lc '%u:%a' -- "$backup")" != "$(id -u):700" ]; then
       echo "Back-up afgebroken: $backup moet een bestaande eigen map met modus 0700 zijn." >&2
       exit 1
     fi
     mkdir -m 0700 -- "$backup/data" &&
       cp -a -- "$LABPILOT_STATE/data/." "$backup/data/"
   )
   ```

   Elke poging vereist een nieuwe doelmap `data`. Mislukt de kopie, beschouw de gedeeltelijke back-up als onbruikbaar en kies voor de volgende poging een nieuwe privéback-upmap.

2. Bewaar de bijbehorende 32-byte sleutel afzonderlijk op beveiligde opslag. Gebruik bij Compose `$LABPILOT_STATE/keys/master.key`, bij systemd `/etc/labpilot/master.key`. Noteer release, datum en welke sleutelkopie bij de database hoort. Beperk ook toegang tot de database-back-up omdat deze account- en sessiegegevens bevat.
3. Bouw voor een upgrade vanuit de nieuwe release. Gebruik voor Compose dezelfde projectnaam, datamap en sleutel en voer `docker compose up --build --wait` uit. Gebruik voor de bestaande native installatie `./update.sh` zoals hierboven beschreven.
4. Stop bij herstel de Compose-services met `docker compose stop`. Stop bij native herstel op een gedeelde host alleen de backend met `sudo systemctl stop labpilot` en laat Caddy draaien. Op een host die uitsluitend LabPilot bedient, stop je beide services met `sudo systemctl stop labpilot caddy`. Bewaar de huidige datamap en sleutel op een aparte plek. Zet de volledige datamap terug in een leeg doel en herstel de bijbehorende sleutel op het oorspronkelijke pad. Gebruik voor Compose de ingestelde UID/GID en native `labpilot:labpilot`. Zet beide privémappen op 0700 en het sleutelbestand op 0600. Gebruik bij terugdraaien de release van de back-up.

   - **Compose.** Voer vanuit de bronmap van die release met de oorspronkelijke projectnaam `docker compose up --build --force-recreate --wait` uit. Zo worden beide images opnieuw gebouwd en wordt de herstelde sleutel opnieuw aangekoppeld.
   - **Native.** Houd de backend gestopt tijdens het herstel. Gebruik vanuit de bronmap van de genoteerde release het volledige bouw- en installatieblok onder ‘Native installatie met systemd’. Ga alleen verder als dit blok slaagt. Installeer `deploy/labpilot.service` in `/etc/systemd/system/`. Herstel uit dezelfde release het LabPilot-siteblok in de actieve Caddy-configuratie. Behoud op een gedeelde host de globale opties en andere sites.

     Voer daarna deze opdrachten achtereenvolgens uit. Ga na elke opdracht alleen verder als deze slaagt.

     ```sh
     sudo systemd-analyze verify /etc/systemd/system/labpilot.service
     sudo caddy validate --config /etc/caddy/Caddyfile
     sudo systemctl daemon-reload
     sudo systemctl start labpilot
     ```

     Herlaad op de gedeelde host de gevalideerde Caddy-configuratie met het daarvoor ingestelde mechanisme (bijvoorbeeld `sudo systemctl reload caddy` als de unit dit ondersteunt). Herstart Caddy kort met `sudo systemctl restart caddy` als de host een herstart vereist. Start op de exclusieve host de gestopte proxy met `sudo systemctl start caddy`.

5. Controleer de actieve backend- en frontendrelease volgens ‘Installatie controleren’. Controleer daarna health, inloggen en toegang tot bestaande providergegevens.

## Installatie controleren

- Kies bij een native proefupgrade van A naar B een asset uit A die ontbreekt in B. Controleer vóór de upgrade dat de asset via Caddy bereikbaar is en bewaar de URL in `oude_url`. Voer na de upgrade vanuit de bronmap van B beide controles uit.

  ```sh
  diff -qr frontend/build /srv/labpilot
  test "$(curl -sS -o /dev/null -w '%{http_code}' "$oude_url")" = 404
  ```

- Controleer bij een proefherstel van release A na een upgrade naar B dat de backend én de frontend weer bij A horen. Vergelijk voor beide containers de image-ID uit `docker inspect` met die van de image die voor de betreffende service uit A is gebouwd.
- Voer bij dezelfde native herstelproef vanuit de bouwmap van A onderstaande controles uit. De eerste vergelijkt het draaiende proces met de gebouwde binary. De tweede vergelijkt de geïnstalleerde webmap met A, inclusief bestanden die alleen in B voorkomen. Vraag vervolgens via Caddy de startpagina en een daarin genoemd JavaScript-bestand op en vergelijk beide met A. Elke vergelijking moet slagen.

  ```bash
  sudo cmp target/release/labpilot-server "/proc/$(systemctl show -p MainPID --value labpilot.service)/exe"
  diff -qr frontend/build /srv/labpilot
  (set -o pipefail; curl -fsS http://127.0.0.1:8081/ | cmp frontend/build/index.html -)
  asset=$(grep -oE '_app/immutable/[^" ]+\.js' frontend/build/index.html | head -n 1)
  test -n "$asset" && (set -o pipefail; curl -fsS "http://127.0.0.1:8081/$asset" | cmp "frontend/build/$asset" -)
  ```

- Controleer op een gedeelde testhost vóór de installatie een bestaande site met een herkenbare respons. Vraag dezelfde URL ook tijdens en na het toepassen van de configuratie op en controleer zowel die respons als de LabPilot-healthcheck. Herhaal deze controle na een upgrade.
- Vraag bij een proefherstel op een gedeelde host dezelfde andere site op terwijl LabPilot gestopt is, tijdens de bouw en na het toepassen van de configuratie. Controleer telkens de herkenbare respons. Onderbreek bij een tweede proef de bouw en controleer dat de andere site ook dan bereikbaar blijft.

`bash deploy/test-compose.sh` bouwt de images en test met een eigen projectnaam, tijdelijke opslag, willekeurige sleutel en vrije loopbackpoort. De test controleert de frontend, health en versie, stopt de containers, controleert de afsluitmelding en vergelijkt de migratietijd na opnieuw aanmaken. Vereisten naast Docker zijn Bash, OpenSSL, curl, jq en Python 3. CI voert deze test en de systemd-unitcontrole uit. Lokaal zijn de unit met `systemd-analyze verify` en de Caddyfile met `caddy validate` gecontroleerd. De gebouwde frontend, een JavaScript-asset, de API en SIGTERM zijn samen getest met afzonderlijke native processen. Een koude kopie van een tijdelijke installatie is teruggezet en gecontroleerd door een bestaande sessie te hervatten en opnieuw in te loggen. De implementatieomgeving had geen Docker-daemon of draaiende systemd-systeemmanager. Een start bij het booten en volledig back-upherstel op een installatiehost zijn nog praktijktests.
