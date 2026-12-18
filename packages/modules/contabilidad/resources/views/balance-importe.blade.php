{{ ltrim((string) $importe, '-') }}@if (str_starts_with((string) $importe, '-'))<small class="balance-signo">{{ $tipoSaldo ?? 'Negativo' }}</small>@endif
