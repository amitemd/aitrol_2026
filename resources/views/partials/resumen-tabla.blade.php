<p class="tabla-resumen" role="status">
    @if ($total === 0)
        {{ __('0 registros') }}
    @elseif ($hasta === null)
        {{ __('No hay registros en esta página') }}
    @elseif ($total === 1)
        {{ __('Mostrando 1 de 1 registro') }}
    @else
        {{ __('Mostrando :rango de :total registros', [
            'rango' => $desde.'–'.$hasta,
            'total' => number_format($total, 0, '', app()->getLocale() === 'es' ? '.' : ','),
        ]) }}
    @endif
</p>
