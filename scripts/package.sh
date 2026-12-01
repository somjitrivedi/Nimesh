#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
name="nimesh-${version}"
mkdir -p dist
rm -rf "dist/${name}"

cargo build --release --offline -p nimesh-cli
mkdir -p "dist/${name}/bin"
cp target/release/nimesh "dist/${name}/bin/"

tar --exclude=./target --exclude=./dist -cf - . | (mkdir -p "dist/${name}/source" && cd "dist/${name}/source" && tar -xf -)
tar -C dist -czf "dist/${name}-x86_64-linux.tar.gz" "${name}"
echo "dist/${name}-x86_64-linux.tar.gz"
