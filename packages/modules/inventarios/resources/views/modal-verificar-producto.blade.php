<dialog class="cliente-dialog cliente-dialog-redisenado" aria-labelledby="verificar-producto-titulo" data-dialogo-verificar-producto>
    <header class="d-flex align-items-center justify-content-between gap-3 cliente-dialog-cabecera">
        <h2 class="fs-5 fw-semibold mb-0" id="verificar-producto-titulo"><i class="bi bi-boxes me-2" aria-hidden="true"></i>Verificar producto</h2>
        <form method="dialog">
            <button class="cliente-dialog-cerrar" type="submit" aria-label="Cerrar"><i class="bi bi-x-lg" aria-hidden="true"></i></button>
        </form>
    </header>
    <div class="cliente-dialog-cuerpo">
        @include('inventarios::selector-verificar-producto', ['selectorId' => 'verificar-producto-modal', 'producto' => null])
        <div data-verificar-resultado aria-live="polite"></div>
    </div>
</dialog>
