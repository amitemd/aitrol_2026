@extends('layouts.adminlte')

@section('title', 'Nueva solicitud de compra')
@push('styles')
    <link rel="stylesheet" href="{{ asset('factura-venta.css') }}?v={{ filemtime(public_path('factura-venta.css')) }}">
@endpush
@section('content')
    @include('comercial::captura-orden', [
        'solicitud' => true,
        'periodo' => $presupuesto['anio'],
        'fecha' => (int) $presupuesto['anio'] === now('America/Guayaquil')->year ? now('America/Guayaquil')->toDateString() : $presupuesto['anio'].'-01-01',
        'lineasCaptura' => $lineas->isEmpty() ? [[]] : $lineas,
    ])
@endsection
