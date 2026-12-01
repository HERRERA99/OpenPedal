# Prompt para la siguiente sesión

Copia y pega esto en una sesión nueva de Claude Code abierta en este repositorio:

---

Continúa con OpenPedal (https://github.com/HERRERA99/OpenPedal, público). Lee `README.md`, `CHANGELOG.md` (0.4.0), `docs/ui-ux.md` (sistema de diseño y arquitectura de la UI), `docs/plan/v0.3.0-ui-plan.md` (incluye el registro de revisiones) y `docs/release/releasing.md`.

Estado (2026-11-28): la versión **0.3.0** (rediseño completo de la interfaz en rojo, componentes propios, tokens, globals por funcionalidad y corrección del tamaño de las barras) está publicada como release estable y verificada (hashes y firma de `latest.json`).

Web: la landing está en `site/` (ver `docs/website.md`) y se publica en GitHub Pages con `.github/workflows/pages.yml`. Se hizo en la rama `feat/website`. Comprueba si ya está fusionada y si Pages está activado (Settings → Pages → Source: GitHub Actions). Los tests son `node --test "site/tests/*.test.mjs"` y la vista previa usa `python -I tools/build_site.py`.

Arquitectura de la UI: `crates/openpedal-app/ui/{tokens,components,pages}`, `state.slint` (un global por funcionalidad) y `app.slint` (la carcasa). Para añadir una funcionalidad: un global, una página, una `NavEntry` y una línea `if` en `app.slint`. En Rust, los callbacks se registran con `ui.global::<XState>().on_*`. Los tests de UI sin ventana están en `src/ui_tests.rs` y necesitan `with_debug_info` (`build.rs`).

Clave de firma de actualizaciones: la pública está en `assets/update-public-key.txt` y la privada en `%USERPROFILE%\.openpedal\update-signing.key` (no la leas ni la imprimas). El secreto `OPENPEDAL_UPDATE_KEY` ya existe.

Versión **0.4.0** (PR #6 fusionada y etiqueta `v0.4.0`; comprueba que la release se publicó con sus 5 archivos). Pedales (rama `feat/more-pedals`, plan en `docs/plan/v0.4.0-pedals-plan.md`): catálogo de 23 pedales USB (`devices/catalog.toml`) y la **configuración de pedales** en la app (Dispositivos → Configurar como pedales…), que aprende los ejes pisando cada pedal y guarda una definición no verificada en `<data>\devices\custom-<vid>-<pid>.toml`. Se probó en el LED MONITOR con la T3PM real ocultando su definición (con `--data-dir` y una copia de `thrustmaster-t3pm.toml` con `pid = 0xFFFF` en `<data-dir>\data\devices\`): el diálogo se abre y espera movimiento. Falta pisar los pedales de verdad para completar el flujo.

Rama **`feat/game-profiles`** (2026-12-01, sin push), cinco commits sobre `main` para la 0.5.0:
- Perfiles por juego: página Juegos, detección de procesos (`openpedal-windows::processes`), lógica pura en `games.rs` (`docs/game-profiles.md`). Probado en simulación con un exe falso.
- Firma de código preparada para SignPath Foundation: `PRIVACY.md`, `docs/release/code-signing-policy.md`, recursos de versión en la CLI, pasos de firma en `release.yml` (inactivos hasta definir `SIGNPATH_ORGANIZATION_ID`), `.signpath/*.xml`. Falta que el mantenedor solicite el programa (lista en `docs/release/code-signing.md`).
- Plan de pruebas con hardware H1–H7 en `docs/testing/manual-checklist.md` (Q5, Q9, flujo de configuración de pedales, ejes adicionales). Pendiente de hacer con los pedales.
- Página Práctica: traza de 6 s y ejercicio de frenada con objetivo (`practice.rs`, `docs/practice.md`).
- Ejes adicionales en vJoy: combinado (X) y timón (Rx) por dispositivo (`AxisMix`, `docs/combined-axes.md`).

Rama **`feat/signal-and-sharing`** (2026-12-01, sin push), apilada sobre `feat/game-profiles` (PR #7):
- Filtros One Euro y mediana de 3 (`Smoothing`), con el tiempo real entre informes desde la sesión; selector de filtro en el editor.
- Comprobación de ruido al calibrar (`core::noise`): oscilación y picos, con recomendación de zona muerta y filtro aplicable desde el diálogo.
- Preajustes por tipo de pedal: `brake-load-cell`, `brake-potentiometer`, `clutch-bite` (también en la demo web).
- Códigos para compartir perfiles (`storage::share`, `OPENPEDAL1:`), Copiar/Pegar código en Perfiles, y galería de la comunidad (`community/profiles/`, `gallery.json`, `site/js/gallery.js`).
- Diagnóstico como ZIP (`storage::zip`, `app/diagnostics.rs`).
- «Compartir con OpenPedal…» para pedales aprendidos: issue «New pedal» prerrellenado y definición en el portapapeles.
- Atajos globales (`windows::hotkeys`), desactivados por defecto.
Pendiente de probar con hardware: los filtros y la comprobación de ruido con la T3PM real, y los atajos pulsando las teclas dentro de un juego.

Tareas propuestas:
1. Comprobar con el usuario que la 0.2.2 instalada se actualiza a la 0.3.0 desde la app (Ajustes → Comprobar ahora).
2. Prueba con hardware de la 0.3.0: pisar cada pedal en el editor y en Dispositivos (las barras no deben moverse), el embrague por vJoy (eje Y) y una sesión real en un juego.
3. Firma de código: solicitar SignPath Foundation (gratis, firma desde CI). Plan B: certificado Open Source de Certum (SimplySign, firma manual en local). Azure Artifact Signing no está disponible para particulares en España (`docs/release/code-signing.md`). Cuando las versiones estén firmadas, actualiza el aviso de SmartScreen en la web y en sus preguntas frecuentes.
4. Siguiente funcionalidad: perfiles automáticos por juego, como una página nueva siguiendo la arquitectura anterior.

Pruebas visuales: en la segunda pantalla ("LED MONITOR", a la izquierda, x = -1920). Mueve la ventana con `SetWindowPos` y usa `switch_display`. Para no tocar la configuración real, usa `--data-dir` con una carpeta temporal. La OpenPedal instalada es de una sola instancia: ciérrala antes y vuelve a abrirla al terminar.

Reglas: tests para cada función nueva, documentación a la vez que el código, commits locales por bloque. No hagas push sin pedirlo. Antes de quedarte sin cuota, actualiza este archivo.

---
