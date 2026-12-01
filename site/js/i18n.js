// Page translations. English lives in index.html itself (so the page reads
// well without JavaScript and for search engines); Spanish is here.
// tests/i18n.test.mjs checks that every data-i18n key has a translation.

export const LANGS = ['en', 'es'];

export const ES = {
  'meta.description': 'Calibra tus pedales de simracing, ajusta su respuesta con curvas y filtros sin retraso, cambia de perfil en cada juego y practica la frenada. Gratis y de código abierto para Windows.',
  'nav.skip': 'Saltar al contenido',
  'nav.label': 'Principal',
  'nav.features': 'Funciones',
  'nav.how': 'Cómo funciona',
  'nav.screens': 'Capturas',
  'nav.gallery': 'Perfiles',
  'nav.faq': 'Preguntas',
  'nav.language': 'Idioma',
  'nav.download': 'Descargar',

  'hero.pill': 'Última',
  'hero.pillText': 'Novedades',
  'hero.title': 'Tus pedales,<br><span class="grad">ajustados al milímetro.</span>',
  'hero.lead': 'OpenPedal calibra tus pedales de simracing, ajusta su respuesta con zonas muertas, curvas y filtros sin retraso, cambia de perfil en cada juego y hace que cualquier juego vea el resultado. Gratis, de código abierto y hecho para Windows.',
  'hero.meta': 'Windows 10 / 11 · 64 bits · MIT o Apache-2.0',
  'cta.download': 'Descargar para Windows',
  'cta.source': 'Ver el código',

  'lab.eyebrow': 'Pruébalo aquí',
  'lab.title': 'Pisa un pedal',
  'lab.hint': 'Mantén <kbd>A</kbd> <kbd>S</kbd> <kbd>D</kbd> o mantén pulsada una barra',
  'lab.pedals': 'Pedales',
  'lab.clutch': 'Embrague',
  'lab.brake': 'Freno',
  'lab.throttle': 'Acelerador',
  'lab.curve': 'Curva de respuesta',
  'lab.in': 'Entrada',
  'lab.out': 'Salida',
  'lab.presets': 'Preajuste de curva',
  'lab.deadzone': 'Zona muerta en reposo',
  'preset.linear': 'Lineal',
  'preset.progressive': 'Progresiva',
  'preset.aggressive': 'Agresiva',
  'preset.scurve': 'Curva en S',
  'preset.brake': 'Freno suave',
  'preset.loadcell': 'Freno con célula de carga',
  'preset.pot': 'Freno con potenciómetro',
  'preset.clutch': 'Punto de mordida del embrague',

  'strip.label': 'Destacados',
  'strip.1': 'Procesado en menos de 1 ms (p99)',
  'strip.2': 'Funciona con cualquier juego que lea un joystick',
  'strip.3': 'Actualizaciones automáticas firmadas',
  'strip.4': 'Sin cuenta y sin telemetría',
  'strip.5': 'En español e inglés',
  'strip.6': '100 % código abierto',
  'strip.7': 'Un perfil para cada juego',
  'strip.8': 'Modo práctica de frenada',

  'features.eyebrow': 'Funciones',
  'features.title': 'Todo lo que olvidó el software de tus pedales.',
  'features.lead': 'Desde que los conectas hasta la última vuelta, OpenPedal se encarga de toda la cadena entre tus pies y el juego.',
  'f.wizard.t': 'Asistente de configuración',
  'f.wizard.d': 'Encuentra tus pedales, instala vJoy y HidHide con un clic (instaladores oficiales firmados, verificados antes de ejecutarse), calibra y activa la salida.',
  'f.wizard.s1': 'Pedales',
  'f.wizard.s2': 'Drivers',
  'f.wizard.s3': 'Calibración',
  'f.wizard.s4': 'Salida',
  'f.curve.t': 'Curvas de respuesta',
  'f.curve.d': 'Preajustes, gamma o tus propios puntos sobre una curva suave y monótona, con un marcador en directo que sigue a tu pie.',
  'f.cal.t': 'Calibración y zonas muertas',
  'f.cal.d': 'Por unidad física. Zonas muertas en reposo y a fondo, rango de salida e inversión.',
  'f.smooth.t': 'Filtros sin retraso',
  'f.smooth.d': 'One Euro suaviza el pedal quieto y sigue siendo rápido cuando pisas a fondo; la mediana quita los picos de los sensores gastados. La calibración revisa tus sensores y propone el ajuste adecuado.',
  'f.prof.t': 'Perfiles',
  'f.prof.d': 'Archivos TOML legibles. Importar, exportar, uno predeterminado por dispositivo, deshacer y rehacer.',
  'f.safe.t': 'Salida a prueba de fallos',
  'f.safe.d': 'Los pedales que oculta OpenPedal siempre vuelven a Windows, incluso tras un cierre inesperado.',
  'f.upd.t': 'Actualizaciones firmadas',
  'f.upd.d': 'Actualización automática opcional desde GitHub Releases. Cada manifiesto va firmado con Ed25519 y se comprueba.',
  'f.tray.t': 'Vive en la bandeja',
  'f.tray.d': 'Cambia de perfil o pausa la salida virtual sin abrir la ventana. Se inicia con Windows si quieres.',
  'f.dev.t': 'Cualquier pedal USB',
  'f.dev.d': 'El Thrustmaster T3PM está verificado con hardware real. Para cualquier otro juego de pedales USB, la configuración de pedales te pide pisar cada pedal y aprende qué eje es cada uno. Reconoce 23 modelos populares por su nombre, y también funcionan pedales caseros.',
  'f.games.t': 'Un perfil para cada juego',
  'f.games.d': 'Abre un juego y tus pedales pasan a su perfil; ciérralo y vuelven al anterior. Sin tocar nada entre sesiones.',
  'f.practice.t': 'Práctica de frenada',
  'f.practice.d': 'Una traza en directo de los últimos segundos y un ejercicio con objetivo que puntúa cada frenada: precisión, constancia y tiempo hasta el objetivo.',
  'f.share.t': 'Comparte tu configuración',
  'f.share.d': 'Copia un perfil como un código de una línea y pégalo en cualquier chat, o empieza con un perfil revisado de la <a href="#gallery">galería de la comunidad</a>. La calibración sigue siendo tuya.',
  'f.keys.t': 'Atajos en el juego',
  'f.keys.d': 'Cambia de perfil o pausa la salida virtual sin salir de la cabina. Desactivados hasta que los actives.',
  'f.axes.t': 'Juegos antiguos y simuladores de vuelo',
  'f.axes.d': 'Eje opcional de acelerador y freno combinados para juegos antiguos, y un eje de timón con el embrague y el acelerador.',

  'how.eyebrow': 'Cómo funciona',
  'how.title': 'Una señal limpia desde tu pie hasta el juego.',
  'how.lead': 'OpenPedal lee los pedales en un hilo de tiempo real, aplica tus ajustes y publica el resultado como un joystick virtual. HidHide evita que los juegos lean los pedales dos veces.',
  'how.n1': 'Tus pedales',
  'how.n1d': 'USB',
  'how.c1': 'Calibración',
  'how.c2': 'Zonas muertas',
  'how.c3': 'Curva',
  'how.c4': 'Suavizado',
  'how.n3d': 'Joystick virtual',
  'how.n4': 'Tu juego',
  'how.n4d': 'Ejes Z · Rz · Y',
  'how.note': 'oculta los pedales físicos a los juegos mientras la salida virtual está activa, y los devuelve cuando la desactivas.',
  'how.s1t': 'Instala',
  'how.s1d': 'MSI por usuario, sin permisos de administrador. O el ZIP portable.',
  'how.s2t': 'Sigue el asistente',
  'how.s2d': 'Configura los drivers, calibra tus pedales y activa la salida.',
  'how.s3t': 'Asígnalos en tu juego',
  'how.s3d': 'Usa “vJoy Device”: acelerador Z, freno Rz, embrague Y. Y a correr.',

  'screens.eyebrow': 'Capturas',
  'screens.title': 'Una cabina para tus pedales.',
  'screens.label': 'Pantallas',
  'screens.editor': 'Editor de pedales',
  'screens.devices': 'Dispositivos',
  'screens.cal': 'Calibración',
  'screens.profiles': 'Perfiles',
  'screens.setup': 'Drivers',
  'screens.settings': 'Ajustes',
  'screens.games': 'Juegos',
  'screens.practice': 'Práctica',
  'screens.alt': 'Pantalla de OpenPedal',

  'gallery.eyebrow': 'Perfiles de la comunidad',
  'gallery.title': 'Empieza con la configuración de otro piloto.',
  'gallery.lead': 'Copia el código de un perfil y usa <b>Perfiles → Pegar código</b> en OpenPedal, o descarga el archivo. Nunca incluye la calibración: calibra tus propios pedales.',
  'gallery.empty': 'La galería se carga en la web publicada.',
  'gallery.add': 'Comparte el tuyo: añádelo con una pull request',
  'gallery.copy': 'Copiar código',
  'gallery.copied': 'Copiado',
  'gallery.download': 'Descargar .toml',
  'dl.title': 'Consigue OpenPedal',
  'dl.latest': 'Última versión',
  'dl.msi': 'Descargar instalador (.msi)',
  'dl.zip': 'Portable (.zip)',
  'dl.all': 'Todas las versiones',
  'dl.changelog': 'Novedades',
  'dl.signing': 'Política de firma de código',
  'dl.slint': 'Hecho con',
  'dl.f1t': 'Windows 10 u 11 de 64 bits',
  'dl.f1d': 'Se instala solo para tu usuario, sin permisos de administrador.',
  'dl.f2t': 'Pedales compatibles',
  'dl.f2d': 'Thrustmaster T3PM (verificado) y cualquier juego de pedales USB mediante la configuración de pedales de la app: Fanatec, Heusinkveld, Asetek, Cammus, Simsonn, Leo Bodnar y más.',
  'dl.f3t': 'Sobre el aviso de Windows',
  'dl.f3d': 'Las versiones aún no están firmadas, así que SmartScreen puede avisarte. Elige “Más información → Ejecutar de todas formas”, o compara antes el archivo con SHA256SUMS.',

  'faq.eyebrow': 'Preguntas',
  'faq.title': 'Preguntas frecuentes.',
  'faq.q1': '¿De verdad es gratis?',
  'faq.a1': 'Sí. OpenPedal es código abierto con licencia MIT o Apache-2.0. Sin cuenta, sin anuncios y sin telemetría.',
  'faq.q2': '¿Funciona con mi juego?',
  'faq.a2': 'Si el juego admite ejes de joystick o volante, sí: verá un “vJoy Device” con los pedales ajustados. Asigna el acelerador a Z, el freno a Rz y el embrague a Y.',
  'faq.q3': '¿Añade retraso?',
  'faq.a3': 'El procesado tarda bastante menos de un milisegundo (p99) en un hilo de tiempo real propio. Solo el suavizado opcional añade latencia, y la app te dice cuánta.',
  'faq.q4': '¿Por qué Windows avisa del instalador?',
  'faq.a4': 'Porque las versiones aún no están firmadas. El instalador y el ZIP los compila GitHub Actions a partir del código público, y cada versión publica sus hashes SHA-256.',
  'faq.q5': '¿Funcionarán mis pedales?',
  'faq.a5': 'Si se conectan al PC por USB, lo más probable es que sí. Abre «Configurar como pedales…» en la página Dispositivos y pisa cada pedal una vez: OpenPedal aprende los ejes y guarda el resultado. Los pedales que se conectan a una base de volante aún no son compatibles. Para que los tuyos sean compatibles oficialmente, consulta CONTRIBUTING.md en GitHub.',
  'faq.q6': '¿Qué pasa con los pedales si OpenPedal se cierra de golpe?',
  'faq.a6': 'Vuelven. Los pedales ocultos se restauran al salir de la app, en el siguiente arranque tras un fallo o con “Mostrar todos los pedales” en Instalación y drivers.',
  'faq.q7': '¿Puedo usar ajustes distintos en cada juego?',
  'faq.a7': 'Sí. Añade tus juegos en la página Juegos y elige un perfil para cada uno. Al abrir un juego, OpenPedal pasa a su perfil, y al cerrarlo vuelve el anterior.',
  'faq.q8': '¿Puedo compartir mi configuración o usar la de otro?',
  'faq.a8': 'Sí. Perfiles → Copiar código convierte un perfil en una línea de texto que puedes pegar en cualquier sitio; Pegar código importa uno. La calibración nunca se incluye, así que sirve en cualquier unidad de los mismos pedales. Tienes perfiles listos en la galería de la comunidad, más arriba.',

  'footer.label': 'Pie de página',
  'footer.guide': 'Guía de usuario',
  'footer.contrib': 'Contribuir',
  'footer.security': 'Seguridad',
  'footer.signing': 'Política de firma de código',
  'footer.privacy': 'Privacidad',
  'footer.legal': 'MIT o Apache-2.0. Thrustmaster y T3PM son marcas de sus respectivos propietarios; OpenPedal no está afiliado a ellos ni cuenta con su respaldo. Esta web no usa cookies ni rastreadores.',
};

/**
 * Chooses the page language: `?lang=` first, then a stored choice, then the
 * browser's preferred languages. Anything unknown falls back to English.
 */
export function detectLang({ query = '', stored = null, languages = [] } = {}) {
  const fromQuery = new URLSearchParams(query).get('lang');
  if (LANGS.includes(fromQuery)) return fromQuery;
  if (LANGS.includes(stored)) return stored;
  for (const l of languages) {
    const base = String(l).toLowerCase().split('-')[0];
    if (LANGS.includes(base)) return base;
  }
  return 'en';
}

/** Parses `data-i18n-attr="content:key;alt:key2"` into `[[attr, key], ...]`. */
export function parseAttrSpec(spec) {
  return String(spec || '')
    .split(';')
    .map((s) => s.trim())
    .filter(Boolean)
    .filter((s) => s.includes(':'))
    .map((s) => {
      const i = s.indexOf(':');
      return [s.slice(0, i).trim(), s.slice(i + 1).trim()];
    })
    .filter(([a, k]) => a && k);
}

/**
 * Applies `lang` to every element below `root`. The English originals are
 * remembered on first use so switching back needs no second dictionary.
 */
export function applyLang(root, lang) {
  const dict = lang === 'es' ? ES : null;
  for (const el of root.querySelectorAll('[data-i18n]')) {
    if (el.dataset.i18nEn === undefined) el.dataset.i18nEn = el.innerHTML;
    const key = el.dataset.i18n;
    el.innerHTML = dict && key in dict ? dict[key] : el.dataset.i18nEn;
  }
  for (const el of root.querySelectorAll('[data-i18n-attr]')) {
    for (const [attr, key] of parseAttrSpec(el.dataset.i18nAttr)) {
      const store = `i18nEn_${attr.replace(/-/g, '_')}`;
      if (el.dataset[store] === undefined) el.dataset[store] = el.getAttribute(attr) ?? '';
      el.setAttribute(attr, dict && key in dict ? dict[key] : el.dataset[store]);
    }
  }
  const html = root.documentElement ?? root.ownerDocument?.documentElement;
  if (html) html.lang = lang;
}
