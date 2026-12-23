---
tipo: tecnica
tags: [diseño]
---

# Arquitectura

Un único servicio en Rust con una base de datos PostgreSQL.

- `src/routes.rs`: rutas públicas. Ver [[API de reservas]].
- `src/auth.rs`: inicio de sesión y tokens. Ver [[Autenticación]].
- `src/bookings.rs`: reglas de reserva.
- `src/notifications.rs`: avisos. Ver [[Notificaciones]].

Los datos se describen en [[Base de datos]].
