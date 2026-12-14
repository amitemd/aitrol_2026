@if ($idProveedor && Gate::allows('permiso', ['proveedores.lista', 'leer']) && Gate::allows('permiso', ['proveedores.reportes.cuentas-por-pagar', 'leer']))
    <a class="small fw-normal d-block mt-1 text-nowrap" href="{{ route('proveedores.estado-cuenta', ['proveedor' => $idProveedor, 'corte' => $fechaCorte ?? null]) }}"
        data-workspace-link="proveedores.estado-cuenta.{{ $idProveedor }}" data-workspace-label="Estado de cuenta" data-workspace-forward>
        <i class="bi bi-wallet2 me-1" aria-hidden="true"></i>Estado de cuenta
    </a>
@endif
