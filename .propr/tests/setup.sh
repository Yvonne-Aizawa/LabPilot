#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."
fixture=$(mktemp -d "$PWD/.setup-test.XXXXXX")
trap 'rm -rf "$fixture"' EXIT
mkdir -p "$fixture"/{.propr,bin,tools,cargo/bin}
cp .propr/setup.sh "$fixture/.propr/"
cd "$fixture"
echo 'channel = "1.80.0"' > rust-toolchain.toml

# Isolate discovery from the host Rust installation.
for command in bash dirname sed ln; do
    ln -s "$(type -P "$command")" "bin/$command"
done
cat > tools/rustup <<'PROXY'
#!/bin/bash
set -eu
case ${0##*/} in
    rustup) [[ "$*" == "--version" || "$*" == "toolchain install 1.80.0 --no-self-update --profile minimal --component rustfmt --component clippy" ]] ;;
    rustc) echo 'rustc 1.80.0 (fixture)' ;;
    cargo) exit 0 ;;
esac
PROXY
chmod +x tools/rustup
ln -s rustup tools/cargo
cp tools/rustup cargo/bin/rustup

for source in tools tools-first cargo/bin; do
    mkdir "$fixture/proxies-${source##*/}"
    proxies="$fixture/proxies-${source##*/}"
    search="$proxies:$fixture/bin"
    if [[ $source == tools-first ]]; then
        source=tools
        search="tools:$search"
    elif [[ $source == tools ]]; then
        search="$search:tools"
    fi
    PATH="$search" CARGO_HOME=cargo bash .propr/setup.sh
    for tool in rustc cargo rustfmt cargo-fmt clippy-driver cargo-clippy; do
        [[ $(readlink "$proxies/$tool") == /* && $proxies/$tool -ef $source/rustup ]]
    done
    (cd bin && PATH="$search" bash -ec 'rustup --version && cargo --version && rustc --version')
done
