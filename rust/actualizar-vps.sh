#!/usr/bin/env bash
set -euo pipefail

proyecto=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
export PATH="$HOME/.cargo/bin:$PATH"
cache=${CACHE_DIRECTORY:?Ejecuta este script mediante aitrol-rust-actualizar.service}
cargo build --locked --release --manifest-path "$proyecto/rust/Cargo.toml" --bin aitrol --target-dir "$cache"
