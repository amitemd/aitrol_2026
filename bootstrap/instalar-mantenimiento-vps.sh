#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/sbin:/usr/bin

if [[ $EUID != 0 || $# -gt 2 ]]; then
    printf 'Uso: sudo bash bootstrap/instalar-mantenimiento-vps.sh [USUARIO_WEB] [PERFIL_POSTGRESQL]\n' >&2
    exit 1
fi

proyecto=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
usuario_web=${1:-apache}
perfil=
if [[ $# == 2 ]]; then
    perfil=$2
fi
solicitudes=/var/lib/aitrol-mantenimiento
unidad=/etc/systemd/system

usuario_rust=$(systemctl show --property=User --value aitrol-rust.service)
orden_rust=$(systemctl show --property=ExecStart --value aitrol-rust.service)
pid_rust=$(systemctl show --property=MainPID --value aitrol-rust.service)
if [[ -z "$perfil" && "$pid_rust" =~ ^[1-9][0-9]*$ && -r "/proc/$pid_rust/environ" ]]; then
    while IFS= read -r -d '' variable; do
        if [[ "$variable" == AITROL_CONFIG_NATIVA=* ]]; then
            perfil=${variable#AITROL_CONFIG_NATIVA=}
            break
        fi
    done < "/proc/$pid_rust/environ"
fi
if [[ ! "$orden_rust" =~ ^\{\ path=([^[:space:]\;]+)\ \; ]]; then
    printf 'No se pudo identificar el ejecutable de Aitrol Rust.\n' >&2
    exit 1
fi
ejecutable_rust=$(realpath -e -- "${BASH_REMATCH[1]}")
case "$ejecutable_rust" in
    /usr/local/bin/aitrol|/usr/local/bin/aitrol-rust) ;;
    *) printf 'El ejecutable de Aitrol Rust debe estar en /usr/local/bin.\n' >&2; exit 1 ;;
esac
if ! runuser -u administrador -- test -x "$ejecutable_rust"; then
    printf 'El trabajador necesita permiso para ejecutar Aitrol Rust.\n' >&2
    exit 1
fi
for usuario in "$usuario_rust" "$usuario_web" administrador; do
    if [[ ! "$usuario" =~ ^[a-z_][a-z0-9_-]*$ ]] || ! uid=$(id -u -- "$usuario") || [[ $uid == 0 ]]; then
        printf 'Configura cuentas Linux fijas y sin privilegios para Rust, el servidor web y el trabajador administrador.\n' >&2
        exit 1
    fi
done
if ! command -v setfacl >/dev/null; then
    printf 'Instala el paquete acl antes de habilitar Mantenimiento.\n' >&2
    exit 1
fi
if [[ -L "$solicitudes" || -e "$solicitudes/reiniciar" || -L "$solicitudes/reiniciar" ]]; then
    printf 'Revisa el directorio de solicitudes. Hay un enlace o un reinicio pendiente.\n' >&2
    exit 1
fi
if [[ -n "$perfil" ]]; then
    if [[ ! "$perfil" =~ ^/[a-zA-Z0-9_./-]+$ || ! -f "$perfil" ]]; then
        printf 'Indica una ruta absoluta válida al perfil PostgreSQL de Rust.\n' >&2
        exit 1
    fi
    if ! runuser -u administrador -- test -r "$perfil"; then
        printf 'La cuenta administrador del trabajador debe poder leer el perfil PostgreSQL.\n' >&2
        exit 1
    fi
    if ! runuser -u "$usuario_rust" -- test -r "$perfil"; then
        printf 'La cuenta de Rust debe poder leer el perfil PostgreSQL.\n' >&2
        exit 1
    fi
fi

if ! runuser -u administrador -g apache -- test -w "$proyecto/storage/framework"; then
    printf 'El trabajador administrador con grupo apache necesita escritura en %s/storage/framework para publicar el estado.\n' "$proyecto" >&2
    exit 1
fi
install -d -m 0700 -o root -g root "$solicitudes"
for usuario in "$usuario_rust" "$usuario_web" administrador; do
    setfacl -m "u:$usuario:rwx" "$solicitudes"
done
for archivo in aitrol-rust-reiniciar.path aitrol-rust-reiniciar.service aitrol-mantenimiento.service aitrol-mantenimiento.timer aitrol-rust-estado.service aitrol-rust-estado.timer aitrol-importaciones.service aitrol-facturas-programadas.service aitrol-facturas-programadas.timer aitrol-catastro-sri.service aitrol-catastro-sri.timer; do
    install -m 0644 "$proyecto/bootstrap/$archivo" "$unidad/$archivo"
done
if [[ -f "$unidad/aitrol-rust-actualizar.service" ]]; then
    install -m 0644 "$proyecto/bootstrap/aitrol-rust-actualizar.service" "$unidad/aitrol-rust-actualizar.service"
fi

install -d -m 0755 "$unidad/aitrol-rust.service.d" "$unidad/aitrol-mantenimiento.service.d" "$unidad/aitrol-rust-actualizar.service.d" "$unidad/aitrol-importaciones.service.d" "$unidad/aitrol-facturas-programadas.service.d" "$unidad/aitrol-catastro-sri.service.d"
printf '[Service]\nEnvironment=AITROL_MANTENIMIENTO_WEB=true\nReadWritePaths=%s\n' "$solicitudes" \
    > "$unidad/aitrol-rust.service.d/20-mantenimiento-web.conf"
printf '[Service]\nEnvironment=AITROL_MANTENIMIENTO_WEB=true\n' \
    > "$unidad/aitrol-mantenimiento.service.d/20-mantenimiento-web.conf"
printf '[Service]\nExecStart=\nExecStart=%s aitrol:mantenimiento-procesar --no-interaction\n' "$ejecutable_rust" \
    > "$unidad/aitrol-mantenimiento.service.d/20-ejecutable-rust.conf"
grupo_rust=$(id -gn -- "$usuario_rust")
printf '[Service]\nUser=%s\nGroup=%s\nWorkingDirectory=%s\nExecStart=\nExecStart=%s aitrol:importaciones-procesar --continuo\n' "$usuario_rust" "$grupo_rust" "$proyecto" "$ejecutable_rust" \
    > "$unidad/aitrol-importaciones.service.d/20-ejecutable-rust.conf"
printf '[Service]\nUser=%s\nGroup=%s\nWorkingDirectory=%s\nExecStart=\nExecStart=%s aitrol:facturas-programar\n' "$usuario_rust" "$grupo_rust" "$proyecto" "$ejecutable_rust" \
    > "$unidad/aitrol-facturas-programadas.service.d/20-ejecutable-rust.conf"
printf '[Service]\nUser=%s\nGroup=%s\nWorkingDirectory=%s\nEnvironment=AITROL_PROJECT_ROOT=%s\nExecStart=\nExecStart=%s catastro-sri actualizar\n' "$usuario_rust" "$grupo_rust" "$proyecto" "$proyecto" "$ejecutable_rust" \
    > "$unidad/aitrol-catastro-sri.service.d/20-ejecutable-rust.conf"

if [[ -n "$perfil" ]]; then
    printf '[Service]\nEnvironment=AITROL_CONFIG_NATIVA=%s\n' "$perfil" \
        > "$unidad/aitrol-mantenimiento.service.d/20-perfil-postgresql.conf"
    printf '[Service]\nEnvironment=AITROL_CONFIG_NATIVA=%s\n' "$perfil" \
        > "$unidad/aitrol-rust-actualizar.service.d/20-perfil-postgresql.conf"
    for servicio in aitrol-importaciones aitrol-facturas-programadas aitrol-catastro-sri; do
        printf '[Service]\nEnvironment=AITROL_CONFIG_NATIVA=%s\n' "$perfil" \
            > "$unidad/$servicio.service.d/20-perfil-postgresql.conf"
    done
fi

systemctl daemon-reload
systemctl enable --now aitrol-rust-reiniciar.path aitrol-mantenimiento.timer
systemctl is-active --quiet aitrol-rust-reiniciar.path
systemctl is-active --quiet aitrol-mantenimiento.timer
systemctl enable --now aitrol-rust-estado.timer
systemctl start aitrol-rust-estado.service
systemctl is-active --quiet aitrol-rust-estado.timer
systemctl enable aitrol-importaciones.service
systemctl restart aitrol-importaciones.service
systemctl enable --now aitrol-facturas-programadas.timer
systemctl enable --now aitrol-catastro-sri.timer
systemctl is-active --quiet aitrol-importaciones.service
systemctl is-active --quiet aitrol-facturas-programadas.timer
systemctl is-active --quiet aitrol-catastro-sri.timer
runuser -u "$usuario_web" -- test -r /run/aitrol-rust-estado/estado.ini
runuser -u "$usuario_web" -- test -w "$solicitudes"
runuser -u administrador -g apache -- test -w "$solicitudes"
printf 'Receptor activo. Espera al próximo ciclo de mantenimiento (30 s) y pulsa Actualizar estado en el sitio.\n'
