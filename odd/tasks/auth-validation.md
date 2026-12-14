# DateAPP authentication validation

Implemented on `fix/auth-validation`, now on local `develop`; requested delivery target is `origin/develop`, not `main`. The coordinated API, Flutter client and regression slice is `3e5c8cc` (987 authored diff lines including spec and tests). Independent/native review must resolve before publishing.

## Specs

- S1 — «Identifica la política actual de contraseñas implementada en Rust.» «Identifica las validaciones implementadas en Flutter.» «Comprueba si ambas implementaciones son consistentes.» «Localiza el origen exacto del mensaje genérico.» «Determina si el rechazo ocurre en el frontend o en el backend.»
- S2 — «Mostrar los requisitos de contraseña antes de enviar el formulario.» «Validar los requisitos dinámicamente mientras el usuario escribe.» «Utilizar indicadores visuales para diferenciar los requisitos cumplidos de los pendientes.» «Incorporar un botón para mostrar u ocultar la contraseña.» «Mostrar mensajes específicos cuando las contraseñas no coincidan.» «Mantener la identidad visual existente de DateAPP.» «Evitar que los mensajes de validación generen cambios bruscos en la distribución de los componentes.»
- S3 — «Evalúa la política actual de contraseñas siguiendo las recomendaciones modernas de OWASP y NIST.» «Prioriza una longitud adecuada, la aceptación de frases de contraseña y la compatibilidad con gestores de contraseñas.» «No introduzcas restricciones arbitrarias de mayúsculas, números o caracteres especiales sin una justificación técnica.» «Mantén Argon2id para el almacenamiento seguro de contraseñas.» «El backend debe continuar siendo la autoridad definitiva de validación.»
- S4 — «Implementa mensajes específicos y comprensibles para los errores de registro, incluyendo:» «Nombre inválido.» «Correo electrónico inválido.» «Contraseña que no cumple los requisitos.» «Confirmación de contraseña incorrecta.» «Errores de conexión.» «Errores internos del servidor.» «Utiliza códigos de error estructurados en el backend y su correspondiente interpretación en Flutter.» «Evita exponer información interna, credenciales o detalles que faciliten la enumeración de cuentas.»
- S5 — «Contraseñas válidas e inválidas.» «Valores límite de longitud.» «Consistencia entre frontend y backend.» «Actualización dinámica de los indicadores visuales.» «Coincidencia de contraseñas.» «Interpretación de errores provenientes de la API.» «Ejecuta las pruebas existentes y las nuevas, además de Cargo Clippy, Flutter Analyzer y los controles de formato.»
- S6 — «No modifiques innecesariamente la arquitectura ni elimines los datos existentes.» «Al finalizar, documenta la política anterior, los problemas encontrados, la política definitiva, los archivos modificados y los resultados reales de las pruebas.» «No realices push ni despliegues externos sin mi autorización.» «Sin embargo, me gustaria que esto lo subieras a una rama "develop", por favor y luego pues se le hace las pruebas y se mergea a main cuando sea totalmente funcional»

## Tasks

- T1 — S1, S3–S6 · Reproduce policy mismatch; implement and test Rust enrollment rules, neutral response, and caller contract · inline; functional checks passed, review in T3 · `3e5c8cc`.
- T2 — S2, S4–S6 · Implement and test Flutter registration/login feedback and API interpretation · inline; functional checks passed, review in T3 · `3e5c8cc`.
- T3 — S5–S6 · Integrated verification, documentation and authorized develop delivery subject to native guard · differential passed; independent and native review blocked by the session Git identity, no remote push · `3e5c8cc`.

## Log

### L1 — Original request

OK, en este momento he hecho un push a una rama main en un repositorio de github nuevo, el punto es quem e gustaria que hicieras lo siguiente:

He comenzado a probar manualmente DateAPP y he identificado un problema de experiencia de usuario en la pantalla de registro.

Cuando introduzco una contraseña, la aplicación muestra un mensaje genérico indicando que debo ingresar una contraseña válida, pero no explica cuáles son los requisitos que debe cumplir.

Quiero que realices una revisión y corrección integral de las validaciones de los formularios de autenticación.

### 1. Diagnóstico

- Identifica la política actual de contraseñas implementada en Rust.
- Identifica las validaciones implementadas en Flutter.
- Comprueba si ambas implementaciones son consistentes.
- Localiza el origen exacto del mensaje genérico.
- Determina si el rechazo ocurre en el frontend o en el backend.

### 2. Mejoras de interfaz

- Mostrar los requisitos de contraseña antes de enviar el formulario.
- Validar los requisitos dinámicamente mientras el usuario escribe.
- Utilizar indicadores visuales para diferenciar los requisitos cumplidos de los pendientes.
- Incorporar un botón para mostrar u ocultar la contraseña.
- Mostrar mensajes específicos cuando las contraseñas no coincidan.
- Mantener la identidad visual existente de DateAPP.
- Evitar que los mensajes de validación generen cambios bruscos en la distribución de los componentes.

### 3. Política de seguridad

Evalúa la política actual de contraseñas siguiendo las recomendaciones modernas de OWASP y NIST.

Prioriza una longitud adecuada, la aceptación de frases de contraseña y la compatibilidad con gestores de contraseñas.

No introduzcas restricciones arbitrarias de mayúsculas, números o caracteres especiales sin una justificación técnica.

Mantén Argon2id para el almacenamiento seguro de contraseñas.

El backend debe continuar siendo la autoridad definitiva de validación.

### 4. Manejo de errores

Revisa la comunicación de errores entre Rust y Flutter.

Implementa mensajes específicos y comprensibles para los errores de registro, incluyendo:

- Nombre inválido.
- Correo electrónico inválido.
- Contraseña que no cumple los requisitos.
- Confirmación de contraseña incorrecta.
- Errores de conexión.
- Errores internos del servidor.

Utiliza códigos de error estructurados en el backend y su correspondiente interpretación en Flutter.

Evita exponer información interna, credenciales o detalles que faciliten la enumeración de cuentas.

### 5. Validación

Agrega pruebas automatizadas para comprobar:

- Contraseñas válidas e inválidas.
- Valores límite de longitud.
- Consistencia entre frontend y backend.
- Actualización dinámica de los indicadores visuales.
- Coincidencia de contraseñas.
- Interpretación de errores provenientes de la API.

Ejecuta las pruebas existentes y las nuevas, además de Cargo Clippy, Flutter Analyzer y los controles de formato.

No modifiques innecesariamente la arquitectura ni elimines los datos existentes.

Al finalizar, documenta la política anterior, los problemas encontrados, la política definitiva, los archivos modificados y los resultados reales de las pruebas.

No realices push ni despliegues externos sin mi autorización.

Sin embargo, me gustaria que esto lo subieras a una rama "develop", por favor y luego pues se le hace las pruebas y se mergea a main cuando sea totalmente funcional
