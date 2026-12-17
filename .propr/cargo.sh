#!/usr/bin/env bash
set -euo pipefail

# Keep the caller's working directory and resolve the pinned toolchain from
# the repository, even when Cargo is invoked by a separate workflow shell.
repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
channel=$(sed -n 's/^channel = "\([^"]*\)"$/\1/p' "$repo_root/rust-toolchain.toml")
if [[ -z $channel ]]; then
    echo "Geen Rust-toolchain gevonden in rust-toolchain.toml." >&2
    exit 1
fi

rustup="${CARGO_HOME:-$HOME/.cargo}/bin/rustup"
if [[ ! -x $rustup ]]; then
    rustup=$(type -P rustup || true)
fi
if [[ -z $rustup || ! -x $rustup ]]; then
    echo "Rustup ontbreekt. Voer eerst bash .propr/setup.sh uit." >&2
    exit 1
fi

exec "$rustup" run "$channel" cargo "$@"
