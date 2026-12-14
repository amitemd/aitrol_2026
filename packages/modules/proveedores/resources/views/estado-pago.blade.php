<span class="badge rounded-pill {{ $pago['clase'] }}">{{ $pago['estado'] }}</span>
@if ($pago['vencido'])
    <small class="d-block text-danger fw-semibold">Vencida</small>
@endif
