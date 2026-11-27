# Prompt para la siguiente sesión

Copia y pega esto en una sesión nueva de Claude Code abierta en este repositorio:

---

Continúa con OpenPedal (app en Rust + Slint para configurar pedales de simracing; primer objetivo: Thrustmaster T3PM). Lee primero `docs/README.md`, `CHANGELOG.md` (sección Unreleased), `docs/development.md`, `docs/open-questions.md`, `docs/testing/manual-checklist.md` y `docs/release/code-signing.md`.

Estado actual: v0.1.0 + cambios sin publicar, con 334 tests en verde, clippy `-D warnings` limpio y traducciones al 116/116. Desde la v0.1.0 se ha añadido:
- bandeja con menú de perfiles, pausa de la salida virtual y aviso único;
- identidad por unidad física (modelo + número de serie, R42);
- MSI por usuario con WiX 5 (`python -I tools/build_msi.py`, ADR-0012), ya probado: instala, crea el acceso del menú Inicio y desinstala limpio;
- estudio de firma de código.

Los hallazgos R32–R45 de Codex están corregidos, pero **Codex no ha aprobado** el plan ni ha hecho la inspección final. El usuario pidió seguir sin Codex de momento: no lo uses salvo que lo pida.

Pruebas visuales: el usuario quiere ver la ventana en la **segunda pantalla ("LED MONITOR")**, porque en la principal está con la PS5. Con computer use:
- Pide acceso a la ruta completa `...\target\release\openpedal-app.exe`.
- Haz clic en la ventana, pulsa `super+shift+right` y cambia con `switch_display` a "LED MONITOR".
- Usa `--data-dir` con una carpeta temporal.
- En los ComboBox, si el primer clic no selecciona, repite con `mouse_move` + `left_mouse_down`/`up`.
- El icono de la bandeja está en el área de iconos ocultos (^) de la pantalla principal. El shell solo admite clic izquierdo.

Hardware: en la última sesión no había pedales conectados ni vJoy/HidHide instalados. Pregunta primero al usuario si ya los tiene.

Tareas, en este orden:
1. **M0 con hardware real** (si el T3PM está conectado). Pregunta si usa el adaptador T.RJ12 USB o la base de un volante (Q1). Ejecuta `cargo run -p openpedal-cli -- probe --descriptor` y luego `record` con barridos lentos de cada pedal. Actualiza `devices/thrustmaster-t3pm.toml` con el PID y los usages reales (`placeholder = false`), sustituye el fixture sintético y añade un golden test. Analiza los feature reports solo en lectura (Q2) y actualiza el ADR-0004 si hace falta. Mira también si el T3PM reporta número de serie (R42).
2. **Validar la salida virtual en real** (Q8/Q9, con vJoy y HidHide instalados por el usuario):
   - Comprueba los flags de `HidHideCLI.exe` (incluido `--inv-state`) y el formato de su salida.
   - Comprueba el dispositivo 1 de vJoy (ejes Y, Z y Rz).
   - Recorre el ciclo activar → jugar → pausar desde la bandeja → reanudar → desactivar → cierre forzoso → recuperación al arrancar.
   - Prueba el cierre a la bandeja (punto 25 del checklist).
   - Ejecuta `cargo test -p openpedal-output --features hw-tests`.
3. **Pendientes sin hardware:**
   - Al desinstalar, limpiar el valor `Run` de "Iniciar con Windows" (ADR-0012, consecuencias).
   - Glifos de pedales e ilustración del estado vacío (ui-ux.md, "Assets to produce").
   - Guía de usuario y guía para contribuir definiciones de pedales (M5).
   - Pasar el checklist manual a la versión actual y anotar la ejecución.
4. **Firma de código:** decidir con el usuario entre SignPath Foundation (comprobar la regla de licencias duales frente a `MIT OR Apache-2.0`) y Azure Artifact Signing. Confirma la URL pública del repositorio.

Reglas: tests para cada función nueva, documentación a la vez que el código, commits locales por bloque. No hagas push sin pedírmelo. Antes de quedarte sin cuota, actualiza este archivo con el siguiente prompt.

---
