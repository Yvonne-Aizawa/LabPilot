# LabPilot — ontwikkelplan

LabPilot moet bestaande servers, virtuele machines, containers en opslag samenbrengen in één beheeromgeving. De eerste mijlpaal is **v0.3**. Een beheerder kan dan een storing opmerken, van een container naar de onderliggende VM en host navigeren, logs bekijken en gericht ingrijpen.

**Ontwerpregel** — Als LabPilot uitvalt, blijven de beheerde diensten draaien. Bestaande machines behouden hun besturingssysteem. Een lokale installatie werkt zonder cloudaccount.

## Versies en planning

De schattingen gelden per versie voor één ontwikkelaar die regelmatig Codex gebruikt. Het zijn grove indicaties voor een werkende versie. Hardwaretests en productiehardening kunnen extra tijd kosten.

| Versie | Fasen | Doel | Indicatie |
| --- | --- | --- | --- |
| 0.1 | 0–1 | Inventaris van apparaten, services en netwerken | 1–2 weken |
| 0.2 | 2–3 | Monitoring en Proxmox | 2–4 weken |
| **0.3** | **4–5** | **Dagelijks beheer** | **3–5 weken** |
| 0.4 | 6 | Netwerkintegraties en meerdere locaties | 2–4 weken |
| 0.5 | 7–8 | Applicaties, opslag en herstel | 4–8 weken |
| 0.6 | 9 | Automatische OS-installatie | 3–6 weken |
| 0.7 | 10 | Cloudproviders en VPS-beheer | 2–4 weken |
| 1.0 | 11 | Orchestratie | 6–12 weken |

De checklist beschrijft gepland werk. Vink een taak af zodra de implementatie en bijbehorende tests zijn samengevoegd. Elke fase eindigt met een praktijktest.

## v0.1 — Fundament en inventarisatie

### Fase 0 — Architectuur

- [x] Maak een Rust-workspace met afzonderlijke modules voor kernlogica, server en providers.
- [x] Bouw een REST API met Axum en publiceer de OpenAPI-specificatie.
- [x] Verbind de SvelteKit-frontend in TypeScript met de API.
- [x] Richt SQLite en versiegebonden databasemigraties in.
- [x] Implementeer authenticatie, gebruikersbeheer en autorisatie voor beheeracties.
- [x] Versleutel toegangsgegevens en houd sleutels en tokens buiten de logs.
- [x] Definieer een provider-interface en een gesimuleerde provider.
- [x] Maak een wachtrij voor achtergrondtaken met status, foutmelding en auditlog.
- [ ] Ondersteun installatie via Docker Compose en als systemd-service.
- [x] Automatiseer builds en tests met GitHub Actions.

**Praktijktest** — Start met een lege database, meld je aan en voer een gesimuleerde taak uit. Controleer na een herstart of de status en het auditlog behouden zijn.

### Fase 1 — Dashboard en inventarisatie

- [x] Voeg locaties en apparaten handmatig toe met hostnaam, IP-adres, labels en notities.
- [ ] Leg relaties tussen fysieke hosts, VM’s en containers vast.

**Services per apparaat**

- [x] Registreer services per apparaat met naam, installatietype en optionele beschrijving via de API en SQLite ([#57](https://github.com/Yvonne-Aizawa/LabPilot/issues/57)).
- [x] Toon services per apparaat en voeg ze toe in de webinterface ([#58](https://github.com/Yvonne-Aizawa/LabPilot/issues/58)).
- [ ] Wijzig en verwijder serviceregistraties via API en webinterface ([#59](https://github.com/Yvonne-Aizawa/LabPilot/issues/59)).

**Netwerken en IP-adresbeheer (IPAM)**

- [ ] Bewaar netwerken en subnetten per locatie via de API met naam, CIDR en optioneel VLAN-ID en gateway.
- [ ] Maak netwerken aan, bekijk ze, wijzig ze en verwijder ze via een eigen netwerkpagina. Waarschuw bij bestaande koppelingen.
- [ ] Koppel IP-adressen aan subnetten en netwerkinterfaces van apparaten. Ondersteun meerdere interfaces per apparaat en signaleer dubbele adressen binnen hetzelfde netwerk.
- [ ] Toon per subnet welke adressen volgens de inventaris bezet of beschikbaar zijn en bij welk apparaat een adres hoort.

Registratie in fase 1 verandert niets aan draaiende services of netwerkapparatuur. Automatische netwerkdetectie via UniFi volgt in fase 6.

**Dashboard en demo**

- [ ] Controleer bereikbaarheid en toon het tijdstip van de laatste meting.
- [ ] Bouw een responsive dashboard met filters, groepen en een licht en donker thema.
- [ ] Lever een demo-omgeving met fictieve apparaten en storingen.

**Praktijktest** — Registreer een service op één van twee apparaten en koppel een IP-adres aan een subnet. Controleer na herladen de koppelingen en de adresbezetting. Verwijder de registratie en controleer dat de service blijft draaien. Vind op telefoon en desktop de fysieke host van een gesimuleerde VM en herken een onbereikbaar apparaat.

## v0.2 — Monitoring en Proxmox

### Fase 2 — Rust-agent

- [ ] Begin met Linux op x86-64. Voeg daarna ARM64 toe en onderzoek Windows.
- [ ] Registreer agents met een eenmalig token en ondersteun beveiligde communicatie en intrekking van toegang.
- [ ] Inventariseer hardware en detecteer ondersteunde functies per machine.
- [ ] Meet CPU, geheugen, schijfruimte, temperatuur, netwerkverkeer en waar beschikbaar GPU en VRAM.
- [ ] Toon processen, systemd-services en historische grafieken met instelbare bewaartermijn.
- [ ] Ondersteun gecontroleerde agentupdates.

**Praktijktest** — Koppel een Linux-VM, onderbreek de verbinding en controleer of het dashboard verouderde metingen markeert en na herstel nieuwe gegevens toont.

### Fase 3 — Proxmox VE

- [ ] Koppel meerdere onafhankelijke installaties via API-tokens, te beginnen met alleen-lezen toegang.
- [ ] Ontdek nodes, VM’s, LXC-containers en opslag. Toon verbruik en back-upstatus.
- [ ] Koppel agentgegevens aan de juiste VM zonder dubbele inventarisvermeldingen.
- [ ] Ondersteun starten, stoppen, herstarten en snapshotbeheer met afzonderlijke rechten.
- [ ] Maak VM’s en LXC-containers aan en beheer opslag.
- [ ] Controleer of een migratie mogelijk is en volg de uitvoering.

**Praktijktest** — Importeer een testomgeving tweemaal zonder duplicaten. Controleer dat een gebruiker met alleen leesrechten geen VM kan stoppen.

## v0.3 — Dagelijks beheer

### Fase 4 — Docker

- [ ] Ontdek containers, images, volumes en netwerken en bied beheeracties per type.
- [ ] Toon live logs en ondersteun starten, stoppen en herstarten.
- [ ] Importeer bestaande Compose-projecten en bewerk hun configuratie.
- [ ] Detecteer beschikbare updates en toon configuratieverschillen vóór het uitrollen.
- [ ] Bewaar configuratiegeschiedenis en ondersteun opnieuw uitrollen.

**Praktijktest** — Importeer een draaiend Compose-project zonder onderbreking. Rol een wijziging uit en herstel de vorige configuratie.

### Fase 5 — Meldingen en onderhoud

- [ ] Controleer uptime, HTTP, TCP, DNS en de geldigheid van certificaten.
- [ ] Stel waarschuwingen in voor CPU, RAM en opslag en rapporteer beschikbare systeemupdates.
- [ ] Plan opdrachten en onderhoudsvensters.
- [ ] Verstuur meldingen via e-mail, ntfy en webhooks en maak een dagelijks gezondheidsoverzicht.
- [ ] Visualiseer afhankelijkheden en toon welke diensten geraakt worden door gepland onderhoud.

**Praktijktest** — Stop een testcontainer. Volg de melding naar de logs en de host, herstart de container en controleer de herstelmelding. Stop daarna LabPilot en controleer of de dienst blijft draaien.

## v0.4 — Meerdere locaties

### Fase 6 — Netwerk en externe servers

- [ ] Koppel bestaande VPS’en en groepeer machines per locatie met eigen toegangsrechten.
- [ ] Laat agents zelf verbinding maken met de beheeromgeving.
- [ ] Onderzoek WireGuard, Headscale en NetBird en implementeer een eerste koppeling.
- [ ] Integreer UniFi, ontdek netwerkapparaten en toon VLAN’s op een interactieve infrastructuurkaart.
- [ ] Ondersteun Wake-on-LAN op geschikte netwerken.

**Praktijktest** — Koppel een bestaande VPS zonder cloud-API. Controleer bij verbindingsverlies dat de lokale omgeving beheersbaar blijft.

## v0.5 — Applicatieplatform

### Fase 7 — Applicatiecatalogus

- [ ] Definieer een YAML-schema voor installatievorm, hardwarevereisten, opslag, poorten en instellingen.
- [ ] Genereer configuratieformulieren en filter hosts op geschiktheid.
- [ ] Ondersteun Docker Compose- en Proxmox LXC-templates.
- [ ] Importeer versies uit GitHub en configureerbare communityrepositories.
- [ ] Integreer een reverse proxy en bied updates aan.
- [ ] Simuleer een installatie en toon geplande wijzigingen vóór uitvoering.

**Praktijktest** — Laat de catalogus geschikte hosts voor Jellyfin tonen. Controleer dat simuleren geen containers of volumes aanmaakt.

### Fase 8 — Opslag en back-ups

- [ ] Registreer lokale en externe opslag en integreer Synology, NFS en SMB.
- [ ] Lees SMART-gegevens uit waar beschikbaar.
- [ ] Kies Restic of Borg en implementeer back-upschema’s en retentiebeleid.
- [ ] Ondersteun consistente databaseback-ups en een back-up van LabPilot zelf.
- [ ] Documenteer herstelprocedures en automatiseer hersteltests op een afzonderlijk doel.

**Praktijktest** — Herstel een applicatie met database en bestanden in een lege testomgeving. Controleer inhoud en werking zonder de bron te overschrijven.

## v0.6 — Fysieke servers installeren

### Fase 9 — Netwerkboot en automatische installatie

- [ ] Ondersteun PXE en iPXE en bewaar installatiebestanden lokaal.
- [ ] Start onbekende machines in een tijdelijke Linux-omgeving die hardware inventariseert en de schijven ongemoeid laat.
- [ ] Maak installatieprofielen voor Ubuntu Autoinstall, Debian en Proxmox Automated Installation.
- [ ] Vraag vóór het wissen expliciete toestemming voor de gekozen machine en schijf. Bind de eenmalige opdracht aan de schijfidentiteit.
- [ ] Registreer de agent na installatie en voorkom dat een volgende netwerkboot de installatie herhaalt.
- [ ] Ondersteun herstelmodus, herinstallatie en waar mogelijk Wake-on-LAN, IPMI en Redfish.

**Praktijktest** — Start een lege Proxmox-VM via PXE met twee virtuele schijven. Controleer dat alleen de goedgekeurde schijf verandert en dat opnieuw opstarten geen herinstallatie veroorzaakt.

## v0.7 — Hybride cloud

### Fase 10 — Cloudproviders en VPS-beheer

- [ ] Begin met Hetzner Cloud en importeer bestaande VPS’en via de provider-API.
- [ ] Beheer SSH-sleutels, cloud-init, snapshots en volumes.
- [ ] Toon kostenramingen en controleer maandbudgetten vóór het aanmaken van betaalde resources.
- [ ] Ondersteun aanmaken en verwijderen met expliciete goedkeuring, ook voor tijdelijke servers met vooraf gekozen vervaldatum.
- [ ] Rapporteer achtergebleven resources en breid de provider-interface uit met een tweede aanbieder.

**Praktijktest** — Gebruik een gesimuleerde provider. Blokkeer een te dure aanvraag, maak een tijdelijke VPS aan en controleer bij afloop of de cleanup gelukt is.

## v1.0 — Orchestratie

### Fase 11 — Automatische plaatsing en herstel

- [ ] Filter op locatie, privacy, opslag en vereiste hardware voordat geschikte hosts worden gerangschikt.
- [ ] Combineer historisch verbruik met CPU- en geheugenreserveringen en GPU-toewijzing.
- [ ] Vergelijk energieverbruik, lokale kosten en cloudkosten en voorspel capaciteitstekorten.
- [ ] Plan onderhoud en verplaatsingen met aandacht voor afhankelijkheden, data en herstelmogelijkheden.
- [ ] Vergelijk gewenste en werkelijke configuratie en herstel storingen binnen het ingestelde beleid.
- [ ] Toon een uitvoeringsplan met onderbouwing en vraag goedkeuring voor acties buiten het beleid.

**Praktijktest** — Vraag Immich aan met minimaal 6 GB RAM, gedeelde NAS-opslag, dagelijkse back-up en uitsluitend lokale uitvoering. Als geen lokale host voldoet, legt LabPilot uit wat ontbreekt en maakt het geen VPS aan.

## Voorgestelde architectuur

```mermaid
flowchart TD
    UI[Webinterface] --> API[REST API]
    CLI[CLI] --> API
    API --> Core[LabPilot Core]
    Core --> DB[SQLite]
    Core --> Jobs[Taakwachtrij]
    Core --> Monitoring[Monitoring]
    Core --> Planner[Planner]
    Planner --> Jobs
    Jobs --> Providers[Providers]
    Monitoring --> Providers
    Providers --> Agent[Rust-agent]
    Providers --> PVE[Proxmox VE]
    Providers --> Cloud[Cloudproviders]
    Providers --> Net[Netwerk en NAS]
    Agent --> OS[Besturingssysteem]
    Agent --> Docker[Docker]
```

### Datamodel

| Object | Betekenis |
| --- | --- |
| Site | Fysieke of externe locatie met eigen toegangsbeleid |
| Provider | Koppeling die infrastructuur kan inventariseren of beheren |
| Node | Fysieke machine, VM of VPS |
| Workload | Applicatie of dienst die op een node draait |
| Storage | Lokale of gedeelde opslaglocatie |
| Network | Netwerk, subnet of VLAN |
| Capability | Ondersteunde functie, zoals snapshots of GPU-toewijzing |
| Job | Opdracht met uitvoeringsstatus en resultaat |
| Secret | Versleuteld opgeslagen toegangsgegeven |

Een Proxmox-host is een node en kan via de Proxmox-provider VM’s aanbieden. Een VM kan op haar beurt Docker-workloads draaien. Door die relaties vast te leggen kan LabPilot vóór een herstart de gevolgen voor andere diensten tonen.

### Voorgestelde monorepo

| Pad | Verantwoordelijkheid |
| --- | --- |
| `crates/core/` | Datamodel, beleid en provider-interface |
| `crates/server/`, `crates/cli/`, `crates/agent/` | API, opdrachtregel en agent |
| `crates/database/`, `migrations/` | Opslag en schemawijzigingen |
| `crates/scheduler/`, `crates/monitoring/`, `crates/provisioning/` | Planning, metingen en installatie |
| `crates/providers/` | Integraties voor Proxmox, Docker, Synology, UniFi en Hetzner |
| `frontend/` | SvelteKit en TypeScript |
| `applications/`, `deployment/` | Applicatiecatalogus en installatie van LabPilot |
| `docs/`, `tests/`, `.github/` | Documentatie, tests en CI |

### Voorbeeld van een applicatiedefinitie

Dit schetsontwerp voor fase 7 onderscheidt vereiste opslag van optionele hardwareversnelling.

```yaml
name: Jellyfin
category: media
deployment:
  type: docker-compose
requirements:
  cpu: 2
  memory: 2GB
capabilities:
  optional:
    - hardware-transcoding
storage:
  - name: media
    type: shared
  - name: config
    type: persistent
ports:
  - 8096
```

## Werkwijze

Volg de regels voor kleine, zelfstandige issues in [AGENTS.md](AGENTS.md#kleine-zelfstandige-issues). Splits roadmapdoelen op in kleine, testbare implementatiestappen met expliciete afhankelijkheden. Streef naar 5–15 minuten agent-implementatietijd per issue, maximaal drie gelijktijdige niet-conflicterende implementaties en één logisch resultaat per PR. Grote doelen blijven open totdat alle deelstappen en tests gereed zijn.

Splits het werk per fase op in GitHub Issues met een testbaar resultaat. Volg de voortgang in GitHub Projects en houd pull requests klein genoeg voor afzonderlijke review. Gebruik gesimuleerde providers in CI en een aparte Proxmox-testomgeving voor integratietests. Taken voor Nachtwerk en ProPR kunnen dezelfde acceptatiecriteria gebruiken.
