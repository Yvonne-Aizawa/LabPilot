#!/usr/bin/env bash
set -euo pipefail
trap 'echo "Rust-setup mislukt op regel $LINENO: $BASH_COMMAND" >&2' ERR

cd "$(dirname "$0")/.."
cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
rustup="$cargo_bin/rustup"
if [[ ! -x $rustup ]]; then
    existing_rustup=$(type -P rustup || true)
    if [[ -n $existing_rustup ]]; then
        rustup="$existing_rustup"
    else
        # rustup-init installs rustup itself and the proxies in TOOLS and DUP_TOOLS.
        for tool in rustup rustc rustdoc cargo rust-lldb rust-gdb rust-gdbgui rls \
                    cargo-clippy clippy-driver cargo-miri rust-analyzer rustfmt cargo-fmt; do
            if [[ -e $cargo_bin/$tool || -L $cargo_bin/$tool ]]; then
                echo "Rustup-installatie afgebroken: $cargo_bin/$tool bestaat al." >&2
                exit 1
            fi
        done
        installer=$(mktemp)
        trap 'rm -f "$installer"' EXIT
        curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o "$installer"
        sh "$installer" -y --no-modify-path --default-toolchain none
    fi
fi

if [[ $rustup != /* ]]; then
    rustup="$PWD/$rustup"
fi

channel=$(sed -n 's/^channel = "\([^"]*\)"$/\1/p' rust-toolchain.toml)
"$rustup" toolchain install "$channel" --no-self-update --profile minimal --component rustfmt --component clippy
# Rustup run selects the pinned toolchain and supplies its bin directory to
# the command without relying on a writable directory on the inherited PATH.
version=$("$rustup" run "$channel" rustc --version)
if [[ $version != "rustc $channel "* ]]; then
    echo "Verwacht Rust $channel, gevonden: $version. Controleer de toolchain-installatie." >&2
    exit 1
fi
echo "$version"
bash .propr/cargo.sh --version
bash .propr/cargo.sh fmt --version
bash .propr/cargo.sh clippy --version
