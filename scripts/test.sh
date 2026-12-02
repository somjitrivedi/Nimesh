#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --workspace --offline
./target/debug/nimesh doctor
cargo test --workspace --offline "$@"
