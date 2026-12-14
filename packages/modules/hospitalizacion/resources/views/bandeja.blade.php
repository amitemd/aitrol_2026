@use('Aitrol\Hospitalizacion\Domain\FlujoHospitalario', 'Flujo')
<section class="amb-panel" id="solicitudes">
    <div class="amb-panel-head"><h2>{{ $tituloBandeja }}</h2></div>
    @if($filtrarBandeja ?? false)
        <form class="amb-form hosp-inline-form" action="{{ route($rutaServicio, $parametrosServicio) }}#solicitudes" method="get">
            @if($estancia)<input type="hidden" name="estancia" value="{{ $estancia->id }}">@endif
            @if(($filtros['modo'] ?? '') === 'consulta')<input type="hidden" name="modo" value="consulta">@endif
            <label>Estado<select name="estado"><option value="">Todos</option>@foreach(Flujo::TAREAS as $id => $estado)<option value="{{ $id }}" @selected(($filtros['estado'] ?? null) === $id)>{{ $estado }}</option>@endforeach</select></label>
            <button class="amb-btn" type="submit">Filtrar</button>
        </form>
    @endif
    @if($solicitudes->isEmpty())
        <div class="amb-empty"><p>No hay registros para esta selección.</p></div>
    @else
        <div class="amb-table-wrap">
            <table class="amb-table">
                <thead><tr>@if($mostrarPaciente)<th scope="col">Paciente</th>@endif<th scope="col">Registro</th><th scope="col">Prioridad</th><th scope="col">Estado</th><th scope="col">Fecha</th><th scope="col">Acción</th></tr></thead>
                <tbody>
                    @foreach($solicitudes as $fila)
                        <tr>
                            @if($mostrarPaciente)<td>{{ trim($fila->nombre.' '.$fila->apellido) }}<small>Estancia #{{ $fila->id_estancia }}</small></td>@endif
                            <td><strong>{{ $fila->contenido['titulo'] }}</strong><small>{{ Flujo::AREAS[$fila->area][0] }}</small></td>
                            <td><span class="hosp-status hosp-status-{{ $fila->prioridad }}">{{ Flujo::PRIORIDADES[$fila->prioridad] }}</span></td>
                            <td><span class="hosp-status hosp-status-{{ $fila->estado }}">{{ Flujo::TAREAS[$fila->estado] }}</span></td>
                            <td>@include('hospitalizacion::fecha', ['fecha' => $fila->created_at])</td>
                            <td><a class="amb-btn amb-small" href="{{ route('hospitalizacion.solicitudes.show', [$fila->area, $fila->id]) }}">Ver registro</a></td>
                        </tr>
                    @endforeach
                </tbody>
            </table>
        </div>
        @include('hospitalizacion::paginacion', ['pagina' => $solicitudes, 'ancla' => 'solicitudes'])
    @endif
</section>
