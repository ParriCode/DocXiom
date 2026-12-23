---
tipo: tecnica
tags: [configuracion]
---

# Configuración

El servicio lee `config/app.toml` al arrancar. Reinícialo después de cambiarlo.

| Clave | Valor | Para qué sirve |
| --- | --- | --- |
| `port` | 8080 | Puerto HTTP |
| `request_timeout` | 30 | Segundos antes de abortar una petición |
| `max_booking_days` | 90 | Antelación máxima al reservar |
| `slot_minutes` | 30 | Duración mínima de una reserva |
| `cancellation_notice_hours` | 24 | Antelación mínima para cancelar |
| `token_ttl_hours` | 8 | Duración de la sesión |
| `reminder_minutes` | 60 | Antelación del recordatorio |
