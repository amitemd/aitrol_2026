@if($ultimoTriaje)
    <section class="amb-panel">
        <div class="amb-panel-head">
            <h2>Último triaje</h2>
            <a class="amb-inline-action" data-panel-navegacion="triaje" href="{{ route('ambulatorio.ficha', ['turno' => $cita->id, 'panel' => 'triaje']) }}#panel-clinico">@include('ambulatorio::icono', ['icono' => 'clock']) Ver triaje e historial</a>
        </div>
        <div class="amb-triaje-preview">
            <small>{{ $ultimoTriaje->autor }} · {{ \Illuminate\Support\Carbon::parse($ultimoTriaje->created_at)->timezone(config('auditoria.zona_horaria'))->format('d/m/Y H:i') }}</small>
            @include('ambulatorio::mediciones-triaje', ['toma' => $ultimoTriaje])
        </div>
    </section>
@endif
