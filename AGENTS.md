# LabPilot — agentinstructies

## Rust-toolchain

Gebruik vanuit de repositoryhoofdmap de toolchain uit `rust-toolchain.toml`, met het bestaande `Cargo.lock`.
ProPR voert `bash .propr/setup.sh` vóór de agent uit. De setup installeert Rust in de eigen Cargo/Rustup-map; die map hoeft niet op het overgeërfde PATH te staan.

Gebruik daarom `bash .propr/cargo.sh` in plaats van een losse `cargo`-opdracht, ook voor opdrachten uit GitHub-issues. Argumenten blijven hetzelfde. Bijvoorbeeld:

```bash
bash .propr/cargo.sh metadata --format-version 1 --no-deps --locked
bash .propr/cargo.sh build --locked -p labpilot-core
bash .propr/cargo.sh fmt --all -- --check
bash .propr/cargo.sh build --workspace --locked
bash .propr/cargo.sh clippy --workspace --all-targets --locked -- -D warnings
bash .propr/cargo.sh test --workspace --locked
bash .propr/cargo.sh run --locked -p labpilot-server -- --version
```

Pas de vastgelegde toolchain of het lockbestand niet enkel aan om een omgevingsprobleem op te lossen. Maak geen symlinks naar systeempaden en gebruik geen sudo voor de setup.

## Roadmap bijhouden

Controleer bij elke taak welke punten in `ROADMAP.md` door de wijziging worden geraakt. Controleer vóór het openen of bijwerken van de pull request ook of de checklist voor de betreffende fase nog klopt.

- Rondt de PR een roadmaptaak volledig af? Vink die taak in dezelfde PR af met `[x]` zodra de implementatie en bijbehorende tests klaar zijn en de controles slagen. Zo komt het vinkje tegelijk met de implementatie en de tests op `main`.
- Is een taak al afgerond maar staat die nog open? Verifieer op `main` dat de implementatie en tests zijn samengevoegd en werk het vinkje in deze PR bij.
- Laat gedeeltelijk uitgevoerde of onvoldoende geteste taken open. Vermeld in de PR wat er nog ontbreekt. Als de checklist al klopt, laat `ROADMAP.md` ongewijzigd.

## Frontendvalidatie

Voer bij frontendwijzigingen vanuit `frontend/` achtereenvolgens `npm ci --engine-strict`, `npm run check`, `npm test`, `npm run test:browser` en `npm run build` uit. Een PR is pas gereed wanneer alle controles slagen. De ProPR-hook installeert Chromium via `.propr/setup-browser.sh`.
