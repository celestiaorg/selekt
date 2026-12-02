#!/bin/sh
# The app version lives only in src-tauri/Cargo.toml; tauri.conf.json has none,
# so the bundles, Info.plist and the About panel all read it from there.
#   scripts/version.sh         print it
#   scripts/version.sh X.Y.Z   set it (and Cargo.lock)
set -eu
cd "$(dirname "$0")/../src-tauri"
case "${1:-}" in
  "") sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 ;;
  [0-9]*.[0-9]*.[0-9]*)
    sed -i.bak '1,/^version = /s/^version = ".*"/version = "'"$1"'"/' Cargo.toml
    sed -i.bak '/^name = "selekt"$/{n;s/^version = ".*"/version = "'"$1"'"/;}' Cargo.lock
    rm Cargo.toml.bak Cargo.lock.bak ;;
  *) echo "usage: $0 [X.Y.Z]" >&2; exit 2 ;;
esac
