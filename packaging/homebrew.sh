#!/bin/sh
# Build a self-contained Apple Silicon tap, or use an HTTPS release directory.
set -eu
cd "$(dirname "$0")/.."
if [ "$(uname -sm)" != "Darwin arm64" ]; then
  echo "Build on an Apple Silicon Mac." >&2
  exit 1
fi
# Keep local source paths and account names out of panic locations.
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
cargo build --locked --release --target-dir target --target aarch64-apple-darwin
binary=target/aarch64-apple-darwin/release/botmon
codesign --verify "$binary"
version=$("$binary" --version | cut -d' ' -f2)
file="botmon-$version-aarch64-apple-darwin.tar.gz"
out=target/homebrew-botmon
mkdir -p "$out/Formula"
COPYFILE_DISABLE=1 tar --uid 0 --gid 0 --uname root --gname wheel -czf "$out/$file" -C "$(dirname "$binary")" botmon
sha=$(shasum -a 256 "$out/$file" | cut -d' ' -f1)
case "${1-}" in
  "") url='file://#{__dir__}/../'"$file" ;;
  --release) url="https://github.com/blasterpal/botmon/releases/download/v$version/$file" ;;
  *) echo "Usage: packaging/homebrew.sh [--release]" >&2; exit 1 ;;
esac
sed -e "s|@URL@|$url|" -e "s/@VERSION@/$version/" -e "s/@SHA256@/$sha/" \
  packaging/botmon.rb.in > "$out/Formula/botmon.rb"
printf 'Formula: %s/Formula/botmon.rb\nArchive: %s/%s\nSHA-256: %s\n' "$out" "$out" "$file" "$sha"
