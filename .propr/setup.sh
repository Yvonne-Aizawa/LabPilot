#!/usr/bin/env bash
set -euo pipefail
trap 'echo "Rust-setup mislukt op regel $LINENO: $BASH_COMMAND" >&2' ERR

cd "$(dirname "$0")/.."
cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
rustup=$(type -P rustup || true)
if [[ -z $rustup ]]; then
    rustup="$cargo_bin/rustup"
    if [[ ! -x $rustup ]]; then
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
IFS=: read -ra directories <<< "$PATH"
absolute_path=
for directory in "${directories[@]}"; do
    if [[ $directory == /* ]]; then
        absolute_path="${absolute_path:+$absolute_path:}$directory"
    fi
done
for tool in rustup rustc cargo rustfmt cargo-fmt clippy-driver cargo-clippy; do
    existing=$(type -P "$tool" || true)
    if [[ $existing == /* && $existing -ef $rustup ]]; then
        continue
    fi
    for directory in "${directories[@]}"; do
        if [[ -n $existing && $existing == "$directory/$tool" && ! $existing -ef $rustup ]]; then
            break
        fi
        if [[ $directory == /* && -d $directory && -w $directory && -x $directory &&
              ! -e $directory/$tool && ! -L $directory/$tool ]]; then
            ln -s "$rustup" "$directory/$tool"
            break
        fi
    done
    if [[ -z $absolute_path || ! $(PATH="$absolute_path" type -P "$tool") -ef $rustup ||
          ! $(type -P "$tool") -ef $rustup ]]; then
        echo "Geen vrije plek voor $tool op PATH vóór een eventuele bestaande tool." >&2
        exit 1
    fi
done

version=$(rustc --version)
if [[ $version != "rustc $channel "* ]]; then
    echo "Verwacht Rust $channel, gevonden: $version. Controleer rustup-overrides." >&2
    exit 1
fi
echo "$version"
cargo --version
cargo fmt --version
cargo clippy --version
