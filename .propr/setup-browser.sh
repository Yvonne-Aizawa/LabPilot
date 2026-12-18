#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../frontend"
npm ci --engine-strict
pw=./node_modules/.bin/playwright
"$pw" install --only-shell chromium

# Use the same library path as the test runner, including in a fresh shell.
multiarch=$(dpkg-architecture -qDEB_HOST_MULTIARCH)
runtime="$PWD/.propr-chromium"
export LD_LIBRARY_PATH="$runtime/usr/lib/$multiarch:$runtime/lib/$multiarch${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
probe() {
    node --input-type=module -e 'import { chromium } from "@playwright/test"; const browser = await chromium.launch(); await browser.close();'
}
if probe; then
    exit 0
fi

# The Debian ProPR image runs as node. Resolve package dependencies against
# the image's dpkg database and unpack signed-repository packages privately.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/lists/partial" "$tmp/archives/partial"
apt=(apt-get -o Debug::NoLocking=true -o "Dir::State::lists=$tmp/lists" -o "Dir::Cache::archives=$tmp/archives"
    -o Dir::Etc::sourcelist=/etc/apt/sources.list.d/debian.sources
    -o Dir::Etc::sourceparts=- -o APT::Update::Error-Mode=any)
"${apt[@]}" update
"${apt[@]}" install --download-only --no-install-recommends -y \
    libglib2.0-0 libnspr4 libnss3 libatk1.0-0 libatk-bridge2.0-0 libdbus-1-3 \
    libx11-6 libxcomposite1 libxdamage1 libxext6 libxfixes3 libxrandr2 libgbm1 \
    libxcb1 libxkbcommon0 libasound2 libatspi2.0-0
for package in "$tmp"/archives/*.deb; do
    dpkg-deb -x "$package" "$runtime"
done
probe
