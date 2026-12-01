# Guía de usuario de OpenPedal

*[English version](user-guide.md)*

OpenPedal te permite calibrar tus pedales de simracing, ajustar su respuesta
(zonas muertas, curvas, suavizado) y guardar perfiles. Mediante un joystick
virtual hace que los juegos vean los pedales ajustados.

**Pedales:** el **Thrustmaster T3PM** es compatible y está verificado.
Cualquier otro juego de pedales USB se puede usar con la **configuración de
pedales** (más abajo): OpenPedal reconoce por su nombre 23 modelos populares
(Fanatec, Heusinkveld, Asetek, Cammus, Simsonn, controladoras Leo Bodnar y
más), y también funcionan pedales caseros o desconocidos.

## Instalación

1. Descarga `OpenPedal-X.Y.Z-x64.msi` de la
   [última versión](https://github.com/HERRERA99/OpenPedal/releases/latest)
   y ejecútalo. Se instala solo para tu usuario (sin permisos de
   administrador), en `%LOCALAPPDATA%\Programs\OpenPedal`, con acceso en el
   menú Inicio.
   - **Portable:** descomprime `OpenPedal-X.Y.Z-x64-portable.zip` donde
     quieras. Los ajustes y perfiles se guardan en esa carpeta.
2. **Avisos de Windows:** mientras las versiones no estén firmadas, SmartScreen
   puede mostrar "Windows protegió tu PC" (elige *Más información → Ejecutar
   de todas formas*). **Smart App Control** puede bloquearla directamente.
   Puedes comprobar el archivo con `SHA256SUMS` de la versión.

## Primer arranque: el asistente

El asistente te guía por:
1. **Pedales:** conéctalos (el T3PM, con su adaptador T.RJ12 USB). Las barras
   se mueven al pisar.
2. **Drivers:** los juegos necesitan **vJoy** (joystick virtual) y **HidHide**
   (oculta los pedales físicos para que no se lean dos veces). *Instalar…*
   descarga el instalador oficial, comprueba su firma digital y abre su
   asistente. Windows pedirá permiso de administrador. HidHide puede pedir
   reiniciar.
3. **Calibración:** pisa cada pedal hasta el fondo, despacio, tres veces.
4. **Salida:** activa la salida virtual. También puedes activar la búsqueda
   automática de actualizaciones.

Puedes omitirlo y abrirlo luego desde **Ajustes → Abrir el asistente de
configuración**.

## Otros pedales: la configuración de pedales

Si tus pedales no son unos T3PM, aparecen en la página **Dispositivos**, en
**Otros mandos**, con su nombre si OpenPedal conoce el modelo.

1. Pulsa **Configurar como pedales…**.
2. Deja todos los pedales sin pisar, pulsa **Empezar** y pisa a fondo el
   pedal que te pida (acelerador, freno, embrague) y suéltalo. Una barra
   muestra el movimiento y el eje detectado. Usa **Omitir** si no tienes ese
   pedal, o **Repetir** si se movió el que no era.
3. Revisa el resumen y pulsa **Guardar**. Los pedales aparecen al momento
   como un dispositivo normal. Después, **calíbralos** en el editor.

El resultado se guarda como una definición de dispositivo en tu carpeta de
datos de OpenPedal (`devices\custom-<vid>-<pid>.toml`) y se marca como *no
verificada*. Para repetirla, usa **Configurar de nuevo** en la tarjeta del
dispositivo. Si quieres que tus pedales sean compatibles oficialmente,
pulsa **Compartir con OpenPedal…** en la tarjeta: copia la definición y abre
en GitHub un issue «New pedal» ya rellenado, donde la pegas y lo envías
(consulta también [CONTRIBUTING.md](../CONTRIBUTING.md)). Nunca se escribe
nada en los pedales.

Los pedales que se conectan a una base de volante (y no al PC) forman parte
del dispositivo USB del volante, y todavía no son compatibles.

## En el juego

Asigna los ejes de **"vJoy Device"**, no los de los pedales: acelerador =
**Z**, freno = **Rz**, embrague = **Y**. Con la salida virtual activa, los
pedales físicos quedan ocultos para los juegos.

## Ajustes del pedal (Editor de pedales)

- Haz clic en la columna de un pedal para editarlo.
- **Curva:** predefinidas (Lineal, Progresiva, Agresiva, Curva en S, Freno
  suave), gamma o tus propios puntos: arrastra para mover, doble clic para
  añadir, clic derecho para quitar.
- **Zonas muertas** en reposo y a fondo, **rango de salida**, **suavizado**
  (con la latencia que añade) e **invertir eje**.
- **Deshacer/Rehacer**, **Revertir** y **Guardar** (los cambios se aplican en
  vivo, pero solo se guardan al pulsar Guardar).
- **Calibrar…** guarda en el dispositivo (para todos los perfiles) o solo en
  el perfil actual.

### Filtros de suavizado y comprobación del sensor

**Suavizado** ofrece cuatro filtros: *No*, *EMA* (suavizado constante),
*1€* (One Euro: suave con el pedal quieto y casi sin retraso cuando pisas
deprisa; suele ser la mejor opción) y *Mediana* (quita los picos bruscos de
un sensor gastado). La etiqueta muestra el retraso que añade cada uno.

Al **calibrar**, OpenPedal también comprueba si cada sensor oscila o da
picos, y propone una zona muerta y un filtro; **Aplicar los ajustes
recomendados** los pone en el perfil.

**Preajustes por tipo de pedal**: *Freno: célula de carga* (casi lineal,
para frenos que miden fuerza), *Freno: potenciómetro* (progresivo, para
frenos que miden recorrido) y *Embrague: mordida* (más control alrededor
del centro).

## Perfiles

En **Perfiles** puedes crear, renombrar, duplicar, eliminar, importar y
exportar (`.toml`). Uno por juego de pedales es el predeterminado. El menú
del icono de la bandeja también cambia de perfil.

Para compartir un perfil en un chat o foro, selecciónalo y pulsa **Copiar
código**; quien lo reciba copia el código y pulsa **Pegar código**. La
calibración no se incluye. En la web hay perfiles listos de la comunidad:
<https://herrera99.github.io/OpenPedal/#gallery> ([detalles](profile-sharing.md)).

## Juegos: perfiles que cambian solos

En la página **Juegos**, añade los juegos a los que juegas: abre el juego y
elígelo entre los programas abiertos, o busca su `.exe`. Después elige el
perfil de cada juego. Mientras el juego está abierto, OpenPedal usa ese
perfil; al cerrarlo vuelve el perfil que tenías.

- Si hay varios juegos de la lista abiertos, manda el primero.
- Un perfil que elijas a mano durante la partida se respeta.
- Los cambios sin guardar del editor de pedales nunca se pierden: guárdalos
  o deshazlos y se aplicará el perfil del juego.
- **Cambiar automáticamente** desactiva la función sin borrar la lista.

Algunos juegos se abren con un lanzador: añade el programa que está abierto
mientras conduces (Assetto Corsa Competizione es `AC2-Win64-Shipping.exe`).
Detalles: [game-profiles.md](game-profiles.md).

## Ejes adicionales: pedales combinados y timón

Para los juegos que los necesitan, **Instalación y drivers → Ejes
adicionales** añade dos ejes opcionales al dispositivo virtual de los
pedales seleccionados:

- **Acelerador y freno combinados** (vJoy X), para juegos antiguos: en
  reposo queda en el centro, el acelerador lo sube y el freno lo baja.
- **Timón** (vJoy Rx), para simuladores de vuelo: el embrague gira a la
  izquierda y el acelerador a la derecha.

Los ejes normales de los pedales siguen funcionando. Detalles:
[combined-axes.md](combined-axes.md).

## Práctica: control del freno

La página **Práctica** dibuja los últimos 6 segundos de acelerador y freno,
y propone un ejercicio: elige un objetivo de frenada (por ejemplo 70 %) y
una tolerancia, y pisa y suelta el freno una y otra vez. Cada frenada
muestra su pico, cuánto se alejó del objetivo y cuánto tardó en llegar; el
resumen de la sesión indica cuántas frenadas acertaron y lo constante que
eres (la dispersión de los picos). Detalles: [practice.md](practice.md).

## Atajos de teclado en los juegos

Activa **Ajustes → Atajos de teclado que funcionan en los juegos** para
controlar OpenPedal sin salir del juego:

| Atajo | Acción |
| --- | --- |
| Ctrl+Alt+N | Perfil siguiente de los pedales seleccionados |
| Ctrl+Alt+B | Perfil anterior |
| Ctrl+Alt+P | Pausar o reanudar la salida virtual |

Vienen desactivados porque funcionan en cualquier programa. Si otro programa
ya usa alguno, OpenPedal lo avisa y los demás siguen funcionando. Un atajo
nunca descarta cambios sin guardar. Para cambiarlos, edita la sección
`[hotkeys]` de `settings.toml` (por ejemplo `next_profile = "Ctrl+Shift+F9"`;
hace falta Ctrl, Alt o Win) y desactiva y vuelve a activar la opción.

## Bandeja del sistema

Con la salida virtual activa, cerrar la ventana deja OpenPedal en el área de
notificación (mira en **^**), para que los juegos sigan funcionando. Su menú
ofrece *Abrir*, *Perfil*, *Pausar salida virtual* (los juegos vuelven a ver
los pedales) y *Salir*.

## Actualizaciones

**Ajustes → Actualizaciones**: búsqueda automática (una vez al día, opcional)
o *Comprobar ahora*. Cuando hay versión nueva aparece un aviso con
*Actualizar*: la app la descarga, la comprueba, la instala y se reinicia.
*Omitir esta versión* oculta el aviso.

## Problemas frecuentes

- **Un pedal ha desaparecido de los juegos:** abre OpenPedal → **Instalación
  y drivers → Mostrar todos los pedales**. OpenPedal también los recupera al
  arrancar tras un cierre inesperado.
- **"vJoy Device" no se mueve en el juego:** comprueba que la salida virtual
  está activa (arriba a la derecha en el Editor de pedales) y que asignaste
  los ejes de vJoy.
- **No detecta los pedales:** reconecta el USB. Los mandos no compatibles
  aparecen en "Otros mandos": mira [CONTRIBUTING.md](../CONTRIBUTING.md) para
  añadir el tuyo.
- **Una actualización no se instaló:** mira
  `%LOCALAPPDATA%\OpenPedal\logs\update-helper.log` y `update-msi.log`, o
  descarga el MSI desde la página de versiones.
- **Informar de un problema:** Ajustes → *Guardar diagnóstico* guarda un ZIP
  con un informe, tus ajustes, los registros recientes y las definiciones de
  pedales que hayas creado. Revísalo y adjúntalo en un issue. OpenPedal nunca
  lo envía por su cuenta.
