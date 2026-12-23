@php
    $areas = [
        ['foto' => 'empresas', 'etiqueta' => 'Empresas', 'titulo' => 'Tus empresas, bajo control.', 'descripcion' => 'Centraliza la administración de una o varias empresas.'],
        ['foto' => 'medica', 'etiqueta' => 'Administración médica', 'titulo' => 'Coordina la atención médica.', 'descripcion' => 'Gestiona pacientes, citas y servicios de salud.'],
        ['foto' => 'contabilidad', 'etiqueta' => 'Contabilidad', 'titulo' => 'Tus cuentas, al día.', 'descripcion' => 'Consulta tus movimientos contables y estados financieros.'],
        ['foto' => 'inventario', 'etiqueta' => 'Inventario', 'titulo' => 'Conoce tu inventario.', 'descripcion' => 'Controla existencias, movimientos y bodegas.'],
        ['foto' => 'tributacion', 'etiqueta' => 'Tributación', 'titulo' => 'Gestiona tus impuestos.', 'descripcion' => 'Organiza tus comprobantes y obligaciones tributarias.'],
        ['foto' => 'importaciones', 'etiqueta' => 'Importaciones', 'titulo' => 'Controla tus importaciones.', 'descripcion' => 'Gestiona compras internacionales y sus costos.'],
        ['foto' => 'logistica', 'etiqueta' => 'Logística', 'titulo' => 'Coordina cada entrega.', 'descripcion' => 'Organiza traslados, despachos y guías de remisión.'],
        ['foto' => 'servicios', 'etiqueta' => 'Servicios', 'titulo' => 'Organiza tus servicios.', 'descripcion' => 'Gestiona tus servicios, clientes y facturación.'],
    ];
    shuffle($areas);
    $primeraArea = $areas[0];
@endphp
<div class="access-brand-copy">
    <p class="access-brand-title" data-showcase-title>{{ __($primeraArea['titulo']) }}</p>
    <p data-showcase-description>{{ __($primeraArea['descripcion']) }}</p>
</div>
<canvas class="access-network" aria-hidden="true"></canvas>
<section class="access-showcase" aria-label="{{ __('Áreas de gestión') }}" data-auth-showcase data-showcase-shuffled>
    <div class="access-showcase-frame" id="access-showcase-photos">
        @foreach ($areas as $area)
            <figure @class(['access-slide', 'is-active' => $loop->first]) data-showcase-slide
                data-slide-title="{{ __($area['titulo']) }}" data-slide-description="{{ __($area['descripcion']) }}"
                aria-hidden="{{ $loop->first ? 'false' : 'true' }}">
                <picture>
                    <source media="(min-width: 768px)" srcset="{{ rtrim(request()->getBasePath(), '/') }}/auth-erp/{{ $area['foto'] }}.jpg">
                    <img src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"
                        alt="" draggable="false" decoding="async" fetchpriority="{{ $loop->first ? 'high' : 'low' }}">
                </picture>
                <figcaption>{{ __($area['etiqueta']) }}</figcaption>
            </figure>
        @endforeach
    </div>
    <div class="access-showcase-controls" data-showcase-controls hidden>
        <span class="access-showcase-label" data-showcase-label>{{ __($primeraArea['etiqueta']) }}</span>
        <div class="access-showcase-dots" role="group" aria-label="{{ __('Elegir imagen') }}">
            @foreach ($areas as $area)
                <button type="button" data-showcase-select aria-label="{{ __($area['etiqueta']) }}"
                    aria-controls="access-showcase-photos" aria-current="{{ $loop->first ? 'true' : 'false' }}"></button>
            @endforeach
        </div>
        <button type="button" class="access-showcase-playback" data-showcase-playback
            data-pausar="{{ __('Pausar') }}" data-reanudar="{{ __('Reanudar') }}">{{ __('Pausar') }}</button>
    </div>
</section>
