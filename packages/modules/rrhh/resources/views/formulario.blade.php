@extends('layouts.adminlte')

@php
    use Aitrol\Rrhh\Application\DatosRrhh;
    $ruta = 'rrhh.'.$seccion;
    $pestanas = match ($seccion) {
        'empleados' => ['general' => ['Datos personales', 'bi-person'], 'laboral' => ['Información laboral', 'bi-diagram-3'], 'ubicacion' => ['Ubicación y contacto', 'bi-geo-alt'], 'formacion' => ['Formación', 'bi-mortarboard'], 'documentos' => ['Documentos', 'bi-folder2-open']],
        'contratos' => ['general' => ['Contrato', 'bi-file-earmark-text'], 'laboral' => ['Condiciones laborales', 'bi-wallet2']],
        default => [],
    };
    $laborales = array_flip($seccion === 'empleados'
        ? ['ingreso', 'salida', 'id_departamento', 'id_cargo']
        : ['sueldo', 'horas_semanales']);
    $grupos = $pestanas ? ['general' => array_diff_key($campos, $laborales), 'laboral' => array_intersect_key($campos, $laborales)] : ['general' => $campos];
    if ($seccion === 'empleados') {
        $ubicacion = array_flip(['id_ciudad', 'direccion', 'telefono', 'correo_personal']);
        $formacion = array_flip(['nivel_estudios', 'profesion', 'institucion_formacion', 'formacion_adicional']);
        $grupos['general'] = array_diff_key($grupos['general'], $ubicacion, $formacion);
        $grupos['ubicacion'] = array_intersect_key($campos, $ubicacion);
        $grupos['formacion'] = array_intersect_key($campos, $formacion);
        $grupos['documentos'] = [];
    }
    $conInterruptor = in_array($seccion, ['conceptos', 'organizacion'], true);
    $estado = match ($seccion) {
        'nomina' => 'Borrador',
        'empleados', 'contratos' => 'Vigencia según fechas',
        'organizacion' => null,
        default => config('rrhh.procesos.'.$seccion.'.estados.'.($registro?->estado ?? 'pendiente'), ucfirst($registro?->estado ?? 'pendiente')),
    };
@endphp
@section('title', $registro ? 'Editar registro | Recursos humanos' : 'Nuevo registro | Recursos humanos')
@section('content')
    @include('rrhh::cabecera')
    <div class="app-content">
        <div class="container-fluid">
            <form @class(['card', 'ficha-empleado' => $seccion === 'empleados']) method="POST" data-ajax-form data-usuario-form @if ($seccion === 'empleados') enctype="multipart/form-data" novalidate @endif action="{{ $registro ? route($ruta.'.update', $registro->id) : route($ruta.'.store') }}">
                @csrf
                @if ($registro)
                    @method('PUT')
                @endif
                @if ($soloEstado)
                    <input type="hidden" name="solo_estado" value="1">
                @endif
                <div class="card-header"><h2 class="card-title">{{ $registro ? 'Editar registro' : 'Nuevo registro' }}</h2></div>
                <div class="card-body">
                    @if ($seccion === 'nomina')
                        <p class="text-body-secondary mb-0">Selecciona el mes. El cierre toma los contratos vigentes y las novedades y beneficios aprobados.</p>
                    @endif
                    @if ($soloEstado)
                        <p class="text-body-secondary mb-0">{{ $registro->titulo }}. Cambia su disponibilidad para las próximas nóminas.</p>
                    @elseif ($seccion === 'conceptos')
                        <p class="text-body-secondary mb-0">La nómina aplica los conceptos activos y aprobados que estén vigentes al último día del mes.</p>
                    @endif
                    @if ($pestanas)
                        @include('partials.pestanas-ficha', ['pestanas' => $pestanas, 'contexto' => 'rrhh'])
                    @endif
                    @foreach ($grupos as $grupo => $camposGrupo)
                    @continue($camposGrupo === [] && $grupo !== 'documentos')
                    <section class="ficha-bloque" @if ($pestanas) id="rrhh-{{ $grupo }}" role="tabpanel" aria-labelledby="rrhh-tab-{{ $grupo }}" data-usuario-panel="{{ $grupo }}" @endif>
                        @include('partials.ficha-bloque-titulo', ['tituloBloque' => $pestanas[$grupo][0] ?? config('rrhh.secciones.'.$seccion.'.0'), 'iconoBloque' => $pestanas[$grupo][1] ?? config('rrhh.secciones.'.$seccion.'.1')])
                        @php
                            $conFoto = $seccion === 'empleados' && $grupo === 'general';
                        @endphp
                        @if ($conFoto)<p class="small text-body-secondary">Para abrir la ficha solo necesitas el primer nombre. Completa los demás datos cuando estén disponibles.</p>@endif
                        @if ($conFoto)<div class="ficha-perfil">@endif
                        <div class="row g-3">
                    @foreach ($camposGrupo as $clave => $campo)
                        @php
                            [$etiqueta, $tipo, $obligatorio] = $campo;
                            $valor = $registro->{$clave} ?? '';
                            if ($valor !== '' && in_array($clave, ['importe', 'sueldo'], true)) {
                                $valor = DatosRrhh::importe((int) $valor);
                            }
                            $valor = old($clave, $valor);
                        @endphp
                        @if ($tipo === 'ubicacion')
                            @include('partials.ubicacion-selects', ['idCiudad' => $valor])
                            @continue
                        @endif
                        @if ($conFoto && $clave === 'nombre')
                            <details class="col-12" data-nombre-anterior-empleado @if((blank(old('primer_nombre', $registro?->primer_nombre)) && filled($valor)) || $errors->has('nombre')) open @endif>
                                <summary>Nombre completo anterior</summary>
                                <label class="form-label mt-2" for="rrhh-nombre">Nombre registrado</label>
                                <input class="form-control @error('nombre') is-invalid @enderror" id="rrhh-nombre" name="nombre" value="{{ $valor }}" maxlength="160">
                                @error('nombre')<div class="invalid-feedback">{{ $message }}</div>@enderror
                                <small class="form-text">Completa los nombres y apellidos de arriba para actualizar este registro.</small>
                            </details>
                            @continue
                        @endif
                        <div class="{{ $tipo === 'textarea' ? 'col-12' : ($conFoto ? 'col-md-6' : 'col-md-6 col-xl-4') }}">
                            <label class="form-label" for="rrhh-{{ $clave }}">{{ __($etiqueta) }}</label>
                            @if ($tipo === 'textarea')
                                <textarea class="form-control @error($clave) is-invalid @enderror" id="rrhh-{{ $clave }}" name="{{ $clave }}" rows="3" maxlength="3000">{{ $valor }}</textarea>
                            @elseif ($tipo === 'select')
                                <select class="form-select @error($clave) is-invalid @enderror" id="rrhh-{{ $clave }}" name="{{ $clave }}" @required($obligatorio)>
                                    <option value="">{{ __('Seleccionar') }}</option>
                                    @foreach ($campo[3] as $id => $nombre)
                                        <option value="{{ $id }}" @selected((string) $valor === (string) $id)>{{ $nombre }}</option>
                                    @endforeach
                                </select>
                            @elseif ($seccion === 'empleados' && $clave === 'identificacion')
                                @include('partials.identificacion-persona', [
                                    'formularioPersona' => 'empleados', 'idPersonaCampo' => 'rrhh-identificacion',
                                    'valorPersona' => $valor, 'maximoPersona' => 40,
                                ])
                            @else
                                <input class="form-control @error($clave) is-invalid @enderror" type="{{ $tipo }}" id="rrhh-{{ $clave }}"
                                    name="{{ $clave }}" value="{{ $valor }}" @required($obligatorio) @if ($tipo === 'number') step="0.01" min="0" @endif
                                    @if ($conFoto && isset(\App\Models\Persona::COMPONENTES_NOMBRE[$clave])) maxlength="{{ \App\Models\Persona::COMPONENTES_NOMBRE[$clave][1] }}" @endif
                                    @if ($clave === 'codigo' && $seccion === 'empleados') maxlength="30" placeholder="Automático al guardar" @endif>
                                @if ($clave === 'codigo' && $seccion === 'empleados')<small class="form-text">Único por empresa.</small>@endif
                                @if ($clave === 'ingreso' && $seccion === 'empleados')<small class="form-text">Puedes completarla más adelante. Se requiere para registrar contratos.</small>@endif
                            @endif
                            @error($clave)<div class="invalid-feedback">{{ $message }}</div>@enderror
                        </div>
                    @endforeach
                        </div>
                        @if ($conFoto)
                            <aside class="ficha-perfil-foto">
                                @include('partials.campo-adjunto', [
                                    'campo' => 'foto', 'nombre' => 'foto', 'titulo' => 'Foto del empleado', 'iconoAdjunto' => 'bi-person',
                                    'formatos' => 'image/jpeg,image/png,image/webp', 'ayuda' => 'JPG, PNG o WebP · máximo 3 MB',
                                    'accion' => !empty($registro?->foto) ? 'Cambiar fotografía' : 'Seleccionar imagen',
                                    'vistaPrevia' => true, 'urlImagen' => !empty($registro?->foto) ? route('rrhh.empleados.foto', $registro->id) : null,
                                ])
                            </aside>
                        </div>
                        @endif
                        @if ($seccion === 'empleados' && in_array($grupo, ['formacion', 'documentos'], true))
                            @include('rrhh::adjuntos-empleado', ['categorias' => config('rrhh.documentos_empleado.'.$grupo), 'registro' => $registro])
                        @endif
                    </section>
                    @endforeach
                </div>
                <div class="card-footer d-flex flex-wrap align-items-center gap-2">
                    @if ($conInterruptor)
                        @include('partials.interruptor-activo', ['activo' => $registro?->activo])
                    @endif
                    @if ($estado)
                        <span class="badge text-bg-secondary">{{ $estado }}</span>
                    @endif
                    @error('activo')<span class="text-danger small">{{ $message }}</span>@enderror
                    <div class="ms-auto d-flex gap-2">
                    <a class="btn btn-outline-secondary" href="{{ route($ruta.'.index') }}" data-ajax-close>{{ __('Cancelar') }}</a>
                    <button class="btn btn-primary" type="submit">{{ __('Guardar') }}</button>
                    </div>
                </div>
            </form>
        </div>
    </div>
@endsection
