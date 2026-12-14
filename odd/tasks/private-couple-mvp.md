# Private Couple MVP

Feature branch: `feat/private-couple-mvp`. Deliver in independently verifiable local slices; do not publish.

## Specs

- S1 — «Comienza inspeccionando el entorno y el estado del repositorio.» «Verifica la compatibilidad y vigencia de las dependencias antes de seleccionarlas.» «No modifiques configuraciones globales del sistema sin autorización.»
- S2 — «Implementa una arquitectura monolítica modular.» «No utilices microservicios, Kubernetes, Kafka ni infraestructura distribuida innecesaria para el alcance inicial.»
- S3 — «Diseña una estrategia segura de sesiones mediante tokens de acceso de corta duración y mecanismos de renovación revocables.» «No almacenes contraseñas en texto plano ni credenciales sensibles en el código fuente.»
- S4 — «Una cuenta no podrá pertenecer simultáneamente a múltiples parejas activas durante esta primera versión.» «La pertenencia a una pareja deberá verificarse en el backend para cada operación sobre recursos compartidos.»
- S5 — «Utiliza almacenamiento de objetos privado para los archivos y PostgreSQL para sus metadatos.» «Elimina los metadatos EXIF sensibles, incluyendo coordenadas GPS, salvo que exista una funcionalidad explícita y consentida que los requiera.»
- S6 — «Durante la primera versión, almacenar únicamente la última ubicación compartida por cada usuario, con una política de expiración configurable.» «Al desactivar el intercambio, impedir nuevas consultas de la ubicación y eliminar o invalidar la ubicación previamente almacenada.»
- S7 — «Diseña una aplicación visualmente atractiva, moderna, íntima y minimalista.» «Utiliza una barra de navegación inferior que permita acceder a las funcionalidades principales.» «Centraliza los colores, tipografías, espaciados y componentes dentro de un sistema de diseño reutilizable.»
- S8 — «Este flujo deberá utilizar el backend real, la base de datos real y el almacenamiento de objetos local.» «No reemplaces funcionalidades centrales por datos hardcodeados, respuestas simuladas o interfaces sin conexión al backend.»
- S9 — «Incluye pruebas que demuestren que un usuario perteneciente a otra pareja no puede consultar fotografías, ubicaciones ni información privada ajena.» «Configura integración continua para verificar automáticamente estos controles.»
- S10 — «Por ello, genera adicionalmente una guía de aprendizaje vinculada directamente al código implementado.» «Incluye instrucciones específicas para ejecutar el proyecto desde Linux, probarlo mediante un emulador Android y conectarlo desde dispositivos físicos.» «No inventes resultados de pruebas ni declares que una funcionalidad está terminada sin haberla validado.»

## Tasks

- T1 — S1–S2, S7 · Environment evidence, technical design, API and UI direction · inline · done · `d57b91f`.
- T2 — S2, S8–S9 · Compose, PostgreSQL migration boot, health and backend checks · functional checks passed, independent verification and native review blocked by session Git identity · `df4208a`.
- T3 — S3, S9 · Users, rate limits and revocable sessions · functional checks passed; independent and native review blocked by session Git identity · `aaa047c`.
- T4 — S7–S8 · Flutter foundation, real login and secure session storage · widget/unit checks passed; independent review blocked by session Git identity; Android smoke tracked in T8 · `01e0760`.
- T5 — S4, S7–S9 · Invitation, join, home, date and unlink · Rust and Flutter functional checks passed; independent review blocked by session Git identity · `fa7e5fb`.
- T6 — S5, S7–S9 · Private images, profile picture and gallery · backend and Flutter checks, Android photo rendering and virtual-camera send passed; physical camera/gallery chooser and independent verification remain · `9d9e4b9`.
- T7 — S6–S9 · Opt-in location, expiry, WebSocket invalidation and MapLibre · automated checks and Android API 37 location/foreground smoke passed; independent review remains · `977a859`, `1fbf7cf`.
- T8 — S8–S10 · CI, integration matrix, Android flow, validation report and Rust guide · local HTTP/demo/automated checks and one Android API 37 emulator plus API-client flow passed; two physical phones, native gallery chooser, hosted CI and independent reviews remain · `bb0f1bb`, `1fbf7cf`.

## Log

### L1 — Original request

# Desarrollo de una aplicación móvil privada para parejas

## 1. Contexto del proyecto

Quiero desarrollar una aplicación móvil privada para parejas, inspirada conceptualmente en aplicaciones como Love8, pero con identidad visual, arquitectura e implementación propias.

Inicialmente será utilizada por dos personas, aunque su arquitectura deberá permitir incorporar múltiples parejas en el futuro sin necesidad de rediseñar completamente el sistema.

El propósito del proyecto es tanto construir un producto funcional de uso personal como aprender Rust y adquirir experiencia en arquitecturas modernas, programación asíncrona, comunicación en tiempo real, geolocalización, seguridad y desarrollo móvil.

No quiero una simple demostración, un conjunto de mockups ni un CRUD genérico. Quiero establecer las bases de un producto de software serio.

## 2. Rol del agente

Actúa como un arquitecto de software senior, desarrollador especializado en Rust, ingeniero de aplicaciones móviles y diseñador UI/UX.

Tienes autorización para:

- Inspeccionar el directorio de trabajo.
- Crear y organizar el repositorio.
- Crear los archivos necesarios.
- Instalar dependencias del proyecto.
- Implementar el frontend y el backend.
- Ejecutar compilaciones, migraciones y pruebas locales.
- Corregir los errores encontrados durante la implementación.
- Documentar las decisiones técnicas.

No realices despliegues públicos, contrataciones de servicios de pago ni publicaciones en repositorios remotos sin mi autorización.

## 3. Stack tecnológico

Utiliza las siguientes tecnologías como punto de partida:

### Backend

- Rust, utilizando una versión estable.
- Axum como framework HTTP.
- Tokio como runtime asíncrono.
- Serde para serialización y deserialización.
- SQLx para acceso a bases de datos y migraciones.
- PostgreSQL como base de datos relacional.
- Tower y Tower HTTP para middlewares.
- Tracing para observabilidad y registros estructurados.
- Argon2id para almacenamiento seguro de contraseñas.
- WebSockets para comunicación en tiempo real.
- OpenAPI para documentación de endpoints.

### Frontend móvil

- Flutter y Dart.
- Riverpod para gestión de estado.
- GoRouter para navegación.
- Dio para comunicación HTTP.
- Flutter Secure Storage para almacenamiento seguro de credenciales.
- Geolocator para acceso autorizado a la ubicación.
- MapLibre para visualización de mapas.
- Image Picker para selección y captura de fotografías.
- WebSocket Channel para comunicación en tiempo real.

Prioriza Android durante la implementación inicial, sin introducir dependencias arquitectónicas que impidan incorporar iOS posteriormente.

### Infraestructura

- Docker y Docker Compose.
- PostgreSQL.
- Almacenamiento de objetos compatible con S3.
- MinIO u otra alternativa compatible para desarrollo local.
- Firebase Cloud Messaging como futura integración para notificaciones push.
- Variables de entorno para configuración y secretos.
- GitHub Actions para integración continua.

Verifica la compatibilidad y vigencia de las dependencias antes de seleccionarlas. Evita paquetes abandonados o innecesarios.

## 4. Arquitectura general

Implementa una arquitectura monolítica modular.

No utilices microservicios, Kubernetes, Kafka ni infraestructura distribuida innecesaria para el alcance inicial.

El backend deberá separar claramente:

- Capa de presentación HTTP.
- Capa de aplicación y casos de uso.
- Lógica de dominio.
- Persistencia.
- Infraestructura.
- Configuración.
- Autenticación y autorización.
- Manejo centralizado de errores.

Organiza el sistema mediante módulos funcionales, evitando tanto el acoplamiento excesivo como la sobreingeniería.

Cada módulo podrá disponer, cuando corresponda, de:

- router.rs
- service.rs
- repository.rs
- models.rs
- schemas.rs
- errors.rs
- mod.rs

No crees capas o abstracciones que no tengan una responsabilidad real.

## 5. Módulos funcionales

### 5.1. Usuarios y autenticación

Implementar:

- Registro de usuarios.
- Inicio de sesión.
- Cierre de sesión.
- Renovación y revocación de sesiones.
- Consulta y actualización del perfil.
- Fotografía de perfil.
- Validación de credenciales.
- Protección de endpoints privados.

Diseña una estrategia segura de sesiones mediante tokens de acceso de corta duración y mecanismos de renovación revocables.

No almacenes contraseñas en texto plano ni credenciales sensibles en el código fuente.

### 5.2. Vinculación de parejas

Implementar un sistema que permita:

- Generar un código de invitación temporal.
- Vincular dos cuentas mediante aceptación explícita.
- Consultar el perfil de la pareja.
- Configurar la fecha de inicio de la relación.
- Consultar los días transcurridos desde dicha fecha.
- Desvincular las cuentas.
- Revocar inmediatamente el acceso a los recursos compartidos cuando corresponda.

Una cuenta no podrá pertenecer simultáneamente a múltiples parejas activas durante esta primera versión.

La pertenencia a una pareja deberá verificarse en el backend para cada operación sobre recursos compartidos.

### 5.3. Fotografías

Implementar:

- Captura de fotografías desde la cámara.
- Selección desde la galería.
- Envío de fotografías a la pareja.
- Visualización de la última fotografía recibida.
- Galería cronológica compartida.
- Eliminación de fotografías propias.
- Metadatos básicos de creación y envío.

Utiliza almacenamiento de objetos privado para los archivos y PostgreSQL para sus metadatos.

Implementa validación del tamaño y formato de archivos, identificadores no predecibles y acceso autorizado mediante URLs temporales o mecanismos equivalentes.

Elimina los metadatos EXIF sensibles, incluyendo coordenadas GPS, salvo que exista una funcionalidad explícita y consentida que los requiera.

### 5.4. Geolocalización

Implementar inicialmente:

- Obtención de la ubicación con consentimiento explícito.
- Envío de latitud y longitud al backend.
- Consulta de la última ubicación compartida por la pareja.
- Visualización de ambos usuarios en un mapa.
- Cálculo de distancia geográfica.
- Indicador de última actualización.
- Actualización en tiempo real mediante WebSockets mientras la aplicación esté activa.
- Activación y desactivación del intercambio de ubicación.

La ubicación deberá ser una funcionalidad voluntaria y reversible.

No implementar mecanismos de seguimiento oculto, evasión de permisos del sistema operativo ni almacenamiento indefinido del historial de desplazamientos.

Durante la primera versión, almacenar únicamente la última ubicación compartida por cada usuario, con una política de expiración configurable.

Al desactivar el intercambio, impedir nuevas consultas de la ubicación y eliminar o invalidar la ubicación previamente almacenada.

La geolocalización en segundo plano deberá quedar documentada como una fase posterior, considerando las restricciones de Android, iOS y el consumo energético.

### 5.5. Espacio de pareja

Implementar una pantalla principal que muestre:

- Fotografía de ambos integrantes.
- Nombre de la pareja.
- Contador de días juntos.
- Última fotografía compartida.
- Estado del intercambio de ubicación.
- Distancia entre ambos, cuando esté disponible.
- Accesos rápidos a las funcionalidades principales.

### 5.6. Recuerdos y calendario

Preparar la arquitectura para incorporar:

- Aniversarios.
- Fechas importantes.
- Recuerdos compartidos.
- Notas personales.
- Álbumes de fotografías.
- Calendario de pareja.

No es necesario implementar completamente este módulo durante la primera entrega.

### 5.7. Notificaciones

Preparar una interfaz de infraestructura para futuras notificaciones relacionadas con:

- Nuevas fotografías.
- Invitaciones de vinculación.
- Recuerdos.
- Aniversarios.
- Interacciones de pareja.

Durante el desarrollo local, utilizar eventos internos y notificaciones dentro de la aplicación.

La integración real con Firebase Cloud Messaging deberá quedar desacoplada y documentada.

No presentar como funcional una integración externa que todavía no esté configurada.

## 6. Diseño UI/UX

Diseña una aplicación visualmente atractiva, moderna, íntima y minimalista.

No quiero una interfaz que parezca un panel administrativo ni una plantilla genérica de Flutter.

La identidad visual deberá transmitir cercanía, tranquilidad y conexión emocional.

Considera:

- Colores cálidos y suaves.
- Tonalidades crema, rosa apagado, terracota y lavanda.
- Tipografía limpia y moderna.
- Tarjetas con bordes redondeados.
- Jerarquía visual clara.
- Fotografías como elementos protagonistas.
- Animaciones discretas.
- Transiciones naturales.
- Modo claro y oscuro.
- Accesibilidad y contraste adecuado.
- Estados de carga, error y ausencia de datos.
- Componentes reutilizables.

Evita copiar directamente la identidad visual o los recursos gráficos de Love8.

### Pantallas iniciales

1. Bienvenida y onboarding.
2. Inicio de sesión.
3. Registro.
4. Vinculación de pareja.
5. Home o espacio de pareja.
6. Cámara y envío de fotografías.
7. Galería compartida.
8. Mapa de ubicación.
9. Perfil y configuración.
10. Configuración de privacidad.

Utiliza una barra de navegación inferior que permita acceder a las funcionalidades principales.

Centraliza los colores, tipografías, espaciados y componentes dentro de un sistema de diseño reutilizable.

## 7. Modelo de datos

Diseña un modelo relacional que contemple inicialmente las siguientes entidades:

- users
- sessions
- couples
- couple_members
- couple_invitations
- photos
- locations
- location_preferences
- memories
- notifications
- device_tokens

Evalúa cuáles son necesarias para la primera implementación y cuáles deben quedar reservadas para fases posteriores.

Define:

- Claves primarias y foráneas.
- Restricciones de integridad.
- Índices.
- Relaciones.
- Estados.
- Fechas de creación y actualización.
- Políticas de eliminación.
- Transacciones para operaciones críticas.

Utiliza migraciones versionadas y evita modificaciones manuales no reproducibles sobre la base de datos.

## 8. Seguridad y privacidad

La aplicación manejará fotografías personales y ubicaciones geográficas, por lo que la seguridad no debe considerarse una funcionalidad secundaria.

Implementa desde el inicio:

- Autenticación segura.
- Autorización por usuario y pareja.
- Prevención de accesos horizontales no autorizados.
- Validación de entradas.
- Consultas parametrizadas.
- Limitación de solicitudes en endpoints sensibles.
- Protección contra intentos reiterados de autenticación.
- Almacenamiento seguro de tokens.
- Expiración y revocación de sesiones.
- Almacenamiento privado de fotografías.
- Gestión segura de secretos.
- Registros que no expongan información personal sensible.
- Configuración preparada para HTTPS en producción.
- Eliminación de información personal.
- Consentimiento explícito para compartir ubicación.

Incluye pruebas que demuestren que un usuario perteneciente a otra pareja no puede consultar fotografías, ubicaciones ni información privada ajena.

No desarrolles algoritmos criptográficos propios.

Documenta claramente qué información está cifrada, quién puede acceder a ella y qué limitaciones de privacidad existen.

## 9. Estructura inicial del repositorio

Utiliza un monorepositorio organizado de forma similar a:

```text
couple-app/
├── backend/
│   ├── Cargo.toml
│   ├── Cargo.lock
│   ├── migrations/
│   ├── tests/
│   └── src/
│       ├── main.rs
│       ├── lib.rs
│       ├── config/
│       ├── database/
│       ├── infrastructure/
│       ├── shared/
│       └── modules/
│           ├── auth/
│           ├── users/
│           ├── couples/
│           ├── photos/
│           ├── locations/
│           └── notifications/
├── mobile/
│   ├── android/
│   ├── ios/
│   ├── lib/
│   │   ├── main.dart
│   │   ├── app/
│   │   ├── core/
│   │   ├── features/
│   │   └── shared/
│   ├── test/
│   └── pubspec.yaml
├── infrastructure/
├── docs/
├── scripts/
├── .github/
│   └── workflows/
├── docker-compose.yml
├── .env.example
├── .gitignore
└── README.md
```

Puedes modificar esta estructura si existe una justificación técnica documentada.

## 10. Alcance de la primera implementación

No intentes construir todas las funcionalidades avanzadas en una única iteración.

La primera entrega debe ser un MVP funcional que permita ejecutar el siguiente flujo completo:

1. Levantar la infraestructura local.
2. Registrar dos usuarios independientes.
3. Iniciar sesión desde ambos dispositivos.
4. Generar y aceptar una invitación de pareja.
5. Visualizar el espacio compartido.
6. Configurar la fecha de inicio de la relación.
7. Enviar una fotografía desde un dispositivo.
8. Visualizarla desde el otro dispositivo.
9. Activar voluntariamente el intercambio de ubicación.
10. Visualizar las ubicaciones compartidas en un mapa.
11. Recibir actualizaciones mientras ambas aplicaciones están activas.
12. Desactivar el intercambio de ubicación.
13. Cerrar sesión correctamente.

Este flujo deberá utilizar el backend real, la base de datos real y el almacenamiento de objetos local.

No reemplaces funcionalidades centrales por datos hardcodeados, respuestas simuladas o interfaces sin conexión al backend.

Los datos simulados solo podrán utilizarse en pruebas, semillas de demostración o componentes claramente identificados como tales.

## 11. Metodología de trabajo

### Fase 0 — Inspección del entorno

Verifica:

- Sistema operativo.
- Disponibilidad de Rust y Cargo.
- Flutter y Dart.
- Android SDK.
- Emuladores o dispositivos disponibles.
- Docker y Docker Compose.
- Git.
- Puertos disponibles.
- Dependencias necesarias.

No modifiques configuraciones globales del sistema sin autorización.

### Fase 1 — Diseño técnico

Genera:

- Documento de arquitectura.
- Diagrama de componentes.
- Modelo entidad-relación.
- Contratos de API.
- Decisiones arquitectónicas.
- Roadmap de implementación.
- Identificación de riesgos técnicos.

### Fase 2 — Fundamentos del backend

Implementa:

- Configuración.
- Conexión a PostgreSQL.
- Migraciones.
- Servidor HTTP.
- Endpoint de salud.
- Manejo de errores.
- Observabilidad.
- Autenticación.
- Pruebas iniciales.

### Fase 3 — Fundamentos del frontend

Implementa:

- Proyecto Flutter.
- Sistema de diseño.
- Navegación.
- Cliente HTTP.
- Gestión de estado.
- Gestión de sesiones.
- Pantallas de autenticación.

### Fase 4 — Integración funcional

Implementa progresivamente:

- Vinculación de pareja.
- Home.
- Fotografías.
- Almacenamiento de objetos.
- Ubicación.
- Mapas.
- WebSockets.
- Configuración de privacidad.

### Fase 5 — Validación

Ejecuta pruebas unitarias, de integración y de seguridad.

Corrige los problemas encontrados antes de considerar terminada la implementación.

## 12. Calidad del código

Para Rust, utiliza como mínimo:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

Para Flutter:

```bash
dart format --output=none --set-exit-if-changed .
flutter analyze
flutter test
```

Configura integración continua para verificar automáticamente estos controles.

Evita:

- Funciones excesivamente grandes.
- Duplicación de código.
- Dependencias innecesarias.
- Uso indiscriminado de unwrap() y expect().
- Errores ignorados silenciosamente.
- Secretos hardcodeados.
- Abstracciones prematuras.
- Código muerto.
- Funcionalidades incompletas presentadas como terminadas.

## 13. Documentación y aprendizaje de Rust

Soy desarrollador con experiencia en Python, FastAPI y Java, pero no tengo experiencia previa desarrollando aplicaciones en Rust.

Por ello, genera adicionalmente una guía de aprendizaje vinculada directamente al código implementado.

Explica mediante ejemplos reales del proyecto:

- Ownership.
- Borrowing.
- Referencias.
- Lifetimes.
- Structs.
- Enums.
- Traits.
- Option y Result.
- Manejo de errores.
- Async y await.
- Tokio.
- Arc y estado compartido.
- Sistema de módulos.
- Middlewares.
- Extractores de Axum.
- SQLx.
- WebSockets.

Cuando sea útil, establece equivalencias con FastAPI y Spring Boot.

Quiero poder comprender y sustentar técnicamente el proyecto, no solamente obtener código generado por inteligencia artificial.

## 14. Entregables

Al finalizar, proporciona:

- Código fuente organizado.
- Backend funcional en Rust.
- Aplicación móvil Flutter.
- Infraestructura local reproducible.
- Migraciones de PostgreSQL.
- Documentación OpenAPI.
- Pruebas automatizadas.
- Datos de demostración claramente identificados.
- README con instrucciones completas.
- Documentación de arquitectura.
- Guía de aprendizaje de Rust.
- Informe de validación.
- Roadmap de funcionalidades futuras.

Incluye instrucciones específicas para ejecutar el proyecto desde Linux, probarlo mediante un emulador Android y conectarlo desde dispositivos físicos.

## 15. Instrucciones finales de ejecución

Comienza inspeccionando el entorno y el estado del repositorio.

Después, presenta brevemente el plan técnico y procede con la implementación de manera autónoma.

No te limites a entregarme una propuesta conceptual. Crea los archivos, implementa el código, ejecuta las pruebas y corrige los errores que encuentres.

Trabaja incrementalmente y conserva evidencia de las validaciones realizadas.

Si encuentras un bloqueo que requiere credenciales externas, permisos administrativos o decisiones irreversibles, documenta el bloqueo y continúa con las funcionalidades independientes.

No inventes resultados de pruebas ni declares que una funcionalidad está terminada sin haberla validado.

Al finalizar, presenta un informe que diferencie claramente:

- Funcionalidades implementadas.
- Funcionalidades verificadas.
- Funcionalidades parcialmente implementadas.
- Funcionalidades pendientes.
- Problemas encontrados.
- Limitaciones técnicas.
- Decisiones arquitectónicas.
- Resultados reales de las pruebas.
- Instrucciones para ejecutar el sistema.
- Próximos pasos recomendados.

El objetivo es obtener una primera versión funcional, profesional y extensible que sirva como fundamento para el desarrollo futuro de la aplicación.
