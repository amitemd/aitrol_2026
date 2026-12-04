#!/usr/bin/env bash
set -euo pipefail

proyecto=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
servicio=aitrol-rust.service
orden=$(systemctl show --property=ExecStart --value "$servicio")
if [[ ! "$orden" =~ ^\{\ path=([^[:space:]\;]+)\ \; ]]; then
    printf 'No se pudo identificar ExecStart de %s.\n' "$servicio" >&2
    exit 1
fi
ejecutable=${BASH_REMATCH[1]}
if [[ ! "$ejecutable" =~ ^/.*/aitrol(-rust)?$ || ! -x "$ejecutable" ]]; then
    printf '%s debe ejecutar directamente un binario aitrol existente. ExecStart usa %s.\n' "$servicio" "$ejecutable" >&2
    exit 1
fi
ejecutable=$(realpath -e -- "$ejecutable")
perfil=(--release)
salida=release
if [[ "$ejecutable" == */debug/* ]]; then
    perfil=()
    salida=debug
fi
directorio=$(dirname -- "$ejecutable")
if [[ ! -w "$directorio" ]]; then
    printf 'El usuario de compilación necesita escribir en %s.\n' "$directorio" >&2
    exit 1
fi

export PATH="$HOME/.cargo/bin:$PATH"
cache=${CACHE_DIRECTORY:?Ejecuta este script mediante aitrol-rust-actualizar.service}
ejecucion=${RUNTIME_DIRECTORY:?Ejecuta este script mediante aitrol-rust-actualizar.service}
cargo build --locked "${perfil[@]}" --manifest-path "$proyecto/rust/Cargo.toml" --bin aitrol --target-dir "$cache"

compilado="$cache/$salida/aitrol"
if ! cmp -s -- "$compilado" "$ejecutable"; then
    temporal=$(mktemp "$directorio/.aitrol-actualizar.XXXXXXXX")
    trap 'rm -f -- "$temporal"' EXIT
    cat -- "$compilado" > "$temporal"
    chgrp --reference="$ejecutable" -- "$temporal"
    chmod --reference="$ejecutable" -- "$temporal"
    mv -fT -- "$temporal" "$ejecutable"
    printf 'Binario actualizado en %s.\n' "$ejecutable"
fi

ln -sfn -- "$ejecutable" "$ejecucion/binario"
