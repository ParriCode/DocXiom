---
tipo: tecnica
tags: [api, reservas]
---

# API de reservas

Todas las rutas, salvo `/login` y `/health`, exigen un token. Ver [[Autenticación]].

| Método | Ruta | Descripción |
| --- | --- | --- |
| GET | `/rooms` | Lista las salas |
| GET | `/bookings` | Lista tus reservas |
| POST | `/bookings` | Crea una reserva |
| DELETE | `/bookings/{id}` | Cancela una reserva |

Cancelar con menos de 24 horas de antelación devuelve `409 TooLateToCancel`.
Las reglas para los usuarios están en [[Política de cancelación]].
