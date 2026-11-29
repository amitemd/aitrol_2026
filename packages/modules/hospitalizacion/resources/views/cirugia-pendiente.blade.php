@extends('hospitalizacion::layout')
@section('title', 'Cirugía')
@section('content')
    @include('hospitalizacion::navegacion')
    <section class="amb-hero"><div><h1>Cirugía</h1><p>Agenda y seguimiento quirúrgico</p></div></section>
    <p class="amb-alert" role="status">La agenda quirúrgica requiere la actualización de la base de datos.</p>
    <a class="amb-btn" href="{{ route('hospitalizacion.cirugia.registros') }}">Ver registros anteriores</a>
@endsection
