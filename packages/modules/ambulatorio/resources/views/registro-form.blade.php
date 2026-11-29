<details class="amb-create">
    <summary><span aria-hidden="true">＋</span> {{ $nombresRegistro[$tipoRegistro] }}</summary>
    <form method="post" action="{{ route('ambulatorio.registros.store', $cita->id) }}" class="amb-form" data-preserve>
        @csrf
        <input type="hidden" name="tipo_registro" value="{{ $tipoRegistro }}">
        <input type="hidden" name="clave" value="{{ \Illuminate\Support\Str::uuid() }}">
        <p class="amb-inline-status" role="alert" data-form-error hidden></p>
        @if($tipoRegistro === 'consulta')
            <label>Motivo<textarea name="amb_motivo" rows="2" maxlength="4000" required></textarea></label>
            <label>Examen y hallazgos<textarea name="amb_examen" rows="3" maxlength="10000"></textarea></label>
            <label>Diagnóstico<textarea name="amb_diagnostico" rows="2" maxlength="4000" required></textarea></label>
            <label>Plan y seguimiento<textarea name="amb_plan" rows="3" maxlength="10000" required></textarea></label>
        @else
            @if(isset($relaciones[$tipoRegistro]))
                @php($disponibles = $ordenes->where('tipo', $relaciones[$tipoRegistro]))
                @if($disponibles->isEmpty() && $tipoRegistro !== 'procedimiento')
                    <p class="amb-muted">Esta atención no tiene órdenes pendientes de este tipo.</p>
                @else
                    <label>Orden relacionada<select name="id_orden" @if($tipoRegistro !== 'procedimiento') required @endif>
                        <option value="">{{ $tipoRegistro === 'procedimiento' ? 'Sin orden vinculada' : 'Selecciona una orden' }}</option>
                        @foreach($disponibles as $orden)<option value="{{ $orden->id }}">{{ $orden->titulo }}</option>@endforeach
                    </select></label>
                @endif
            @endif
            @unless(isset($disponibles) && $disponibles->isEmpty() && $tipoRegistro !== 'procedimiento')
                <label>{{ $tipoRegistro === 'receta' ? 'Medicamento' : 'Título' }}<input name="amb_titulo" maxlength="180" required></label>
                <label>{{ $tipoRegistro === 'receta' ? 'Dosis, vía, frecuencia, duración e indicaciones' : 'Detalle' }}<textarea name="amb_detalle" rows="5" maxlength="16000" required></textarea></label>
            @endunless
        @endif
        @unless(isset($disponibles) && $disponibles->isEmpty() && $tipoRegistro !== 'procedimiento')
            <button class="amb-btn amb-primary">Guardar registro</button>
        @endunless
    </form>
</details>
