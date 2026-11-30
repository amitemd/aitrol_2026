<form method="get" action="{{ route('inventarios.productos.verificar') }}" class="mb-3">
    <label class="form-label" for="{{ $selectorId }}">Producto</label>
    <div class="d-flex align-items-start gap-2">
        <div class="flex-grow-1">
            <select class="form-select" id="{{ $selectorId }}" name="producto" data-select2-placeholder="Busca por código o nombre"
                data-select2-url="{{ route('inventarios.productos.opciones', ['catalogo' => 'productos']) }}" required>
                <option value=""></option>
                @isset($producto)
                    <option value="{{ $producto->id }}" selected>{{ $producto->codigo }} · {{ $producto->nombre }}</option>
                @endisset
            </select>
        </div>
        <button class="btn btn-primary" type="submit">Consultar</button>
    </div>
</form>
