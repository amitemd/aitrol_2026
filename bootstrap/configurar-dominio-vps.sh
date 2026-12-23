#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/sbin:/usr/bin

if [[ $EUID != 0 || $# != 2 ]]; then
    printf 'Uso: sudo bash bootstrap/configurar-dominio-vps.sh DOMINIO_HTTPS ORIGEN_TAILSCALE\n' >&2
    exit 1
fi

dominio=$1
alterno=$2
if [[ ! "$dominio" =~ ^[a-zA-Z0-9][a-zA-Z0-9.-]*\.[a-zA-Z0-9-]+$ ||
      ! "$alterno" =~ ^https?://[a-zA-Z0-9.-]+(:[0-9]+)?$ ]]; then
    printf 'Indica un dominio y un origen HTTP o HTTPS sin rutas.\n' >&2
    exit 1
fi
host_alterno=${alterno#*://}
if [[ "${host_alterno,,}" == "${dominio,,}" ]]; then
    printf 'Los dos accesos deben tener hosts diferentes.\n' >&2
    exit 1
fi

proyecto=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
if ! grep -q AITROL_ADDITIONAL_ORIGINS "$proyecto/rust/src/nativo.rs"; then
    printf 'Actualiza primero el código de Aitrol.\n' >&2
    exit 1
fi
if ! systemctl is-active --quiet aitrol-rust.service || ! systemctl is-active --quiet httpd.service; then
    printf 'Los servicios aitrol-rust y httpd deben estar activos.\n' >&2
    exit 1
fi
systemctl start aitrol-rust-actualizar.service

pid=$(systemctl show -p MainPID --value aitrol-rust.service)
escucha=$(tr '\0' '\n' < "/proc/$pid/environ" | sed -n 's/^AITROL_LISTEN=//p')
escucha=${escucha:-127.0.0.1:8081}
if [[ ! "$escucha" =~ ^127\.0\.0\.1:[0-9]+$ ]]; then
    printf 'No se pudo identificar el puerto local de Rust.\n' >&2
    exit 1
fi

vhost=/etc/httpd/conf.d/zz-aitrol-publico.conf
entorno=/etc/aitrol/origenes-publicos.env
dropin=/etc/systemd/system/aitrol-rust.service.d/90-aitrol-origenes.conf
marca='# Generado por configurar-dominio-vps.sh'
for archivo in "$vhost" "$entorno" "$dropin"; do
    if [[ -L "$archivo" ]] || { [[ -e "$archivo" ]] && ! grep -Fxq "$marca" "$archivo"; }; then
        printf 'Revisa el archivo existente antes de configurar el dominio: %s\n' "$archivo" >&2
        exit 1
    fi
done

mkdir -p /etc/aitrol /etc/systemd/system/aitrol-rust.service.d
temporal=$(mktemp -d /tmp/aitrol-dominio.XXXXXXXX)
for archivo in "$vhost" "$entorno" "$dropin"; do
    if [[ -f "$archivo" ]]; then
        cp -a -- "$archivo" "$temporal/${archivo##*/}"
    fi
done
limpiar() {
    rm -f -- "$temporal/zz-aitrol-publico.conf" "$temporal/origenes-publicos.env" "$temporal/90-aitrol-origenes.conf"
    rmdir -- "$temporal"
}
trap limpiar EXIT
restaurar() {
    for archivo in "$vhost" "$entorno" "$dropin"; do
        if [[ -f "$temporal/${archivo##*/}" ]]; then
            cp -a -- "$temporal/${archivo##*/}" "$archivo"
        else
            rm -f -- "$archivo"
        fi
    done
    systemctl daemon-reload
    systemctl restart aitrol-rust.service
    systemctl reload httpd.service
}

umask 022
configurar() {
    printf '%s\nAITROL_PUBLIC_ORIGIN=https://%s\nAITROL_ADDITIONAL_ORIGINS=%s\n' "$marca" "$dominio" "$alterno" > "$entorno" &&
    printf '%s\n[Service]\nEnvironmentFile=%s\n' "$marca" "$entorno" > "$dropin" &&
    printf '%s\n<VirtualHost *:80>\n    ServerName %s\n    ProxyRequests Off\n    ProxyPreserveHost On\n    ProxyPass / http://%s/\n    ProxyPassReverse / http://%s/\n</VirtualHost>\n' \
        "$marca" "$dominio" "$escucha" "$escucha" > "$vhost"
}

if ! configurar || ! httpd -t || ! systemctl daemon-reload || ! systemctl restart aitrol-rust.service; then
    restaurar
    printf 'No se pudo aplicar la configuración. Se recuperó la anterior.\n' >&2
    exit 1
fi

comprobar_rust() {
    local host=$1 respuesta
    for intento in {1..15}; do
        respuesta=$(curl --disable --noproxy '*' --silent --show-error --connect-timeout 2 --max-time 3 -o /dev/null -w '%{http_code}' -H "Host: $host" "http://$escucha/registro" 2>/dev/null || true)
        if [[ "$respuesta" == 200 ]]; then
            return 0
        fi
        sleep 1
    done
    return 1
}
if ! comprobar_rust "$dominio" || ! comprobar_rust "$host_alterno" || ! systemctl reload httpd.service; then
    restaurar
    printf 'La comprobación de los dos accesos falló. Se recuperó la configuración anterior.\n' >&2
    exit 1
fi

comprobar_apache() {
    local origen=$1 cabeceras
    cabeceras=$(curl --disable --noproxy '*' --silent --show-error --connect-timeout 3 --max-time 5 -D - -o /dev/null -H "Host: $dominio" "$origen/registro" 2>/dev/null) || return 1
    grep -qE '^HTTP/[0-9.]+ 200' <<< "$cabeceras" &&
        grep -qiE '^x-aitrol-runtime:[[:space:]]*rust-native[[:space:]]*$' <<< "$cabeceras"
}
if ! comprobar_apache 'http://127.0.0.1' && ! comprobar_apache "$alterno"; then
    restaurar
    printf 'Rust respondió, pero Apache no entregó el registro. Se recuperó la configuración anterior.\n' >&2
    exit 1
fi

printf 'Rust respondió correctamente para %s y %s.\n' "$dominio" "$host_alterno"
printf 'Apache publica el dominio en el puerto 80 conservando el host de la solicitud.\n'
printf 'Comprueba el acceso desde https://%s/registro.\n' "$dominio"
