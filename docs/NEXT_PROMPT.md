# Prompt para la siguiente sesión

Copia y pega esto en una sesión nueva de Claude Code abierta en este repositorio:

---

Continúa con OpenPedal (app en Rust + Slint para configurar pedales de simracing; primer objetivo: Thrustmaster T3PM). Lee primero `docs/README.md`, `CHANGELOG.md` (sección Unreleased), `docs/development.md`, `docs/open-questions.md`, `docs/testing/manual-checklist.md` y `docs/release/code-signing.md`.

Estado actual: v0.1.0 + cambios sin publicar, con 337 tests en verde, clippy limpio y traducciones al 116/116. Incluye bandeja con perfiles y pausa, identidad por unidad (R42), MSI por usuario con WiX 5 (ADR-0012) y estudio de firma. **M0 está hecho**: el T3PM real (`044F:B678` "T-Pedals", acelerador = Rz, freno = Z, embrague = Slider, invertidos, 50 Hz) está en `devices/thrustmaster-t3pm.toml` con `placeholder = false`, hay un fixture real anonimizado con test golden, y el ADR-0013 deja el T3PM solo con salida virtual. Se comprobó en vivo en la app. Codex no ha aprobado: el usuario pidió seguir sin él, no lo uses salvo que lo pida. El proyecto será **open source**.

Pruebas visuales: el usuario quiere ver la ventana en la **segunda pantalla ("LED MONITOR")**, porque en la principal está con la PS5. Con computer use:
- Pide acceso a la ruta completa `...\target\release\openpedal-app.exe`.
elease\openpedal-app.exe`.
- Haz clic en la ventana, pulsa `super+shift+right` y cambia con `switch_display` a "LED MONITOR".
- Usa `--data-dir` con una carpeta temporal.
- Para pruebas con los pedales, pregunta con AskUserQuestion cuándo está listo y captura justo después.

Tareas, en este orden:
1. **Q1:** pregunta qué cable o adaptador usa el T3PM (T.RJ12 USB u otro) y si necesita el modo a través de la base de un volante. Si es así, captura ese modo y añade su `[[device.match]]` o un driver propio.
2. **Validar la salida virtual en real** (Q8/Q9). Pide al usuario que instale vJoy y HidHide (la app abre las páginas oficiales). Después:
   - Comprueba los flags de `HidHideCLI.exe` (incluido `--inv-state`) y el formato de su salida.
   - Comprueba el dispositivo 1 de vJoy (ejes Y, Z y Rz).
   - Recorre el ciclo activar → jugar → pausar desde la bandeja → reanudar → desactivar → cierre forzoso → recuperación al arrancar.
   - Prueba el cierre a la bandeja (punto 25 del checklist).
   - Ejecuta `cargo test -p openpedal-output --features hw-tests`.
3. **Mejoras vistas en M0:** el T3PM solo envía informes cuando algo se mueve, así que al arrancar los valores raw salen como "—" hasta el primer movimiento. Valora mostrar "en reposo" o leer el estado inicial.
4. **Pendientes sin hardware:**
   - Al desinstalar, limpiar el valor `Run` (ADR-0012).
   - Glifos de pedales e ilustración del estado vacío.
   - Guía de usuario y guía para contribuir definiciones (M5).
   - Repasar el checklist manual con el T3PM real.
5. **Open source y firma:** confirma la URL pública del repositorio (`Cargo.toml` y `installer/openpedal.wxs` dicen `github.com/openpedal/openpedal`), añade `CONTRIBUTING.md` y `CODE_OF_CONDUCT.md`, y prepara la solicitud a SignPath Foundation (`docs/release/code-signing.md`; comprueba la regla de licencias duales).

Reglas: tests para cada función nueva, documentación a la vez que el código, commits locales por bloque. No hagas push sin pedírmelo. Antes de quedarte sin cuota, actualiza este archivo con el siguiente prompt.

---
