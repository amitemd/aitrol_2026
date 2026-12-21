#!/usr/bin/env bash
set -euo pipefail

proyecto=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
export PATH="$HOME/.cargo/bin:$PATH"
cache=${CACHE_DIRECTORY:?Ejecuta este script mediante aitrol-rust-actualizar.service}
exec 9<>"$cache/actualizacion.lock"
flock -x -w 15 9
opciones=()
if [[ -n ${AITROL_RUST_FEATURES:-} ]]; then
    opciones+=(--features "$AITROL_RUST_FEATURES")
fi
cargo build --locked --release --manifest-path "$proyecto/rust/Cargo.toml" --bin aitrol --target-dir "$cache" "${opciones[@]}"
AITROL_PROJECT_ROOT="$proyecto" "$cache/release/aitrol" esquema-postgresql --aplicar
