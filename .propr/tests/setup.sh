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

# Bootstrap must preserve occupied destinations even without a usable rustup.
expect_bootstrap_conflict() {
    if PATH="$fixture/cargo/bin:$fixture/bin" CARGO_HOME=cargo bash .propr/setup.sh 2>error; then
        echo "Setup unexpectedly succeeded with existing $1" >&2
        exit 1
    fi
    grep -F -- "$1" error
}
printf '#!/bin/sh\nexit 42\n' > original-cargo
cp original-cargo cargo/bin/cargo
chmod +x cargo/bin/cargo
expect_bootstrap_conflict cargo/bin/cargo
cmp original-cargo cargo/bin/cargo
rm cargo/bin/cargo

ln -s missing cargo/bin/rustdoc
expect_bootstrap_conflict cargo/bin/rustdoc
[[ $(readlink cargo/bin/rustdoc) == missing ]]
rm cargo/bin/rustdoc

cp tools/rustup cargo/bin/rustup

for source in tools cargo/bin; do
    mkdir "$fixture/proxies-${source##*/}"
    proxies="$fixture/proxies-${source##*/}"
    search="$proxies:$fixture/bin"
    if [[ $source == tools ]]; then
        search="$search:tools"
    fi
    PATH="$search" CARGO_HOME=cargo bash .propr/setup.sh
    for tool in rustc cargo rustfmt cargo-fmt clippy-driver cargo-clippy; do
        [[ $(readlink "$proxies/$tool") == /* && $proxies/$tool -ef $source/rustup ]]
    done
    (cd bin && PATH="$search" bash -ec 'rustup --version && cargo --version && rustc --version')
done

# A later absolute proxy must stay ahead of directory-local competitors after cd.
published=(rustup rustc cargo rustfmt cargo-fmt clippy-driver cargo-clippy)
mv tools proxy-source
mkdir -p managed other/tools
for tool in "${published[@]}"; do
    ln proxy-source/rustup "managed/$tool"
    cp original-cargo "other/$tool"
    chmod +x "other/$tool"
    cp original-cargo "other/tools/$tool"
    chmod +x "other/tools/$tool"
done
for entry in tools ''; do
    proxies="$fixture/early-${entry:-empty}"
    mkdir "$proxies"
    search="$proxies:$entry:$fixture/managed:$fixture/bin"
    PATH="$search" CARGO_HOME=cargo bash .propr/setup.sh
    (cd other && PATH="$search" bash -ec '
        for tool do
            [[ $(type -P "$tool") -ef ../managed/rustup ]]
            "$tool" --version
        done
    ' bash "${published[@]}")
    if PATH="$entry:$fixture/managed:$fixture/bin" CARGO_HOME=cargo bash .propr/setup.sh 2>error; then
        echo "Setup unexpectedly accepted a leading directory-dependent PATH entry" >&2
        exit 1
    fi
    grep -F 'Geen vrije plek voor rustup' error
done

mkdir unused
PATH="$fixture/unused:$fixture/managed:tools:$fixture/bin" CARGO_HOME=cargo bash .propr/setup.sh
for tool in "${published[@]}"; do
    [[ ! -L unused/$tool ]]
done
