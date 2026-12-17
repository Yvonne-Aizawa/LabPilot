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

## Lokaal ontwikkelen

De Cargo-workspace bevat drie crates. In `crates/core` staat de gedeelde domeinlogica, in `crates/providers` komen de concrete koppelingen met beheerde systemen en `crates/server` bevat het uitvoerbare programma. De kern kan zelfstandig worden gebouwd en getest.

De versie en onderdelen staan in `rust-toolchain.toml`. Voer op Linux vanuit de hoofdmap de setup uit als gewone gebruiker. Hiervoor zijn Bash en curl nodig, plus een schrijfbare Rustup/Cargo-installatiemap. Er is geen schrijfbare map op het bestaande PATH nodig. Voor de eerste installatie is uitgaand HTTPS-verkeer naar `sh.rustup.rs` en `static.rust-lang.org` nodig. De Cargo-wrapper gebruikt altijd de vastgelegde toolchain, onafhankelijk van een lokale override.

```sh
bash .propr/setup.sh
bash .propr/cargo.sh --version
```

Voer de volgende opdrachten uit vanuit de hoofdmap. Ze werken zonder homelab of inloggegevens.

```sh
bash .propr/cargo.sh fmt --all -- --check
bash .propr/cargo.sh build --workspace --locked
bash .propr/cargo.sh clippy --workspace --all-targets --locked -- -D warnings
bash .propr/cargo.sh test --workspace --locked
bash .propr/cargo.sh run --locked -p labpilot-server -- --version
```

De laatste opdracht start de server, toont de pakketnaam en versie en sluit direct af.

## Testen in ProPR

Voor implementaties en PR-vervolgopdrachten voert ProPR de setup uit vóór de agent start. Een installatiefout stopt de taak. Gebruik in niet-interactieve agent-shells `bash .propr/cargo.sh` in plaats van `cargo` om de juiste toolchain te gebruiken. De wrapper werkt ook wanneer Cargo niet op het overgeërfde PATH staat. Na afloop voert ProPR de vier controles voor opmaak, compilatie, Clippy en tests afzonderlijk uit. ProPR leest `.propr/workflow.yml` van de basisbranch. Controleer bij de eerste nieuwe taak na de merge de toolchain in het hooklog en de vier validatieresultaten in het taakoverzicht.

De setup en wrapper kunnen zonder Rust-download worden gecontroleerd met `bash .propr/test-setup.sh`. Deze regressietest simuleert Rustup buiten PATH en controleert argument- en foutdoorgifte.
