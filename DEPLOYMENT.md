# Despliegue nativo de Aitrol

En Windows, `rust/iniciar.ps1` admite un perfil PostgreSQL y un puerto. En AlmaLinux, Apache publica Aitrol y `aitrol-rust.service` ejecuta su binario. Las unidades `bootstrap/aitrol-rust-actualizar.*` recompilan tras actualizar el árbol del proyecto. El publicador de `bootstrap/aitrol-rust-publicar.sh` se instala como archivo de root y publica un binario compilado por un usuario normal.

Comprueba `systemctl status aitrol-rust.service`, el registro del actualizador y el encabezado HTTP `x-aitrol-runtime: rust-native`. Realiza la aceptación con un perfil de base separado del entorno real. La matriz de paridad y las pruebas de integración forman parte de la comprobación previa a producción. Mantén disponible Laravel hasta la aceptación y autorización de cambio.

## Mantenimiento desde el ERP

La pantalla `/configuraciones/mantenimiento` muestra **Servicio Aitrol Rust** a los administradores globales tanto desde Rust como desde Laravel. **Actualizar estado** consulta `aitrol-rust.service`. **Reiniciar servicio** registra una solicitud que systemd ejecuta en una unidad aparte.

Las tarjetas de **Git y mantenimiento de Laravel** usan la tabla `ejecuciones_mantenimiento` que consume `aitrol-mantenimiento.timer`. Rust, la vista web de Laravel y el trabajador deben conectarse a la misma base PostgreSQL para compartir esa cola. En la configuración del servidor, `AITROL_MANTENIMIENTO_WEB=true` habilita las acciones y `AITROL_MANTENIMIENTO_GIT=true` habilita **Desplegar desde Git**. Rust lee estas variables al iniciar. **Aplicar migraciones** y **Desplegar desde Git** usan el comando PostgreSQL que comprueba el destino y conserva los nombres físicos del esquema. Configura `DB_CONNECTION=pgsql` y el mismo destino en la configuración de Laravel web si esa instancia sirve la pantalla de mantenimiento.

Si `aitrol-rust.service` usa un perfil PostgreSQL separado, define el mismo `AITROL_CONFIG_NATIVA` con su ruta absoluta en `/etc/aitrol/mantenimiento.env` o en una extensión de `aitrol-mantenimiento.service`. La cuenta del trabajador debe poder leer ese perfil. Con una sola configuración ambos servicios pueden usar el `.env` del proyecto. El resultado de cada solicitud queda en la tarjeta y en `journalctl -u aitrol-mantenimiento.service`.

Activa `aitrol-mantenimiento.timer` si el trabajador todavía no está en ejecución. Las unidades originales están en `bootstrap/aitrol-mantenimiento.service` y `bootstrap/aitrol-mantenimiento.timer`. Desde la raíz del proyecto, una cuenta autorizada puede instalarlas y habilitar el temporizador:

```bash
sudo install -m 0644 bootstrap/aitrol-mantenimiento.service bootstrap/aitrol-mantenimiento.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now aitrol-mantenimiento.timer
```

El instalador habilita el receptor de reinicios y los temporizadores de mantenimiento y estado. Da acceso a la carpeta de solicitudes a las cuentas de Rust, PHP y del trabajador. Ejecútalo desde `/var/www/html/aitrol`. Si el servicio Rust usa un perfil PostgreSQL separado, indica la misma ruta absoluta como segundo argumento.

~~~bash
sudo bash bootstrap/instalar-mantenimiento-vps.sh apache /etc/aitrol/postgresql.env
sudo systemctl is-active aitrol-rust.service aitrol-rust-reiniciar.path aitrol-mantenimiento.timer aitrol-rust-estado.timer
~~~

Si se usa un perfil compartido en `.env`, omite el segundo argumento. En Laravel web, habilita `AITROL_MANTENIMIENTO_WEB=true` y vuelve a generar la caché de configuración si está en uso. El primer reinicio de Rust carga la configuración del instalador. Para comprobar las migraciones pendientes sin aplicarlas, usa el perfil del trabajador.

~~~bash
sudo -u administrador env AITROL_CONFIG_NATIVA=/etc/aitrol/postgresql.env \
    php artisan aitrol:mantenimiento-migrar-postgresql --estado
~~~

### Verificar el reinicio desde el sitio

Con el mantenimiento web habilitado, el trabajador publica cada 30 segundos en `storage/framework/aitrol-rust.json` el estado de la unidad y del receptor. Debe poder escribir allí como administrador con grupo apache. El panel descarta informes de más de 90 segundos. Las instalaciones con acceso directo a systemd conservan su vía anterior. Laravel también puede leer el estado reciente de `/run/aitrol-rust-estado/estado.ini`.

En **Configuración → Mantenimiento del servidor**, pulsa **Actualizar estado**. Con el mensaje «El servicio de mantenimiento verificará el reinicio», **Reiniciar servicio** usa la cola existente. El trabajador vuelve a comprobar el administrador global, el servicio y el receptor. El resultado «Reinicio verificado» exige una nueva ejecución activa con otro InvocationID y que el receptor haya retirado la solicitud. Una petición aceptada por sí sola no confirma el reinicio.

Si después de un ciclo sigue sin haber estado, revisa desde el servidor sin enviar otro reinicio

~~~bash
sudo systemctl is-active aitrol-mantenimiento.timer aitrol-rust-reiniciar.path aitrol-rust-estado.timer
sudo journalctl -u aitrol-mantenimiento.service -u aitrol-rust-reiniciar.service -n 30 --no-pager
sudo -u apache cat storage/framework/aitrol-rust.json
sudo systemctl show -p ActiveState -p InvocationID aitrol-rust.service
~~~

### Instalación manual del receptor directo

Usa un usuario Linux fijo y sin privilegios de root en el servicio principal.

```bash
usuario=$(systemctl show --property=User --value aitrol-rust.service)
if [ -n "$usuario" ] && [ "$usuario" != root ]; then
    sudo install -d -m 0700 -o "$usuario" /var/lib/aitrol-mantenimiento
    sudo install -m 0644 bootstrap/aitrol-rust-reiniciar.path bootstrap/aitrol-rust-reiniciar.service /etc/systemd/system/
    sudo systemctl daemon-reload
    sudo systemctl enable --now aitrol-rust-reiniciar.path
else
    printf '%s\n' 'Configura un usuario sin privilegios para aitrol-rust.service.' >&2
fi
```

Si el servicio principal usa `ProtectSystem=strict`, incorpora `ReadWritePaths=/var/lib/aitrol-mantenimiento` en la sección `[Service]` de su archivo de extensión. Usa `journalctl -u aitrol-rust-reiniciar.service --no-pager` para consultar el resultado del reinicio.

Si Laravel sirve el panel con una cuenta distinta de Rust, otorga acceso al directorio de solicitudes únicamente a la cuenta que ejecuta PHP. Por ejemplo, si esa cuenta es `apache`, usa `sudo setfacl -m u:apache:rwx /var/lib/aitrol-mantenimiento`. El panel muestra si el receptor está disponible para la cuenta que atiende la solicitud.

El motor fiscal de Rust utiliza las bibliotecas de ejecución de libxml2 y OpenSSL 3 para validar XSD, abrir certificados P12/PFX y firmar comprobantes. En Linux carga `libxml2.so.2` y `libcrypto.so.3` del sistema, o las rutas absolutas configuradas en `AITROL_LIBXML2` y `AITROL_LIBCRYPTO`. En Windows admite las DLL de esas bibliotecas junto a la ubicación configurada en `AITROL_LIBPQ` y los mismos ajustes de ruta explícita. El servicio principal conserva la `APP_KEY` de Laravel para abrir los certificados ya cifrados. Comprueba la carga y firma con un certificado de prueba en un perfil aislado antes de reemplazar uno en producción.

Si **Ver trazabilidad** muestra «Emisión» y la tabla de inventario antigua, revisa qué binario atiende la instancia. Desde el árbol que usa el actualizador, publica la revisión aprobada y comprueba el proceso en ejecución.

```bash
cd /var/www/html/aitrol
git pull --ff-only
sudo systemctl start aitrol-rust-actualizar.service
sudo journalctl -u aitrol-rust-actualizar.service -n 30 --no-pager
pid=$(systemctl show -p MainPID --value aitrol-rust.service)
sudo grep -aqF 'data-trazabilidad-diagrama' "/proc/$pid/exe" && echo 'Diagrama incluido en el binario activo'
```

Recarga el ERP y abre **Ventas → Lista de ventas → Opciones → Ver trazabilidad**. La barra **Diagrama de trazabilidad** debe aparecer contraída y ensanchar el modal al abrirla.

Para usar la ficha clínica completa mientras se completa la migración de Ambulatorio, publica Laravel en un origen accesible desde el navegador. Configura `AITROL_CLINICA_LARAVEL_ORIGIN` en el servicio Rust, en el perfil `AITROL_CONFIG_NATIVA` o en el `.env` del proyecto, en ese orden de precedencia. El valor es un origen HTTP o HTTPS sin ruta, como `https://clinica.example.invalid`. Debe usar un host o puerto distinto al de Rust. Laravel debe apuntar a la base que contiene las atenciones y conservar la `APP_KEY` con la que se cifraron los registros clínicos.

Al reiniciar Rust con esa configuración, el menú de Ambulatorio y los enlaces de turnos abren Laravel. Allí se inicia sesión con los permisos clínicos habituales. Verifica que el turno abra **Historia clínica**, y que **Consultas y evoluciones** muestre **Tipo de diagnóstico** al editar una nota. Hospitalización sigue disponible en Rust.

En AlmaLinux, `sudo journalctl -u aitrol-rust --since today --no-pager | grep -F 'Ambulatorio:' | tail -1` indica qué ficha sirve el proceso. Si muestra **ficha básica de Rust**, agrega la dirección de Laravel y reinicia `aitrol-rust`. Si muestra **ficha clínica completa en Laravel**, al abrir el turno desde Rust se espera una redirección HTTP 307 a Laravel.
