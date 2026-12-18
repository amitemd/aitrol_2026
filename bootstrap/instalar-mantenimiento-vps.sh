#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/sbin:/usr/bin

if [[ $EUID != 0 || $# -lt 1 || $# -gt 2 ]]; then
    printf 'Uso: sudo bash bootstrap/instalar-mantenimiento-vps.sh USUARIO_PHP [PERFIL_POSTGRESQL]\n' >&2
    exit 1
fi

proyecto=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
usuario_php=$1
perfil=
if [[ $# == 2 ]]; then
    perfil=$2
fi
solicitudes=/var/lib/aitrol-mantenimiento
unidad=/etc/systemd/system

usuario_rust=$(systemctl show --property=User --value aitrol-rust.service)
for usuario in "$usuario_rust" "$usuario_php" administrador; do
    if [[ ! "$usuario" =~ ^[a-z_][a-z0-9_-]*$ ]] || ! uid=$(id -u -- "$usuario") || [[ $uid == 0 ]]; then
        printf 'Configura cuentas Linux fijas y sin privilegios para Rust, PHP y el trabajador administrador.\n' >&2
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
fi

if ! runuser -u administrador -g apache -- test -w "$proyecto/storage/framework"; then
    printf 'El trabajador administrador con grupo apache necesita escritura en %s/storage/framework para publicar el estado.\n' "$proyecto" >&2
    exit 1
fi
install -d -m 0700 -o root -g root "$solicitudes"
for usuario in "$usuario_rust" "$usuario_php" administrador; do
    setfacl -m "u:$usuario:rwx" "$solicitudes"
done
for archivo in aitrol-rust-reiniciar.path aitrol-rust-reiniciar.service aitrol-mantenimiento.service aitrol-mantenimiento.timer aitrol-rust-estado.service aitrol-rust-estado.timer; do
    install -m 0644 "$proyecto/bootstrap/$archivo" "$unidad/$archivo"
done

install -d -m 0755 "$unidad/aitrol-rust.service.d" "$unidad/aitrol-mantenimiento.service.d"
printf '[Service]\nEnvironment=AITROL_MANTENIMIENTO_WEB=true\nReadWritePaths=%s\n' "$solicitudes" \
    > "$unidad/aitrol-rust.service.d/20-mantenimiento-web.conf"
printf '[Service]\nEnvironment=AITROL_MANTENIMIENTO_WEB=true\n' \
    > "$unidad/aitrol-mantenimiento.service.d/20-mantenimiento-web.conf"

if [[ -n "$perfil" ]]; then
    printf '[Service]\nEnvironment=AITROL_CONFIG_NATIVA=%s\n' "$perfil" \
        > "$unidad/aitrol-mantenimiento.service.d/20-perfil-postgresql.conf"
fi

systemctl daemon-reload
systemctl enable --now aitrol-rust-reiniciar.path aitrol-mantenimiento.timer
systemctl is-active --quiet aitrol-rust-reiniciar.path
systemctl is-active --quiet aitrol-mantenimiento.timer
systemctl enable --now aitrol-rust-estado.timer
systemctl start aitrol-rust-estado.service
systemctl is-active --quiet aitrol-rust-estado.timer
runuser -u "$usuario_php" -- test -r /run/aitrol-rust-estado/estado.ini
runuser -u "$usuario_php" -- test -w "$solicitudes"
runuser -u administrador -g apache -- test -w "$solicitudes"
printf 'Receptor activo. Espera al próximo ciclo de mantenimiento (30 s) y pulsa Actualizar estado en el sitio.\n'
