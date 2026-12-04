# Despliegue nativo de Aitrol

En Windows, `rust/iniciar.ps1` admite un perfil PostgreSQL y un puerto. En AlmaLinux, Apache publica Aitrol y `aitrol-rust.service` ejecuta su binario. Las unidades `bootstrap/aitrol-rust-actualizar.*` recompilan tras actualizar el árbol del proyecto. El publicador de `bootstrap/aitrol-rust-publicar.sh` se instala como archivo de root y publica un binario compilado por un usuario normal.

Comprueba `systemctl status aitrol-rust.service`, el registro del actualizador y el encabezado HTTP `x-aitrol-runtime: rust-native`. Realiza la aceptación con un perfil de base separado del entorno real. La matriz de paridad y las pruebas de integración forman parte de la comprobación previa a producción. Mantén disponible Laravel hasta la aceptación y autorización de cambio.
