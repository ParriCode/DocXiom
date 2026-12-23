---
tipo: tecnica
tags: [seguridad]
---

# Autenticación

`POST /login` recibe email y contraseña y devuelve un token firmado.
El código está en `src/auth.rs`.

El token caduca a las 8 horas. Después hay que iniciar sesión de nuevo, porque
no existe renovación automática. La duración se cambia en [[Configuración]].
