#!/usr/bin/env bash
# Builds cruisectl as it is released for one system, and packs it with its licenses into
# target/release-files. The system has to be the one that this runs on.
set -euo pipefail

target=${1:-}
[ -n "$target" ] || { echo "Say for which system, such as: scripts/package.sh x86_64-unknown-linux-gnu" >&2; exit 1; }
cd "$(dirname "$0")/.."
name=cruisectl-$target
files=target/release-files

cargo build --release --locked --package cruisectl --target "$target"
rm -rf "${files:?}/$name"
mkdir -p "$files/$name"
cp "target/$target/release/cruisectl" LICENSE "$files/$name"
scripts/licenses.sh "$target" >"$files/$name/THIRD-PARTY-LICENSES.txt"
# Without this, the tar of macOS adds files of its own.
COPYFILE_DISABLE=1 tar -C "$files" -czf "$files/$name.tar.gz" "$name"
rm -r "${files:?}/$name"
cp scripts/install.sh "$files"
cd "$files"
if command -v sha256sum >/dev/null; then sha256sum ./*.tar.gz; else shasum -a 256 ./*.tar.gz; fi |
    sed 's/  \.\//  /' >SHA256SUMS
echo "$files/$name.tar.gz"
