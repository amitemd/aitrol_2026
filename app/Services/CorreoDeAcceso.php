<?php

namespace App\Services;

use App\Models\User;
use Illuminate\Support\Facades\Password;
use Symfony\Component\Mailer\Exception\TransportExceptionInterface;

final class CorreoDeAcceso
{
    public function disponible(): bool
    {
        $mailer = config('mail.default');
        $transporte = config("mail.mailers.{$mailer}.transport");

        return is_string($transporte)
            && $transporte !== 'log'
            && ($transporte !== 'array' || app()->runningUnitTests())
            && ! in_array('log', config("mail.mailers.{$mailer}.mailers", []), true);
    }

    public function invitar(User $usuario): string
    {
        if (! $usuario->activo) {
            return 'Activa la cuenta antes de enviar la invitación.';
        }

        if (! $this->disponible()) {
            return 'Configura el correo saliente para enviar la invitación.';
        }

        try {
            $estado = Password::sendResetLink(['email' => $usuario->email]);
        } catch (TransportExceptionInterface $exception) {
            report($exception);

            return 'El servidor de correo rechazó el envío. Puedes reenviar la invitación.';
        }

        return match ($estado) {
            Password::ResetLinkSent => 'Se envió el enlace para crear la contraseña.',
            Password::ResetThrottled => 'Espera un minuto antes de enviar otro enlace.',
            default => 'La invitación quedó pendiente. Puedes reenviarla desde la lista de usuarios.',
        };
    }
}
