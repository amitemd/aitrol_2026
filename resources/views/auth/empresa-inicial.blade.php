@extends('layouts.auth')

@section('title', __('Registrar empresa'))

@section('content')
    <header class="access-heading">
        <h1 id="access-title">{{ __('Registrar empresa') }}</h1>
        <p>{{ __('Comienza con dos datos de tu empresa. Aitrol te ayudará con lo demás.') }}</p>
    </header>

    <form method="POST" action="{{ route('empresa.inicial') }}" class="access-form" data-empresa-inicial
        data-ruc-url="{{ route('empresa.inicial.consultar-ruc', [], false) }}"
        data-ruc-invalido="{{ __('Escribe exactamente 10 o 13 dígitos numéricos.') }}"
        data-ruc-buscando="{{ __('Buscando en el catastro del SRI…') }}"
        data-ruc-encontrado="{{ __('Datos encontrados. Revisa la información antes de registrar.') }}"
        data-ruc-sin-catastro="{{ __('El catastro aún no está cargado. Puedes escribir los datos manualmente.') }}"
        data-ruc-no-encontrado="{{ __('No encontramos ese RUC en las provincias cargadas. Puedes consultar el SRI o completar los datos.') }}"
        data-ruc-no-asociado="{{ __('No encontramos un RUC asociado a esa cédula en las provincias cargadas. Escribe el RUC completo de 13 dígitos.') }}"
        data-ruc-error-consulta="{{ __('No pudimos consultar el catastro. Puedes completar los datos manualmente o volver a intentar.') }}"
        data-ruc-incompleto="{{ __('Hay archivos del catastro que no se pueden leer. Revisa sus permisos o integridad.') }}"
        data-ruc-sesion="{{ __('Actualiza la página e inicia sesión nuevamente para consultar el catastro.') }}"
        data-ruc-servicio="{{ __('La consulta del catastro no está disponible. Revisa el servicio de Aitrol y sus permisos de lectura.') }}"
        data-ruc-motor-desactualizado="{{ __('Actualiza el ejecutable de Aitrol Rust para habilitar la consulta del catastro.') }}"
        data-ruc-requiere-completo="{{ __('Para registrar la empresa necesitas el RUC de 13 dígitos.') }}">
        @csrf
        <div class="access-field">
            <label for="ruc">{{ __('RUC') }}</label>
            <input id="ruc" name="ruc" type="text" value="{{ old('ruc') }}"
                maxlength="32" required inputmode="numeric" pattern="[0-9]{10}(?:[0-9]{3})?"
                @error('ruc') aria-invalid="true" aria-describedby="ruc-error"
                @else aria-describedby="ruc-ayuda ruc-consulta-estado" @enderror>
            @error('ruc') <p id="ruc-error" class="access-error" role="alert">{{ $message }}</p> @enderror
            <small id="ruc-ayuda" class="access-field-help">{{ __('Escribe 10 dígitos de cédula o 13 de RUC. La búsqueda se realiza al salir del campo.') }}</small>
            <p id="ruc-consulta-estado" class="access-ruc-status" role="status" aria-live="polite" hidden></p>
            <details class="access-company-extra access-ruc-detalle" data-ruc-detalle hidden>
                <summary>{{ __('Información del catastro SRI') }}</summary>
                <dl class="mb-0 mt-2">
                    @foreach ([
                        'razon_social' => 'Razón social',
                        'estado' => 'Estado del contribuyente',
                        'tipo' => 'Tipo de contribuyente',
                        'regimen' => 'Régimen tributario',
                        'obligado' => 'Obligado a llevar contabilidad',
                        'actividad' => 'Actividad económica',
                        'numero_establecimiento' => 'Establecimiento consultado',
                        'ubicacion' => 'Ubicación',
                        'fecha_actualizacion' => 'Fecha de actualización del contribuyente',
                        'fuente' => 'Provincia del catastro',
                        'dias_desde_carga' => 'Días desde la carga del catastro',
                    ] as $campo => $etiqueta)
                        <div data-ruc-fila="{{ $campo }}" hidden>
                            <dt>{{ __($etiqueta) }}</dt>
                            <dd class="mb-2" data-ruc-valor></dd>
                        </div>
                    @endforeach
                </dl>
            </details>
            <a class="d-inline-block mt-2" href="https://srienlinea.sri.gob.ec/sri-en-linea/SriRucWeb/ConsultaRuc/Consultas/consultaRuc" target="_blank" rel="noopener noreferrer">{{ __('Verificar RUC en el SRI') }}</a>
        </div>
        <div class="access-field">
            <label for="razon_social">{{ __('Razón social') }}</label>
            <input id="razon_social" name="razon_social" type="text" value="{{ old('razon_social') }}" maxlength="160" required
                @error('razon_social') aria-invalid="true" aria-describedby="razon_social-error" @enderror>
            @error('razon_social') <p id="razon_social-error" class="access-error">{{ $message }}</p>
            @else <small class="access-field-help">{{ __('Escribe el nombre registrado en el RUC.') }}</small> @enderror
        </div>
        <details class="access-company-extra" data-ruc-opcionales
            @if (old('nombre_comercial') || old('email') || old('telefono') || old('direccion') || $errors->hasAny(['nombre_comercial', 'email', 'telefono', 'direccion'])) open @endif>
            <summary>{{ __('Más datos (opcional)') }}</summary>
            <div class="access-form mt-3">
                @foreach ([
                    'nombre_comercial' => ['Nombre comercial', 'text', 160],
                    'email' => ['Correo de la empresa', 'email', 254],
                    'telefono' => ['Teléfono', 'tel', 30],
                    'direccion' => ['Dirección', 'text', 255],
                ] as $campo => [$etiqueta, $tipo, $limite])
                    <div class="access-field">
                        <label for="{{ $campo }}">{{ __($etiqueta) }}</label>
                        <input id="{{ $campo }}" name="{{ $campo }}" type="{{ $tipo }}" value="{{ old($campo) }}"
                            maxlength="{{ $limite }}"
                            @error($campo) aria-invalid="true" aria-describedby="{{ $campo }}-error" @enderror>
                        @error($campo) <p id="{{ $campo }}-error" class="access-error">{{ $message }}</p> @enderror
                    </div>
                @endforeach
            </div>
        </details>
        <button class="btn btn-primary access-button" type="submit">{{ __('Registrar empresa') }}</button>
    </form>
    <form method="POST" action="{{ route('logout') }}" class="access-company-logout"
        data-accion-confirmar="¿Deseas salir del sistema?" data-confirmar-titulo="{{ __('Cerrar sesión') }}"
        data-confirmar-boton="Sí, cerrar sesión" data-confirmar-cancelar="Seguir trabajando">
        @csrf
        <button type="submit" class="btn access-logout-button">{{ __('Cerrar sesión') }}</button>
    </form>
@endsection

@push('scripts')
    <script nonce="{{ request()->attributes->get('csp_nonce') }}" src="{{ asset('empresa-catastro.js') }}?v={{ filemtime(public_path('empresa-catastro.js')) }}" defer></script>
@endpush
