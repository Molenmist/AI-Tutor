#!/usr/bin/env bash
# Builds the app (Linux/macOS). Needs rustup. Does not download models.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v cargo >/dev/null || { echo "Install Rust first: https://rustup.rs"; exit 1; }
rustup target add wasm32-unknown-unknown
command -v trunk >/dev/null || cargo install trunk --locked
(cd apps/frontend && trunk build --release)
cargo build --release -p api
echo "Built. Start with: ./target/release/api"
