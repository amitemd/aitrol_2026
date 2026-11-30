@extends('layouts.adminlte')

@section('title', 'Verificar producto | Inventarios')

@section('content')
    @include('partials.listado-cabecera', ['titulo' => 'Verificar producto', 'subtitulo' => 'Inventarios', 'icono' => 'bi-boxes'])
    <div class="app-content">
        <div class="container-fluid">
            <div class="card"><div class="card-body">
                @include('inventarios::selector-verificar-producto', ['selectorId' => 'verificar-producto-pagina'])
                @include('inventarios::existencias-producto')
            </div></div>
        </div>
    </div>
@endsection
