# Prompt para la siguiente sesión

Copia y pega esto en una sesión nueva de Claude Code abierta en este repositorio:

---

Continúa con OpenPedal (https://github.com/HERRERA99/OpenPedal, público). Lee `README.md`, `CHANGELOG.md` (0.3.0), `docs/ui-ux.md` (sistema de diseño y arquitectura de la UI), `docs/plan/v0.3.0-ui-plan.md` (incluye el registro de revisiones) y `docs/release/releasing.md`.

Estado (2026-11-28): la versión **0.3.0** (rediseño completo de la interfaz en rojo, componentes propios, tokens, globals por funcionalidad y corrección del tamaño de las barras) se ha fusionado en `main` mediante una PR. La 0.2.2 está publicada y se actualiza sola. Comprueba si ya existe la etiqueta `v0.3.0`; si no existe, pregunta al usuario antes de publicarla.

Arquitectura de la UI: `crates/openpedal-app/ui/{tokens,components,pages}`, `state.slint` (un global por funcionalidad) y `app.slint` (la carcasa). Para añadir una funcionalidad: un global, una página, una `NavEntry` y una línea `if` en `app.slint`. En Rust, los callbacks se registran con `ui.global::<XState>().on_*`. Los tests de UI sin ventana están en `src/ui_tests.rs` y necesitan `with_debug_info` (`build.rs`).

Clave de firma de actualizaciones: la pública está en `assets/update-public-key.txt` y la privada en `%USERPROFILE%\.openpedal\update-signing.key` (no la leas ni la imprimas). El secreto `OPENPEDAL_UPDATE_KEY` ya existe.

Tareas propuestas:
1. Con el permiso del usuario, publicar la 0.3.0: `git tag v0.3.0` y `git push origin v0.3.0`. Vigila el workflow de Release y comprueba que la 0.2.2 instalada se actualiza a la 0.3.0 desde la app.
2. Prueba con hardware de la 0.3.0: pisar cada pedal en el editor y en Dispositivos (las barras no deben moverse), el embrague por vJoy (eje Y) y una sesión real en un juego.
3. Firma de código con SignPath Foundation (`docs/release/code-signing.md`).
4. Siguiente funcionalidad: perfiles automáticos por juego, como una página nueva siguiendo la arquitectura anterior.

Pruebas visuales: en la segunda pantalla ("LED MONITOR", a la izquierda, x = -1920). Mueve la ventana con `SetWindowPos` y usa `switch_display`. Para no tocar la configuración real, usa `--data-dir` con una carpeta temporal. La OpenPedal instalada es de una sola instancia: ciérrala antes y vuelve a abrirla al terminar.

Reglas: tests para cada función nueva, documentación a la vez que el código, commits locales por bloque. No hagas push sin pedirlo. Antes de quedarte sin cuota, actualiza este archivo.

---
