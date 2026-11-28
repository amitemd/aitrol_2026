@extends('layouts.auth')

@section('title', 'Establece tu contraseña')

@section('content')
    <header class="access-heading">
        <h1 id="access-title">Establece tu contraseña</h1>
        <p>Cambia tu contraseña inicial para continuar. Usa al menos 12 caracteres.</p>
    </header>

    <form method="POST" action="{{ route('password.initial.update') }}" class="access-form">
        @csrf
        @foreach ([
            'current_password' => ['Contraseña inicial', 'current-password'],
            'password' => ['Nueva contraseña', 'new-password'],
            'password_confirmation' => ['Confirmar contraseña', 'new-password'],
        ] as $campo => [$etiqueta, $autocompletar])
            <div class="access-field">
                <label for="{{ $campo }}">{{ $etiqueta }}</label>
                <input id="{{ $campo }}" name="{{ $campo }}" type="password" autocomplete="{{ $autocompletar }}"
                    maxlength="72" @if ($campo !== 'current_password') minlength="12" @endif required
                    @error($campo) aria-invalid="true" aria-describedby="{{ $campo }}-error" @enderror>
                @error($campo) <p id="{{ $campo }}-error" class="access-error">{{ $message }}</p> @enderror
            </div>
        @endforeach
        <button class="btn btn-primary access-button" type="submit">Guardar y continuar</button>
    </form>

    <form method="POST" action="{{ route('logout') }}" class="mt-3">
        @csrf
        <button class="btn btn-link access-back" type="submit">Cerrar sesión</button>
    </form>
@endsection
