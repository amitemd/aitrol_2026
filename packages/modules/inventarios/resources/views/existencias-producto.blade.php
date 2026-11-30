<div data-existencias-producto>
    @isset($producto)
        <h3 class="h6">{{ $producto->codigo }} · {{ $producto->nombre }}</h3>
        @if ($producto->tipo_producto !== 'producto')
            <p class="mb-0 text-body-secondary">Este producto o servicio no maneja existencias.</p>
        @else
            <p class="mb-2"><strong>Existencia total de la empresa</strong> <span class="badge text-bg-primary">{{ $total }} {{ $producto->unidad }}</span></p>
            <div class="table-responsive">
                <table class="table table-sm align-middle mb-0">
                    <thead><tr><th scope="col">Sucursal</th><th scope="col" class="text-end">Existencia actual</th></tr></thead>
                    <tbody>
                        @foreach ($existencias as $saldo)
                            <tr>
                                <th scope="row">{{ $saldo->nombre }}
                                    @if ((int) $saldo->id === (int) $sucursal)
                                        <span class="badge text-bg-secondary ms-1">Sucursal activa</span>
                                    @endif
                                </th>
                                <td class="text-end text-nowrap">{{ \Aitrol\Inventarios\Domain\CantidadInventario::decimal((int) $saldo->cantidad, 3) }} {{ $producto->unidad }}</td>
                            </tr>
                        @endforeach
                    </tbody>
                </table>
            </div>
        @endif
    @endisset
</div>
