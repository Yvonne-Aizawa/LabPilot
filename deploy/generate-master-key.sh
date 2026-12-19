#!/bin/sh
set -eu
umask 077
cd -- "${1:?Geef de sleutelmap op}"
tmp=$(mktemp .master.key.XXXXXXXX)
trap 'rm -f -- "$tmp"' EXIT
openssl rand 32 > "$tmp"
size=$(wc -c < "$tmp")
if [ "$size" -ne 32 ]; then
    echo "Sleutelgeneratie mislukt: verwacht precies 32 bytes." >&2
    exit 1
fi
ln -T -- "$tmp" master.key
