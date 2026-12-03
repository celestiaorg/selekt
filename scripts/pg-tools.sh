#!/bin/bash
# Fetches portable PostgreSQL client tools (github.com/theseus-rs/postgresql-binaries)
# into src-tauri/pg-tools as universal macOS sidecars for tauri.pg-tools.conf.json:
#   scripts/pg-tools.sh && pnpm tauri build --target universal-apple-darwin --config src-tauri/tauri.pg-tools.conf.json
# Without a Developer ID identity, also pass --config '{"bundle":{"macOS":{"hardenedRuntime":false}}}':
# under the hardened runtime, ad-hoc signed tools can't load their bundled libraries.
# The binaries move to Contents/MacOS and their libraries to Contents/Frameworks.
# The builds require macOS 15; on older systems the app falls back to a local install.
set -euo pipefail
VERSION=19.0.0
SHA_aarch64=3165a453906bb345f54e189f65db828a76d60e7696191afd26fca6dc73ba51a4
SHA_x86_64=f255a9c1a3489b4125794c7d2221ff6d82466d5da24876a3a9655c5a596e2efd
BINS=(pg_dump pg_restore psql)
LIBS=(libpq.5 libssl.3 libcrypto.3 libzstd.1 liblz4.1 libreadline.8)
NOTICES=(COPYRIGHT LICENSE dependency-notices/openssl@3 dependency-notices/zstd dependency-notices/lz4 dependency-notices/readline)

cd "$(dirname "$0")/../src-tauri"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

for arch in aarch64 x86_64; do
  name=postgresql-$VERSION-$arch-apple-darwin
  curl -fsSL -o "$tmp/$arch.tar.gz" "https://github.com/theseus-rs/postgresql-binaries/releases/download/$VERSION/$name.tar.gz"
  sha=SHA_$arch
  echo "${!sha}  $tmp/$arch.tar.gz" | shasum -a 256 -c -
  mkdir "$tmp/$arch"
  tar -xzf "$tmp/$arch.tar.gz" -C "$tmp/$arch" --strip-components 1
  for b in "${BINS[@]}"; do
    for l in "${LIBS[@]}"; do
      install_name_tool -change "@loader_path/../lib/$l.dylib" "@loader_path/../Frameworks/$l.dylib" "$tmp/$arch/bin/$b" 2>/dev/null
    done
  done
done

rm -rf pg-tools
mkdir -p pg-tools/lib pg-tools/licenses
for b in "${BINS[@]}"; do
  lipo -create "$tmp"/{aarch64,x86_64}/bin/"$b" -output "pg-tools/$b-universal-apple-darwin"
  # tauri-build checks for these while compiling each half of the universal app.
  for arch in aarch64 x86_64; do cp "$tmp/$arch/bin/$b" "pg-tools/$b-$arch-apple-darwin"; done
done
for l in "${LIBS[@]}"; do
  lipo -create "$tmp"/{aarch64,x86_64}/lib/"$l.dylib" -output "pg-tools/lib/$l.dylib"
done
for n in "${NOTICES[@]}"; do
  cp -R "$tmp/aarch64/$n" pg-tools/licenses/
done
# GPLv3 §6(d): directions to the source of the bundled GNU Readline (and PostgreSQL), shipped beside it.
cat > pg-tools/licenses/SOURCES.txt <<EOF
The bundled pg_dump, pg_restore and psql are PostgreSQL $VERSION client tools, built by
https://github.com/theseus-rs/postgresql-binaries (release $VERSION).

psql links GNU Readline 8.3 (libreadline.8.dylib, GPLv3; see readline/0-COPYING).
Corresponding source:
  https://ftp.gnu.org/gnu/readline/readline-8.3.tar.gz
  https://ftp.gnu.org/gnu/readline/readline-8.3-patches/
  Build recipe: https://github.com/Homebrew/homebrew-core/blob/HEAD/Formula/r/readline.rb

PostgreSQL source: https://ftp.postgresql.org/pub/source/v${VERSION%.0}/
EOF
# install_name_tool and lipo drop the signatures; Tauri re-signs with the release identity.
codesign -f -s - pg-tools/*-apple-darwin pg-tools/lib/*.dylib
