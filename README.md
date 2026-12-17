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
