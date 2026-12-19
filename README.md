# LabPilot

LabPilot wordt een zelf te hosten beheeromgeving voor fysieke servers, virtuele machines, containers en opslag. Je kunt lokaal beginnen en later externe locaties en VPS’en toevoegen.

**Projectstatus** — De ontwikkeling is in de planningsfase. De eerste grote mijlpaal is v0.3 voor dagelijks beheer van Linux, Proxmox VE en Docker.

[Bekijk de volledige roadmap met alle 12 fases en praktijktests](ROADMAP.md)

## Eerste ontwikkelstappen

1. **v0.1** — Leg locaties, apparaten en hun onderlinge relaties vast in een dashboard.
2. **v0.2** — Verzamel meetgegevens via een Rust-agent en koppel bestaande Proxmox-omgevingen.
3. **v0.3** — Beheer Docker Compose-projecten, bekijk logs en ontvang storingsmeldingen.

## Uitgangspunten

- Bestaande machines kunnen hun eigen besturingssysteem behouden.
- LabPilot moet zonder cloudaccount kunnen werken.
- Beheerde diensten blijven draaien als LabPilot uitvalt.

De voorgestelde stack bestaat uit Rust, Axum, SQLite, SvelteKit en TypeScript. De [architectuur en repositoryindeling](ROADMAP.md#voorgestelde-architectuur) beschrijven hoe de onderdelen samenwerken.

## Lokaal installeren

De [installatiehandleiding](deploy/INSTALLATIE.md) beschrijft Docker Compose en systemd, inclusief het eerste beheerdersaccount, upgrades en herstel.

## Lokaal ontwikkelen

De Cargo-workspace bevat vier crates. De SQLite-opslag staat in `crates/database`. In `crates/core` staat de gedeelde domeinlogica, in `crates/providers` komen de concrete koppelingen met beheerde systemen en `crates/server` bevat het uitvoerbare programma. De kern kan zelfstandig worden gebouwd en getest.

De versie en onderdelen staan in `rust-toolchain.toml`. Voer op Linux vanuit de hoofdmap de setup uit als gewone gebruiker. Hiervoor zijn Bash en curl nodig, plus een schrijfbare Rustup/Cargo-installatiemap. Er is geen schrijfbare map op het bestaande PATH nodig. Voor de eerste installatie is uitgaand HTTPS-verkeer naar `sh.rustup.rs` en `static.rust-lang.org` nodig. De Cargo-wrapper gebruikt altijd de vastgelegde toolchain, onafhankelijk van een lokale override.

## GitHub Actions en lokaal testen

De workflow `CI` voert de job `Build en tests` uit bij pull requests naar `main`, bij pushes op `main` en bij een handmatige start via **Actions → CI → Run workflow**. Een nieuwe commit op een pull request annuleert de vorige run voor die PR.

Voer de volgende opdrachten uit vanuit de hoofdmap om de CI-controles lokaal te herhalen. De documentatietest gebruikt Node.js 22 LTS. De tests werken zonder homelab, inloggegevens of externe database. Bij een lege Cargo-cache haalt Cargo de dependencies uit `Cargo.lock` op.

```sh
bash .propr/test-setup.sh
bash .propr/setup.sh
bash .propr/cargo.sh fmt --all -- --check
bash .propr/cargo.sh build --workspace --locked
bash .propr/cargo.sh clippy --workspace --all-targets --locked -- -D warnings
bash .propr/cargo.sh test --workspace --locked
node --test crates/server/tests/docs.test.mjs
```

Toon de pakketnaam en versie met `bash .propr/cargo.sh run --locked -p labpilot-server -- --version`.

## HTTP-server starten

Start de server vanuit de hoofdmap met de standaardinstelling `127.0.0.1:8080`.

```sh
bash .propr/cargo.sh run --locked -p labpilot-server
```

Stel desgewenst `LABPILOT_HOST` in op een IPv4- of IPv6-adres en `LABPILOT_PORT` op een poortnummer van 0 tot 65535. Bij poort 0 kiest het besturingssysteem een vrije poort. Het opstartlog toont het luisteradres.

```sh
LABPILOT_HOST=::1 LABPILOT_PORT=9000 bash .propr/cargo.sh run --locked -p labpilot-server
```

Controleer bij de standaardinstellingen de drie JSON-routes vanuit een tweede terminal.

```sh
curl -fsS http://127.0.0.1:8080/health
curl -fsS http://127.0.0.1:8080/api/v1/version
curl -fsS http://127.0.0.1:8080/api/v1/openapi.json
```

Open `http://127.0.0.1:8080/docs` in een browser om de gedocumenteerde verzoeken lokaal uit te voeren. Stop de server met Ctrl+C of op Unix met SIGTERM. Lopende verzoeken worden eerst afgerond.

## Frontend starten

Start de Rust-server zoals hierboven. Start daarna de SvelteKit-frontend met Node.js `^22.17.0 || >=24` in een tweede terminal.

```sh
cd frontend
npm ci
npm run dev
```

Open het lokale adres dat Vite toont (standaard `http://localhost:5173`). De browser vraagt `/health` en `/api/v1/version` op via dezelfde origin. De ontwikkelproxy stuurt deze verzoeken naar `http://127.0.0.1:8080`. Gebruik bijvoorbeeld `LABPILOT_BACKEND_URL=http://127.0.0.1:9000 npm run dev` als de backend op poort 9000 draait.

Installeer voor de browsertests vanuit `frontend/` de Chromium-headless-shell die bij het lockbestand hoort en voer de vier frontendcontroles uit:

```bash
npm ci --engine-strict
npx --no-install playwright install --with-deps --only-shell chromium
npm run check
npm test
npm run test:browser
npm run build
```

Op Linux vereist installatie van systeembibliotheken beheerdersrechten. Playwright start zelf Vite op poort 4173. De tests simuleren de API en gebruiken fictieve inloggegevens. GitHub Actions bewaart het HTML-rapport en de foutcontext zeven dagen wanneer de suite faalt.

De build heeft geen draaiende backend nodig. Serveer in productie de bestanden uit `frontend/build/` en laat de reverse proxy op dezelfde origin exact `/health` en alle paden onder `/api/` met behoud van pad en origin doorsturen naar de Rust-server.

## SQLite en migraties

Bij de eerste start maakt de server `labpilot.db` in de huidige werkmap aan. Met `LABPILOT_DATABASE_URL` kies je een ander bestand. De standaardwaarde is `sqlite://labpilot.db`. Zorg dat de bovenliggende map bestaat en schrijfbaar is.

```sh
LABPILOT_DATABASE_URL=sqlite:///tmp/labpilot.db bash .propr/cargo.sh run --locked -p labpilot-server
```

De server gebruikt WAL en controleert foreign keys op elke verbinding. Vóór het openen van de HTTP-poort voert SQLx openstaande migraties uit. Bij een fout stopt de server met een melding. Met `--version` blijft de database onaangeroerd.

Voeg voor elke schemawijziging een bestand `migrations/<versie>_<omschrijving>.sql` toe. Zoek het hoogste versienummer in `migrations/` en tel er één bij op. Als `0003_user_roles.sql` de hoogste versie is, heet een nieuwe migratie voor locaties bijvoorbeeld `0004_locaties.sql`. Laat bestaande migraties intact. Bouw en start de server opnieuw om de ingebouwde migraties uit te voeren. SQLx registreert de versies en controlesommen in `_sqlx_migrations`.

## Lokale authenticatie

Maak vanuit dezelfde werkmap en met dezelfde `LABPILOT_DATABASE_URL` als de server het eerste beheerdersaccount aan.

```sh
bash .propr/cargo.sh run --locked -p labpilot-server -- init-admin beheerder
```

Typ het wachtwoord bij de verborgen terminalprompt. De opdracht gebruikt Argon2id met een willekeurige salt en weigert initialisatie zodra er een gebruiker bestaat.

Start de Rust-server met dezelfde database en volg **Frontend starten**. Open het Vite-adres, vul `beheerder` en het gekozen wachtwoord in en kies **Inloggen**. De serverstatus toont je gebruikersnaam en rol. Ververs de pagina om de sessie te hervatten. Kies **Uitloggen** om de sessie in te trekken.

De frontend gebruikt hiervoor de volgende API-verzoeken.

1. Stuur JSON met de tekenreeksvelden `username` en `password` naar `POST /api/v1/auth/login`, met `Content-Type: application/json` en `X-LabPilot-CSRF: 1`. Bij succes ontvangt de client HTTP 204 en een sessiecookie. Ongeldige gegevens geven 401.
2. Stuur de cookie mee met `GET /api/v1/auth/me` voor de interne `id`, `username` en actuele `role`. Zonder geldige sessie volgt 401.
3. Stuur de cookie en `X-LabPilot-CSRF: 1` mee met `POST /api/v1/auth/logout`. Bij HTTP 204 is de sessie ingetrokken en wist de client de cookie. De verplichte header op alle schrijfverzoeken voorkomt cross-origin formulierverzoeken. Sta op een reverse proxy geen cross-origin verzoeken met deze header toe.

`POST /api/v1/auth/login` en `POST /api/v1/auth/password` delen één limiet. Per serverproces mogen vanaf het IP-adres van de directe TCP-verbinding samen maximaal tien pogingen per schuivende minuut worden gedaan, ongeacht de gebruikersnaam. Clients achter dezelfde proxy of NAT delen deze limiet. Bij overschrijding geven beide routes HTTP 429.

Elke login maakt een afzonderlijke sessie voor acht uur. SQLite bewaart de SHA-256-hash van het willekeurige token, zodat herstarten bestaande sessies behoudt. Verlopen sessies verliezen direct toegang. De server ruimt ze bij opstarten en vervolgens elke minuut op.

De hostgebonden cookie gebruikt `HttpOnly`, `SameSite=Strict` en `Path=/`. Voor lokale HTTP-ontwikkeling op loopback staat `LABPILOT_SECURE_COOKIE` standaard op `false`. Gebruik voor externe toegang een HTTPS-reverse-proxy, houd de HTTP-backend privé en start de server met `LABPILOT_SECURE_COOKIE=true` om de cookie uitsluitend via HTTPS te versturen.

## Gebruikersbeheer en bevoegdheden

| Actie | Admin | Operator | Viewer |
| --- | --- | --- | --- |
| Dashboard, servers, statistieken en logs bekijken | Ja | Ja | Ja |
| Diensten herstarten | Ja | Ja | Nee |
| Servers toevoegen of verwijderen | Ja | Nee | Nee |
| Gebruikers en systeeminstellingen beheren | Ja | Nee | Nee |
| Eigen wachtwoord wijzigen | Ja | Ja | Ja |

Onderstaande routes vereisen een sessiecookie. Stuur bij POST en PATCH ook de CSRF-header en JSON mee.

| Methode en pad onder `/api/v1` | Toegang | Invoer en resultaat |
| --- | --- | --- |
| GET `/users` of `/users/{id}` | Admin | Lijst of één gebruiker met id, username, role en active |
| POST `/users` | Admin | username, password en role (admin, operator of viewer), geeft 201 met de actieve gebruiker |
| PATCH `/users/{id}` | Admin | Optioneel username, role en active, geeft de bijgewerkte gebruiker |
| POST `/users/{id}/password` | Admin | new_password, geeft 204 |
| POST `/auth/password` | Alle rollen | current_password en new_password, geeft 204 |

Wie het eigen wachtwoord wijzigt, gebruikt dezelfde limiet als bij het inloggen. Een wachtwoordreset door een beheerder via `POST /api/v1/users/{id}/password` valt buiten die limiet.

Een ongeldige sessie, een inactief account of een onjuist huidig wachtwoord geeft 401. Onvoldoende bevoegdheid of een ontbrekende CSRF-header geeft 403. Een onbekend gebruikers-ID geeft 404. Een bezette gebruikersnaam of een poging de laatste actieve Admin te deactiveren of degraderen geeft 409. Ongeldige veldwaarden geven 422.

Rolwijzigingen gelden vanaf het volgende verzoek. Deactivering en beide wachtwoordroutes trekken alle sessies van de gebruiker in. Ook na heractivering moet de gebruiker opnieuw inloggen.

## Gesimuleerde achtergrondtaken

Met een actieve sessie kunnen Admin en Operator een gezondheidscontrole aanvragen via
`POST /api/v1/jobs`. Stuur de header `X-LabPilot-CSRF: 1` en de JSON-body
`{"action":"check_health"}`. Het antwoord (202) bevat het taak-ID en de status
`queued`. Alle actieve rollen kunnen de status opvragen via `GET /api/v1/jobs/{id}`
en de aanvragen en resultaten bekijken via `GET /api/v1/audit-log`.
Tijdstippen zijn Unix-timestamps in seconden. Het auditlog bevat het numerieke
aanvrager-ID, de actie, het taak-ID en een vaste resultaatcode.

Gebruik één serverproces per SQLite-database. De worker claimt de oudste wachtende
taak en zet de status op `running`. Na uitvoering wordt die `succeeded` of
`failed`. Bij opstarten krijgt een achtergebleven lopende taak de foutcode
`interrupted`. Controleer het resultaat voordat je zelf een nieuwe aanvraag doet.
Wachtende taken worden na de herstart alsnog uitgevoerd.

## Testen in ProPR

Voor implementaties en PR-vervolgopdrachten voert ProPR de setup uit vóór de agent start. Een installatiefout stopt de taak. Gebruik in niet-interactieve agent-shells `bash .propr/cargo.sh` in plaats van `cargo` om de juiste toolchain te gebruiken. De wrapper werkt ook wanneer Cargo niet op het overgeërfde PATH staat. Na afloop controleert ProPR de definitieve werkbestanden. Naast de vier Rust-controles voor opmaak, compilatie, Clippy en tests voert ProPR bij elke taak in `frontend/` achtereenvolgens `npm ci --engine-strict`, `npm run check`, `npm test`, `npm run test:browser` en `npm run build` uit. De installatie gebruikt `package-lock.json` en stopt als de Node.js-versie van de taakomgeving niet voldoet aan de eisen in `package.json`.

De hook `.propr/setup-browser.sh` controleert of Chromium start. Op de Debian-agent downloadt de hook zo nodig de runtimebibliotheken via APT en pakt ze zonder rootrechten uit in `frontend/.propr-chromium/`.

ProPR leest `.propr/workflow.yml` van de basisbranch. Controleer bij de eerste frontendtaak na de merge de toolchain in het hooklog en de afzonderlijke Rust- en frontendstappen in het taakoverzicht.

De setup en wrapper kunnen zonder Rust-download worden gecontroleerd met `bash .propr/test-setup.sh`. Deze regressietest simuleert Rustup buiten PATH en controleert argument- en foutdoorgifte.

### Sleutel voor providergegevens

De interne provideropslag leest bij het openen het bestand uit
`LABPILOT_MASTER_KEY_FILE`. Maak dit eenmalig aan als de servicegebruiker
in een privémap buiten de databasemap. Voorbeeld voor een nieuwe installatie:

```bash
export LABPILOT_MASTER_KEY_FILE=/var/lib/labpilot-keys/master.key
(umask 077; set -C; openssl rand 32 > "$LABPILOT_MASTER_KEY_FILE")
```

Stel dit pad ook in voor het serviceproces. Het bestand bevat precies 32
willekeurige binaire bytes. Gebruik bestandsmodus 0600 en mapmodus 0700.
De eerste opening koppelt de database aan de sleutel. Bij een ontbrekende,
ongeldige of afwijkende sleutel blijft de provideropslag gesloten. Lokale
accounts en sessies werken onafhankelijk van de sleutel.

Bewaar een beveiligde back-up van het sleutelbestand apart van de consistente
SQLite-back-up. Herstel beide als paar, met dezelfde eigenaar en rechten,
en stel het sleutelpad opnieuw in. Overschrijven of verliezen van de enige
sleutel maakt bestaande providergegevens onleesbaar.
