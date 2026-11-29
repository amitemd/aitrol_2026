{{ \Illuminate\Support\Carbon::parse($fecha, config('app.timezone'))->timezone(config('auditoria.zona_horaria'))->format('d/m/Y H:i') }}
