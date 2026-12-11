DO $aitrol$
DECLARE
    objeto record;
    columna record;
    permiso record;
    prefijo text;
    fisica text;
    proyeccion text;
    beneficiario text;
    propietaria text;
    seguridad_por_fila boolean;
    permisos_por_columna boolean;
    identificador_maximo integer := current_setting('max_identifier_length')::integer;
BEGIN
    PERFORM pg_advisory_xact_lock(617241103192);
    IF to_regclass('aitrol_datos.sis_mapa_nombres') IS NOT NULL THEN
        RETURN;
    END IF;
    IF current_setting('server_version_num')::integer < 150000 THEN
        RAISE EXCEPTION 'La migración de nombres físicos requiere PostgreSQL 15 o posterior';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_tables WHERE schemaname = 'public' AND tablename = 'users') THEN
        RAISE EXCEPTION 'Prepara primero las tablas del esquema público de Aitrol';
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_class tabla JOIN pg_namespace esquema ON esquema.oid = tabla.relnamespace
        WHERE esquema.nspname = 'public' AND (tabla.relkind = 'p' OR EXISTS (
            SELECT 1 FROM pg_inherits WHERE inhrelid = tabla.oid OR inhparent = tabla.oid))
    ) THEN
        RAISE EXCEPTION 'El esquema contiene tablas particionadas o con herencia que requieren un mapa propio';
    END IF;

    CREATE SCHEMA aitrol_datos;
    CREATE TABLE aitrol_datos.sis_mapa_nombres (
        sis_tabla_logica text PRIMARY KEY,
        sis_tabla_fisica text NOT NULL UNIQUE,
        sis_columnas jsonb NOT NULL
    );

    -- Las cuentas conservan el mismo alcance sobre las tablas y sus columnas.
    FOR permiso IN
        SELECT acl.*
        FROM pg_namespace esquema
        CROSS JOIN LATERAL aclexplode(coalesce(esquema.nspacl, acldefault('n', esquema.nspowner))) acl
        WHERE esquema.nspname = 'public' AND acl.privilege_type = 'USAGE'
    LOOP
        beneficiario := CASE WHEN permiso.grantee = 0 THEN 'PUBLIC' ELSE quote_ident(pg_get_userbyid(permiso.grantee)) END;
        EXECUTE format('GRANT USAGE ON SCHEMA aitrol_datos TO %s%s', beneficiario,
            CASE WHEN permiso.is_grantable THEN ' WITH GRANT OPTION' ELSE '' END);
    END LOOP;

    FOR objeto IN
        SELECT tabla.oid, tabla.relname::text AS nombre
        FROM pg_class tabla JOIN pg_namespace esquema ON esquema.oid = tabla.relnamespace
        WHERE esquema.nspname = 'public' AND tabla.relkind = 'r'
          AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass
              AND d.objid = tabla.oid AND d.deptype = 'e')
        ORDER BY tabla.relname
    LOOP
        prefijo := CASE
            WHEN split_part(objeto.nombre, '_', 1) IN
                ('af', 'amb', 'hosp', 'cb', 'co', 'com', 'erp', 'inv', 'rh', 'rrhh', 'sri', 'tr', 'ven', 'vt',
                 'per', 'seg', 'sis', 'fd', 'cfg', 'aud')
                THEN split_part(objeto.nombre, '_', 1)
            WHEN starts_with(objeto.nombre, 'formularios_') THEN 'fd'
            WHEN starts_with(objeto.nombre, 'auditoria_') THEN 'aud'
            WHEN objeto.nombre IN ('personas', 'ciudades', 'provincias', 'paises', 'tipos_identificacion')
                OR starts_with(objeto.nombre, 'persona_') OR starts_with(objeto.nombre, 'personas_') THEN 'per'
            WHEN objeto.nombre IN ('users', 'roles', 'permisos', 'sessions', 'password_reset_tokens', 'personal_access_tokens')
                OR starts_with(objeto.nombre, 'permiso_') OR starts_with(objeto.nombre, 'rol_') THEN 'seg'
            WHEN objeto.nombre = 'menu' OR starts_with(objeto.nombre, 'menu_') OR starts_with(objeto.nombre, 'dashboard_') THEN 'cfg'
            WHEN starts_with(objeto.nombre, 'venta') OR starts_with(objeto.nombre, 'factura') THEN 'ven'
            ELSE 'sis'
        END;
        fisica := CASE WHEN starts_with(objeto.nombre, prefijo || '_') THEN objeto.nombre
            ELSE prefijo || '_' || objeto.nombre END;
        IF octet_length(fisica) > identificador_maximo OR fisica = 'sis_mapa_nombres' THEN
            RAISE EXCEPTION 'El nombre físico de la tabla % excede el límite o está reservado', objeto.nombre;
        END IF;

        INSERT INTO aitrol_datos.sis_mapa_nombres
        SELECT objeto.nombre, fisica, coalesce(jsonb_agg(jsonb_build_object(
            'logico', atributo.attname::text,
            'fisico', CASE WHEN starts_with(atributo.attname::text, prefijo || '_') THEN atributo.attname::text
                ELSE prefijo || '_' || atributo.attname::text END) ORDER BY atributo.attnum), '[]'::jsonb)
        FROM pg_attribute atributo
        WHERE atributo.attrelid = objeto.oid AND atributo.attnum > 0 AND NOT atributo.attisdropped;
    END LOOP;

    FOR objeto IN SELECT * FROM aitrol_datos.sis_mapa_nombres ORDER BY sis_tabla_logica LOOP
        IF EXISTS (
            SELECT elemento->>'fisico' FROM jsonb_array_elements(objeto.sis_columnas) elemento
            GROUP BY elemento->>'fisico'
            HAVING count(*) > 1 OR octet_length(elemento->>'fisico') > identificador_maximo
        ) THEN
            RAISE EXCEPTION 'Los nuevos nombres de columnas de % colisionan o exceden el límite', objeto.sis_tabla_logica;
        END IF;
        FOR columna IN SELECT * FROM jsonb_to_recordset(objeto.sis_columnas) AS c(logico text, fisico text) LOOP
            IF columna.logico <> columna.fisico THEN
                EXECUTE format('ALTER TABLE public.%I RENAME COLUMN %I TO %I',
                    objeto.sis_tabla_logica, columna.logico, columna.fisico);
            END IF;
        END LOOP;

        EXECUTE format('ALTER TABLE public.%I SET SCHEMA aitrol_datos', objeto.sis_tabla_logica);
        IF objeto.sis_tabla_logica <> objeto.sis_tabla_fisica THEN
            EXECUTE format('ALTER TABLE aitrol_datos.%I RENAME TO %I', objeto.sis_tabla_logica, objeto.sis_tabla_fisica);
        END IF;
        SELECT pg_get_userbyid(tabla.relowner), tabla.relrowsecurity, EXISTS (
            SELECT 1 FROM pg_attribute a WHERE a.attrelid = tabla.oid AND a.attnum > 0
              AND NOT a.attisdropped AND a.attacl IS NOT NULL
        ) INTO propietaria, seguridad_por_fila, permisos_por_columna
        FROM pg_class tabla WHERE tabla.oid = to_regclass(format('aitrol_datos.%I', objeto.sis_tabla_fisica));
        IF seguridad_por_fila AND permisos_por_columna THEN
            RAISE EXCEPTION 'La tabla % combina políticas por fila y permisos por columna que requieren una vista específica',
                objeto.sis_tabla_logica;
        END IF;
        SELECT string_agg(format('%I AS %I', elemento->>'fisico', elemento->>'logico'), ', ' ORDER BY posicion)
        INTO proyeccion FROM jsonb_array_elements(objeto.sis_columnas) WITH ORDINALITY AS c(elemento, posicion);
        -- Una vista invocadora exige permisos sobre toda su proyección incluso al consultar una sola columna.
        EXECUTE format('CREATE VIEW public.%I WITH (security_invoker = %L) AS SELECT %s FROM aitrol_datos.%I',
            objeto.sis_tabla_logica, NOT permisos_por_columna, coalesce(proyeccion, ''), objeto.sis_tabla_fisica);
        IF propietaria <> current_user THEN
            EXECUTE format('ALTER VIEW public.%I OWNER TO %I', objeto.sis_tabla_logica, propietaria);
        END IF;
        EXECUTE format('COMMENT ON VIEW public.%I IS %L', objeto.sis_tabla_logica, 'Aitrol: nombres fisicos v1');

        FOR permiso IN
            SELECT DISTINCT acl.grantee
            FROM pg_class vista CROSS JOIN LATERAL aclexplode(vista.relacl) acl
            WHERE vista.oid = to_regclass(format('public.%I', objeto.sis_tabla_logica))
              AND acl.grantee <> vista.relowner
        LOOP
            beneficiario := CASE WHEN permiso.grantee = 0 THEN 'PUBLIC' ELSE quote_ident(pg_get_userbyid(permiso.grantee)) END;
            EXECUTE format('REVOKE ALL ON public.%I FROM %s', objeto.sis_tabla_logica, beneficiario);
        END LOOP;
        FOR permiso IN
            SELECT acl.privilege_type, acl.grantee, acl.is_grantable
            FROM pg_class tabla CROSS JOIN LATERAL aclexplode(coalesce(tabla.relacl, acldefault('r', tabla.relowner))) acl
            WHERE tabla.oid = to_regclass(format('aitrol_datos.%I', objeto.sis_tabla_fisica))
              AND acl.privilege_type IN ('SELECT', 'INSERT', 'UPDATE', 'DELETE')
        LOOP
            beneficiario := CASE WHEN permiso.grantee = 0 THEN 'PUBLIC' ELSE quote_ident(pg_get_userbyid(permiso.grantee)) END;
            EXECUTE format('GRANT %s ON public.%I TO %s%s', permiso.privilege_type, objeto.sis_tabla_logica, beneficiario,
                CASE WHEN permiso.is_grantable THEN ' WITH GRANT OPTION' ELSE '' END);
        END LOOP;
        FOR permiso IN
            SELECT c.logico, acl.privilege_type, acl.grantee, acl.is_grantable
            FROM jsonb_to_recordset(objeto.sis_columnas) AS c(logico text, fisico text)
            JOIN pg_attribute atributo ON atributo.attname = c.fisico
            CROSS JOIN LATERAL aclexplode(atributo.attacl) acl
            WHERE atributo.attrelid = to_regclass(format('aitrol_datos.%I', objeto.sis_tabla_fisica))
              AND acl.privilege_type IN ('SELECT', 'INSERT', 'UPDATE')
        LOOP
            beneficiario := CASE WHEN permiso.grantee = 0 THEN 'PUBLIC' ELSE quote_ident(pg_get_userbyid(permiso.grantee)) END;
            EXECUTE format('GRANT %s (%I) ON public.%I TO %s%s',
                permiso.privilege_type, permiso.logico, objeto.sis_tabla_logica, beneficiario,
                CASE WHEN permiso.is_grantable THEN ' WITH GRANT OPTION' ELSE '' END);
        END LOOP;
    END LOOP;
END $aitrol$;
