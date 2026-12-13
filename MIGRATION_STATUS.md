# Estado de la migración

## Nombres físicos en PostgreSQL

PostgreSQL 15 o posterior admite el esquema prefijado de Aitrol. Las tablas de aplicación pasan a `aitrol_datos` con prefijos por módulo y las vistas actualizables de `public` conservan los nombres que usan Laravel, Rust y los vínculos guardados en formularios. Por ejemplo, `public.af_activos.nombre` escribe en `aitrol_datos.af_activos.af_nombre`.

Ejecuta `php rust/preparar-esquema-postgresql.php <perfil> --aplicar --nombres-fisicos` para preparar una base vacía o convertir una base existente conservando sus registros. Para reconstruir las tablas de `aitrol` y eliminar sus datos, incluye `--fresh --confirmar-borrado=aitrol`. `--estado` muestra las migraciones y la cantidad de tablas convertidas. Las migraciones posteriores de estructura deben ejecutarse con el mismo preparador. `--restaurar-nombres` recupera la estructura anterior sin borrar registros. Para mapear columnas en una importación SQL, consulta `aitrol_datos.sis_mapa_nombres`.

En PostgreSQL 17.12 descartable se prepararon 113 tablas y 1.163 columnas desde cero. La ejecución con `--fresh` eliminó el registro ficticio y volvió a crear las 113 tablas. PHPUnit comprobó la conversión y reversión, la lectura desde Laravel y las escrituras en las columnas físicas por los nombres lógicos. En Rust, la consulta HTTP del diseñador devolvió las 113 tablas con etiquetas funcionales, mostró las operaciones autorizadas y rechazó un perfil sin acceso.

## Espaciado del panel administrativo en Rust

El contenedor compartido aplica un margen adaptable a las vistas administrativas, incluidas las que se abren en pestañas. Asientos contables, Plan de cuentas, Períodos, Centros de costos y Bitácora usan la cabecera y las tarjetas del panel. Edge comprobó nueve vistas con márgenes simétricos de 22 px a 1440 px y 16 px a 390 px, sin desbordar el panel. Las consultas HTTP de prueba comprobaron filtros y paginación.

## Comprobantes electrónicos del SRI en Rust

- **Configuración → Empresas → Editar empresa** valida el certificado PKCS#12 y su vigencia y lo almacena cifrado con la clave de aplicación. Rust reutiliza el firmador XAdES-BES de Laravel mediante PHP CLI con OpenSSL y DOM. El certificado y su contraseña se entregan por la entrada privada del proceso.
- El firmador acepta certificados RSA vigentes con series X.509 que PHP devuelve en hexadecimal. Convierte la serie a decimal sin pérdida de precisión para la firma XAdES. El proceso auxiliar de Rust aceptó y firmó un certificado de prueba con una serie de 20 bytes en PHP 8.2 y 8.4.
- Si OpenSSL rechaza el algoritmo de firma RSA-SHA1 requerido por el SRI, la emisión nativa puede reintentar con la configuración de compatibilidad de Red Hat. El reintento se limita al proceso PHP de firma y a la política estándar `DEFAULT` con FIPS desactivado y sin una configuración explícita de OpenSSL del servicio. La ficha de Estado SRI mantiene visible el comprobante y presenta el motivo cuando una acción falla.
- Una prueba HTTP en PostgreSQL descartable verificó que un fallo de firma mantiene la ficha, muestra el motivo y permite volver a firmar sin duplicar el registro. Pasaron las 103 pruebas generales de Rust y las nueve pruebas de Laravel de certificados y firma. La compatibilidad con la política de Red Hat queda pendiente de comprobar en el servidor.
- **Comprobantes electrónicos**, accesible desde Ventas y Retenciones de compra, reúne facturas, retenciones, guías, notas y liquidaciones de la sucursal y período activos. Rust genera facturas nacionales ordinarias 2.1.0, retenciones ATS 2.0.0 y guías de remisión 1.1.0. La bandeja admite XML de origen de notas de crédito 1.1.0, notas de débito 1.0.0 y liquidaciones 1.1.0. Esos tres tipos aún requieren su flujo de emisión.
- Aitrol valida el XML en memoria contra el XSD local antes de confirmar el registro de emisión o entregar el XML generado. El proceso de firma valida tanto el XML de origen como el resultado firmado. La bandeja valida también el XML firmado antes de transmitirlo. Los errores identifican el campo cuando el esquema lo indica. Una factura anterior pendiente de envío puede volver a firmarse en 2.1.0 con la misma clave y el mismo secuencial.
- La bandeja registra los estados de recepción y autorización, permite descargar el XML disponible y consulta la clave antes de reenviar. Conserva la clave y el secuencial ante un rechazo. Una recepción confirmada o clave en procesamiento queda en consulta hasta que el SRI devuelva autorización o rechazo. El despacho usa el ambiente de la clave y requiere que coincida con `SRI_AMBIENTE`. Producción requiere además `AITROL_SRI_ENVIO_PRODUCCION=1`.
- La referencia es la Ficha Técnica de Comprobantes Electrónicos Off-line 2.34 del SRI. Los campos tributarios de regímenes y anexos especiales dependen de los datos fiscales de cada emisor.
- Los seis XSD locales corresponden a las versiones publicadas en el portal del SRI. Se incorporaron desde la copia de Aitrol Borja tras fallar la descarga directa de los paquetes. La factura de referencia pasó el XSD 2.1.0 y la verificación RSA-SHA1 de sus tres referencias. Con un certificado de prueba, el firmador reprodujo la estructura XAdES-BES y pasó las mismas verificaciones. La certificación con el servicio del SRI queda pendiente.
- Se comprobaron ejemplos XML de los seis tipos con los XSD locales. La guía de traslado generada por Rust pasó su XSD. Las pruebas de PostgreSQL descartable de ventas y retenciones verificaron el registro, los asientos y la reversión de operaciones fallidas. La prueba HTTP de la bandeja rechazó un campo inválido antes de firmar, descargó la factura válida 2.1.0 y renovó una firma anterior con la misma clave y un solo registro. Pasaron 103 pruebas generales de Rust y nueve pruebas de Laravel del certificado y la firma.

## Formularios dinámicos en Rust

La vista «Formulario original» de los formularios predeterminados reutiliza la tipografía, AdminLTE y Bootstrap Icons del panel. Conserva los iconos de la pantalla operativa, incluido el de importación de factura electrónica, y sincroniza el tema del diseñador. La vista previa se mantiene aislada y de solo lectura. La prueba HTTP con MariaDB descartable comprobó el recurso de iconos en los cinco formularios y cotejó los iconos del importador y de la captura con los de Nueva compra.

Los formularios predeterminados admiten guardar, probar y publicar una revisión sin componentes adicionales. La revisión vacía retira los componentes en el formulario operativo. El diseñador permite quitar los componentes uno a uno o usar **Quitar todos los componentes** desde las propiedades del formulario.

El diseñador ofrece una sola lista para formularios personalizados y predeterminados autorizados. Busca por nombre original, de borrador o de la última publicación y filtra por tipo y estado. Al editar, probar o publicar conserva la búsqueda y la página del listado. Los predeterminados con personalización abren su borrador existente desde la misma fila. La prueba HTTP en PostgreSQL descartable verificó filtros, paginación, permisos, aislamiento entre empresas y guardado de una nueva revisión con una publicación vigente.

El control **Buscador Select2** reutiliza una consulta de lectura del diseñador y carga páginas de resultados conforme se escribe. El servidor filtra por empresa y permisos, y comprueba el identificador seleccionado al enviar. El lienzo incorpora un asa para mover la selección, ajustes de ancho y alto accesibles con teclado y controles para cancelar un cambio de tamaño.

**Vincular campo** muestra el catálogo de tablas con alias y columnas descriptivas. Los campos de las fuentes autorizadas pueden completar controles con una consulta de lectura. El editor SQL explora el mismo catálogo, admite alias, `JOIN` y `LEFT JOIN` al identificador de otra tabla, y permite convertir las columnas del resultado en campos del formulario. Select2 puede juntar varias columnas visibles con `|` y buscar por cualquiera de ellas. Rust comprueba los permisos y filtra por empresa cada tabla de la consulta.

**Nueva compra**, **Nueva orden de compra**, **Nueva retención de compra**, **Nueva factura** y **Registrar retención recibida** se ofrecen como formularios predeterminados. Su vista original reutiliza los controles del módulo y el lienzo permite elegir la zona, posición, ancho y alto de cada componente. Cada empresa puede publicar su revisión. Nueva compra incluye **Orden de compra del cliente** en Datos del comprobante con la clave existente `orden_cliente`, disponible en el alta manual, la factura XML y el cotejo. Los valores y sus etiquetas se almacenan en `com_documentos.datos_factura`, dentro de `campos_personalizados`, en la misma transacción del documento.

Pasaron 98 pruebas generales de Rust y cinco integraciones en PostgreSQL descartable. Las pruebas comprobaron el guardado de la referencia del cliente en la compra y la orden, la publicación de zonas con posición y medidas, la búsqueda Select2 con etiquetas compuestas y el aislamiento por empresa en las uniones SQL.

El explorador y los selectores de vinculación muestran alias sin prefijo como `activos`. El módulo distingue alias compartidos como `asientos` en Contabilidad y en Caja y bancos. Los nombres descriptivos se conservan en la ficha y en la búsqueda. Edge comprobó la búsqueda y la presentación del alias en el árbol y la ficha. Pasaron 90 pruebas de Rust.

El explorador muestra el módulo, el nombre funcional y una referencia enmascarada para reconocer tablas y columnas. Identifica las columnas de consulta, las gestionadas por el sistema y las disponibles para la operación elegida. La búsqueda directa distingue el nombre de una especialidad del nombre de un consultorio o convenio. Edge verificó que al buscar Apellido se puede abrir **Personas → Apellidos de la persona** y que la búsqueda distingue las operaciones del catálogo. Las pruebas HTTP verificaron las referencias, el acceso por perfil y las escrituras en MariaDB descartable. Pasaron ocho pruebas de Rust.

El lienzo y el inspector permiten vincular un control a una columna desde un selector directo. El selector muestra las columnas compatibles con el tipo de control y con el destino activo. La barra muestra las columnas obligatorias pendientes. El diseñador pide confirmar al mover una columna a otro control o al cambiar de destino. Las opciones y el estado obligatorio del control se recuperan al quitar un vínculo nuevo.

En Edge se verificaron la búsqueda y selección directa, la confirmación al mover, la recuperación de un selector manual, el guardado y el diálogo en una pantalla estrecha. La revisión configurada en el navegador modificó el registro esperado al enviarse publicada. Se verificó que el sandbox deja intacto el registro y que una referencia de otra empresa se rechaza. Pasaron siete pruebas de Rust.

El editor de código reúne los archivos HTML, CSS y JavaScript del formulario. Incluye resaltado de sintaxis, números de línea y atajos para aplicar los cambios al borrador. El acceso de bloque HTML abre un bloque nuevo con vista previa. La plantilla activa incorpora las referencias de los objetos agregados desde el lienzo y retira las referencias de los objetos que salen de su nivel principal.

Desde el explorador de datos se puede abrir **Vincular en el lienzo** para arrastrar columnas a controles compatibles o seleccionar ambos con teclado. Los controles vinculados muestran la columna asignada. Edge verificó la edición de los tres tipos de código, el bloque con vista previa, el rechazo de un destino incompatible y la persistencia de tres vínculos. El flujo en MariaDB descartable comprobó la validación en el sandbox, el rechazo de registros de otra empresa y la escritura de los vínculos creados en el navegador al enviar la versión publicada. Pasaron siete pruebas de Rust.

El explorador de objetos consulta las tablas y columnas de la conexión activa y presenta su estructura en un árbol. Cada operación habilitada permite emparejar las columnas con controles compatibles del formulario. Las operaciones de escritura habilitadas actualizan los catálogos de especialidades, consultorios y quirófanos, seguros y convenios. El explorador ofrece la asignación de especialidad a un profesional cuando la relación existe en el esquema y el perfil tiene permisos.

Con MariaDB descartable se comprobó que el explorador entrega nombres enmascarados y excluye las operaciones ajenas al perfil. El envío publicado creó un consultorio y un seguro, cambió el tipo del espacio y asignó una especialidad. Se verificaron los registros resultantes, el rechazo de referencias ajenas, la ausencia de escrituras en el sandbox y el reintento idempotente. Edge comprobó los cuatro iconos con etiquetas accesibles, el filtro del árbol y el guardado de tres vínculos en el borrador. Pasaron las siete pruebas de Rust del módulo.

El diseñador incorpora **Objetos de datos** y **Código del formulario**. El catálogo muestra nombres funcionales. Especialidades de Ambulatorio permite registrar o modificar una especialidad mediante vínculos autorizados para la empresa activa. Consultorios y quirófanos y Seguros y convenios alimentan selectores. Las operaciones del sandbox validan la respuesta y el destino sin escribir en el catálogo.

El editor guarda con el borrador la plantilla HTML completa, el CSS del formulario y los archivos `.js` con acciones de Aitrol. Las referencias HTML conservan el procesamiento de los controles y la revisión publicada conserva sus recursos. Edge comprobó la importación, el guardado y la ejecución de las acciones. Las pruebas HTTP en MariaDB descartable verificaron el alta y la modificación en el catálogo, el reintento sin duplicados, el rechazo por permisos y la separación entre empresas.

El lienzo permite mover los objetos en dos ejes, dentro del formulario y de sus paneles. El borrador guarda las coordenadas de cada objeto y el sandbox y la versión publicada usan esa distribución. En pantallas estrechas los objetos vuelven al flujo vertical. El menú contextual y la barra del lienzo dan acceso al editor HTML, a las clases CSS, a las acciones JavaScript y a las propiedades que admite el objeto seleccionado.

Edge comprobó el menú de cada tipo de objeto, la edición de HTML con clases CSS y el arrastre de botones dentro de un panel y en el formulario principal. Las posiciones se conservaron al reabrir el borrador y al abrir el sandbox, y los objetos se acomodaron en una sola columna en móvil. Pasaron las cinco pruebas de Rust del módulo.

El inspector incorpora colores y estilos de botón, acciones de formulario, un editor HTML y propiedades de datos. Los selectores pueden consultar especialidades, consultorios o seguros de la empresa activa. Cada respuesta puede guardar claves explícitas y referencias al catálogo dentro del registro cifrado de su revisión. El historial aplica la máscara configurada antes de renderizar el valor. El editor Laravel conserva las revisiones nativas y dirige su consulta a Rust.

La prueba HTTP en MariaDB descartable comprobó el rechazo de contenido HTML ajeno a la lista de elementos permitidos, la validación de la máscara, el rechazo de un catálogo de otra empresa, la publicación y el envío idempotente. Se verificaron las claves de datos en la respuesta cifrada. Edge comprobó el editor HTML, los colores y las acciones de enfoque y mensaje. Pasaron cuatro pruebas del módulo en Rust y tres pruebas HTTP en Laravel.

Los selectores del inspector aplican los cambios de Select2 al lienzo y al borrador. Edge comprobó que un botón dentro de un panel cambia a rojo, conserva el estilo de relleno al reabrir el borrador y se muestra con ese color en el sandbox.

El panel nativo abre Diseñador de formularios y Formularios publicados con la sesión Rust. El servidor aplica la misma regla en el menú y en todas las rutas del módulo. El rol Sistemas se verifica en la empresa activa. El superadministrador accede con su propia empresa activa.

Rust usa el esquema existente y el cifrado compatible con Laravel. La prueba HTTP local con MariaDB descartable verificó el menú, acceso de ambos perfiles, rechazo a otros perfiles, aislamiento por empresa, borrador, sandbox, publicación y envío sin duplicados. La compilación de Rust y la comprobación de JavaScript pasaron.

Las pantallas nativas de formularios comparten la cabecera y el contenedor de Configuración. El diseñador reúne los accesos principales en la cabecera y muestra los borradores en una tabla adaptable dentro de una tarjeta. La prueba HTTP comprobó la estructura en siete pantallas. Edge midió 20 px de margen a cada lado en el diseñador, el catálogo y el alta, con ventanas de 390 y 1440 px.

El diseñador nativo permite crear formularios y añadir campos a borradores existentes. Conserva los campos capturados cuando falla la validación y permite publicar en página o ventana modal. La prueba HTTP con MariaDB descartable verificó dos revisiones, el rechazo de una edición desactualizada, la prueba previa a publicar, los permisos, el aislamiento entre empresas y el historial de respuestas por versión. Dos pruebas Rust verificaron la validación y compatibilidad de los esquemas. Edge comprobó la adición y eliminación de campos, el foco, las opciones y los controles de la ventana modal.

El borrador admite vínculos incompletos. El diseñador permite escoger la columna primero, muestra las relaciones de clave foránea con nombres funcionales y ofrece crear los controles requeridos. La autorización y las validaciones del destino se aplican al probar, publicar y enviar. Los destinos de Productos reutilizan la validación del catálogo nativo.

Consulta SQL genera una vista previa y vincula los resultados como origen de un selector. Las consultas usan columnas explícitas y alias autorizados sobre los catálogos de Productos, Categorías, Marcas y Unidades. Se aplican los permisos de lectura y la empresa activa antes de recuperar datos. Un selector puede completar otros campos de texto y el servidor comprueba sus valores con la fila consultada al enviar. Las pruebas de Rust cubren el rechazo de SQL fuera de la sintaxis admitida y de valores derivados alterados por el navegador.

La integración HTTP en PostgreSQL descartable comprobó el guardado del borrador con vínculos pendientes, el rechazo en sandbox y publicación, la detección de una relación de clave foránea, la vista previa SQL por empresa y el alta de un producto desde un formulario publicado. La ejecución en sandbox no persistió el producto.

El diseñador visual incorpora un lienzo redimensionable, componentes seleccionables y un inspector de propiedades. Cada revisión guarda el diseño y los destinos de acceso en el esquema versionado de formularios. Los paneles agrupan controles y los botones pueden guardar una respuesta, limpiar el formulario o volver al catálogo. Los bloques HTML admiten componentes predefinidos con contenido de texto escapado. Los enlaces directos se actualizan al publicar una revisión y conservan la autorización del catálogo y el contexto de la empresa.

La prueba HTTP con MariaDB descartable verificó el diseño publicado, el registro de una respuesta cifrada, un reintento sin duplicados, el historial, los accesos en el menú y desde otra página, su retiro tras publicar otra revisión y el aislamiento por empresa. Edge verificó el cambio de dimensiones, la edición de propiedades y el reordenamiento de un campo dentro de un panel.

El editor web incorpora una caja de herramientas con búsqueda, guías de inserción en el lienzo, un árbol de controles y un inspector con propiedades agrupadas. Las vistas móvil y de escritorio permiten revisar la distribución antes de guardar el borrador. Tres pruebas de Rust comprobaron la validación y el renderizado. Edge comprobó la búsqueda, la selección desde el árbol, el arrastre entre el lienzo y los paneles y el ajuste de la vista a 1440 y 390 píxeles.

## Especialidad de profesionales en Ambulatorio

Se usa el catálogo de especialidades ambulatorias de cada empresa y se guarda una especialidad principal opcional por profesional. En Laravel se asigna en la ficha de usuario. En Rust se puede asignar desde el alta o desde la sección Profesionales de los catálogos de Ambulatorio. Nuevo turno propaga la especialidad al seleccionar al profesional y el servidor la resuelve desde la cuenta al guardar.

La migración `2026_12_10_194322_asignar_especialidad_a_profesionales_ambulatorios.php` añade la relación después del catálogo de agenda. Las cuentas existentes quedan sin asignación inicial y las atenciones ya guardadas conservan sus datos. La migración quedó preparada para el despliegue autorizado de ambos motores.

En Edge se verificaron dos profesionales con especialidades diferentes y el regreso a selección manual para uno sin asignación. En Laravel pasaron dos pruebas HTTP con 15 aserciones, incluido el rechazo de una especialidad de otra empresa. En Rust pasaron las 12 pruebas clínicas locales. La integración con MariaDB quedó pendiente porque la instancia descartable falló durante el arranque.

## Recetas, Laboratorio y Banco de imágenes

La receta de Ambulatorio abre el mismo formato desde la atención actual y el historial, tanto en Rust como en Laravel. En A4 horizontal, la mitad «Rp» presenta el medicamento y la cantidad a dispensar. La mitad «Prescripción» muestra la pauta y las indicaciones. Ambas conservan la identificación, las alergias, la autoría y el espacio para firma y sello. La marca y el contacto se toman de la empresa activa cuando están configurados.

La suite de Ambulatorio en Laravel pasó 26 pruebas con SQLite en memoria. Rust respondió HTTP 200 para la receta actual y la anterior, y HTTP 404 al consultarlas desde otra empresa en MariaDB descartable. La impresión local en Edge verificó el tamaño A4 horizontal y la continuación de indicaciones extensas en páginas adicionales.

La revisión de IECED siguió las entradas del buscador HC4 y las delegaciones a Laboratorio y procedimientos. El checkout `main` mantiene Laravel 13.44.1 con paquetes por dominio y Rust/Axum como servidor nativo. La [matriz funcional](MIGRATION_PARITY_MATRIX.md#recetas-laboratorio-y-banco-de-imágenes) distingue cada opción, el equivalente y su verificación.

| Área | Archivos del cambio |
| --- | --- |
| Flujo y persistencia Laravel | `packages/modules/ambulatorio/src/Application/AtencionAmbulatoria.php`, `src/Domain/{FlujoAmbulatorio,RepositorioAmbulatorio}.php`, `src/Infrastructure/Http/AmbulatorioController.php` y `src/Infrastructure/Persistence/{ConsultasAmbulatorias,RepositorioAmbulatorioSql}.php`. |
| Interfaz Laravel | `packages/modules/ambulatorio/resources/views/{ficha-panel,ficha-registro,nota-clinica-form,registro-form}.blade.php` y `public/ambulatorio.js`. |
| Servicio e interfaz Rust | `rust/src/modulos/clinica/{dominio,ficha,http,persistencia,registro}.rs` y `public/ambulatorio-nativo.js`. |
| Pruebas y evidencia | `tests/Feature/AmbulatorioTest.php`, prueba nativa en `persistencia.rs`, esta página y `MIGRATION_PARITY_MATRIX.md`. |

El Banco de imágenes usa el almacenamiento clínico cifrado existente. Las consultas y la descarga fijan el turno y la empresa de origen. El permiso vigente de lectura de ficha determina el acceso dentro de la empresa. Laboratorio agrupa favoritos e indicaciones en el registro ambulatorio de orden y recupera el resultado vinculado. Eso preserva la distinción entre la solicitud y el informe. Las recetas usan el documento de impresión existente por turno. El editor de líneas de Laravel conserva la autoría y utiliza la revisión del registro guardado.

Pasaron 25 pruebas HTTP de Laravel con 673 aserciones en SQLite en memoria. Se comprobó el intento de cruce de una captura con un turno de otro paciente, acceso desde otra empresa, descarga PDF de resultado, reenvío de orden, consulta después del cierre y corrección de una línea de receta con revisión. Pint, la comprobación de sintaxis de JavaScript y la revisión del diff terminaron sin errores.

Pasaron 12 pruebas clínicas de Rust y la integración dedicada en MariaDB descartable. La integración recuperó las recetas de dos atenciones del mismo paciente, comprobó que la visita actual aparezca primero y que el resultado permanezca asociado a su propia orden. También verificó la ausencia de registros al consultar desde otra empresa.

El PDF sintético generado con Edge desde la respuesta de impresión fue válido. La prueba de la respuesta verificó la cantidad persistida de 90 tabletas y la frecuencia registrada. El formato existente se imprime o se guarda como PDF desde el navegador. El cambio usa las tablas actuales y quedó sin migraciones, despliegues ni publicaciones a Git. `tests/` conserva la exclusión de Git existente en este checkout.

## Seguimiento clínico de Ambulatorio en Rust

El área médica incorpora los cards **Resultados por revisar** e **Interconsultas** con los componentes visuales de Ambulatorio. El card **Seguimiento del paciente** filtra ambos listados al paciente de la ficha y conserva sus visitas anteriores. Los informes de laboratorio, imágenes, biopsias y resultados externos quedan pendientes de revisión hasta que el equipo los gestiona, incluso con la atención cerrada.

El responsable inicial es el profesional del turno. La bandeja permite reasignar el seguimiento a un profesional habilitado de la empresa, fijar prioridad y plazo y consultar las notas registradas. Un resultado pasa de pendiente a revisado y luego a comunicado. Una interconsulta registra su envío, respuesta y cierre. Estos estados documentan el trabajo del equipo. La migración `2026_12_12_211315_crear_seguimientos_ambulatorios.php` añade el historial de cambios con autor y fecha, cifra la nota clínica y deja intactos los registros de origen. Una revisión desactualizada se rechaza para evitar que dos operadores se sobrescriban.

La ficha de alergias incorpora la gravedad y la verificación como datos opcionales. La receta muestra las alergias registradas al profesional antes de capturar una nueva pauta. Los registros previos siguen visibles con los datos que ya tenían.

Pasaron 104 pruebas generales de Rust y la integración HTTP en PostgreSQL descartable. La integración comprobó la migración, la visibilidad de una biopsia tras el cierre de la atención, los filtros por paciente y responsable, el aislamiento entre empresas, el rechazo de una revisión desactualizada, el plazo vencido, la persistencia de la nota cifrada y el cierre de la interconsulta.

La ficha incorpora el card **Medicación activa**. Reúne los registros del paciente por empresa, permite registrar dosis, vía, frecuencia, fecha de inicio y fuente declaradas, y conserva el historial de actualizaciones, suspensiones, reactivaciones y finalizaciones. La migración `2026_12_12_214234_crear_medicacion_ambulatoria.php` añade la identidad del registro y su historial cifrado con autor y turno. El formulario de recetas muestra la medicación activa registrada y ofrece acceso a la lista completa. La medicación histórica se mantiene disponible para consulta.

El seguimiento de resultados e interconsultas ofrece **Agendar control**. Abre el formulario de agenda con la identificación y los nombres de la persona y propone el profesional de la atención si sigue habilitado. La reserva usa las autorizaciones y las comprobaciones de cruce de la agenda. La fecha se define al agendar.

Pasaron las 104 pruebas generales y la integración HTTP en PostgreSQL descartable. La integración verificó la reserva de un control para el mismo paciente, la visibilidad de la medicación en otra visita y en Recetas, el alta sin duplicados al reenviar, el motivo obligatorio al suspender, el historial cifrado y el aislamiento entre pacientes y empresas.

## Ambulatorio frente a IECED

La rama `main` contiene la entrada PHP en `public/index.php`, Laravel 13.44.1 con PHP 8.4.27, y la alternativa Rust/Axum en `rust/`. El módulo Laravel conserva los límites de aplicación, dominio e infraestructura del paquete Ambulatorio. El router de Rust sirve su propia ficha o redirige a Laravel cuando se configura `AITROL_CLINICA_LARAVEL_ORIGIN`. La copia de IECED se inspeccionó en solo lectura. La [matriz de paridad](MIGRATION_PARITY_MATRIX.md#ambulatorio-frente-a-ieced) distingue los flujos comprobados de los pendientes.

- Agenda. La búsqueda admite nombres y apellidos juntos y conserva filtros, paginación y el alcance por empresa activa. El texto de búsqueda queda cifrado en el enlace de Laravel y en la sesión en Rust. La ficha Laravel calcula la edad del paciente en la fecha del turno con fechas civiles almacenadas con hora de medianoche.
- Enfermería. Se incorporó el permiso `ambulatorio.triaje,escribir`. La acción «Registrar triaje» aparece en la agenda de quien dispone del permiso y puede leer Agenda e Historia clínica. El permiso habilita registrar tomas en espera o atención en los turnos de su empresa y conserva al autor. Las demás escrituras siguen sujetas al permiso clínico y al profesional asignado.
- Cierre. Los guardados previos quedan en su registro original. El profesional puede agregar una evolución posterior y el servidor marca ese seguimiento en su contenido cifrado. El autoguardado de la nueva evolución conserva el control de revisión. Los borradores anteriores permanecen incompletos y su clave ya no permite publicar sobre la nota anterior. Las evoluciones históricas sin marca quedan conservadas en la atención cerrada.
- Migración preparada. `packages/modules/ambulatorio/database/migrations/2026_12_10_004629_habilitar_permiso_de_triaje_ambulatorio.php` va después del catálogo de permisos por empresa. Añade una fila `escribir` por empresa de forma idempotente, sin asignaciones automáticas a roles ni cambios en datos clínicos. Después se puede conceder el permiso al rol de Enfermería desde Roles y permisos. Revertir la migración elimina la opción y revoca sus asignaciones. La migración quedó sin ejecutar.
- PHP. Pasaron 23 pruebas HTTP y 590 aserciones de `AmbulatorioTest` con SQLite en memoria, tablas de laboratorio y datos sintéticos. Incluyen creación y reutilización de paciente, reenvíos secuenciales, estados y cierre, permisos, CIE-10, triaje, antecedentes, evolución, receta impresa y adjuntos. El archivo de pruebas está en el directorio local `tests/`, excluido por el `.gitignore` de este checkout. Pint y la comprobación del diff terminaron sin errores.
- Rust. Pasaron las 12 pruebas clínicas de ejecución local y la integración con MariaDB descartable. Esta última verificó búsqueda nominal, bitácora, delegación de triaje, rechazo entre empresas y conservación de la evolución anterior al cierre. La redirección de Ambulatorio a Laravel tiene una prueba HTTP independiente.
- Límites. Quedan pendientes los envíos genuinamente simultáneos, el cotejo visual en navegador, las variantes IECED ajenas al flujo de receta por turno y la prueba con perfiles reales de despliegue. El turnero físico, las colas de triaje telefónico y los destinos de farmacia y reportes tienen su alcance pendiente en la matriz.

### Archivos del cambio en Ambulatorio

| Área | Archivos |
| --- | --- |
| Laravel, paquete Ambulatorio | `resources/views/agenda.blade.php`, `resources/views/ficha-panel.blade.php`, `routes/ambulatorio.php`, `src/Application/AtencionAmbulatoria.php`, `src/Domain/FlujoAmbulatorio.php`, `src/Infrastructure/Http/AmbulatorioController.php`, `src/Infrastructure/Persistence/ConsultasAmbulatorias.php` y la migración de permiso indicada arriba. |
| Laravel, permisos y pruebas | `app/Services/EmpresaActiva.php`, `config/accesos.php` y `tests/Feature/AmbulatorioTest.php`. |
| Rust, clínica | `rust/src/modulos/clinica/{aplicacion,consulta,dominio,ficha,http,persistencia,registro,vista}.rs`. La prueba de integración reside en `persistencia.rs`. |
| Rust, catálogo de permisos | `rust/src/modulos/configuracion/catalogos-acceso.json`. |
| Evidencia | `MIGRATION_PARITY_MATRIX.md` y `MIGRATION_STATUS.md`. |

## Inventario de la migración

La copia de trabajo contiene Laravel 13 en la raíz, Rust en `rust/` y los recursos de ambos en `public/`. El respaldo `aitrol_2026 - copia` se conserva aparte. Comparé sus archivos de rutas, vistas y código con la copia activa. Las rutas de entrada y de consola y las vistas coinciden. Hay diferencias posteriores en servicios de acceso, panel, clientes, proveedores, configuración y una migración de identidades. El inventario reproducible toma el Laravel de la copia activa y registra el respaldo como referencia histórica.

| Medida | Resultado |
| --- | --- |
| Módulos con paquete Laravel | 12, además de los flujos transversales de autenticación, administración, auditoría e integraciones. |
| Acciones HTTP registradas por Laravel | 1.012 entradas de `route:list` en la revisión actual. El inventario de funciones no HTTP continúa. |
| Recursos localizados | 281 entradas API, 44 controladores en las carpetas HTTP revisadas, 220 plantillas Blade, incluidas las parciales, 100 archivos de migración, 2 jobs en `app/Jobs` y 52 archivos de pruebas Laravel en disco. |
| Registros nativos de Rust | 1.116 pares de método y patrón, incluyendo HEAD y rutas de soporte propias. |
| Candidatos automáticos a equivalencia | 595 de 1.012 entradas de Laravel. |
| Estado de los candidatos | 595 coincidencias estructurales con cotejo funcional por flujo. |
| Entradas sin coincidencia automática | 417. Incluyen posibles alias, rutas pendientes y entradas de framework por clasificar. |
| Menú lateral | El mapa nativo incluye los diez listados de Caja y bancos, las dieciocho secciones de Recursos humanos y los cinco catálogos de Inventarios. |
| Evidencia reciente | Migración web de Recursos humanos y catálogos de Inventarios con las plantillas del respaldo como referencia. |
| Verificación diferencial completa | La revisión estructural actual requiere cotejo funcional por flujo. |
| Comparaciones visuales completas | 0. El comparador queda preparado para ejecutarse con las dos instancias y datos equivalentes. |

El inventario módulo por módulo y método por método está en [MIGRATION_PARITY_MATRIX.md](MIGRATION_PARITY_MATRIX.md). [ROUTE_PARITY.md](ROUTE_PARITY.md) documenta cómo regenerarlo y los alias revisados.

Las dos instalaciones PHP usan Laravel 13.44.1 y registran las mismas 1.010 rutas, incluidas 651 rutas web administrativas. Coinciden el método, la URI, el nombre, el controlador y los middleware declarados. En 406 archivos PHP y Blade compartidos del alcance revisado hay 19 con diferencias de contenido. La instalación principal tiene además cinco servicios propios relacionados con la integración con Rust y la cola de importaciones.

Las instalaciones PHP permiten pegar un código de recuperación de un solo uso en la pantalla de acceso. El comando de terminal existente lo emite con la opción `--codigo` y no envía correo. La misma cuenta y el código deben coincidir para cambiar la contraseña. La pantalla equivalente de Rust sigue pendiente.

En la revisión del 7 de diciembre de 2026 se comparó el `route:list` de ambas instalaciones de Laravel con el router de Rust. Fuera de la API v1 coincidieron 557 de 729 entradas. En la API v1 coincidieron 37 de 281, con 36 de Contabilidad y una de Personas. Entre las entradas sin coincidencia automática hay alias como la consulta de imágenes de productos, cuyo segmento es `imagenes` en Laravel e `imagen` en Rust.

Laravel registró las 100 migraciones de esquema del proyecto activo en una instancia PostgreSQL descartable. Ambas copias tienen los mismos nombres de archivos de migración y difieren en el contenido de `2026_11_28_172337_normalizar_identidad_de_clientes_en_personas.php`. La prueba aplicó la versión activa. La migración de comportamiento y vistas a Rust sigue parcial.

Pasaron las 71 pruebas generales de Rust y 11 de 13 pruebas adicionales de PostgreSQL y su controlador. Entre las aprobadas están Recursos humanos, configuración inicial, sucursales, compras, el cotejo con recepciones, importación de catálogos, ventas y retenciones. La integración clínica se detuvo en una prueba de Contabilidad al no encontrar el centro de costos de la segunda empresa de prueba. La integración de sucursales y panel llegó al detalle de una factura autorizada y falló la comprobación conjunta de la respuesta, la clave y el estado SRI. Siete pruebas adicionales de MariaDB quedaron fuera de esta revisión de PostgreSQL.

El funcionamiento en el servidor queda por comprobar. Con `AITROL_CLINICA_LARAVEL_ORIGIN` configurado, rutas de Ambulatorio pueden redirigir a Laravel. Queda pendiente el cotejo funcional y visual de todas las pantallas con datos equivalentes.

La evolución mensual del Panel general abre en Área desde el primer acceso en Laravel y Rust. Un período sin movimientos muestra doce meses en cero para las series autorizadas. Ambos conservan el tipo de gráfico guardado por el usuario. Las pruebas HTTP de Laravel y Rust verifican el caso sin movimientos en bases PostgreSQL descartables.

### Procesos fuera del router

| Elemento Laravel | Punto de partida nativo |
| --- | --- |
| `ImportarProductos` y `ImportarPersonas` | Módulo nativo `configuracion/importaciones`. Quedan por verificar colas, reinicio y reanudación. |
| `aitrol:facturas-programar` | Disponible en el ejecutable Rust. Prepara borradores vencidos. La configuración del programador sigue pendiente. |
| Emisión y revocación de tokens | Los 20 comandos existentes de los diez grupos se ejecutan en Rust con la tabla y huellas que comparte Sanctum. |
| `ambulatorio:vademecum-fda` | Disponible en Rust con un ZIP local. Queda pendiente la descarga automática. |
| Mantenimiento de servidor | Rust presenta Git, cachés, vistas, rutas, configuración, optimización y migraciones en la misma página que el estado y reinicio de `aitrol-rust.service`. Las acciones de Laravel usan la cola y el trabajador de mantenimiento existentes. |
| Almacenamiento y servicios | Discos privados y públicos, S3 configurable, correo, SRI y Vicky identificados por configuración o referencias de código. Falta probar las integraciones con perfiles aislados. |

El historial web de productos y personas distingue la espera en cola, la lectura del archivo, la revisión y el avance real por filas. Laravel y Rust comparten la actualización del historial y el aviso cuando una consulta de estado falla. Laravel muestra además el diagnóstico de la reserva de la cola por referencia en la columna **Siguiente paso**.

En la configuración de importaciones, **Plantillas contables por categoría** permite crear o reutilizar una plantilla y asignarla en un solo guardado a varias categorías activas de la empresa que todavía estén pendientes de asignación. La selección múltiple toma como referencia el formulario de Inventarios de la copia Laravel.

El importador nativo de personas admite archivos XLSX de hasta 16 MB y 150.000 registros, con límites para el contenido descomprimido y los valores copiados. La validación local leyó las 101.962 filas del libro legado que reproducía el error. PostgreSQL descartable comprobó el guardado por lotes con datos sintéticos, incluidos un registro nuevo, un duplicado y una fila omitida.

La prueba HTTP de Mantenimiento en MariaDB descartable verificó el menú, las ocho acciones compartidas, el bloqueo de solicitudes simultáneas, la expiración y la lectura del resultado. También comprobó el acceso de administrador global, la validación del origen del POST y el estado de Rust en la misma página. Pasaron las siete pruebas del trabajador Laravel con SQLite en memoria y procesos simulados. La ejecución real de despliegues y reinicios usa los receptores de Linux descritos en DEPLOYMENT.md.

El trabajador puede cargar el mismo perfil PostgreSQL que Rust. El proceso hijo comprueba que se conectó a la base de la cola antes de ejecutar las migraciones. PostgreSQL reserva un bloqueo para la migración con ambos esquemas y, cuando usa nombres físicos con prefijo, restaura los nombres lógicos y vuelve a generar las vistas dentro de la transacción. Una consulta independiente lee la solicitud y permite cerrarla por su identificador a través de la vista de compatibilidad. El panel limita la espera de sus consultas y el servicio registra el resultado de cada solicitud.

En una base PostgreSQL descartable con nombres físicos, las siete acciones sin Git se ejecutaron con el trabajador real y liberaron la cola. Las pruebas también comprobaron avance rápido y comandos posteriores con Git simulado, rechazo del destino equivocado, bloqueo entre migraciones y recuperación de vistas y datos tras un fallo.

La vista nativa de Mantenimiento usa el mismo encabezado y los márgenes de Sucursales. Edge verificó la cuadrícula y la posición de las acciones de Rust por encima de la salida de estado a 1440 y 390 px.

Las tarjetas de Mantenimiento muestran las fechas de inicio y fin en `America/Guayaquil`. La conversión aplica al abrir la pantalla y al refrescar el estado. Se comprobó con distintas zonas locales y con una fecha que cambia de día al convertirse desde UTC.

## Revisión administrativa de aitrol_2026 - copia

El inventario se obtuvo de `php artisan route:list --json` ejecutado sobre `aitrol_2026 - copia` y se cruzó con los registros Axum. Los conteos de esta revisión toman las rutas web de los 12 prefijos de la tabla. Excluyen API, configuración ambulatoria y rutas transversales, que conservan su inventario general. Una coincidencia exige URI y al menos un método HTTP común.

| Módulo | Rutas de Laravel | Con ruta candidata en Rust |
| --- | ---: | ---: |
| Activos fijos | 56 | 56 |
| Auditoría | 2 | 1 |
| Caja y bancos | 72 | 72 |
| Clientes | 20 | 20 |
| Compras | 71 | 49 |
| Configuraciones | 55 | 53 |
| Contabilidad | 50 | 50 |
| Inventarios | 74 | 71 |
| Proveedores | 21 | 21 |
| Recursos humanos | 105 | 105 |
| Tributario | 62 | 0 |
| Ventas | 60 | 32 |
| **Total** | **648** | **530** |

Quedan 118 entradas de la muestra sin coincidencia por URI y método. La coincidencia estructural es 81,79 %. Las coincidencias requieren cotejar reglas de negocio, permisos, resultados y presentación antes de asignarles paridad. Los casos por revisar se concentran en Tributario, Ventas y Compras, además de rutas de Inventarios, Configuraciones y Auditoría.

### Inventario de formularios y tablas de la copia

En las plantillas Blade de los módulos administrativos se localizaron 81 archivos con formularios, tablas o referencias directas a estos componentes. El conteo incluye parciales y plantillas compartidas por varias rutas. Sirve como inventario de fuentes para la comparación por pantalla.

| Módulo | Plantillas candidatas |
| --- | ---: |
| Activos fijos | 3 |
| Caja y bancos | 3 |
| Clientes | 4 |
| Comercial, incluidas Compras y Ventas | 26 |
| Configuración | 18 |
| Contabilidad | 5 |
| Inventarios | 10 |
| Proveedores | 5 |
| Recursos humanos | 4 |
| Tributario | 3 |

Proveedores abre Comprobantes de pago, Cuentas por pagar, Pagos vencidos, Saldos por proveedor, Antigüedad de saldos y el formulario para registrar un pago. La cartera usa el corte solicitado y los comprobantes contabilizados, aplica los ajustes y muestra las reversiones según la fecha consultada. El formulario vincula el pago a la compra y usa el movimiento y el asiento de Caja y bancos.

Los listados de movimientos, ajustes, existencias, Kárdex y reportes de inventario muestran selectores de producto y bodega con búsqueda. Al consultar un enlace con un filtro ya elegido se conserva la selección, y el exportador mantiene los filtros del reporte.

La prueba HTTP en PostgreSQL descartable verificó los cinco listados de inventario, el aislamiento de sus catálogos, las tablas de cartera, el saldo a una fecha anterior, el permiso de lectura, el pago parcial sin duplicados, el rechazo de un exceso, las partidas del asiento y la restitución del saldo con la reversión. Sigue pendiente el cotejo visual en navegador con ambas aplicaciones autenticadas.

Rust sirve las 18 secciones de Recursos humanos. El cruce de rutas y métodos confirmó las 105 rutas web de `aitrol_2026 - copia`. La revisión de las plantillas Blade abarcó los encabezados, las columnas, los filtros, los formularios, las fichas y los controles de nómina. La ficha modal de Empleados activa la búsqueda de Personas desde el espacio de trabajo. Las ventanas de Nómina y Roles de pago conservan su encabezado, y la nómina cerrada o pagada permite descargar el CSV desde la misma ventana. Las operaciones nativas conservan el alcance por empresa y sucursal y los permisos por acción. Queda pendiente el cotejo visual en navegador con las dos aplicaciones autenticadas.

Pasaron 104 pruebas generales de Rust y la integración HTTP de Recursos humanos en PostgreSQL descartable. La integración abre las 18 secciones y sus formularios disponibles y comprueba el alta de empleados, la búsqueda de Personas, el aislamiento entre empresas y sucursales, las aprobaciones de vacaciones, el cierre, el desglose de roles, la descarga CSV y el registro del pago.

Inventarios abre Productos, Bodegas, Categorías, Marcas, Unidades de medida y Plantillas contables en sus rutas administrativas. El catálogo de Productos recupera de Laravel 13 en `aitrol_2026 - copia` la distribución de filtros y columnas, las acciones de fila, el detalle modal y la ficha de alta y edición con las pestañas General, Cuentas contables, Precios y costos, Imágenes y Documentación. Usa las tablas compartidas y conserva el asistente de Configuración inicial y la importación web de Rust. La API usa los permisos de Inventarios y su importación comparte el procesamiento de archivos y la confirmación web.

Pasaron 97 pruebas generales de Rust y las integraciones HTTP y de configuración inicial en PostgreSQL descartable. Las comprobaciones incluyeron alta, edición, cambio de estado con existencia, búsqueda por QR y vencimiento, descarga y retiro de una imagen, conflicto por una galería desactualizada, aislamiento entre empresas, autorización con token e importación CSV hasta su confirmación y finalización. Queda pendiente el cotejo visual de Productos en navegador contra la copia de Laravel.

Los selectores de los modales que se abren sobre el espacio de trabajo conservan una sola instancia. Las pruebas de Edge cubren controles estáticos, resultados remotos, ubicación en cascada, reapertura y límites de pantalla.

La protección compartida de Select2 evita que una etiqueta active el desplegable nativo al pulsar el control visible. Abarca los formularios administrativos, los diálogos del espacio de trabajo y las vistas clínicas con configuración propia. En Edge se comprobó la apertura con clic real y teclado en el modal de Usuarios.

La ficha de Usuarios mantiene visible el interruptor Activo/Inactivo. El estado se guarda al editar otra cuenta con permiso y se muestra bloqueado al editar la propia cuenta o una cuenta global protegida. En Datos generales se puede añadir o cambiar la foto JPG, PNG o WebP de hasta 10 MB con vista previa y almacenamiento privado.

Pasaron 71 pruebas de Rust y una integración HTTP ejecutada aparte sobre PostgreSQL descartable. La integración comprobó la nómina, los catálogos de Inventarios, el filtro de estado, el guardado de ambos estados de usuario y el rechazo al intentar desactivar la cuenta propia. También verificó el rechazo de una foto inválida, la carga y sustitución de una foto válida, la actualización del avatar y el rechazo a leer la foto desde otra empresa. En Edge se comprobó la vista previa, quitar la selección y enviar la foto desde el modal.

### Carga de archivos en formularios de la copia Laravel

| Pantalla | Carga revisada en Rust |
| --- | --- |
| Usuarios | Foto con vista previa, sustitución y lectura con acceso por empresa. |
| Empresas | Logo y selección de certificado. El guardado de certificados requiere una compilación con soporte de firma. |
| Caja y bancos | Importación de extractos CSV. |
| Compras | Lectura de factura XML y respaldo PDF, JPG, PNG o WebP. |
| Ambulatorio | Adjuntos PDF e imágenes JPG o PNG en los registros clínicos correspondientes. |
| Importaciones | Catálogo de productos por XLSX o CSV y Personas por XLSX. |
| Clientes y Proveedores | Carga de fotos o logotipo con vista previa, adjuntos privados y lectura autorizada por empresa desde la ficha. Las rutas de archivo de Proveedores comparten la convención de Laravel. |
| Productos | Carga de JPG, PNG o WebP, selección de portada, orden, retiro y lectura privada. El guardado comprueba la versión de la galería para detectar ediciones simultáneas. |
| Tributario | Pendiente el formulario de documentos de respaldo y la carga de archivos. |
| Ventas | Pendiente la carga de XML de retenciones recibidas. |

El respaldo contiene 859 archivos en los directorios de aplicación, configuración, migraciones, idiomas, módulos, recursos públicos, plantillas, rutas y pruebas. Todos tienen una ruta equivalente en el proyecto activo. Hay 53 archivos de contenido distinto y se conservan las versiones activas durante el traslado de funciones a Rust.

- **Trazabilidad de ventas y compras.** Se trasladó el árbol plegable con factura, documentos asociados, asientos, reversos, inventario, conceptos y cobros, más el directorio de documentos y el recorrido por fecha. Se reutilizan las clases, las hojas de estilo y la función JavaScript de Laravel que dibuja las conexiones y resalta sus destinos. El importe pendiente reutiliza el cálculo de cobros de Rust.
- **Documentos y reportes de Clientes.** El menú enlaza los archivos de facturas, retenciones, notas de crédito y débito, el listado de comprobantes y los cuatro reportes de cartera. Se conservan los permisos de lectura por opción. Los documentos y los cobros se filtran por empresa, sucursal y período. Los reportes calculan saldos históricos, días de vencimiento y movimientos al corte, y enlazan al estado de cuenta y al formulario de cobro cuando el usuario tiene permiso. Notas de venta conserva la vista informativa de Laravel. La comparación visual completa sigue pendiente.
- **Verificación de Clientes.** Pasaron las 61 pruebas generales de Rust y 11 consultas HTTP dirigidas en PostgreSQL descartable. Las consultas validaron el saldo de la factura, el corte, comprobantes, permisos y aislamiento entre dos empresas y dos sucursales. En navegador se abrieron los diez destinos y la pestaña de estado de cuenta. La integración general con PostgreSQL se detuvo antes de Clientes en la actualización de un centro de costos. La evidencia de Clientes procede de las consultas dirigidas y de la navegación de prueba.
- **Menú administrativo.** El primer cruce del menú activo en una base descartable encontró 75 enlaces nativos de 118 destinos administrativos. Las entregas posteriores incorporaron los destinos de Activos fijos y Recursos humanos. La tabla actual mide rutas HTTP y la comprobación funcional se registra por flujo.
- **Ventas, Compras y Proveedores.** Se habilitaron Anulaciones y Reportes de Ventas y Compras, incluidas las vistas de detalle, la exportación CSV y Compras pendientes. Proveedores abre los archivos de facturas, retenciones y notas de crédito y débito. Liquidaciones de compra conserva la vista informativa de la versión original.
- **Verificación de esta entrega.** Pasaron 62 pruebas generales de Rust y 22 comprobaciones HTTP con PostgreSQL descartable. Las consultas verificaron CSV, vigencia, neto, cantidades pendientes, comprobantes, permisos y aislamiento por empresa. En navegador se abrieron Anulaciones de Ventas, Reportes de Compras, Compras pendientes y la factura de compra desde Proveedores. Queda pendiente la comparación visual completa contra Laravel.
- **Listas y visores de Ventas y Compras.** Las listas muestran las columnas de auditoría y el resumen de paginación de Laravel. El detalle abre la hoja de factura dentro del modal desde el número o la acción de la fila. El visor de compra conserva la consulta del cotejo y permite previsualizar y descargar el respaldo. En navegador se cotejaron las dos listas y los dos modales con los mismos datos en la copia Laravel y en Rust. Ambos visores midieron 944 px de ancho en el escritorio probado. Coincidieron los totales y el saldo de la factura de venta. Pasaron 62 pruebas generales y 12 comprobaciones HTTP dirigidas en PostgreSQL descartable, incluida la descarga de un respaldo y el rechazo de acceso entre empresas. La descarga del PDF autorizado del SRI sigue pendiente.
- **Logo en facturas de venta.** Configuración → Empresas permite cargar y previsualizar el logo de la empresa activa con permiso de actualización. El logo se guarda en la identidad compartida con Laravel y aparece en el encabezado del visor de Ventas y del archivo de Clientes. La actualización usa una transacción con bloqueo de la empresa y conserva los datos del certificado. Pasaron 63 pruebas de Rust y 10 comprobaciones HTTP en PostgreSQL descartable, incluidas la carga, el reemplazo, los permisos, el aislamiento entre empresas y los visores de Ventas, Clientes y Compras. La pantalla de Empresas cubre la gestión del logo.
- **Administración de Empresas.** Rust incorpora el directorio de la empresa activa, la búsqueda, el detalle con logo y las pestañas General, Ubicación, Logo y firma y Configuración. Las tarifas fiscales se consultan, crean y editan por vigencia con precisión decimal y aislamiento por empresa. Pasaron 64 pruebas de Rust y 22 comprobaciones HTTP en PostgreSQL descartable. En navegador se abrieron el detalle, las pestañas de edición y Nueva tarifa desde el espacio de trabajo. Queda pendiente el cotejo visual automatizado con Laravel y la aceptación de un PKCS#12 válido en una compilación con OpenSSL.
- **Caja y bancos.** Los diez listados web y los nueve detalles navegan desde el menú de Rust. Los listados usan búsqueda, paginación y los filtros aplicables de cuenta, fecha, estado y extracto. Los estados de conciliación, el libro por moneda y su CSV se consultan con la empresa y sucursal activas. Conciliar y desconciliar exigen permiso de actualización, bloquean la cuenta y el extracto y guardan el historial en la misma transacción. Para conciliar se valida la partida por cuenta, importe, signo y disponibilidad.
- **Verificación de Caja y bancos.** Pasaron las 61 pruebas generales y la integración HTTP en PostgreSQL descartable. La integración abrió los diez listados y probó filtros, aislamiento por empresa y sucursal, totales, CSV, conciliación, reversión y auditoría. En navegador se verificó la apertura desde el menú, el selector de cuentas y la fila del extracto con sus acciones. Sigue pendiente la comparación visual con Laravel.
- **Pruebas de trazabilidad comercial.** Pasaron 61 pruebas generales de Rust y la integración HTTP en PostgreSQL descartable con dos empresas. La integración comprobó retención y reversión, cobro, conciliación, enlaces y respuestas 404 desde otra empresa. La prueba de referencia de la nota de crédito de Laravel pasó en SQLite en memoria con 12 aserciones. En navegador se abrió **Ver trazabilidad** desde el listado de ambos sistemas con una misma venta sintética. Ambos modales pasaron de 736 px contraídos a 1168 px desplegados y mostraron las mismas ramas y conexiones. Los tamaños móviles y los casos de compra siguen pendientes.
- **Escrituras web de Caja y bancos.** Los listados de Rust enlazan el alta y la edición de cuentas, la apertura y el cierre de caja y la importación de extractos. Las escrituras usan el contexto activo de empresa y sucursal. El cierre conserva el saldo del libro y exige justificar diferencias. La importación valida referencias e importes y registra el extracto en una transacción. Se probaron la lectura de CSV, los importes exactos y el rechazo de valores inválidos. La integración de estas escrituras con MariaDB descartable quedó pendiente por el bloqueo de la conexión local.
- **Verificación de esta etapa.** Pasaron 63 pruebas Rust, incluida la composición del router comercial. Quedaron fuera tres pruebas de sockets locales y 19 integraciones marcadas como dependientes de infraestructura. En Laravel de referencia pasaron dos pruebas de Caja y bancos con 66 aserciones en SQLite en memoria. Para esas pruebas se agregó una sucursal a cada empresa en una copia temporal de los datos de prueba y se redirigió la compilación de Blade.
- **Configuración inicial.** La URL plural de Laravel para finalizar el asistente abre la misma operación nativa que la URL singular de Rust y mantiene sus comprobaciones de permisos y configuración.
- **Comparación de vistas con la copia Laravel.** En Caja y bancos se trasladaron el encabezado adaptable, el menú de acciones por fila, los distintivos de estado, la paginación, las fechas de auditoría de Guayaquil y las referencias a asientos. Se cotejaron el orden de campos y las etiquetas de los detalles, el interruptor de cuentas, los formularios de caja y conciliación y el selector de extractos. En Empresas se igualaron el estado del listado y la presentación del detalle con logo. Pasaron 64 pruebas de Rust, incluida la comprobación de acciones por permiso y estado, y las dos pruebas de Laravel con 66 aserciones. La comparación se hizo sobre las plantillas y los componentes de la copia. Queda pendiente el cotejo pixel a pixel con ambas aplicaciones autenticadas sobre los mismos datos.
- **Movimientos manuales de Caja y bancos.** Rust abre los formularios y selectores nativos de ingresos, egresos, transferencias, depósitos y notas bancarias. El registro valida empresa y sucursal, moneda, apertura de caja, saldo y fecha. Los reintentos reconocen la operación original y rechazan cambios con la misma clave. La reversión conserva el movimiento original y exige desconciliar primero las partidas vinculadas. El movimiento, sus partidas, los saldos y el asiento contable aplicable se guardan en una sola transacción. Queda pendiente la prueba de persistencia de este flujo sobre una base descartable.
- **Activos fijos web.** Rust abre los diez destinos desde el menú. Incluye catálogos jerárquicos, alta y edición de bienes, adquisiciones, traslados, asignaciones, bajas, depreciación consecutiva, órdenes de mantenimiento y reportes con CSV. Las escrituras verifican el contexto de empresa y sucursal, el estado de los bienes y las vinculaciones. Alta, baja y depreciación publican sus asientos en la misma transacción cuando la integración está vigente. La desactivación de un subtipo o ubicación revisa los bienes activos de todas las sucursales de la empresa. Quedan pendientes el cotejo en navegador, la integración de persistencia en Rust con una base descartable y el API con token.
- **Referencia de Activos fijos.** Pasaron dos pruebas de Laravel con 70 aserciones en SQLite en memoria. La copia temporal de la prueba recibió una sucursal por empresa y vinculó la compra sintética con su sucursal. Las pruebas verificaron formularios y selectores, alta, traslados, asignación, mantenimiento, baja, depreciación, CSV y aislamiento entre empresas en Laravel.
- **Pendientes administrativos.** Quedan las API con token de Activos fijos y Caja y bancos, los flujos de Tributario y las operaciones sin cotejar de los módulos con implementación parcial. El inventario de `aitrol_2026 - copia` registra Recursos humanos como módulo web.

## Transferencias de inventario

- El menú abre **Transferencias y guías de remisión** en Rust. La vista lista traslados entre bodegas de la empresa, filtra por el período activo, permite abrir el detalle del movimiento y muestra las partidas del kárdex.
- El registro conserva el costo promedio de la bodega de origen y valora el ingreso en el destino. La clave de operación reconoce reintentos. Con cuentas contables autorizadas y un período abierto se registra el asiento en la misma transacción que el movimiento.
- La confirmación de recepción registra al responsable, el resultado y las novedades desde la sucursal de destino. La reversión puede aplicarse a una parte o a todo el saldo pendiente y mantiene la trazabilidad con el traslado original. Se conserva el costo de salida y el redondeo acumulado del asiento. La reversión de todo el saldo invalida las guías internas pendientes de firma y conserva los XML firmados y autorizados.
- La guía valida el transporte y las series SRI de origen y destino. Guarda el XML 1.1.0, el secuencial y la clave de acceso de 49 dígitos. La consulta permite descargar los XML disponibles e imprimir un borrador. El PDF reproduce la vista previa o el RIDE cuando hay una autorización guardada que coincide con la guía. Quedan pendientes la firma, el envío y la consulta al SRI.
- La prueba de referencia de Laravel para transferencias valoradas pasó en SQLite en memoria con 131 aserciones y respuestas simuladas del SRI.
- Pasaron 60 pruebas generales de Rust y la integración HTTP en PostgreSQL descartable con el esquema de Laravel. Esta integración comprobó el aislamiento por empresa y sucursal, la reversión ante un fallo contable, los reintentos, el redondeo de los asientos, la clave de la guía y la conservación del XML autorizado al revertir el traslado.
- La integración HTTP también verificó la impresión del borrador, la apertura del PDF, la descarga del RIDE y el rechazo de una autorización perteneciente a otra guía. Se renderizaron y revisaron la vista previa y el RIDE con datos sintéticos.
- Los formularios de alta de esta etapa son para transferencias. Los otros tipos de movimiento, la API de Inventarios y la comparación visual con Laravel continúan pendientes.
- **Ver estado e historial** muestra el número, la clave de acceso, la disponibilidad de los XML y los eventos de preparación o anulación de la guía. La bitácora guarda fecha y usuario en la misma transacción que el cambio. Un reintento sobre el XML guardado conserva el documento y su historial.
- El generador valida el XML con `roxmltree`. OpenSSL y el soporte TLS quedan como dependencias opcionales de `sri-emision`. El flujo actual termina en XML preparado y pendiente de firma.

## Consultas adicionales del menú

- **Ventas** abre las cotizaciones y las notas de crédito y débito existentes. **Compras** abre órdenes de compra y notas de crédito y débito. Cada pantalla lista los documentos de la sucursal y el período seleccionados y permite abrir el detalle.
- **Inventarios** abre movimientos, ajustes, existencias, Kárdex y reportes. El reporte exporta el mismo filtro en CSV. El acceso rápido **Nueva factura** abre el formulario de ventas que ya está disponible en Rust.
- Las nuevas opciones de documentos y ajustes cubren la consulta. El alta y la edición se completan al migrar cada operación.
- La integración HTTP en PostgreSQL descartable verificó el historial sin duplicados, el aislamiento de guías y documentos, el filtro de existencias por sucursal, el CSV y la apertura de las nuevas listas y sus detalles.

## Comandos nativos de terminal

- Se incorporan los pares `token` y `revocar-token` de Personas, Clientes, Proveedores, Usuarios, Inventarios, Comercial, Activos fijos, Caja y bancos, Contabilidad y Tributario. Mantienen los alcances y vencimientos por módulo. La emisión guarda la huella SHA-256 y devuelve la credencial una vez. La revocación comprueba el titular y el alcance del módulo.
- `aitrol:facturas-programar` consulta la fecha de Guayaquil, bloquea cada recurrencia, prepara el borrador y avanza la fecha en la misma transacción. Conserva el día original en frecuencias mensuales y anuales y recupera fechas que ya tienen un borrador. La confirmación del borrador y la recurrencia desde la interfaz mantienen su estado de migración previo.
- `ambulatorio:vademecum-fda <ndctext.zip>` lee el ZIP local, actualiza las presentaciones humanas de la FDA y conserva la vigencia anterior si el lote falla. El importador conserva las filas de otras fuentes.
- Pasaron 60 pruebas generales de Rust y tres integraciones en PostgreSQL descartable. Se verificaron la huella, vigencia y revocación de credenciales, el salto de enero a febrero en año bisiesto, la recuperación de borradores existentes y la reversión ante un lote de vademécum inválido. El ejecutable también importó un ZIP comprimido desde la terminal. Pasaron dos pruebas de referencia de Laravel con 26 aserciones.
- Los comandos usan el perfil `AITROL_CONFIG_NATIVA`, o el `.env` del proyecto cuando no se indica un perfil. Quedan pendientes la restauración del menú, la importación GeoNames, la creación e invitación de usuarios, la recuperación de contraseñas, el mantenimiento programado y el gestor de migraciones de esquema.

## Catálogos y reportes contables

- **Plan de cuentas** conserva el árbol, la búsqueda, los saldos existentes y el detalle con auditoría. El alta propone el primer código auxiliar libre y vuelve a calcularlo bajo bloqueo al guardar. La empresa y el grupo activo determinan la clase contable. El servidor distingue la edición de auxiliares de la consulta de grupos.
- **Períodos contables** lista, detalla, abre y cierra períodos. La apertura valida fechas y solapamientos. El cierre registra el motivo y el usuario y bloquea períodos futuros o ya cerrados. La escritura se coordina con los asientos mediante el bloqueo de empresa que usa Laravel.
- **Centros de costos** permite buscar, consultar, crear y editar centros. Conserva código, descripción, estado, autor y fecha. Los permisos de lectura, creación y actualización se aplican junto con la empresa y la sucursal.
- **Estado de situación financiera** consulta los asientos hasta la fecha de corte, presenta activos a la izquierda y pasivos y patrimonio a la derecha y conserva siete cuadros de totales. Calcula liquidez corriente, prueba ácida, liquidez inmediata, capital de trabajo y tres indicadores de endeudamiento y patrimonio. La vista permite imprimir y exportar en CSV.
- **Balance de comprobación** presenta saldos de apertura y cierre y débitos y créditos del intervalo. **Estado de resultados** calcula ingresos, costos y gastos del intervalo. Ambos reportes tienen filtro de fechas, paginación y CSV.
- Pasaron 56 pruebas generales de Rust y la integración HTTP con el esquema de Laravel en PostgreSQL descartable. La integración verificó permisos, aislamiento por empresa, código auxiliar libre, solapamiento y cierre de períodos, indicadores, saldos por fecha y el contenido de los tres CSV.
- Esta etapa añadió 27 coincidencias estructurales web. Los asientos manuales y dos reportes adicionales se registran en la etapa siguiente.
- En Laravel con SQLite en memoria pasaron las dos pruebas de referencia del estado de situación y la de asientos con siete reportes. La prueba web de pantallas y cierre recibió HTTP 302 al abrir Asientos antes de probar el cierre.

## Asientos manuales, Libro diario, Mayorización y reglas contables

- **Asientos contables** lista el período activo, muestra las partidas y registra operaciones de 2 a 100 partidas. Valida la partida doble en centavos, las cuentas auxiliares activas, los centros de costos, los movimientos patrimoniales y la clasificación del efectivo. El número y las partidas se guardan en la misma transacción que la cabecera.
- Las claves de operación reconocen reintentos del mismo asiento. Una prueba comprobó la huella de Laravel para texto con acentos y barras. El servidor bloquea claves reutilizadas con otros importes o conceptos.
- La reversión de un asiento manual invierte Debe y Haber y conserva centro, detalle y clasificación patrimonial. Vincula ambos asientos y evita una nueva reversión. Las operaciones automáticas se revierten desde su módulo de origen.
- **Libro diario** y **Mayorización** consultan por fechas y exportan CSV. Mayorización acepta una cuenta o todas y parte del saldo previo al intervalo. Los totales y las páginas comparten una lectura consistente.
- **Contabilización automática** edita las reglas y la fecha de inicio. Valida la clase y el carácter de efectivo de las cuentas, comprueba que las cajas estén en USD y evita asignarles la misma cuenta de efectivo. Lee configuraciones previas de Laravel con mapas vacíos.
- Esta etapa añadió 15 coincidencias estructurales web. Los cuatro reportes restantes del menú se incorporan en la etapa siguiente.
- La prueba de referencia de Laravel para asientos y siete reportes pasó con SQLite en memoria. La prueba de contabilización operativa recibió HTTP 422 al crear la caja de prueba porque faltaba el identificador de sucursal.
- Pasaron 57 pruebas generales de Rust y la integración HTTP con PostgreSQL descartable. Se verificaron el bloqueo de períodos cerrados, la reversión con una cuenta inactiva, la reapertura del detalle de asientos, la paginación del Diario, los totales y saldos de Mayorización y el guardado de las reglas.
- También pasó la prueba de regresión de sucursales, panel y documentos comerciales en una base PostgreSQL descartable independiente.

## Flujo de caja, patrimonio y centros de costos

- **Estado de flujo de caja** calcula los saldos inicial y final y agrupa las entradas y salidas por el efectivo neto de cada asiento. Los traspasos quedan fuera de las actividades y el cuadro de diferencia identifica el movimiento del efectivo sin clasificación reportable.
- **Estado de cambios en el patrimonio** toma las clasificaciones de cada partida, separa los movimientos del período y conserva la fila del resultado acumulado pendiente de traspaso.
- **Resultados y movimientos por centro de costos** consultan todos los centros de la empresa, uno específico o las partidas sin asignación. Los centros inactivos quedan disponibles para consultar el histórico. Los totales cubren todo el filtro y el CSV incluye todas las filas.
- Pasaron las 57 pruebas generales de Rust y la integración HTTP con PostgreSQL descartable. La integración verificó las ocho rutas, la diferencia de efectivo, los aportes y el resultado acumulado, la paginación, el CSV completo y el rechazo de un centro de otra empresa. La prueba de referencia de Laravel para resultados, movimientos y reversiones por centro pasó con SQLite en memoria y 28 aserciones.
- El menú de Contabilidad incorpora los cuatro destinos. Las ocho rutas de consulta y descarga web se suman a la matriz. La comparación visual y la prueba de estos reportes en MySQL quedan pendientes.

## API de reportes contables

- Las 18 rutas de consulta y exportación de los nueve reportes operan en `/api/v1/contabilidad/reportes`. Los importes se devuelven como cadenas decimales en JSON. Los informes que admiten paginación incluyen enlaces y totales del filtro completo. El balance financiero devuelve los indicadores al corte y la Mayorización exige elegir una cuenta para descargar el CSV.
- Rust usa los tokens Sanctum guardados por Laravel. Verifica vencimiento, usuario activo, empresa del titular, configuración inicial, alcance `contabilidad:leer` o comodín, y permiso de cada reporte. El límite de 60 solicitudes por minuto y usuario se aplica en cada proceso Rust.
- Pasaron las 58 pruebas generales de Rust y la integración HTTP de las 18 rutas en PostgreSQL descartable. La integración verificó los importes y las descargas, la paginación, el saldo acumulado de Mayorización y el rechazo por token vencido, revocado, de otra empresa, sin alcance o sin permiso. También verificó el bloqueo por configuración inicial pendiente y el registro del último uso del token.
- Las dos pruebas de referencia de Laravel para reportes contables y centros de costos pasaron con SQLite en memoria y 74 aserciones.

## API de operaciones contables

- Rust incorpora las 18 rutas de cuentas, centros de costos, períodos, asientos e integración contable. Junto a los reportes, el inventario ubica las 36 entradas de la API v1 de Contabilidad en el router nativo.
- Las consultas devuelven los datos y la auditoría del registro. Los listados conservan la búsqueda y la paginación. El listado de asientos mantiene el período en los enlaces cuando el cliente lo envía.
- Las escrituras reutilizan las transacciones de las pantallas web y exigen `contabilidad:escribir` y el permiso de alta o actualización. El alta devuelve el registro creado y la cabecera `Location`. Los asientos conservan la clave de operación, el balance Debe/Haber, los centros de costos y el vínculo de reversión. El cierre del período impide registrar nuevas partidas en sus fechas.
- Pasaron las 58 pruebas generales de Rust y la integración HTTP en PostgreSQL descartable. La integración recorrió las 18 rutas incorporadas y las 18 de reportes. Verificó la auditoría, los permisos de alta y actualización, el rechazo de recursos de otra empresa, el reintento de un asiento, la reversión con el mismo centro de costos y el bloqueo después del cierre.
- Tres pruebas Laravel de referencia pasaron con SQLite en memoria y 97 aserciones. El cotejo integral de respuestas entre ambas aplicaciones y la ejecución en MySQL de estas rutas quedan pendientes.

## Menú y administración nativa

- El menú lateral abre las pantallas nativas de **Administrar menú**, **Roles y permisos**, **Usuarios**, **Ubicaciones**, **Catálogos de Ambulatorio** y **Bitácora** cuando corresponden al acceso del usuario. La estructura se carga del menú existente y respeta el orden personal guardado.
- Esta etapa dejó 22 destinos configurables enlazados. La tabla de inventario incluye también los enlaces de las etapas posteriores.
- Administrar menú usa el catálogo de destinos configurado en Laravel. Protege las opciones de sistema, valida el grupo padre y evita ciclos. En PostgreSQL, el orden máximo es 32767 por el tipo de la columna existente.
- Rust guarda roles, asignaciones y permisos directos por empresa. Los usuarios se vinculan con Personas y las cuentas nuevas usan una clave temporal con cambio obligatorio. La invitación por correo, la carga de fotos y el cotejo visual de las pantallas siguen pendientes. La consulta de una foto existente usa el almacenamiento privado.
- **Vista de Usuarios.** La tabla nativa recupera la cabecera, la búsqueda, la paginación y las acciones de la vista Laravel 13. Crear y editar abren el formulario sobre la tabla con las pestañas Datos generales y Ubicación. La prueba de vista comprueba los atributos del modal, la acción de guardado, la búsqueda y la paginación. Quedan pendientes la comprobación en navegador y la comparación de las escrituras con una base descartable.
- Ubicaciones mantiene el catálogo compartido de países, provincias y ciudades. Las altas quedan reservadas al administrador global. Los selectores dependientes recuperan la ubicación guardada y devuelven resultados paginados para buscar.
- Bitácora lee los registros existentes y filtra por ámbito, nivel, módulo, usuario y fecha. La vista de sistema y la que reúne varias empresas se habilitan para administradores globales. El registro general de eventos en Rust y la auditoría del cambio de pestaña siguen pendientes.
- Pasaron 56 pruebas generales y la integración HTTP seleccionada en PostgreSQL descartable. La integración verificó el alta, la edición y la separación por empresa, la jerarquía del menú, los permisos directos, los filtros de auditoría y las altas geográficas. Edge verificó los selectores dependientes de Ubicaciones con datos ficticios a 390 y 1600 píxeles.
- Dos pruebas de referencia de accesos y ubicaciones en Laravel redirigieron con HTTP 302 antes de llegar al comportamiento bajo prueba. La referencia usa usuarios de prueba sin una empresa activa. La equivalencia diferencial sigue pendiente.

## Cambios de la entrega de selectores y contexto

- Las 13 declaraciones HTML de `select` nativas tienen proveedor AJAX y se inicializan mediante Select2. Se agregaron los catálogos de opciones fijas y se preservaron los valores actuales y las elecciones guardadas.
- La URL Laravel de preferencias del panel y el formulario de entrada en la raíz ya tienen un handler nativo. Sus pruebas diferenciales quedan pendientes.
- Rust sirve jQuery 3.7.1 y Select2 4.0.13 desde el origen de Aitrol. La apertura sin texto devuelve el catálogo cuando tiene menos de 20 opciones. Desde 20 se pide escribir y la búsqueda devuelve hasta 20 resultados por página.
- El panel envía a la pantalla de contexto cuando debe elegirse una sucursal. La validación rechaza sucursales ajenas. La ruta de Laravel acepta solicitudes de formulario y JSON.
- Rust y Laravel presentan tarjetas para las sucursales de la empresa. La selección inicial guarda el año actual de Ecuador. Las pruebas HTTP con PostgreSQL descartable verificaron esa selección, el rechazo de una sucursal ajena y el cambio posterior de período.
- El menú admite el orden vacío para restablecer solo la preferencia del usuario en su empresa. El bloqueo de credenciales devuelve JSON con el campo de error y el tiempo de espera.
- Pasaron 39 pruebas nativas y las dos integraciones PostgreSQL con tablas temporales. Las pruebas comprueban la entrega de los archivos locales, la apertura con 19 y 20 opciones, la contabilización de inventario y el restablecimiento aislado del menú.
- La línea base de Laravel se ejecutó en SQLite en memoria. Pasaron 6 de 12 pruebas de contexto y menú. Las seis fallas incluyen aserciones de menú y paginación y un documento de prueba que omite forma de pago e IVA.

## Bloqueos y siguiente entrega

El entorno local carece de la instalación de Playwright para ejecutar la comparación. Los efectos contables, documentos e integraciones que faltan por cotejar tienen sus matrices de apoyo.

- **ERP administrativo**. Completar edición y anulación de órdenes de compra, solicitud previa y presupuestos, operaciones de Ventas e Inventarios, Caja y bancos, Activos fijos, Recursos humanos y flujos tributarios. Verificar la API con token, procesos de cola y reportes con casos de referencia por flujo.
- **Hospitalización**. Migrar la agenda quirúrgica con quirófanos, disponibilidad, reprogramación y etapas. Completar el autoguardado visual y la consulta de secciones de Emergencia, y los filtros y el censo de egresados de Recepción.
- **Ambulatorio**. Completar el autoguardado y edición de borradores de receta, los flujos restantes de secciones clínicas y el cotejo visual de ficha e impresión con Laravel.
- **Vicky**. El panel administrativo de Rust carga el asistente y atiende `POST /asistente/vicky` en el mismo origen del navegador. La consulta nativa usa sesión, empresa, permisos y sucursal cuando corresponde. Ventas, compras, bancos, cartera, directorios y contabilidad se consultan localmente. Las guías de módulos admiten Vicky Core por HTTP en red privada, con un identificador de empresa derivado y sin enviar la pregunta libre ni datos del ERP. Quedan pendientes la paridad de interpretación libre, valoración y correo.
- La prueba HTTP con MariaDB descartable verificó el origen público leído desde el perfil, la sesión, el rechazo de otro origen, ventas y cartera. Una instancia local simulada verificó el protocolo de Vicky Core y Edge verificó que el botón abre el chat y muestra la respuesta.

### Accesos clínicos y PostgreSQL

- El menú de usuario muestra **Ambulatorio** y **Hospitalización** según el permiso de lectura de la empresa activa. Durante el arranque, los accesos llevan a Configuración inicial. Al completar el arranque, abren `/ambulatorio` y `/hospital` directamente.
- Rust admite PostgreSQL para agenda diaria y semanal, búsqueda, filtros, turnos, reprogramación, recepción ambulatoria, transiciones de atención, bitácora y recursos clínicos. Hospitalización abre el tablero, lista camas y consulta los censos por unidad. Cirugía muestra el censo y permite las solicitudes del servicio.
- De 54 entradas HTTP de Ambulatorio, Hospitalización y los catálogos ambulatorios, 40 tienen coincidencia estructural y 14 carecen de coincidencia automática. La prueba HTTP de Rust con PostgreSQL descartable verifica accesos, agenda, autoguardado, triaje, perfil clínico, cobertura, antecedentes, órdenes vinculadas, adjuntos y separación de empresas.
- **Nuevo turno** carga los profesionales habilitados y los catálogos de la empresa al abrir la agenda. La búsqueda en Personas recupera la filiación y deja habilitar su edición. El turno conserva el indicador de cortesía y una referencia de reserva para reintentos. Las altas de catálogo se abren en otra pestaña y las opciones se actualizan al volver sin perder el formulario. El alta de profesionales está disponible para administradores y crea una cuenta de Ambulatorio con cambio obligatorio de contraseña.
- La paridad clínica sigue parcial. En Ambulatorio están pendientes el editor con selecciones estructuradas de antecedentes y los catálogos de sugerencias. Rust conserva las recetas históricas de texto libre y las selecciones de antecedentes previamente registradas al actualizar su observación.
- **Hospitalización → Admisión hospitalaria** busca por identificación, recupera o crea el registro en Personas y permite registrar el ingreso con responsable y cama. El motivo y el grupo sanguíneo se guardan con el cifrado de Laravel. El sexo registrado, el grupo sanguíneo y su fuente también actualizan el perfil clínico compartido.
- **Recepción y gestión de camas** muestra un mapa en Rust agrupado por piso y sala o habitación, basado en el tablero de Aitrol Borja. Incluye filtros por piso, unidad y estado, creación de pisos, salas y camas y cambios operativos autorizados. La migración compartida conserva las ubicaciones anteriores bajo **Sin piso asignado** hasta configurarlas.
- La ficha registra traslados, egresos e historial de movimientos. Al liberar la asignación, la ficha pasa la cama a **En limpieza**. El mapa ofrece la confirmación de limpieza para devolverla a **Disponible** y deriva la ocupación de las estancias activas. Se consultaron [HL7 FHIR Location](https://hl7.org/fhir/R4/location.html), [limpieza hospitalaria de CDC](https://www.cdc.gov/healthcare-associated-infections/hcp/cleaning-global/procedures.html), [Epic Hospital Patient Flow](https://www.epic.com/software/hospital-patient-flow/) y [Oracle Health System Operations](https://www.oracle.com/health/clinical-operations/systems-operations/).
- Una prueba HTTP de Rust en MariaDB descartable comprobó el catálogo de pisos, salas y camas, filtros combinados, rechazo de registros de otra empresa, bloqueo ante estados desactualizados, admisión en una cama liberada y retorno a limpieza al egresar.
- El mapa incorpora accesos por piso, ocupación por habitación y el movimiento físico de camas de Borja. Se puede arrastrar una cama sin estancia activa o elegir el destino desde su tarjeta. Rust conserva el código y el estado, valida empresa, origen y duplicados y actualiza la unidad y la habitación en una transacción. La prueba HTTP en MariaDB descartable verificó reintentos, restricciones y la nueva ubicación en Admisión. Edge verificó el realce del destino y la confirmación mediante arrastre y botón en dos tamaños de pantalla.
- El mapa ordena las camas por código numérico sin distinguir mayúsculas. Cada tarjeta abre una ficha operativa con piso, habitación, unidad, estado y acciones según permisos. Los datos de la estancia activa se consultan al abrir la ficha, bajo el permiso de lectura clínica de la empresa activa. La prueba HTTP en MariaDB descartable verificó el orden al devolver una cama y la separación de los datos clínicos por permiso y empresa. Edge verificó la ficha, la navegación por teclado y los accesos de gestión en dos tamaños de pantalla.
- Cada sala o habitación admite un color propio elegido desde el alta o desde **Cambiar color** en el mapa. El modo **Automático** toma el color de la unidad y distingue en dorado los espacios llamados Quirófano o Quirófanos. La prueba HTTP verificó la migración y el cambio de color en MariaDB descartable, la conservación de habitaciones y camas y los permisos por empresa. Edge comprobó los colores distintos dentro de una misma unidad y el selector en escritorio y móvil.
- La portada de Hospitalización incorpora los iconos y el catálogo de servicios cotejados con `aitrol_borja`. Los módulos usan un encabezado común y las fichas muestran los accesos, solicitudes abiertas y resultados completados de la estancia según el perfil. Altas permite consultar estancias activas y egresadas y abrir su ficha autorizada.
- Las páginas de entrada de los 19 servicios y Recepción usan el patrón de Ambulatorio con tarjetas, filtros y bandejas paginadas. Los filtros se ejecutan en la consulta del servicio y conservan el alcance de empresa. La integración HTTP en PostgreSQL descartable comprobó los 19 accesos y filtró pacientes, prioridad, fechas, resultados y camas por unidad y estado.
- **Resultados clínicos** reúne las solicitudes completadas de las áreas autorizadas. **Radioterapia** y **Quimioterapia** registran solicitudes y seguimiento cifrado por estancia, con permisos propios. La gestión especializada de planificación radioterápica, protocolos aprobados y administración de ciclos de Borja sigue pendiente.
- La prueba HTTP específica de Hospitalización en PostgreSQL descartable verificó las cuatro rutas nuevas o habilitadas, la creación idempotente de solicitudes, la transición a resultado, el egreso, los permisos y el rechazo de consultas y escrituras de otra empresa.
- En PostgreSQL descartable se verificaron el alta de un paciente, el bloqueo de ingresos duplicados, el aislamiento entre empresas, las transiciones de cama y la lectura del motivo, el grupo sanguíneo y el perfil cifrados por Rust con el descifrador de Laravel.
- La ficha nativa de Ambulatorio ya abre la sección de trabajo con **+** y la consulta paralela con **ojo**. En vista dividida, **Resumen del paciente** y **Secciones clínicas** se pliegan y se abren con el mouse. Rust consulta la identidad, el contacto, los próximos turnos, la bitácora y el índice de registros completos por paciente y empresa. Las tarjetas muestran conteo, tipo del último registro, fecha y profesional.
- La prueba HTTP en PostgreSQL descartable confirmó ambas vistas en un turno atendido, el cierre tras registrar una consulta completa, la exclusión de borradores y el bloqueo de solicitudes de otra empresa. Edge verificó los dos paneles y los bloques plegables con los mismos datos de prueba.
- La vista de **Consultas y evoluciones** de Rust lee y autoguarda notas con el esquema existente. El diagnóstico admite **Presuntivo** y **Definitivo** y selección del catálogo CIE-10. La nota completa alimenta el resumen de la visita y se puede consultar desde el panel del ojo. El autoguardado protege las revisiones y acepta reintentos de la misma versión.
- En vista dividida los formularios pertenecen al panel izquierdo y el panel derecho consulta el historial. Rust aplica el estado del turno y el permiso de escritura de Laravel. En un turno atendido conserva la consulta original y permite una evolución con diagnóstico, CIE-10, examen, signos, plan, control e indicaciones.
- Los resultados vinculados validan la orden pendiente y los registros de procedimiento se enlazan con el procedimiento de la misma atención. Los adjuntos PDF, JPG y PNG se guardan cifrados con el formato de Laravel, en la misma transacción que su registro.
- La ficha nativa permite agregar alergias desde Antecedentes y alergias, también en turnos atendidos. Guarda el tipo, el alérgeno y la reacción u observaciones en el historial cifrado. La prueba HTTP en MariaDB descartable verificó la validación, los reintentos, la compatibilidad con registros previos, el resumen y la receta impresa en otra atención del paciente, y el aislamiento entre empresas.
- El modo nativo usa `APP_KEY` y `APP_PREVIOUS_KEYS` de la configuración de Laravel para las notas. La prueba HTTP verificó que Rust abre una nota cifrada por Laravel y que Laravel descifra la versión actualizada por Rust, además del rechazo de un código CIE-10 ajeno al catálogo y de una revisión obsoleta.
- Edge verificó con datos ficticios la ficha de tres columnas, el selector CIE-10, los dos paneles y las barras plegables en escritorio, y la navegación en pantallas de 1.024 y 390 píxeles.
- Las tarjetas de secciones clínicas de Rust usan columnas según el ancho disponible y encabezados alineados. Edge verificó los títulos, los botones y las filas en el resumen, la vista de trabajo y la vista dividida entre 320 y 1.900 píxeles.
- La opción `AITROL_CLINICA_LARAVEL_ORIGIN` permite abrir Ambulatorio desde Rust en el origen de Laravel. La prueba HTTP verificó que el enlace conserva el turno y la sección seleccionada y que Hospitalización se sirve en Rust. La prueba clínica nativa pasó en PostgreSQL descartable con esa opción desactivada.
- Rust busca la dirección clínica en el `.env` del proyecto cuando el perfil de base no la define. En una atención cerrada de prueba, Edge verificó la sección abierta con **+** y el panel paralelo con **ojo**. Con ambos paneles abiertos, **Resumen del paciente** y **Secciones clínicas** se despliegan al pasar el mouse sin desplazar el trabajo.
- En Nueva factura de venta, Laravel y Rust colocan las nuevas líneas al inicio y las envían en el orden visible.

### Sucursales, acceso y documentos fiscales

- Rust registra las seis entradas de Laravel para listar, crear, consultar y editar sucursales. La escritura protege el código `PRINCIPAL`, valida el par establecimiento y punto de emisión y mantiene la unicidad y la auditoría por empresa.
- El flujo comercial dirige a Configuración inicial o a Contexto operativo cuando corresponde. El cierre de configuración exige una sucursal seleccionada y todos los pasos requeridos.
- El detalle nativo lee la clave y el ambiente registrados, muestra el estado SRI persistido y recupera la serie de compras históricas cuyo número guardado es la clave. El cálculo nativo admite factura `01` y retención `07` y se cotejó con el dígito verificador de Laravel.
- La suite general de Rust pasó 43 pruebas. En PostgreSQL descartable también pasaron las integraciones de sucursales, contexto, alta inicial, importación y el flujo HTTP con dos empresas. Ese flujo verificó inicio de sesión, elección de sucursal, panel, consulta de facturas, compras y retenciones, además del bloqueo comercial sin sucursal o con configuración pendiente.
- Pasaron cinco pruebas de referencia de Laravel en SQLite en memoria, incluida la generación del XML ATS de retención con secuencial propio. Las respuestas del SRI de esa prueba se simularon localmente.
- Esta etapa dejó listo el cálculo de clave de acceso. El registro y la anulación de ventas se detallan en la entrega posterior.
- La comparación visual y el cotejo completo de los mensajes HTTP de autenticación continúan pendientes.

### Compra manual y contabilización

- **Nueva compra** reutiliza la hoja de estilos de Laravel y su distribución de comprobante, líneas y resumen lateral. El IVA y la bodega se muestran según los productos seleccionados y el resumen se recalcula con los importes de cada línea. Las pruebas en PostgreSQL descartable verificaron el registro, el aislamiento del catálogo y los campos publicados en las zonas del comprobante y los productos. También se verificó el cálculo en JavaScript con cantidades, descuentos e IVA.
- Rust sirve el formulario, los selectores y la escritura en las rutas web de Laravel. El guardado comprueba el usuario, la empresa, la sucursal, el período, el proveedor, la serie y la clave opcional del proveedor. Conserva la forma de pago, los días de crédito, la aritmética decimal de las líneas y el IVA del catálogo para las compras con serie.
- Una sola transacción guarda el documento y sus líneas, registra las entradas de mercadería en la bodega principal de la empresa, actualiza el costo promedio y el kárdex, y publica el asiento obligatorio vinculado al documento. La contabilización debe estar activa y vigente para la fecha de la factura, con un período abierto y cuentas auxiliares válidas de la empresa.
- En PostgreSQL descartable, la prueba de una compra de USD 43,00 confirmó débitos de USD 20,00 a inventario, USD 20,00 a la cuenta del servicio y USD 3,00 a IVA, con un crédito de USD 43,00 a proveedores. También verificó documentos duplicados, proveedor ajeno, costo promedio y reversión ante regla contable faltante y período cerrado.
- La prueba HTTP verificó formulario, guardado, respuesta ante duplicado, consulta del documento y bloqueo del guardado sin sucursal. Pasaron 44 pruebas generales de Rust y dos pruebas Laravel de referencia para la compra manual, serie, clave del proveedor y bodega principal.
- En esta entrega quedaron en Laravel las compras importadas por XML, el cotejo con recepciones, las devoluciones y las anulaciones. La validación visual diferencial y la paridad completa de la API con token están pendientes.

### Facturas de venta y anulación local

- **Nueva factura → Nuevo cliente** registra el documento de identidad y el contacto en `personas` y vincula el registro a la empresa de la factura en `erp_clientes` en la misma transacción. Si la identificación ya existe, conserva la ficha. La ventana selecciona el cliente y conserva los datos de la factura. La prueba HTTP en PostgreSQL descartable verificó escritura, duplicados, fichas inactivas y permisos. Los usuarios con acceso al sandbox solo visualizan el formulario predeterminado.
- El alta desde la factura verifica primero si ya existe un cliente para el tipo y número de identificación en la empresa activa. Si solo existe la persona, crea el cliente con su `id_persona`. Si ambos registros faltan, valida los datos de la persona y crea las dos filas en una transacción. La cédula, el RUC o el pasaporte bastan para seleccionar o vincular un registro existente. La prueba HTTP con MariaDB descartable verificó los tres casos, el reintento simultáneo, los permisos y el bloqueo de fichas inactivas o eliminadas.
- La factura de venta en Rust usa la distribución y la hoja de estilos de `aitrol_2026 - copia`. Recupera el contacto del cliente, el resumen lateral, los importes por línea y hasta cinco pares de nombre y valor para la información adicional. La vista conserva los componentes publicados del diseñador en sus zonas. Se cotejaron también las columnas de auditoría de cotizaciones, notas y retenciones recibidas y la presentación de los formularios de cobro y anulación.
- Edge con datos de prueba verificó la distribución en escritorio y móvil, el cálculo con descuentos, IVA y propina, el envío de información adicional junto con los campos publicados y la base de una retención recibida. Pasaron las 104 pruebas generales de Rust. En PostgreSQL descartable se verificaron el formulario, la consulta de tarifas y el rechazo de una fecha inválida, además del registro del documento con su kárdex y asiento y la reversión en caso de error.
- También pasaron las pruebas directas de compra y retención en PostgreSQL descartable, con comprobaciones de inventario, asiento, XML y reversión según el documento.
- La prueba HTTP conjunta se detuvo en los datos de Contabilidad antes de llegar a los nuevos controles de cobro y retención. La programación recurrente y la importación de comprobantes de retención siguen pendientes en Rust.
- La lista de ventas abre el formulario nativo de factura. Los selectores consultan clientes activos de la empresa y productos de su catálogo. Las bodegas pertenecen a la sucursal activa.
- El guardado valida emisor, cliente, fecha, serie SRI, tarifas vigentes, pago y disponibilidad. Reserva el secuencial por empresa y punto de emisión, genera la clave de acceso de 49 dígitos y registra cabecera, líneas, IVA, descuento y propina. Para productos inventariables actualiza existencias y kárdex al costo promedio. Todo se confirma junto al asiento de cuentas por cobrar, ventas, impuestos, propinas y costo de ventas.
- La anulación local requiere permiso de actualización y un motivo. Bloquea facturas con cobros activos o documentos vinculados vigentes. Las facturas firmadas o enviadas al SRI requieren el flujo tributario. La reposición, la anotación de anulación y el asiento de reversión se guardan juntos.
- PostgreSQL descartable verificó la persistencia fiscal, las partidas por categoría y sus débitos y créditos, el kárdex y la reposición en bodega. También verificó el rechazo de un cliente de otra empresa, una bodega de otra sucursal, la falta de existencias, un cobro vigente y un período cerrado. Pasaron 45 pruebas generales de Rust, las integraciones de venta y compra en PostgreSQL y cuatro pruebas Laravel de referencia en SQLite en memoria. La integración HTTP confirmó formulario, aislamiento de clientes y bodegas, guardado con el secuencial de la sucursal, anulación y rechazo de una segunda anulación.
- La primera entrega de facturas dejó pendientes las retenciones, la importación de compras por XML, el cotejo de recepciones, las devoluciones, la anulación de compras y la firma y el envío al SRI. Los avances posteriores se detallan en sus secciones. Las facturas recurrentes y las rutas API con token requieren una entrega posterior.

### Retenciones de compras registradas manualmente

- **Compras → Retenciones → Nueva retención** utiliza la factura de la sucursal activa, consulta el catálogo vigente y valida la fecha, el sustento, la identificación del proveedor y los importes retenidos acumulados. El subtotal de la compra es la base de Renta y el IVA de la compra es la base de retención de IVA.
- La clave de acceso se genera como comprobante 07 y usa el secuencial de retenciones independiente de las facturas. El detalle permite descargar el XML ATS 2.0.0 y consultar su estado.
- Cuando la contabilización aplica, la retención debita Proveedores y acredita Retenciones por pagar. El asiento, el XML y el documento se guardan juntos. La retención de importe cero conserva el XML y el comprobante.
- La anulación local requiere el permiso de actualización y un motivo. Restituye el saldo de la compra y revierte el asiento cuando existe. Las retenciones firmadas o enviadas se gestionan en el flujo tributario.
- En PostgreSQL con el esquema de Laravel se verificaron las bases de Renta e IVA, importes, XML y asientos, el bloqueo de otra sucursal, el límite acumulado, la anulación con asiento inverso y el rechazo de una retención en trámite tributario. La prueba HTTP confirmó el formulario, el catálogo, la descarga, el aislamiento entre empresas y la anulación. Pasaron 46 pruebas generales de Rust, cuatro integraciones PostgreSQL seleccionadas y dos pruebas de referencia Laravel en SQLite en memoria.
- Esta entrega dejó pendientes las retenciones recibidas de clientes, las retenciones sobre compras importadas, el cotejo de recepciones, las devoluciones y la anulación de facturas de compra. El avance de importación y de retenciones sobre compras importadas se detalla a continuación. La firma, el envío al SRI, el cotejo visual y las rutas de API con token requieren su propia verificación.

### Compras desde archivos XML

- **Compras → Nueva compra → Importar factura electrónica** permite cargar un XML UTF-8 de hasta 1 MB o consultar la autorización por clave de acceso del SRI. Rust usa el cliente HTTPS del sistema para la consulta y verifica que la respuesta corresponda a la clave antes de pasarla a la revisión de compras. Aitrol valida el comprador, la fecha, la serie, el IVA, los totales y los pagos.
- La revisión sugiere productos de la empresa cuyo código coincide con el archivo. Al confirmar se vuelven a validar los datos del XML. El proveedor se identifica por RUC y se reutiliza o se crea vinculado a Personas dentro de la misma transacción de la compra.
- El archivo original, la clave, los pagos, las líneas, las entradas de la bodega principal y el asiento vinculado se confirman juntos. El XML cargado y el obtenido por clave de acceso siguen la misma validación contable. Si falla el asiento, se revierte la compra y cualquier alta de proveedor o movimiento generado al confirmarla.
- En PostgreSQL descartable, la prueba HTTP con el esquema completo verificó el rechazo con la integración desactivada y la creación de un solo asiento vinculado al reintentar compras manuales y XML. Las pruebas de compra y cotejo verificaron las partidas, la reversión por fecha o período, y el rechazo de importes en cero. Pasaron 101 pruebas generales de Rust. La prueba HTTP antigua con esquema reducido se detuvo en la consulta de permisos por falta de `rol_usuario`.
- El detalle descarga el XML conservado. La retención de compra reutiliza los códigos de IVA y los importes del archivo y los compara con la compra guardada.
- En PostgreSQL descartable se verificaron el alta del proveedor, el archivo preservado, la tarifa del XML con un IVA distinto en el catálogo local, la entrada por bodega, el asiento, el rechazo de duplicados y la reversión por período cerrado. La prueba HTTP confirmó la vista previa, el guardado, la descarga aislada por empresa y la retención de una compra importada. Pasaron 48 pruebas generales de Rust, cuatro integraciones PostgreSQL seleccionadas y dos pruebas de referencia Laravel en SQLite en memoria.
- La interpretación de la autorización SRI se verifica con respuestas sintéticas. La consulta real depende del cliente HTTPS del servidor y de la disponibilidad del SRI. El cotejo se detalla en la entrega siguiente.

### Estado de cuenta de proveedor y destino de las líneas de compra

- El directorio y la ficha de Proveedores enlazan al estado de cuenta con fecha de corte y al historial de compras del período activo. El estado de cuenta usa la cartera de la sucursal, con facturas contabilizadas, ajustes, retenciones, abonos, saldo y acceso a registrar pagos según permisos.
- La vista previa del XML permite vincular un producto existente o crear uno en el catálogo desde la línea. Al confirmar, las líneas inventariables vinculadas generan la entrada en la bodega principal y las líneas sin producto se registran como gasto.
- El detalle de la compra identifica la entrada registrada, la mercadería aplicada desde una recepción, el producto o servicio vinculado y el gasto sin producto. Muestra la bodega del movimiento y enlaza al Kárdex cuando el usuario tiene permiso.
- La prueba HTTP en PostgreSQL descartable verificó los accesos desde el directorio y la ficha, la exclusión de compras sin asiento del estado de cuenta, la actualización del saldo después de un pago, el detalle de líneas con y sin movimiento, y el rechazo de usuarios de otra empresa o sin los permisos del módulo. También pasaron la prueba de importación XML con escritura de inventario y asiento, y las 101 pruebas generales del ejecutable Rust.

### Cotejo de facturas XML con recepciones parciales

- En **Compras → Nueva compra → Importar factura XML**, la opción **Cotejar con recepciones de compra** busca órdenes vigentes del RUC del comprobante y de la sucursal activa. Permite elegir hasta 25 recepciones registradas y vincular cada línea del XML a una línea de la orden.
- Al confirmar se recalculan los saldos bajo el bloqueo de la empresa. El importe de cada aplicación se prorratea y se consume de la recepción más antigua a la más reciente. La factura puede consumir una parte de una recepción y dejar el remanente disponible para otra factura.
- Se rechazan las cantidades superiores al saldo, las recepciones de otra orden o sucursal, los comprobantes duplicados y las facturas anteriores a las recepciones usadas. Las diferencias de precio, base o IVA requieren permiso contable y un motivo.
- Se conservan el XML y sus importes, las relaciones de orden, las recepciones y el detalle aplicado. El asiento descarga las cuentas transitorias originales y registra servicios, diferencia de mercancía, IVA y proveedores según corresponda. La factura usa los movimientos de inventario ya registrados por las recepciones.
- En PostgreSQL descartable se verificó una primera factura distribuida en dos recepciones y una segunda que agotó el saldo de una de ellas, la reversión ante período cerrado, el permiso contable de diferencias y las contrapartidas originales de dos recepciones con cuentas distintas. Existencias, movimientos y kárdex conservaron sus saldos y filas. La prueba HTTP confirmó la selección, el guardado y la trazabilidad. Pasaron 49 pruebas generales de Rust, dos integraciones PostgreSQL seleccionadas y ocho pruebas de referencia de Laravel en SQLite en memoria.
- El detalle de la compra muestra las recepciones aplicadas, cantidades, bases, IVA de recepción y motivo de aprobación cuando existe. El flujo parte de recepciones existentes y contabilizadas. Las devoluciones y anulaciones de compras cotejadas se detallan a continuación.

### Devoluciones y anulaciones de compras cotejadas

- Desde el detalle de una **compra cotejada → Devoluciones**, Rust presenta la recepción, la bodega, la cantidad facturada y el saldo pendiente de devolver. Registra la nota de crédito contra la factura y vincula cada salida con la línea de recepción. Los importes se prorratean sobre la base y el IVA facturados, con control de redondeos y de cantidades ya devueltas.
- El asiento de devolución reduce proveedores y el IVA de la factura original, acredita inventario al costo de salida y contabiliza la diferencia de precio cuando corresponde. Salidas, kárdex, nota y asiento se confirman en una sola transacción.
- La anulación de una devolución repone las unidades al costo de la salida, revierte el asiento y reabre su saldo. La anulación de una compra cotejada revierte su asiento y libera las recepciones para otro cotejo. Se exige resolver pagos y documentos vinculados vigentes, y se bloquea la anulación de compras con activos capitalizados.
- En PostgreSQL descartable se verificó la nota por USD 13,44, la salida desde la bodega original, el asiento con inventario, IVA, proveedores y diferencia de precio, y el rechazo de cantidades superiores al saldo. También se confirmó la reversión ante período cerrado, el bloqueo por devolución o pago vigente, la reposición al costo original y la reapertura de cantidades para un nuevo cotejo. Las ocho pruebas Laravel de referencia de recepciones pasaron en SQLite en memoria.
- Pasaron 50 pruebas generales de Rust y cinco integraciones seleccionadas en PostgreSQL. La prueba HTTP autenticada recorrió el detalle de la compra, el registro de la devolución, el bloqueo con la nota vigente y la anulación de ambos documentos.
- Los flujos aplican permisos de notas de crédito, inventario y actualización según la acción. Operan sobre recepciones ya registradas y contabilizadas.

### Registro y anulación de recepciones de compra

- **Compras → Órdenes de compra → Recepciones** permite recibir productos de la orden en una bodega de la sucursal activa. El formulario muestra el saldo de cada línea. Las recepciones parciales conservan los totales de base e IVA tras el redondeo. La clave de operación reconoce reintentos.
- La recepción guarda el vínculo con la orden, aumenta existencias, registra el kárdex y contabiliza el débito a inventario y el crédito a mercadería recibida por facturar. Si falta la configuración contable o un período abierto, la operación se revierte entera.
- La anulación exige motivo y bloquea recepciones vinculadas a facturas vigentes. Registra la salida al costo promedio, revierte el asiento original y contabiliza la diferencia de costo cuando corresponde. Las rutas de API con token y el cotejo sin XML todavía requieren trabajo.
- Pasaron 60 pruebas generales de Rust y dos integraciones con PostgreSQL descartable, una HTTP y otra del cotejo XML parcial. La integración HTTP verificó reintentos, cantidades, bodega, sucursal, bloqueo por factura vinculada y las partidas de recepción, reversión y ajuste de costo. Las 15 pruebas de referencia de Laravel para recepciones parciales y Hospitalización pasaron en SQLite en memoria con 400 aserciones.

### Órdenes de compra y aprobación

- **Compras → Órdenes de compra → Nueva orden** selecciona proveedor, productos y servicios activos de la empresa. Valida fecha y período, cantidades, precios, IVA y descuentos. Guarda el documento y sus partidas. Las existencias y la contabilidad se actualizan al registrar la recepción.
- La política establece el umbral de aprobación por empresa. Las órdenes que alcanzan el umbral quedan pendientes y requieren otra persona con permiso de aprobación. La bandeja filtra por estado. La decisión guarda al responsable y el rechazo requiere motivo. Cuando la orden rechazada procede de una solicitud convertida, se libera el presupuesto asociado.

### Menús de Ventas, Compras, Clientes y Proveedores

- Las facturas en Rust tienen un menú por comprobante. Debajo del número aparecen el asiento y su reversión cuando existen. La compra también muestra la clave de acceso. Ventas muestra el saldo vigente y el estado SRI registrado.
- Desde Ventas se abre el asiento, se puede contabilizar una factura pendiente, se registra un cobro en una cuenta de Caja y bancos y se agrega una retención recibida manualmente. La trazabilidad reúne movimientos de inventario, documentos vinculados, asientos, cobros y saldo. El historial SRI consulta los eventos locales y permite descargar el XML autorizado cuando está guardado.
- Desde Compras se abre la trazabilidad, el asiento y la generación de retenciones. El menú admite respaldos PDF, JPG, PNG y WebP en almacenamiento privado. Para las compras cotejadas se ofrecen la devolución y la anulación según los permisos.
- Clientes y Proveedores comparten el diseño de listado y el menú de detalle, edición y eliminación lógica. Se puede dar de alta una ficha o editarla en PostgreSQL. Ambos directorios vinculan la identificación con Personas y el estado de cuenta del cliente calcula el saldo a la fecha de corte.
- Nueva factura abre la misma ficha de Cliente que el directorio en el diálogo del espacio de trabajo. Conserva sus cuatro pestañas, los nombres separados, los datos de distribución y los contactos. Selecciona el cliente al guardar. Las fotos y los documentos se administran desde los directorios de Clientes y Proveedores.
- Pasaron las 104 pruebas generales de Rust. La prueba HTTP en PostgreSQL descartable verificó el alta desde factura, la persistencia del perfil y los contactos, el rechazo de una ciudad inexistente y la subida y descarga de fotos y documentos en ambos directorios. Los enlaces a archivos devuelven 404 desde otra empresa. Se comprobó la navegación de pestañas y el foco de errores en JavaScript. El cotejo visual autenticado sigue pendiente.
- Pasaron 60 pruebas generales de Rust y la integración HTTP en PostgreSQL descartable. La integración comprobó alta, edición, baja lógica, reutilización de Personas, aislamiento por empresa, contabilización de la factura, cargo a Caja y bancos, abono a clientes, rechazo de caja cerrada, reintentos del cobro, retención y reversión, trazabilidad, carga y descarga del respaldo, historial SRI y descarga del XML autorizado guardado.
- Quedan pendientes la comparación visual completa, la anulación con nota de crédito fiscal de Venta, la anulación general de compras sin cotejo, la importación de XML de retenciones recibidas, el PDF fiscal de Ventas y los reportes de cartera y pagos a proveedores que todavía dependen de Laravel.

### Solicitudes hospitalarias y Emergencia

- Los desplegables nativos de las vistas de Ambulatorio y Hospitalización usan Select2. Comparten altura y alineación vertical. Edge verificó a 1440 y 390 px la agenda, la selección de camas por unidad en admisión, el cálculo de Glasgow y el desplegable dentro del diálogo de movimiento.

- Las consultas de estancia usan las tarjetas de Ambulatorio. El resumen queda visible al abrir solo la consulta y los dos paneles conservan acciones independientes. Triaje y cronología muestran el encabezado con autor y fecha, la presión separada, los signos vitales, Glasgow y la nota. Solicitudes, resultados y altas comparten la presentación. Se verificaron 18 vistas de servicio y el aislamiento entre empresas en MariaDB descartable, y la distribución de Triaje en Edge a 1440 y 390 px.
- Las secciones hospitalarias se mantienen visibles con solo el editor o la consulta abiertos. Al abrir los dos se pliegan en barras y vuelven a mostrarse al cerrar cualquiera de los paneles. Edge a 1440 y 390 px verificó los dos órdenes de apertura y que el editor conserva el borrador al abrir y cerrar la consulta.

- Desde la ficha de estancia o la bandeja de cada servicio se registran solicitudes de Laboratorio, Farmacia, Imágenes, Enfermería y otros servicios clínicos. Las transiciones conservan autor y fecha. El resultado o motivo de cancelación se guardan cifrados en el formato de Laravel.
- La ficha de estancia y las atenciones por servicio reutilizan la cuadrícula de Ambulatorio a todo el ancho. El botón **+** abre el registro a la izquierda y el ojo abre la consulta a la derecha. Las selecciones son independientes y pueden mostrar la misma sección. Los controles respetan los permisos y la empresa activa.
- La cola de Emergencia filtra pacientes por fase y muestra prioridad y salidas. La cronología se vincula con cada ingreso a la unidad. El registro valida el movimiento y la revisión anterior, conserva Glasgow y la clasificación registrada y exige justificar cambios de prioridad respecto a la sugerida por las reglas existentes.
- Triaje muestra en vivo los componentes de Glasgow y el total cuando las tres respuestas son evaluables. Usa la paleta de Aitrol Borja para los rangos 3–8, 9–12, 13–14 y 15. La prioridad clínica conserva su selección y validación. Pasaron 75 pruebas generales de Rust. La prueba HTTP en MariaDB descartable comprobó la vista dividida en 16 servicios y el guardado y la consulta del Glasgow registrado.
- En Edge a 1440 y 390 píxeles se verificaron la disposición de los paneles, el cálculo y los colores de Glasgow. La prueba de cambio de panel usó respuestas HTML capturadas de Rust y confirmó que el formulario de edición conserva lo escrito.
- Los formularios clínicos nativos muestran avisos y confirmaciones con SweetAlert2 y conservan los datos ante errores de guardado. Emergencia indica el campo que requiere corrección y acepta la coma decimal en los signos vitales numéricos. Triaje y Valoración guardan cambios válidos sobre el mismo registro y recuperan la última edición propia al recargar. La presión sistólica y diastólica se introducen en campos separados y se conservan en el formato histórico del registro.
- Los datos principales de la estancia se distribuyen en una cuadrícula y el motivo y el egreso tienen su propio resumen. El mapa de camas muestra paciente, ubicación, ingreso y procedencia al pasar por una cama ocupada si el usuario tiene permiso para consultar la ficha. Las tarjetas hospitalarias comparten los controles de Ambulatorio e identifican cada servicio con su icono.
- La prueba HTTP con MariaDB descartable comprobó el rechazo por campo, el guardado sin duplicados, la recuperación del triaje y el aislamiento entre empresas al consultar una cama. En Edge se verificaron la alerta del formulario, el autoguardado, la vista rápida de la cama y la distribución de los datos principales a 1440 y 390 píxeles.

### Receta ambulatoria estructurada

- La ficha consulta medicamentos del inventario de la empresa y del vademécum, valida la pauta y calcula la cantidad a dispensar. Conserva la cantidad en letras y vincula el producto al confirmar el registro. La impresión reutiliza la hoja A4 de Laravel, agrupa los medicamentos de la visita por profesional e incluye identificación, edad, diagnóstico, alergias y espacios para firma. El retiro durante la atención conserva el medicamento y su historial cifrado.
- Las pantallas se contrastaron con los campos y reglas de Laravel. La comparación visual completa en navegador queda pendiente.
- Pasaron 60 pruebas generales de Rust y una integración HTTP con PostgreSQL descartable. La integración verificó la aprobación independiente, las transiciones de solicitudes y Emergencia, la pauta y el retiro de medicamentos, el acceso entre empresas y la hoja de impresión con los datos de la receta.
- La comparación con Laravel ejecutó 31 pruebas en SQLite en memoria. Pasaron 30. La prueba de filiación y cobertura crea solo `amb_turnos` y `amb_registros`, y falla cuando Laravel consulta `amb_pacientes` en ese esquema de prueba.
