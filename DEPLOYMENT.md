# Despliegue nativo de Aitrol

En Windows, `rust/iniciar.ps1` admite un perfil PostgreSQL y un puerto. En AlmaLinux, Apache publica Aitrol y `aitrol-rust.service` ejecuta su binario. Las unidades `bootstrap/aitrol-rust-actualizar.*` recompilan tras actualizar el árbol del proyecto. El publicador de `bootstrap/aitrol-rust-publicar.sh` se instala como archivo de root y publica un binario compilado por un usuario normal.

Comprueba `systemctl status aitrol-rust.service`, el registro del actualizador y el encabezado HTTP `x-aitrol-runtime: rust-native`. Realiza la aceptación con un perfil de base separado del entorno real. La matriz de paridad y las pruebas de integración forman parte de la comprobación previa a producción. Mantén disponible Laravel hasta la aceptación y autorización de cambio.

## Preparación de PostgreSQL desde Rust

Desde la raíz del proyecto, el ejecutable de Aitrol admite `esquema-postgresql`. Usa el perfil del servicio (`AITROL_CONFIG_NATIVA`) por defecto o indica la ruta real al perfil PostgreSQL local.

```bash
./rust/target/release/aitrol esquema-postgresql --estado
./rust/target/release/aitrol esquema-postgresql --aplicar --nombres-fisicos
```

En una instalación nueva, puedes añadir `--superadmin=correo` para crear la cuenta administrativa inicial. Guarda la contraseña temporal que muestra el comando. Aitrol solicitará cambiarla al entrar por primera vez. La instalación incorpora las 133 migraciones del esquema y los catálogos de referencia. La actualización nativa incluye las 133 revisiones consecutivas y conserva los datos, incluidos identidad, permisos, sucursales, catálogos históricos, reglas contables, registros de agenda y hospitalización. En las instalaciones anteriores a la separación por empresa que contienen datos históricos sin empresa, configura `AITROL_EMPRESA_INICIAL` con el identificador existente de la empresa de destino antes de actualizar. El perfil puede especificar `SRI_PUNTO_EMISION` para las sucursales históricas. El administrador histórico se crea únicamente en la consola cuando se proporciona una configuración válida de correo y hash bcrypt o se usa la opción explícita `--superadmin`. Consulta `--estado` para identificar la revisión actual. Si se quiere borrar deliberadamente una instalación local llamada `aitrol` y volver a sus catálogos iniciales, la opción `--aplicar --fresh --confirmar-borrado=aitrol` exige confirmar ese destino. Usa `--restaurar-nombres` para recuperar las tablas lógicas conservando los datos.

## Respaldo y recuperación de PostgreSQL

El comando nativo usa las herramientas oficiales `pg_dump` y `pg_restore`. Instala las herramientas cliente de la versión correspondiente de PostgreSQL y mantenlas en el `PATH` del servicio o define sus rutas absolutas con `AITROL_PG_DUMP` y `AITROL_PG_RESTORE`. Desde la raíz del proyecto, puedes crear, verificar y recuperar el archivo con el mismo ejecutable de Aitrol.

```bash
./rust/target/release/aitrol respaldo-postgresql crear /ruta/privada/aitrol.dump /ruta/perfil-postgresql.env
./rust/target/release/aitrol respaldo-postgresql verificar /ruta/privada/aitrol.dump
./rust/target/release/aitrol respaldo-postgresql restaurar /ruta/privada/aitrol.dump /ruta/perfil-base-vacia.env
```

La creación usa el formato de archivo personalizado de PostgreSQL y requiere una ruta de salida nueva. La verificación lee el contenido completo sin conectarse a una base e informa su SHA-256. La recuperación exige una base local vacía y ejecuta la restauración en una sola transacción. El respaldo incluye tablas, registros, índices, restricciones, secuencias y nombres físicos. La recuperación crea los objetos con el propietario configurado en el perfil de destino y conserva los permisos de aplicación registrados en la base. Los roles y privilegios del clúster PostgreSQL y las claves de cifrado de la instalación se administran en el respaldo de infraestructura. Usa el respaldo integral para conservar también los archivos privados.

Referencias de las herramientas oficiales de [respaldo](https://www.postgresql.org/docs/17/app-pgdump.html) y [recuperación](https://www.postgresql.org/docs/17/app-pgrestore.html).

### Respaldo integral de la instalación

Detén los servicios que escriben datos de Aitrol (web, importaciones, facturas programadas y mantenimiento) antes de crear la copia o recuperarla. Ejecuta desde la raíz de la instalación. Para una carpeta o proyecto distinto, configura `AITROL_PROJECT_ROOT` con su ruta.

~~~bash
/usr/local/bin/aitrol respaldo-integral crear /ruta/privada/copia-aitrol /ruta/perfil-postgresql.env --servicios-detenidos
/usr/local/bin/aitrol respaldo-integral verificar /ruta/privada/copia-aitrol
/usr/local/bin/aitrol respaldo-integral restaurar /ruta/privada/copia-aitrol /ruta/perfil-base-vacia.env --servicios-detenidos
~~~

Usa una carpeta de respaldo nueva, fuera de `storage/app/private`. La copia incluye `base.dump`, el árbol de documentos privados y un inventario con las huellas SHA-256. Conserva la carpeta completa en una ubicación con acceso restringido. La verificación detecta archivos ausentes, modificados o adicionales. La recuperación requiere una base vacía y recupera los archivos en `storage/app/private`. Si existían archivos diferentes, rechaza el reemplazo. Una recuperación interrumpida después de preparar los archivos puede repetirse mientras la base de destino siga vacía.

Conserva `APP_KEY` y `APP_PREVIOUS_KEYS` en la configuración protegida de infraestructura. La copia incorpora únicamente una huella de esas claves y la recuperación comprueba que coincidan con las de origen. Los servicios pueden volver a arrancar después de finalizar la operación y comprobar una instalación recuperada.

## Importaciones y facturas programadas

El instalador de mantenimiento incluye los servicios `aitrol-importaciones.service` y `aitrol-facturas-programadas.timer`. El trabajador nativo usa los mismos archivos privados, usuario, perfil y conexión que Aitrol Rust. Mantén la programación antigua de Laravel desactivada al trasladar las tareas pendientes y comprueba que no se esté ejecutando ningún trabajador PHP de importaciones. Ejecuta la recuperación con el mismo usuario y perfil que el servicio nativo desde la raíz del proyecto:

```bash
/usr/local/bin/aitrol aitrol:importaciones-procesar --adoptar-anteriores
sudo systemctl is-active aitrol-importaciones.service aitrol-facturas-programadas.timer
sudo journalctl -u aitrol-importaciones.service -u aitrol-facturas-programadas.service -n 30 --no-pager
```

El traslado recupera las importaciones activas con archivos conservados y continúa a partir del progreso registrado. Las importaciones pendientes de aprobación aparecen en la revisión correspondiente. Los archivos se almacenan en `storage/app/private`; incluye ese directorio y la base de datos en la estrategia de recuperación. El trabajador procesa automáticamente la cola, y el temporizador prepara cada cinco minutos los borradores de facturas recurrentes.

## Consola administrativa

Desde la raíz del proyecto, utiliza el mismo ejecutable y perfil que el servicio de Aitrol. Las opciones siguientes actúan sobre la base configurada y sirven para recuperar el catálogo de menú, crear cuentas e incorporar ubicaciones.

```bash
/usr/local/bin/aitrol aitrol:menu
/usr/local/bin/aitrol aitrol:menu --restaurar
/usr/local/bin/aitrol aitrol:usuario-crear usuario@ejemplo.com "Nombre del usuario"
/usr/local/bin/aitrol aitrol:usuario-crear administrador@ejemplo.com "Administrador" --administrador --clave-inicial
/usr/local/bin/aitrol ubicaciones:importar --directorio=/ruta/geonames
```

El comando de usuarios administrativos pide la contraseña dos veces sin mostrarla. La contraseña temporal de al menos ocho caracteres exige un cambio posterior. La cuenta normal recibe la invitación si están configurados el correo saliente y `AITROL_PUBLIC_ORIGIN`. Para importar ubicaciones desde archivos locales, coloca `countryInfo.txt`, `admin1CodesASCII.txt` y `cities500.zip` en la carpeta indicada. Con `--completo` utiliza `allCountries.zip`. Si omites `--directorio`, Aitrol utiliza la carpeta privada `geonames` y descarga los archivos que falten mediante la utilidad de sistema curl. La carga conserva los registros existentes y revierte las escrituras si el catálogo es inválido.

## Mantenimiento desde el ERP

La pantalla `/configuraciones/mantenimiento` muestra **Servicio Aitrol Rust** a los administradores globales tanto desde Rust como desde Laravel. **Actualizar estado** consulta `aitrol-rust.service`. **Reiniciar servicio** registra una solicitud que systemd ejecuta en una unidad aparte.

Las tarjetas de **Actualización y mantenimiento de Aitrol** usan la tabla `ejecuciones_mantenimiento`. El temporizador `aitrol-mantenimiento.timer` invoca el ejecutable Rust con `aitrol:mantenimiento-procesar`. El trabajador vuelve a comprobar que el usuario sea administrador global, reserva cada solicitud de forma atómica y registra su resultado. `AITROL_MANTENIMIENTO_WEB=true` habilita las acciones y `AITROL_MANTENIMIENTO_GIT=true` habilita **Actualizar código desde Git**, que exige un repositorio limpio y un avance rápido de la rama configurada. El actualizador de Rust compila la nueva revisión, aplica las migraciones nativas de PostgreSQL y publica el binario cuando ambas operaciones terminan correctamente. La tarjeta de código confirma la actualización del repositorio. El resultado de la compilación y publicación está en `aitrol-rust-actualizar.service`.

Si `aitrol-rust.service` usa un perfil PostgreSQL separado, define el mismo `AITROL_CONFIG_NATIVA` con su ruta absoluta en `/etc/aitrol/mantenimiento.env` para el trabajador y el actualizador. La cuenta de ambos procesos debe poder leer ese perfil. Con una sola configuración, los servicios pueden usar el `.env` del proyecto. Las acciones de caché, vistas, rutas y optimización de Laravel se conservan en la aplicación de referencia. El panel operativo de Rust ofrece el mantenimiento que utiliza su propio motor.

Activa `aitrol-mantenimiento.timer` si el trabajador todavía no está en ejecución. Las unidades originales están en `bootstrap/aitrol-mantenimiento.service` y `bootstrap/aitrol-mantenimiento.timer`. Desde la raíz del proyecto, una cuenta autorizada puede instalarlas y habilitar el temporizador:

```bash
sudo install -m 0644 bootstrap/aitrol-mantenimiento.service bootstrap/aitrol-mantenimiento.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now aitrol-mantenimiento.timer
```

El instalador habilita el receptor de reinicios y los temporizadores de mantenimiento y estado. Da acceso a la carpeta de solicitudes a las cuentas de Rust, del servidor web y del trabajador. Ejecútalo desde `/var/www/html/aitrol`. Si el servicio Rust usa un perfil PostgreSQL separado, indica la misma ruta absoluta como segundo argumento. En la instalación habitual con Apache y un perfil compartido, se puede ejecutar sin argumentos.

~~~bash
sudo bash bootstrap/instalar-mantenimiento-vps.sh apache /etc/aitrol/postgresql.env
sudo systemctl is-active aitrol-rust.service aitrol-rust-reiniciar.path aitrol-mantenimiento.timer aitrol-rust-estado.timer
~~~

Si se usa un perfil compartido en `.env`, omite el segundo argumento. El primer reinicio de Rust carga la configuración del instalador. Para comprobar las migraciones pendientes sin aplicarlas, usa el ejecutable en la misma cuenta y con el perfil del trabajador.

~~~bash
sudo -u administrador env AITROL_CONFIG_NATIVA=/etc/aitrol/postgresql.env \
    /usr/local/bin/aitrol esquema-postgresql --estado
~~~

Si la unidad principal utiliza `/usr/local/bin/aitrol-rust`, usa ese mismo nombre de ejecutable. Para actualizar por Git debe estar activo el temporizador `aitrol-rust-actualizar.timer`. El trabajador y el compilador usan un bloqueo de archivo en el directorio de caché del actualizador para coordinar el momento de modificar el código.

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

Ambulatorio y Hospitalización utilizan la sesión y las rutas de Rust. El servicio conserva la `APP_KEY` con la que se cifraron los registros clínicos, necesaria para consultar las atenciones históricas. Al actualizar, puede retirarse la antigua variable `AITROL_CLINICA_LARAVEL_ORIGIN` del servicio o del perfil de configuración.

En AlmaLinux, `sudo journalctl -u aitrol-rust --since today --no-pager | grep -F 'Ambulatorio:' | tail -1` debe mostrar **Ambulatorio: atención y expediente clínico en Rust.** Verifica con una sesión autorizada que el turno abra **Historia clínica** en el mismo origen de Aitrol y que **Consultas y evoluciones** permita editar el tipo de diagnóstico según los permisos y el estado de la atención.
