# Despliegue nativo de Aitrol

En Windows, `rust/iniciar.ps1` admite un perfil PostgreSQL y un puerto. En AlmaLinux, Apache publica Aitrol y `aitrol-rust.service` ejecuta su binario. Las unidades `bootstrap/aitrol-rust-actualizar.*` recompilan tras actualizar el árbol del proyecto. El publicador de `bootstrap/aitrol-rust-publicar.sh` se instala como archivo de root y publica un binario compilado por un usuario normal.

Comprueba `systemctl status aitrol-rust.service`, el registro del actualizador y el encabezado HTTP `x-aitrol-runtime: rust-native`. Realiza la aceptación con un perfil de base separado del entorno real. La matriz de paridad y las pruebas de integración forman parte de la comprobación previa a producción. Mantén disponible Laravel hasta la aceptación y autorización de cambio.

Para cargar certificados P12 o PFX desde **Configuración → Empresas**, la compilación necesita la funcionalidad Cargo `sri-emision` y las bibliotecas de desarrollo de OpenSSL. En el VPS con actualización automática, configura `Environment=AITROL_RUST_FEATURES=sri-emision` en la sección `[Service]` de un archivo de extensión de `aitrol-rust-actualizar.service`. El servicio principal debe usar la misma `APP_KEY` configurada en Laravel para mantener la compatibilidad del certificado cifrado. Comprueba la carga con un certificado de prueba en un perfil aislado antes de reemplazar uno en producción.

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
