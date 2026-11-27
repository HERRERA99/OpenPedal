# Prompt para la siguiente sesión

Copia y pega esto en una sesión nueva de Claude Code abierta en este repositorio:

---

Continúa con OpenPedal (app en Rust + Slint para configurar pedales de simracing; primer objetivo: Thrustmaster T3PM). Lee primero `docs/README.md`, `CHANGELOG.md` (sección Unreleased), `docs/development.md`, `docs/open-questions.md`, `docs/plan/v0.1.0-review-log.md` y `docs/testing/manual-checklist.md`.

Estado actual: v0.1.0 + cambios sin publicar. Son 9 crates con 330 tests en verde, clippy `-D warnings` limpio y traducciones al 111/111. Hay icono de bandeja, logo e icono propios (`tools/make_icons.py`) y tema "Sistema". La UI se probó a mano con el simulador (checklist con 28 puntos). Los 14 hallazgos de la ronda 4 de Codex (R32–R45) están corregidos, con R42 solo documentado. Codex **todavía no ha aprobado**: la inspección final se quedó sin cuota.

Pruebas visuales: el usuario quiere ver la ventana en la **segunda pantalla ("LED MONITOR")**, porque en la principal está con la PS5. Con computer use, pide acceso a la ruta completa `...\target\release\openpedal-app.exe`, haz clic en la ventana, pulsa `super+shift+right` y cambia con `switch_display` a "LED MONITOR". Usa `--data-dir` con una carpeta temporal. En los ComboBox, si el primer clic no selecciona, repite con `mouse_move` + `left_mouse_down`/`up`.

Tareas, en este orden (Claudex Loop con host=claude y `--model gpt-6-astra` para Codex, porque el modelo por defecto del usuario no está disponible en su cuenta):

1. **Cerrar el Claudex Loop.** Ronda 5 de revisión del plan, reanudando la sesión de Codex de la ronda 4. Su `result.json` está en el scratchpad antiguo; si ya no existe, abre una sesión nueva y pasa las disposiciones R32–R45 del review log como feedback. Después, inspección final en una sesión **nueva** con `--base 7b4e5ab`. Arregla lo aceptado, vuelve a ejecutar `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `python -I tools/check_translations.py` y `python -I tools/make_icons.py --check`, y registra todo en el log.
2. **M0 con hardware real.** Pregunta al usuario si conecta el T3PM por el adaptador T.RJ12 USB o por la base de un volante (Q1). Ejecuta `cargo run -p openpedal-cli -- probe --descriptor` y luego `record` con barridos lentos. Actualiza `devices/thrustmaster-t3pm.toml` con el PID y los usages reales (`placeholder = false`), sustituye el fixture sintético y añade un golden test. Analiza los feature reports solo en lectura (Q2) y actualiza el ADR-0004 si hace falta.
3. **Validar la salida virtual en real** (Q8/Q9, con vJoy y HidHide instalados por el usuario):
   - Comprueba los flags de `HidHideCLI.exe`, incluido el nuevo `--inv-state`, y el formato de su salida.
   - Comprueba el dispositivo 1 de vJoy (ejes Y, Z y Rz).
   - Recorre el ciclo activar → jugar → desactivar → cierre forzoso → recuperación al arrancar.
   - Prueba el cierre a la bandeja con la salida virtual activa (punto 25 del checklist).
   - Ejecuta `cargo test -p openpedal-output --features hw-tests`.
4. **Pendientes de v0.2:**
   - Instalador MSI con `cargo-wix`, que incluya el icono.
   - Notificación única al ocultarse en la bandeja.
   - Entradas de la bandeja para cambiar de perfil y pausar la salida.
   - Identidad por modelo + número de serie (R42).
   - Estudiar la firma de código: Smart App Control bloquea los binarios sin firmar (Q7).

Reglas: tests para cada función nueva, documentación a la vez que el código, commits locales por bloque. No hagas push sin pedírmelo. Antes de quedarte sin cuota, actualiza este archivo con el siguiente prompt.

---
