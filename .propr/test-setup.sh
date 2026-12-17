#!/usr/bin/env bash
set -euo pipefail

repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Keep all tools outside the inherited PATH; simulate an existing Rustup
# installation in the user's Cargo directory without requiring network access.
export CARGO_HOME="$tmp/cargo home"
export PATH=/usr/bin:/bin
mkdir -p "$CARGO_HOME/bin"
export RUSTUP_TEST_LOG="$tmp/rustup.log"
export EXPECTED_CHANNEL
EXPECTED_CHANNEL=$(sed -n 's/^channel = "\([^"]*\)"$/\1/p' "$repo_root/rust-toolchain.toml")

cat > "$CARGO_HOME/bin/rustup" <<'MOCK'
#!/bin/bash
set -euo pipefail
printf '%s\n' "$*" >> "$RUSTUP_TEST_LOG"
case "$1" in
    toolchain)
        [[ $2 == install && $3 == "$EXPECTED_CHANNEL" ]]
        ;;
    run)
        [[ $2 == "$EXPECTED_CHANNEL" ]]
        shift 2
        if [[ $1 == rustc ]]; then
            echo "rustc $EXPECTED_CHANNEL (mock)"
        elif [[ $1 == cargo ]]; then
            shift
            case "$1" in
                --version|fmt|clippy) echo "mock cargo $*" ;;
                test) exit 42 ;;
                *) [[ $# == 3 && $1 == run && $2 == -- && $3 == 'argument with spaces' ]] ;;
            esac
        else
            exit 1
        fi
        ;;
    *) exit 1 ;;
esac
MOCK
chmod +x "$CARGO_HOME/bin/rustup"

cd "$repo_root"
bash .propr/setup.sh
# A new shell must not depend on PATH mutations from the setup hook.
bash .propr/cargo.sh run -- 'argument with spaces'
if bash .propr/cargo.sh test --workspace --locked; then
    echo "De wrapper maskeerde een Cargo-fout." >&2
    exit 1
else
    [[ $? == 42 ]]
fi
grep -Fx "toolchain install $EXPECTED_CHANNEL --no-self-update --profile minimal --component rustfmt --component clippy" "$RUSTUP_TEST_LOG"
echo "Rust-setup en Cargo-wrapper: regressietest geslaagd."
