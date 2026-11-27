# Prompt para la siguiente sesión

Copia y pega esto en una sesión nueva de Claude Code abierta en este repositorio:

---

Continúa con OpenPedal (app en Rust + Slint para configurar pedales de simracing; primer objetivo: Thrustmaster T3PM). Lee primero `docs/README.md`, `CHANGELOG.md`, `docs/development.md`, `docs/open-questions.md` y `docs/plan/v0.1.0-review-log.md`.

Estado actual: v0.1.0 con 9 crates (core, devices, hid, output, storage, windows, engine, cli, app), ~330 tests en verde, clippy `-D warnings` limpio, UI en ES/EN verificada con `--simulate --screenshot`. El plan pasó 3 rondas de revisión de Codex (31 hallazgos, todos resueltos). La ronda 4 y la inspección final de código no llegaron a terminarse por cuota de Codex: compruébalo en el review log.

Tareas, en este orden (usa Claudex Loop: `claudex-loop` con host=claude, `--model gpt-6-astra` para Codex, porque el modelo por defecto del usuario no está disponible en su cuenta):

1. **Cerrar el Claudex Loop de v0.1.0.** Si el log no muestra APPROVED para `docs/plan/v0.1.0-plan.md`, lanza otra ronda de revisión. Después, inspección final en una sesión nueva de Codex, con `--base 7b4e5ab` (el commit previo al build). Arregla los hallazgos aceptados, vuelve a ejecutar `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` y `python -I tools/check_translations.py`, y registra todo en el log.
2. **M0 con hardware real.** El usuario conecta el T3PM (pregúntale si usa el adaptador T.RJ12 USB o la base de un volante, Q1). Ejecuta `cargo run -p openpedal-cli -- probe --descriptor`, después `record` con barridos lentos de cada pedal. Actualiza `devices/thrustmaster-t3pm.toml` con el PID y los usages reales (pon `placeholder = false`), sustituye el fixture sintético por la captura real y añade un golden test. Analiza los feature reports, solo en lectura (Q2), y actualiza el ADR-0004 si hace falta.
3. **Validar la salida virtual en real** (Q8/Q9): con vJoy y HidHide instalados por el usuario, verifica los flags de `HidHideCLI.exe` y el formato de su salida (`crates/openpedal-windows/src/hidhide.rs`), la configuración del dispositivo 1 de vJoy (ejes Y, Z y Rz), y el ciclo completo de activar → jugar → desactivar → cierre forzoso → reconciliación al arrancar. Ejecuta `cargo test -p openpedal-output --features hw-tests`.
4. **Pruebas manuales de la UI** con un checklist: arrastrar puntos de la curva, doble clic y clic derecho, deshacer/rehacer, asistente de calibración, guardar, importar y exportar perfiles, idioma, tema y autoarranque. Documenta el resultado en `docs/testing/manual-checklist.md`.
5. **Pendientes de v0.2** (ver roadmap): icono en la bandeja del sistema, icono y logo de la app (SVG/ICO, originales), instalador MSI con `cargo-wix`, y estudiar la firma de código (Smart App Control bloquea los binarios sin firmar, Q7).

Reglas: tests para cada función nueva, documentación a la vez que el código, commits locales por bloque. No hagas push sin pedírmelo. Antes de quedarte sin cuota, actualiza este archivo con el siguiente prompt.

---
