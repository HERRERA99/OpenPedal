# Prompt para la siguiente sesión

Copia y pega esto en una sesión nueva de Claude Code abierta en este repositorio:

---

Continúa con OpenPedal (https://github.com/HERRERA99/OpenPedal, público). Lee `README.md`, `CHANGELOG.md` (0.2.0), `docs/release/releasing.md`, `docs/adr/0015-self-update-signed-manifest.md` y `docs/testing/manual-checklist.md`.

Estado: versión **0.2.0** preparada en commits locales **sin push** (el usuario debe autorizar el push y la etiqueta). Está hecho:
- asistente de primer arranque;
- instalación de drivers con un clic;
- T3PM real;
- actualizador automático con manifiesto Ed25519;
- workflow de publicación (`.github/workflows/release.yml`);
- avisos de terceros;
- atribución de Slint (`AboutSlint` en Ajustes → Acerca de);
- CONTRIBUTING, SECURITY, CODE_OF_CONDUCT, plantillas y guía de usuario ES/EN.

368 tests en verde y clippy limpio. "Comprobar ahora" está probado en la app: devuelve un 404 controlado porque aún no existe ninguna Release.

Clave de firma de actualizaciones: la pública está en `assets/update-public-key.txt` y la privada en `%USERPROFILE%\.openpedal\update-signing.key` (no la leas ni la imprimas).

Tareas, en este orden:
1. Pide al usuario que guarde una copia de seguridad de la clave privada y que cree el secreto (lo hace él, o tú solo con su permiso explícito):
   `gh secret set OPENPEDAL_UPDATE_KEY --repo HERRERA99/OpenPedal < $env:USERPROFILE\.openpedal\update-signing.key`
2. Con su permiso: `git push origin main` y comprobar que la CI pasa. Después `git tag v0.2.0` y `git push origin v0.2.0`. Vigila el workflow de Release y revisa los archivos publicados (MSI, ZIP, latest.json, latest.json.sig, SHA256SUMS).
3. Prueba real de actualización: instala el MSI 0.2.0, publica una 0.2.1 estable de prueba (las pre-releases no las ve el actualizador) y comprueba descargar → instalar → reiniciar desde la app.
4. Pendiente con hardware: el embrague por vJoy (eje Y), una sesión real en un juego y el cierre a la bandeja con la salida virtual activa.
5. Firma de código: solicita SignPath Foundation (`docs/release/code-signing.md`) y añade sus pasos en `release.yml` donde está marcado. Cuando las versiones vayan firmadas, pasa `--signer-cn` a `release manifest`.
6. Al desinstalar, limpiar el valor `Run` (ADR-0012). Después, perfiles automáticos por juego (la siguiente funcionalidad propuesta).

Pruebas visuales: en la segunda pantalla ("LED MONITOR"). Con computer use, pide acceso a la ruta completa del exe, pulsa `super+shift+right` y usa `switch_display`. Usa `--data-dir` con una carpeta temporal.

Reglas: tests para cada función nueva, documentación a la vez que el código, commits locales por bloque. No hagas push sin pedirlo. Antes de quedarte sin cuota, actualiza este archivo.

---
