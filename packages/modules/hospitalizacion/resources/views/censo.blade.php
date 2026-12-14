@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
<section class="amb-panel" id="censo">
    <div class="amb-panel-head">
        <h2>{{ $tituloCenso }}</h2>
        @isset($area)
            <div class="hosp-actions">
                <a class="amb-btn amb-small" href="{{ route($rutaServicio, $parametrosServicio) }}#censo" @if(($filtros['censo'] ?? '') !== 'egresados') aria-current="page" @endif>Activos</a>
                <a class="amb-btn amb-small" href="{{ route($rutaServicio, $parametrosServicio + ['censo' => 'egresados']) }}#censo" @if(($filtros['censo'] ?? '') === 'egresados') aria-current="page" @endif>Egresados</a>
            </div>
        @endisset
    </div>
    @if(request()->routeIs('hospitalizacion.recepcion'))
        <form class="amb-form hosp-inline-form" action="{{ route('hospitalizacion.buscar') }}" method="post">
            @csrf
            <label>Paciente<input name="hosp_buscar" minlength="2" maxlength="100" placeholder="Identificación, nombre o apellido" autocomplete="off"></label>
            <label>Estancias<select name="censo">
                <option value="activos">Activas</option>
                <option value="egresados" @selected(($filtros['censo'] ?? '') === 'egresados')>Egresadas</option>
            </select></label>
            <button class="amb-btn" type="submit">@include('ambulatorio::icono', ['icono' => 'search']) Buscar</button>
            @if(! empty($filtros['busqueda']))<a href="{{ route('hospitalizacion.recepcion') }}#censo">Limpiar búsqueda</a>@endif
        </form>
    @endif
    @if($estancias->isEmpty())
        <div class="amb-empty"><p>No hay estancias para esta selección.</p></div>
    @else
        <div class="amb-table-wrap">
            <table class="amb-table">
                <thead><tr><th scope="col">Estancia</th><th scope="col">Paciente</th><th scope="col">Unidad y cama</th><th scope="col">Ingreso</th><th scope="col">Acciones</th></tr></thead>
                <tbody>
                    @foreach($estancias as $fila)
                        <tr>
                            <td class="hosp-numeric">#{{ $fila->id }}</td><td><strong>{{ trim($fila->nombre.' '.$fila->apellido) }}</strong></td>
                            <td>{{ Flujo::UNIDADES[$fila->unidad] }}<small>{{ $fila->codigo ? 'Hab. '.$fila->habitacion.' · Cama '.$fila->codigo : ($fila->egreso_at ? 'Egresado' : 'Sin cama asignada') }}</small></td>
                            <td>@include('hospitalizacion::fecha', ['fecha' => $fila->ingreso_at])</td>
                            <td><div class="hosp-actions">
                                @can('permiso', ['hospitalizacion.ficha', 'leer'])
                                    <a class="amb-btn amb-small" href="{{ route('hospitalizacion.ficha', $fila->id) }}">Abrir ficha</a>
                                @endcan
                                @if(isset($config) && $config[4] !== null && $fila->egreso_at === null)
                                    @can('permiso', [Flujo::permiso($area), 'escribir'])
                                        <a class="amb-btn amb-small" href="{{ route($rutaServicio, $parametrosServicio + ['estancia' => $fila->id, 'modo' => 'registro']) }}#nueva-solicitud">Nuevo registro</a>
                                    @endcan
                                @endif
                            </div></td>
                        </tr>
                    @endforeach
                </tbody>
            </table>
        </div>
        @include('hospitalizacion::paginacion', ['pagina' => $estancias, 'ancla' => 'censo'])
    @endif
</section>
