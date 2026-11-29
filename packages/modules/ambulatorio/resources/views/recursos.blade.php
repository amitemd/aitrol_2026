@extends('ambulatorio::layout')
@section('title', $titulo)
@section('content')
    <div class="amb-hero">
        <h1>{{ $titulo }}</h1>
        <a class="amb-btn amb-primary" href="{{ route('ambulatorio.index') }}">@include('ambulatorio::icono', ['icono' => 'arrow-left']) Volver a la agenda</a>
    </div>
    @can('permiso', ['ambulatorio.ficha', 'escribir'])
        <details class="amb-panel amb-new">
            <summary class="amb-panel-head"><h2>Agregar registro</h2><span class="amb-plus" aria-hidden="true"></span></summary>
            @include('ambulatorio::recurso-form', ['recurso' => null])
        </details>
    @endcan
    <section class="amb-panel">
        <div class="amb-record-list">
            @forelse($recursos as $recurso)
                <details class="amb-record">
                    <summary><strong>{{ $recurso->nombre }}</strong><span class="amb-plus" aria-hidden="true"></span></summary>
                    <p class="amb-catalog-detail">{{ $recurso->detalle }}</p>
                    @can('permiso', ['ambulatorio.ficha', 'actualizar'])
                        @include('ambulatorio::recurso-form')
                    @endcan
                </details>
            @empty
                <p class="amb-muted">Sin registros.</p>
            @endforelse
        </div>
        @include('ambulatorio::paginas', ['paginas' => $recursos])
    </section>
@endsection
