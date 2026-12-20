"""Genera el inventario reproducible de rutas desde Laravel y el router Axum."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess


RAIZ = Path(__file__).resolve().parent.parent
METODOS = re.compile(r"\b(get|post|put|patch|delete|head|options)\s*\(\s*(?:([\w:]+)\s*(?=[),]))?")
RUTA = re.compile(r'\.route\(\s*("[^"]*"|[A-Z_]+|&?ruta(?:_archivo|_reporte)?\b|&format!\("\{(?:[A-Z_]+|ruta(?:_archivo)?)\}[^"\n]*"\)),')
FORMATO_CONSTANTE = re.compile(r'&format!\("\{([A-Z_]+)\}([^"\n]*)"\)')
FORMATO_RUTA = re.compile(r'&format!\("\{ruta\}([^"\n]*)"\)')
CADENA = re.compile(r'r(#+)".*?"\1|"(?:\\.|[^"\\])*"', re.DOTALL)
TOKENS_RUST = re.compile(r'//[^\n]*|/\*.*?\*/|r(#*)".*?"\1|"(?:\\.|[^"\\])*"|\'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\'\\\n])\'', re.DOTALL)


def url(uri):
    return "/" + uri.strip("/")


def patron(uri):
    return re.sub(r"\{[^}?]+(\??)\}", r"{parametro\1}", url(uri))


def cerrar_expresion(codigo, inicio):
    nivel = 1
    for caracter in re.finditer(r"[()]", codigo[inicio:]):
        nivel += 1 if caracter[0] == "(" else -1
        if nivel == 0:
            return inicio + caracter.start()
    raise ValueError("Expresión .route sin cierre")


def codigo_productivo(codigo):
    """Conserva atributos de prueba aislados y excluye los módulos y funciones de pruebas."""
    inicio_prueba = re.compile(r'#\[cfg\((?:test|all\(test,[^\n]+\))\)\]\s*(?:#\[[^\n]+\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:mod|fn)\s+\w+[^;{]*\{')
    mascara = TOKENS_RUST.sub(lambda coincidencia: re.sub(r"[^\n]", " ", coincidencia[0]), codigo)
    intervalos = []
    for prueba in inicio_prueba.finditer(mascara):
        nivel = 1
        for llave in re.finditer(r"[{}]", mascara[prueba.end():]):
            nivel += 1 if llave[0] == "{" else -1
            if nivel == 0:
                intervalos.append((prueba.start(), prueba.end() + llave.end()))
                break
    for inicio, fin in reversed(intervalos):
        codigo = codigo[:inicio] + re.sub(r"[^\n]", " ", codigo[inicio:fin]) + codigo[fin:]
    return codigo


def expandir_rutas_de_tesoreria(ruta, codigo):
    if ruta.startswith("/api/v1/tributario/{seccion}"):
        secciones = re.findall(r'seccion!\("([\w-]+)"', codigo)
        if ruta != "/api/v1/tributario/{seccion}":
            secciones = [s for s in secciones if s not in {"documentos", "procesos"}]
        return [ruta.replace("{seccion}", s) for s in secciones]
    if ruta.removeprefix("/api/v1").startswith("/activos-fijos/{seccion}"):
        secciones = re.findall(r'\(\s*"([a-z]+)",\s*"[^"]+",\s*"bi-[^"]+",\s*"[^"]*"\s*,?\s*\)', codigo)
        if ruta.endswith("/{registro}"):
            secciones = [s for s in secciones if s != "reportes"]
        elif ruta.endswith("/{registro}/editar"):
            secciones = [s for s in secciones if s in {"activos", "grupos", "tipos", "subtipos", "ubicaciones", "ordenes"}]
        elif ruta.endswith("/crear") or ruta.endswith("/opciones/{origen}"):
            secciones = [s for s in secciones if s not in {"adquisiciones", "reportes"}]
        return [ruta.replace("{seccion}", s) for s in secciones]
    if ruta.startswith("/api/v1/caja-bancos/{seccion}"):
        secciones = re.findall(r'Seccion::\w+,\s*"([^"]+)",\s*"/caja-bancos/[^"]+"', codigo)
        if ruta.endswith("/revertir"):
            secciones = [s for s in secciones if s in {"movimientos", "transferencias", "depositos", "notas-debito", "notas-credito"}]
        elif ruta.endswith("/{registro}"):
            secciones = [s for s in secciones if s != "reportes"]
        return [ruta.replace("{seccion}", seccion) for seccion in secciones]
    if ruta.startswith("/caja-bancos/{seccion}"):
        if ruta in ("/caja-bancos/{seccion}/crear", "/caja-bancos/{seccion}/opciones/{tipo}",
                    "/caja-bancos/{seccion}/{registro}/revertir"):
            secciones = re.findall(r'clave:\s*"([^"]+)",\s*ruta:', codigo)
            return [ruta.replace("{seccion}", seccion) for seccion in secciones]
        secciones = re.findall(r'Seccion::\w+,\s*"([^"]+)",\s*"/caja-bancos/[^"]+"', codigo)
        excluidas = {
            "/caja-bancos/{seccion}/filtros/cuentas": {"cuentas"},
            "/caja-bancos/{seccion}/{registro}": {"reportes", "movimientos", "conciliacion"},
        }.get(ruta, set())
        return [ruta.replace("{seccion}", seccion) for seccion in secciones if seccion not in excluidas]
    if ruta == "/caja-bancos/conciliacion/{registro}/{accion}":
        acciones = re.findall(r'"([a-z]+)"\s*=>\s*Some\(Self::(?:Conciliar|Desconciliar)\)', codigo)
        return [ruta.replace("{accion}", accion) for accion in acciones]
    return [ruta]


def metodo_de_tesoreria_disponible(ruta, metodo, valor):
    if ruta == "/api/v1/tributario/{seccion}" and metodo == "post":
        return valor.rsplit("/", 1)[-1] not in {"declaraciones", "procesos"}
    if ruta.startswith(("/api/v1/activos-fijos/", "/api/v1/caja-bancos/")):
        ruta = ruta.removeprefix("/api/v1")
        valor = valor.removeprefix("/api/v1")
    if ruta == "/activos-fijos/{seccion}" and metodo == "post":
        return valor.rsplit("/", 1)[-1] not in {"adquisiciones", "reportes"}
    if ruta == "/activos-fijos/{seccion}/{registro}" and metodo in {"put", "post"}:
        return valor.split("/")[2] in {"activos", "grupos", "tipos", "subtipos", "ubicaciones", "ordenes"}
    if ruta == "/caja-bancos/{seccion}" and metodo == "post":
        return valor.rsplit("/", 1)[-1] in {
            "cuentas", "cierres", "extractos", "movimientos", "transferencias", "depositos",
            "notas-debito", "notas-credito",
        }
    if ruta == "/caja-bancos/{seccion}/{registro}" and metodo in {"put", "post"}:
        return valor == "/caja-bancos/cuentas/{registro}"
    return True


def rutas_tributarias(ruta, codigo):
    secciones = re.findall(r'seccion!\("([\w-]+)"', codigo)
    formatos = re.findall(r'seccion!\("([\w-]+)"', codigo.split("const DECLARACIONES", 1)[0])
    nomina = "/tributario/formulario-107/nomina"
    if ruta == "ruta":
        return [("/tributario/" + clave, ["GET", "HEAD"] + (["POST"] if clave in formatos + ["documentos"] else []))
                for clave in secciones] + [(nomina, ["GET", "HEAD", "POST"])]
    sufijo = FORMATO_RUTA.fullmatch(ruta).group(1)
    if sufijo == "/crear":
        return [("/tributario/" + clave + sufijo, ["GET", "HEAD"]) for clave in formatos + ["documentos"]] + [(nomina + sufijo, ["GET", "HEAD"])]
    sufijo = sufijo.replace("{{", "{").replace("}}", "}")
    if "{accion}" in sufijo:
        acciones = re.search(r"for accion in \[([^]]+)\]", codigo).group(1)
        acciones = re.findall(r'"([\w-]+)"', acciones)
        return [("/tributario/" + clave + sufijo.replace("{accion}", accion), ["GET", "HEAD", "POST"])
                for clave in formatos + ["declaraciones"] for accion in acciones]
    return [("/tributario/" + clave + sufijo, ["GET", "HEAD"]) for clave in formatos + ["declaraciones"]]


def inventariar_rust():
    inscritos = {}
    archivos = sorted(archivo for archivo in (RAIZ / "rust/src").rglob("*.rs")
                      if archivo.stem not in {"pruebas", "tests"} and not archivo.stem.endswith(("_pruebas", "_test")))
    textos = {archivo: archivo.read_text(encoding="utf8") for archivo in archivos}
    declaracion = re.compile(r'const ([A-Z_]+): &str = "(/[^"]*)";')
    rutas_por_constante = {}
    for codigo in textos.values():
        for nombre, ruta in declaracion.findall(codigo):
            rutas_por_constante.setdefault(nombre, set()).add(ruta)
    constantes = {nombre: next(iter(rutas)) for nombre, rutas in rutas_por_constante.items() if len(rutas) == 1}
    for archivo, codigo in textos.items():
        principal = codigo_productivo(codigo)
        constantes_locales = constantes | dict(declaracion.findall(principal))
        if archivo.relative_to(RAIZ).as_posix() == "rust/src/modulos/configuracion/http.rs":
            constantes_locales.update(declaracion.findall(textos[archivo.with_name("mod.rs")]))
        sin_cadenas = CADENA.sub(lambda coincidencia: " " * len(coincidencia[0]), principal)
        rutas_generadas = re.findall(r'\("(/[^"]+)", (?:Registro|Pantalla)::\w+\)', principal)
        if len(RUTA.findall(principal)) != len(re.findall(r"\.route\(", sin_cadenas)):
            raise ValueError(f"Hay registros Axum sin reconocer en {archivo.relative_to(RAIZ)}")
        for entrada in RUTA.finditer(principal):
            linea = principal.count("\n", 0, entrada.start()) + 1
            ruta = entrada[1]
            if archivo.name == "api_documentos.rs" and (ruta == "&ruta" or FORMATO_RUTA.fullmatch(ruta)):
                registros = re.findall(r'Registro\s*\{\s*modulo:\s*"(compras|ventas)",\s*tipo:\s*"([\w-]+)"', principal)
                if not registros:
                    raise ValueError("No se encontraron los registros comerciales de API")
                sufijo = "" if ruta == "&ruta" else "/{registro}"
                handler = "listar" if not sufijo else "detalle"
                for modulo, tipo in registros:
                    valor = f"/api/v1/{modulo}/{tipo}{sufijo}"
                    for verbo in ("GET", "HEAD"):
                        inscritos[verbo, patron(valor)] = (valor, f"{archivo.relative_to(RAIZ).as_posix()}:{linea}", handler)
                continue
            if archivo.name == "tributario.rs" and (ruta == "ruta" or FORMATO_RUTA.fullmatch(ruta)):
                for valor, verbos in rutas_tributarias(ruta, principal):
                    for verbo in verbos:
                        inscritos[verbo, patron(valor)] = (valor, f"{archivo.relative_to(RAIZ).as_posix()}:{linea}", "ruta tributaria generada")
                continue
            if ruta.startswith('"'):
                ruta = json.loads(ruta)
                origen_secciones = {"activos_fijos_api.rs": "activos_fijos.rs", "api_tesoreria.rs": "listados_tesoreria.rs"}
                if archivo == RAIZ / "rust/src/modulos/tributario/api_http.rs":
                    fuente_secciones = textos[archivo.parent.with_suffix(".rs")]
                else:
                    fuente_secciones = textos[archivo.with_name(origen_secciones[archivo.name])] if archivo.name in origen_secciones else principal
                rutas = expandir_rutas_de_tesoreria(ruta, fuente_secciones)
            elif formato := FORMATO_CONSTANTE.fullmatch(ruta):
                constante, sufijo = formato.groups()
                rutas = [constantes_locales[constante] + sufijo.replace("{{", "{").replace("}}", "}")]
            elif ruta in constantes_locales:
                rutas = [constantes_locales[ruta]]
            elif ruta == "ruta":
                rutas = rutas_generadas
            elif ruta in ("ruta_archivo", "ruta_reporte") or ruta.startswith('&format!("{ruta_archivo}'):
                grupo = "(?:reportes|documentos)" if archivo.name == "cartera_proveedores.rs" else (
                    "reportes" if ruta == "ruta_reporte" else "documentos"
                )
                rutas = sorted(set(re.findall(rf'\(\s*"(?:clientes|proveedores)\.{grupo}\.[^"]+",\s*"(/(?:clientes|proveedores)/{grupo}/[^"]+)"', principal)))
                if ruta.startswith("&format!"):
                    rutas = [valor + "/{id}" for valor in rutas]
            else:
                rutas = [valor + "/{id}" for valor in rutas_generadas]
            if not rutas:
                raise ValueError(f"Ruta sin resolver en {archivo}:{linea}")
            cuerpo = sin_cadenas[entrada.end():cerrar_expresion(sin_cadenas, entrada.end())]
            for metodo in METODOS.finditer(cuerpo):
                for valor in rutas:
                    if not metodo_de_tesoreria_disponible(ruta, metodo[1], valor):
                        continue
                    verbos = [metodo[1].upper()]
                    if metodo[1] == "get":
                        verbos.append("HEAD")
                    for verbo in verbos:
                        inscritos[verbo, patron(valor)] = (
                            valor, f"{archivo.relative_to(RAIZ).as_posix()}:{linea}",
                            metodo[2] or "cierre de la ruta",
                        )
    return inscritos


def indice_php():
    fuentes = {}
    for raiz in ("app", "packages/modules"):
        for archivo in (RAIZ / raiz).rglob("*.php"):
            codigo = archivo.read_text(encoding="utf8")
            clase = re.search(r"\bnamespace ([\w\\]+);[\s\S]*?\bclass (\w+)", codigo)
            if clase:
                fuentes[clase[1] + "\\" + clase[2]] = (archivo, codigo)
    return fuentes


def detalle_laravel(ruta, fuentes):
    accion = ruta["action"]
    clase, _, metodo = accion.lstrip("\\").partition("@")
    modulo = clase.split("\\")[1] if clase.startswith("Aitrol\\") else (
        ruta.get("name") or ruta["uri"].split("/")[0] or "aplicacion"
    ).split(".")[0]
    if clase not in fuentes:
        return modulo, accion, "Por identificar", "Por revisar"
    archivo, codigo = fuentes[clase]
    destino = archivo.relative_to(RAIZ).as_posix()
    if metodo:
        destino += f"::{metodo}"
    accion_fuente = re.search(
        rf"\bfunction {re.escape(metodo or '__invoke')}\s*\([\s\S]*?(?=\n    (?:public|protected|private) |\Z)", codigo
    )
    vistas = re.findall(r"\bview\(\s*['\"]([\w.:/-]+)['\"]", accion_fuente[0]) if accion_fuente else []
    servicios = re.findall(r"use ((?:App|Aitrol)\\[^;]*(?:Services|Application)\\[^;]+);", codigo)
    return modulo, destino, ", ".join(dict.fromkeys(vistas)) or "—", ", ".join(
        dict.fromkeys(servicio.split("\\")[-1] for servicio in servicios)
    ) or "—"


def celda(valor):
    return str(valor).replace("|", "\\|").replace("\n", " ")


def matriz(rutas, nativas):
    fuentes = indice_php()
    conteo = Counter()
    por_modulo = {}
    filas = []
    clinicas_probadas = {
        "ambulatorio.index", "ambulatorio.ficha", "ambulatorio.turnos.store",
        "ambulatorio.turnos.reprogramar", "ambulatorio.recepcion.update", "ambulatorio.atencion.update",
        "ambulatorio.catalogos.cie10", "ambulatorio.notas.autoguardar",
        "ambulatorio.registros.store", "ambulatorio.adjunto",
        "ambulatorio.identificar", "ambulatorio.catalogos.opciones",
        "configuracion.catalogos-ambulatorio.index", "configuracion.catalogos-ambulatorio.store",
        "ambulatorio.recursos.index", "ambulatorio.recursos.guardar", "ambulatorio.recursos.actualizar",
        "hospitalizacion.index", "hospitalizacion.recepcion", "hospitalizacion.servicio",
        "hospitalizacion.identificar", "hospitalizacion.camas.configurar", "hospitalizacion.habitaciones.store",
        "hospitalizacion.camas.store", "hospitalizacion.camas.update", "hospitalizacion.estancias.store",
        "hospitalizacion.ficha", "hospitalizacion.estancias.traslado", "hospitalizacion.estancias.egreso",
        "hospitalizacion.solicitudes.store", "hospitalizacion.solicitudes.show", "hospitalizacion.solicitudes.update",
        "hospitalizacion.emergencia.index", "hospitalizacion.emergencia.eventos.store",
        "ambulatorio.catalogos.medicamentos", "ambulatorio.recetas.imprimir", "ambulatorio.recetas.destroy",
    }
    administracion_probada = {
        "configuracion.menu.index", "configuracion.menu.store", "configuracion.menu.update",
        "configuracion.menu.destroy", "configuracion.roles.index", "configuracion.roles.store",
        "configuracion.roles.update", "configuracion.roles.destroy", "configuracion.usuarios.index",
        "configuracion.usuarios.create", "configuracion.usuarios.store", "configuracion.usuarios.show",
        "configuracion.usuarios.edit", "configuracion.usuarios.update", "configuracion.usuarios.foto",
        "configuracion.usuarios.permisos", "configuracion.usuarios.permisos.update", "auditoria.logs.index",
        "configuracion.ubicaciones.index", "configuracion.ubicaciones.store", "configuracion.ubicaciones.opciones",
        "activos-fijos.activos.create", "activos-fijos.activos.store", "activos-fijos.activos.edit",
        "activos-fijos.activos.update", "activos-fijos.activos.show", "activos-fijos.activos.opciones",
        "activos-fijos.depreciaciones.store",
        "ventas.cotizaciones.create", "ventas.cotizaciones.opciones", "ventas.cotizaciones.store",
        "ventas.cotizaciones.confirmar", "ventas.cotizaciones.anular",
        "ventas.documentos.sri.consultar", "ventas.documentos.sri.descargar",
    }
    comercio_probado = {
        "ventas.cotizaciones", "ventas.notas-credito", "ventas.notas-debito",
        "compras.ordenes-compra", "compras.notas-credito", "compras.notas-debito",
    }
    tesoreria_probada = {
        f"caja-bancos.{seccion}.index" for seccion in (
            "cuentas", "movimientos", "transferencias", "depositos", "notas-debito",
            "notas-credito", "cierres", "extractos", "conciliacion", "reportes",
        )
    } | {
        "caja-bancos.movimientos.show", "caja-bancos.movimientos.filtro-cuentas",
        "caja-bancos.conciliacion.show", "caja-bancos.conciliacion.candidatos",
        "caja-bancos.conciliacion.conciliar.formulario", "caja-bancos.conciliacion.conciliar",
        "caja-bancos.conciliacion.desconciliar", "caja-bancos.reportes.exportar",
        "caja-bancos.cuentas.show",
    }
    clientes_navegacion = {
        "clientes.documentos." + seccion for seccion in (
            "facturas", "notas-de-venta", "retenciones", "notas-de-credito",
            "notas-de-debito", "comprobantes-de-pago",
        )
    } | {
        "clientes.reportes." + seccion for seccion in (
            "cuentas-por-cobrar", "saldos-de-cartera", "cartera-vencida", "edad-de-cartera",
        )
    } | {"clientes.estado-cuenta"}
    api_probada = {
        "activos-fijos.activos.store", "activos-fijos.activos.show", "activos-fijos.activos.index",
        "activos-fijos.grupos.store", "activos-fijos.grupos.show", "activos-fijos.grupos.index",
        "activos-fijos.tipos.store", "activos-fijos.subtipos.store", "activos-fijos.ubicaciones.store",
        "activos-fijos.reportes.index", "activos-fijos.reportes.exportar",
        "inventarios.movimientos.store", "inventarios.movimientos.show", "inventarios.ajustes.store",
        "inventarios.existencias.index", "inventarios.kardex.index", "inventarios.reportes.exportar",
        "caja-bancos.cuentas.store", "caja-bancos.cuentas.show", "caja-bancos.movimientos.store",
        "caja-bancos.movimientos.revertir", "caja-bancos.extractos.store", "caja-bancos.conciliacion.index",
        "caja-bancos.conciliacion.candidatos", "caja-bancos.conciliacion.conciliar",
        "caja-bancos.conciliacion.desconciliar", "caja-bancos.reportes.index", "caja-bancos.reportes.exportar",
        "tributario.formulario-103.store", "tributario.formulario-103.index", "tributario.formulario-103.show",
        "tributario.formulario-103.exportar", "tributario.formulario-103.revisar",
        "tributario.formulario-103.reabrir", "tributario.formulario-103.registrar-entrega",
        "tributario.documentos.store", "tributario.documentos.archivo", "tributario.procesos.index",
        "clientes.index", "clientes.store", "clientes.show", "clientes.update",
        "proveedores.index", "proveedores.store", "proveedores.show", "proveedores.update", "proveedores.destroy",
        "proveedores.pagos.store", "proveedores.documentos.comprobantes-de-pago",
        "proveedores.reportes.cuentas-por-pagar", "proveedores.reportes.pagos-vencidos",
        "proveedores.reportes.saldos-por-proveedor", "proveedores.reportes.antiguedad-de-saldos",
        "compras.ordenes-compra.recepciones.index", "compras.ordenes-compra.recepciones.store",
        "compras.ordenes-compra.recepciones.anular",
        "compras.documentos.store", "compras.documentos.anular",
        "compras.documentos.devoluciones.index", "compras.documentos.devoluciones.store",
        "ventas.documentos.anular", "ventas.documentos.cobro.store",
        "ventas.cotizaciones.store", "ventas.cotizaciones.anular",
    }
    api_probada = {"api.v1." + nombre for nombre in api_probada}
    for entrada in rutas:
        modulo, controlador, vista, servicios = detalle_laravel(entrada, fuentes)
        metodos = entrada["method"].split("|")
        disponibles = [metodo for metodo in metodos if (metodo, patron(entrada["uri"])) in nativas]
        pendientes = [metodo for metodo in metodos if metodo not in disponibles]
        coincidencias = {
            nativas[metodo, patron(entrada["uri"])]
            for metodo in metodos
            if (metodo, patron(entrada["uri"])) in nativas
        }
        destino = ", ".join(sorted({dato[0] for dato in coincidencias})) or "—"
        handler = ", ".join(sorted(f"{fuente} ({funcion})" for _, fuente, funcion in coincidencias)) or "—"
        clinica = any("/clinica/" in fuente for _, fuente, _ in coincidencias)
        estado = "NOT_STARTED" if not coincidencias else ("METHODS_PENDING" if pendientes else "PARTIAL")
        nombre = entrada.get("name")
        contabilidad = any(fuente.startswith(("rust/src/modulos/contabilidad.rs:", "rust/src/modulos/contabilidad/"))
                           for _, fuente, _ in coincidencias)
        inventarios = any(fuente.startswith(("rust/src/modulos/inventarios.rs:", "rust/src/modulos/inventarios/consultas.rs:"))
                          for _, fuente, _ in coincidencias)
        comercio = bool(coincidencias and nombre and nombre.rsplit(".", 1)[0] in comercio_probado
                        and nombre.rsplit(".", 1)[1] in {"index", "show"})
        recepcion = any("/comercial/recepcion.rs:" in fuente and funcion in {"guardar", "anular"}
                        for _, fuente, funcion in coincidencias)
        orden = any("/comercial/orden.rs:" in fuente and funcion in {
            "nueva", "guardar", "opciones", "bandeja", "decidir", "guardar_politica"
        } for _, fuente, funcion in coincidencias)
        probada = (clinica and nombre in clinicas_probadas) or (coincidencias and nombre in administracion_probada | tesoreria_probada) or comercio or recepcion or orden
        prueba = "HTTP Rust con PostgreSQL descartable" if probada else "Sin prueba por ruta"
        if not probada and (contabilidad or inventarios):
            prueba = "Pruebas del módulo; falta cotejar el contrato individual"
        if coincidencias and nombre in api_probada:
            prueba = "HTTP Rust con PostgreSQL descartable (escenario integrado)"
        if coincidencias and nombre in clientes_navegacion:
            prueba = "Navegador con PostgreSQL descartable"
        conteo[estado] += 1
        canal = "API" if entrada["uri"].startswith("api/") else "Web y soporte"
        por_modulo.setdefault((canal, modulo), Counter())[estado] += 1
        identidad = json.dumps([entrada.get("domain"), entrada["method"], entrada["uri"], entrada.get("name")])
        codigo = sha256(identidad.encode()).hexdigest()[:12]
        filas.append((f"HTTP-{codigo}", modulo, url(entrada["uri"]), entrada["method"],
            controlador, vista, servicios, destino, handler, "Por revisar" if coincidencias else "—",
            estado, "Pendiente", prueba,
            "Cotejar campos clínicos, pantallas y efectos con Laravel" if clinica else
            "Completar los tipos de movimiento, la guía electrónica y el cotejo visual donde corresponda" if inventarios else
            "Cotejar la consulta y completar las acciones de escritura del módulo donde corresponda" if comercio else
            "Revisar comportamiento y efectos" if coincidencias else "Buscar alias o migrar",
            "|".join(disponibles) or "—", "|".join(pendientes) or "—",
            ", ".join(entrada.get("middleware") or []) or "—"))
    encabezados = ("ID", "Módulo", "Ruta Laravel", "Método", "Controlador", "Vista", "Servicios del controlador",
        "Ruta Rust", "Handler", "Persistencia", "Estado funcional", "Estado visual", "Pruebas", "Pendientes",
        "Métodos Rust", "Métodos pendientes", "Middleware Laravel")
    lineas = [
        "# Matriz de paridad HTTP",
        "",
        f"Laravel registró {len(rutas)} entradas. Rust registra {len(nativas)} pares método y patrón, incluidos los HEAD automáticos de GET.",
        f"Hay {conteo['PARTIAL']} candidatos con todos los métodos HTTP coincidentes, {conteo['METHODS_PENDING']} con métodos pendientes y {conteo['NOT_STARTED']} entradas sin coincidencia automática.",
        f"Cobertura estructural completa por entrada: {100 * conteo['PARTIAL'] / len(rutas):.1f} %.",
        "Las coincidencias son candidatos para revisión. Los alias, las rutas con parámetros opcionales y el comportamiento real se contrastan en ROUTE_PARITY.md.",
        "Las vistas son referencias directas detectadas y los servicios son importaciones del controlador. Las vistas indirectas, las delegaciones de negocio y la persistencia se verifican por flujo.",
        "Para el alcance de las pruebas de sucursales, contexto y documentos fiscales, consulta MIGRATION_STATUS.md.",
        "Las dos instalaciones PHP registran los mismos métodos, rutas, controladores y middleware. Ambas canjean códigos de recuperación emitidos desde la terminal sin enviar correo. Rust todavía muestra la pantalla informativa de recuperación.",
        "La selección inicial de sucursal usa tarjetas y asigna el período actual en Laravel y Rust. Las pruebas HTTP cubren el aislamiento por empresa y el cambio posterior de período.",
        "El guardado web y la anulación local de facturas de venta tienen pruebas PostgreSQL de persistencia, asientos y reversión de inventario. El cotejo visual y la equivalencia de las rutas con token siguen pendientes.",
        "La importación web de compras por XML y la retención sobre una compra importada tienen pruebas HTTP y PostgreSQL. Las pruebas verifican los importes, el archivo guardado, el aislamiento por empresa y la reversión ante fallos contables.",
        "El cotejo XML con recepciones parciales deja aplicaciones y un asiento de cuentas por pagar sin duplicar el inventario. El flujo usa recepciones ya contabilizadas.",
        "Rust registra y anula recepciones de compra desde el detalle de la orden. Actualiza el kárdex y contabiliza la cuenta transitoria en la misma transacción.",
        "Rust registra órdenes de compra y aplica una política de aprobación por monto. El historial conserva al autor, al revisor y el resultado de la decisión.",
        "Las devoluciones y anulaciones de compras cotejadas conservan el vínculo con las recepciones y el asiento de origen. La anulación de la factura libera el saldo para un nuevo cotejo.",
        "El historial de importaciones de productos y personas distingue la cola, la lectura del archivo, la revisión y el avance por filas. Las vistas web comparten el aviso de actualización interrumpida.",
        "Los accesos nativos de Ambulatorio y Hospitalización admiten PostgreSQL. El inventario de rutas distingue los flujos clínicos disponibles de los que aún dependen de Laravel.",
        "Hospitalización registra ingresos, traslados, egresos, salas y camas. Los ingresos actualizan el perfil clínico cifrado compartido con Laravel.",
        "Los servicios hospitalarios registran solicitudes, resultados y transiciones. La cola de Emergencia conserva la prioridad y la cronología por ingreso.",
        "La ficha de Hospitalización reúne la creación de solicitudes de laboratorio, imágenes y recetas y consulta órdenes e informes de la misma estancia. Los resultados se filtran por laboratorio o imágenes.",
        "Hospitalización incorpora Recetas con la misma pauta estructurada y cálculo de Emergencia, impresión y seguimiento por Farmacia y Enfermería.",
        "Enfermería reúne las indicaciones, las dosis y los cuidados. La administración se registra desde la dosis programada y conserva el vínculo con la orden dispensada y el consumo de la estancia.",
        "El selector hospitalario muestra presentación y concentración del vademécum. La receta de Emergencia captura la pauta por campos, calcula la cantidad y aplica las alergias registradas al buscar y guardar.",
        "Cirugía registra la programación y confirmación preoperatoria en la solicitud, con historial cifrado. Cirugía y Hospitalización comparten el buscador y visor de registros del expediente. El consentimiento enlaza el modelo publicado por el MSP en 2024. Quedan pendientes las plantillas quirúrgicas oficiales verificadas y los cruces de agenda por sala.",
        "El visor de expediente carga un PDF nativo para cada registro clínico disponible y permite abrirlo en otra pestaña. El PDF aplica los permisos y el aislamiento de la consulta clínica.",
        "Nuevo turno carga profesionales, consultorios, quirófanos, especialidades y seguros de la empresa. El flujo incluye búsqueda en Personas, edición explícita de la filiación, cortesía, altas de catálogo y reintentos de la reserva.",
        "El panel izquierdo concentra los formularios clínicos que habilitan el estado y los permisos del turno. Consultas y evoluciones guarda el diagnóstico, su tipo, el CIE-10 y el plan. En atenciones cerradas los datos nuevos se registran en una evolución.",
        "Rust valida el triaje y las órdenes pendientes, guarda adjuntos cifrados compatibles con Laravel y actualiza los perfiles y las observaciones de antecedentes. La receta estructurada consulta el catálogo, calcula la cantidad a dispensar y tiene impresión y retiro.",
        "Las tarjetas de secciones clínicas conservan encabezados, acciones y filas alineadas en el resumen, la vista de trabajo y la vista dividida. Verificado en Edge entre 320 y 1900 píxeles.",
        "Rust puede dirigir Ambulatorio al origen de Laravel mediante `AITROL_CLINICA_LARAVEL_ORIGIN`, incluso si la base se configura en un perfil separado. La ficha de Laravel conserva los controles de trabajo y consulta paralela en atenciones cerradas.",
        "Nueva factura de venta coloca las líneas nuevas al inicio tanto en Laravel como en Rust.",
        "Los listados de Ventas y Compras muestran su menú contextual, el asiento y su reversión. Rust permite consultar la trazabilidad, registrar cobros y retenciones recibidas, generar el asiento pendiente y adjuntar respaldos de compra. El historial SRI lee los eventos almacenados.",
        "Caja y bancos registra las 72 entradas web y las 38 entradas API de la referencia. La API con token reutiliza las transacciones de movimientos manuales, transferencias, depósitos, notas bancarias, reversiones, cierres y conciliación. El cotejo visual y la revisión de cada contrato siguen pendientes.",
        "El cotejo de plantillas de Caja y bancos con aitrol_2026 - copia cubre encabezados, menú de acciones, paginación, estados, auditoría, detalles y formularios disponibles. Empresas replica el estado del listado y la ficha con logo. Queda pendiente la comparación visual con ambas aplicaciones autenticadas.",
        "Activos fijos incorpora 56 entradas web y 34 entradas API. La API utiliza los mismos procesos de catálogos, adquisición, movimientos, depreciación, mantenimiento y CSV. El cotejo individual de contratos y pantallas continúa.",
        "Inventarios incorpora la API de existencias, kárdex, ajustes y movimientos directos, con asiento obligatorio para movimientos valorizados y ajustes. Tributario incorpora las 40 entradas API de papeles de trabajo, nómina fiscal, transiciones de revisión y respaldos y completa la opción web de declaraciones. Las autorizaciones electrónicas externas se prueban por separado.",
        "Recursos humanos registra las 105 rutas web de la referencia. Inventarios incorpora 40 rutas web de Bodegas, Categorías, Marcas, Unidades de medida y Plantillas contables, incluidos sus formularios y selectores. El cotejo visual completo sigue pendiente.",
        "El manejador compartido de Select2 evita la apertura superpuesta del selector nativo en campos dentro de etiquetas. El modal de Usuarios se probó en Edge con clic y teclado.",
        "Clientes y Proveedores permiten el alta, la edición y la eliminación lógica en PostgreSQL. El estado de cuenta del cliente incluye las notas, retenciones y cobros de su sucursal.",
        "El Panel general muestra la evolución mensual en Área por defecto, incluye los doce meses cuando no hay movimientos y conserva el tipo de gráfico guardado.",
        "Rust expone la administración de menú, roles, permisos, usuarios y ubicaciones, así como la consulta de la bitácora. La vista de Usuarios incluye formularios modales y carga de foto, con pruebas en PostgreSQL y Edge. Quedan pendientes la invitación por correo, el registro general de auditoría y el cotejo visual completo.",
        "Contabilidad abre los catálogos y los nueve reportes web en Rust. La integración con PostgreSQL descartable recorre el registro idempotente y la reversión de asientos manuales, las reglas de contabilización automática, el flujo de caja, los cambios en el patrimonio y los resultados y movimientos por centro de costos.",
        "La API v1 expone las consultas y las descargas CSV de los nueve reportes contables. Rust comprueba el token de Sanctum, la empresa del titular, el alcance contabilidad:leer y los permisos del reporte.",
        "Las rutas restantes de la API contable consultan y registran cuentas, centros de costos, períodos y asientos. También permiten editar catálogos, cerrar períodos, revertir asientos y configurar las reglas de contabilización. Los cambios exigen el alcance contabilidad:escribir y el permiso de la operación.",
        "Los comandos de terminal de credenciales, borradores recurrentes e importación local del vademécum FDA se registran en MIGRATION_STATUS.md. El inventario HTTP conserva sus totales.",
        "Transferencias de inventario registra el kárdex, el asiento opcional, la recepción y las reversiones. Genera el XML de la guía, asigna el secuencial y la clave de acceso y descarga XML guardados. El PDF muestra la vista previa o el RIDE de una autorización guardada. Quedan pendientes la firma y el trámite ante el SRI.",
        "El estado de la guía muestra el XML preparado y la bitácora de generación y anulación interna. El menú abre existencias, ajustes, Kárdex, reportes de inventario, cotizaciones, órdenes de compra y notas de débito y crédito. Los reportes de inventario exportan CSV.",
        "",
    ]
    lineas.extend(["## Resumen por módulo", "", "| Canal | Módulo | Total | Métodos coincidentes | Parciales por método | Sin coincidencia |", "| --- | --- | --- | --- | --- | --- |"])
    for (canal, modulo), estados in sorted(por_modulo.items()):
        lineas.append(f"| {canal} | {modulo} | {sum(estados.values())} | {estados['PARTIAL']} | {estados['METHODS_PENDING']} | {estados['NOT_STARTED']} |")
    lineas.extend(["", "## Inventario por ruta", ""])
    for fila in [encabezados, ("---",) * len(encabezados), *filas]:
        lineas.append("| " + " | ".join(map(celda, fila)) + " |")
    return "\n".join(lineas) + "\n", conteo


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--php", default="php", help="PHP con el que arranca Laravel")
    parser.add_argument("--rutas", type=Path, help="JSON de artisan route:list ya obtenido")
    parser.add_argument("--salida", type=Path, default=RAIZ / "outputs/paridad-rutas-auditoria.md")
    parser.add_argument("--check", action="store_true", help="Compara el inventario actual con el documento guardado")
    parser.add_argument("--catalogos-menu", action="store_true", help="Actualiza los catálogos de administración de menú y permisos usados por Rust")
    args = parser.parse_args()
    if args.rutas:
        rutas = json.loads(args.rutas.read_text(encoding="utf-8-sig"))
    else:
        proceso = subprocess.run(
            [args.php, "artisan", "route:list", "--json", "--no-interaction"],
            cwd=RAIZ, check=True, capture_output=True,
        )
        rutas = json.loads(proceso.stdout)
    nativas = inventariar_rust()
    if args.catalogos_menu:
        proceso = subprocess.run(
            [args.php, "-r",
             'require "vendor/autoload.php"; $app = require "bootstrap/app.php"; '
             r'$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap(); '
             'echo json_encode(["destinos" => config("menu.destinos") + config("clientes.secciones"), '
             '"permisos" => config("accesos"), "reglas_contables" => config("contabilidad.reglas")], JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE);'],
            cwd=RAIZ, check=True, capture_output=True,
        )
        datos = json.loads(proceso.stdout)
        nombres = {ruta.get("name") for ruta in rutas}
        datos["destinos"] = {ruta: nombre for ruta, nombre in datos["destinos"].items() if ruta in nombres}
        catalogo = RAIZ / "rust/src/modulos/configuracion/catalogos-acceso.json"
        contenido = json.dumps(datos, ensure_ascii=False, indent=2) + "\n"
        if args.check:
            if not catalogo.is_file() or catalogo.read_text(encoding="utf8") != contenido:
                raise SystemExit("Cambió el catálogo de destinos o permisos de Laravel.")
        else:
            catalogo.write_text(contenido, encoding="utf8", newline="\n")
    salida, conteo = matriz(rutas, nativas)
    print(json.dumps({"laravel": len(rutas), "rust": len(nativas), **conteo}))
    if args.check:
        if not args.salida.is_file() or args.salida.read_text(encoding="utf8") != salida:
            raise SystemExit("Cambió el inventario HTTP. Revisa la diferencia y regenera la matriz.")
    else:
        args.salida.write_text(salida, encoding="utf8", newline="\n")


if __name__ == "__main__":
    main()
