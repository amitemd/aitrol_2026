@csrf
<input type="hidden" name="accion" value="{{ $accion }}">
<input type="hidden" name="movimiento" value="{{ $paciente->movimiento }}">
<input type="hidden" name="anterior" value="{{ $anterior }}">
<input type="hidden" name="clave" value="{{ $claveEnvio ?? (string) \Illuminate\Support\Str::uuid() }}">
