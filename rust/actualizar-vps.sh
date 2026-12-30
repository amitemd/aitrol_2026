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

cliente="$proyecto/resources/js/inertia"
publico="$proyecto/public"
preparar_inertia() {
    if [[ ! -f "$publico/inertia-formularios.js" ]] &&
        ! grep -Eq '^[[:space:]]*INERTIA_ENABLED[[:space:]]*=[[:space:]]*"?true"?([[:space:]]|$)' "$proyecto/.env"; then
        return
    fi
    fuentes=$(cd "$cliente" && find . -name node_modules -prune -o -type f -print0 |
        LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum)
    if [[ -f "$cache/inertia.fuentes" && "$(<"$cache/inertia.fuentes")" == "$fuentes" ]] &&
        (cd "$publico" && sha256sum --check --status "$cache/inertia.publicado"); then
        return
    fi
    command -v npm >/dev/null || { echo 'Falta npm en el PATH del servicio de actualización.' >&2; exit 1; }
    dependencias=$(cd "$cliente" && sha256sum package.json package-lock.json)
    if [[ ! -x "$cliente/node_modules/.bin/vite" || ! -x "$cliente/node_modules/.bin/vue-tsc" ||
        ! -f "$cache/inertia.dependencias" || "$(<"$cache/inertia.dependencias")" != "$dependencias" ]]; then
        npm --prefix "$cliente" ci --include=dev --prefer-offline --no-audit --no-fund
        printf '%s\n' "$dependencias" > "$cache/inertia.dependencias"
    fi
    salida=$(mktemp -d "$cache/inertia.XXXXXXXX")
    trap 'rm -rf -- "$salida"; if [[ -n ${temporal:-} ]]; then rm -f -- "$temporal"; fi' EXIT
    npm --prefix "$cliente" run build -- --outDir "$salida"
    node "$cliente/verificar.mjs" "$salida"
    (cd "$salida" && sha256sum inertia-chunk-*.js inertia-formularios.js) > "$salida/manifest"
}

salida=''
temporal=''
preparar_inertia
AITROL_PROJECT_ROOT="$proyecto" "$cache/release/aitrol" esquema-postgresql --aplicar

if [[ -n "$salida" ]]; then
    # Las pestañas abiertas siguen usando los módulos anteriores hasta que se recarguen.
    for archivo in "$salida"/inertia-chunk-*.js "$salida/inertia-formularios.js"; do
        destino="$publico/${archivo##*/}"
        if cmp -s -- "$archivo" "$destino"; then continue; fi
        temporal=$(mktemp "$publico/.inertia.XXXXXXXX")
        install -m 0644 -- "$archivo" "$temporal"
        mv -fT -- "$temporal" "$destino"
    done
    (cd "$publico" && sha256sum --check --status "$salida/manifest")
    mv -fT -- "$salida/manifest" "$cache/inertia.publicado"
    printf '%s\n' "$fuentes" > "$cache/inertia.fuentes"
    echo 'Inertia actualizado.'
fi
