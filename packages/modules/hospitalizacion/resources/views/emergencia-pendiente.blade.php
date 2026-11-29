@extends('hospitalizacion::layout')

@section('title', 'Emergencia')

@section('content')
    @include('hospitalizacion::navegacion')
    <section class="amb-panel">
        <div class="amb-panel-head"><h1>Emergencia</h1></div>
        <div class="hosp-copy">
            <p>El tablero nuevo está pendiente de la actualización de base de datos.</p>
            <a class="amb-btn" href="{{ route('hospitalizacion.emergencia.registros') }}">Abrir registros de Emergencia</a>
        </div>
    </section>
@endsection
