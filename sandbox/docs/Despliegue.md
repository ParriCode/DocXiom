---
tipo: operacion
tags: [docker]
---

# Despliegue

1. Construye la imagen `rooms-api`.
2. Ejecuta `docker compose -f deploy/compose.yml up -d`.
3. Comprueba que `http://localhost:8080/health` responde `ok`.

El proxy corporativo reenvía el tráfico al puerto 8080 del servidor.
Si algo falla, consulta [[Incidencias]].
