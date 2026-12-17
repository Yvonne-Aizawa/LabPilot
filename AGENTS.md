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
