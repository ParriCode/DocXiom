---
tipo: operacion
tags: [alertas]
---

# Monitorización

- Sonda de vida: `http://rooms.internal:8080/health` cada minuto.
- Alerta de errores: más del 2 % de respuestas 5xx en `/bookings`.
- Alerta de latencia: percentil 95 por encima de 2 segundos.

Quien esté de guardia sigue la guía de [[Incidencias]].
