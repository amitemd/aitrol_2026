#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/sbin:/usr/bin

servicio=aitrol-rust.service
orden=$(systemctl show --property=ExecStart --value "$servicio")
if [[ ! "$orden" =~ ^\{\ path=([^[:space:]\;]+)\ \; ]]; then
    printf 'No se pudo identificar ExecStart de %s.\n' "$servicio" >&2
    exit 1
fi
ejecutable=$(realpath -e -- "${BASH_REMATCH[1]}")
case "$ejecutable" in
    /usr/local/bin/aitrol|/usr/local/bin/aitrol-rust) ;;
    *)
        printf 'El publicador esperaba el binario de Aitrol en /usr/local/bin. Encontró %s.\n' "$ejecutable" >&2
        exit 1
        ;;
esac
if [[ ! -f "$ejecutable" || ! -x "$ejecutable" || -u "$ejecutable" || -g "$ejecutable" ]]; then
    printf 'El binario de Aitrol debe ser un archivo ejecutable ordinario.\n' >&2
    exit 1
fi

pid=$(systemctl show --property=MainPID --value "$servicio")
if [[ "$pid" == 0 ]]; then
    exit 0
fi
usuario=$(systemctl show --property=User --value "$servicio")
uid=$(awk '$1 == "Uid:" {print $3}' "/proc/$pid/status")
if [[ -z "$usuario" || "$uid" == 0 || "$uid" != "$(id -u -- "$usuario")" ]]; then
    printf '%s debe ejecutarse con un usuario de servicio sin privilegios de root.\n' "$servicio" >&2
    exit 1
fi

compilado=/var/cache/aitrol-rust-actualizar/release/aitrol
# Abre el archivo compilado con el mismo usuario que lo generó.
if ! runuser -u administrador -- cmp -s -- "$compilado" "$ejecutable"; then
    temporal=$(mktemp /usr/local/bin/.aitrol-actualizar.XXXXXXXX)
    trap 'rm -f -- "$temporal"' EXIT
    runuser -u administrador -- cat -- "$compilado" > "$temporal"
    test -s "$temporal"
    chown --reference="$ejecutable" -- "$temporal"
    chmod --reference="$ejecutable" -- "$temporal"
    if command -v selinuxenabled >/dev/null && selinuxenabled; then
        chcon --reference="$ejecutable" -- "$temporal"
    fi
    mv -fT -- "$temporal" "$ejecutable"
    printf 'Binario publicado en %s.\n' "$ejecutable"
fi

if [[ ! "/proc/$pid/exe" -ef "$ejecutable" ]]; then
    systemctl try-restart "$servicio"
fi

# El trabajador duradero también debe cambiar al nuevo binario publicado.
if systemctl is-active --quiet aitrol-importaciones.service; then
    pid_importaciones=$(systemctl show --property=MainPID --value aitrol-importaciones.service)
    if [[ "$pid_importaciones" =~ ^[1-9][0-9]*$ && ! "/proc/$pid_importaciones/exe" -ef "$ejecutable" ]]; then
        systemctl try-restart aitrol-importaciones.service
    fi
fi
