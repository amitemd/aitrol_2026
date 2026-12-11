DO $aitrol$
DECLARE
    objeto record;
    columna record;
BEGIN
    PERFORM pg_advisory_xact_lock(617241103192);
    IF to_regclass('aitrol_datos.sis_mapa_nombres') IS NULL THEN
        RETURN;
    END IF;

    FOR objeto IN SELECT * FROM aitrol_datos.sis_mapa_nombres ORDER BY sis_tabla_logica LOOP
        EXECUTE format('DROP VIEW public.%I', objeto.sis_tabla_logica);
        FOR columna IN SELECT * FROM jsonb_to_recordset(objeto.sis_columnas) AS c(logico text, fisico text) LOOP
            IF columna.logico <> columna.fisico THEN
                EXECUTE format('ALTER TABLE aitrol_datos.%I RENAME COLUMN %I TO %I',
                    objeto.sis_tabla_fisica, columna.fisico, columna.logico);
            END IF;
        END LOOP;
        -- La tabla recupera su nombre una vez fuera del esquema de datos.
        EXECUTE format('ALTER TABLE aitrol_datos.%I SET SCHEMA public', objeto.sis_tabla_fisica);
        IF objeto.sis_tabla_logica <> objeto.sis_tabla_fisica THEN
            EXECUTE format('ALTER TABLE public.%I RENAME TO %I', objeto.sis_tabla_fisica, objeto.sis_tabla_logica);
        END IF;
    END LOOP;
    DROP TABLE aitrol_datos.sis_mapa_nombres;
    DROP SCHEMA aitrol_datos;
END $aitrol$;
