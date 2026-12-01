#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --workspace --offline
./target/debug/nimesh doctor || echo "note: KVM tests will be skipped on this host"
cargo test --workspace --offline "$@"
