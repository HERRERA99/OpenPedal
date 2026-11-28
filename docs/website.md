# Website

The landing page lives in [`site/`](../site) and is published to GitHub
Pages at <https://herrera99.github.io/OpenPedal/> by
[`.github/workflows/pages.yml`](../.github/workflows/pages.yml).

## Design

Same design language as the app ([ui-ux.md](ui-ux.md)): near-black layered
surfaces, red brand colour, telemetry colours for the pedals (throttle green,
brake red, clutch blue), the app logo and its UI icons. On top of that:

- **Interactive hero demo ("Try it here").** Three pedals you hold with the
  mouse, touch or the `A` `S` `D` keys. It shows the raw and output bars, the
  response curve with a live marker, the five curve presets and the dead
  zone at rest. While nobody touches it, the brake presses itself. The maths
  is a port of `openpedal-core` (`site/js/curve.js`). A test checks the
  presets against `curve.rs`, so the demo bends the pedal like the app does.
- Bento grid of features with a cursor spotlight, a signal-flow diagram, an
  animated highlight strip, screenshot tabs inside a window frame that
  straightens as it scrolls in, a download card and an FAQ.
- No framework and no build step: HTML, CSS and ES modules. System fonts
  (Segoe UI Variable on Windows), so there are no font requests. **No
  cookies, analytics or trackers.** The only third-party request is the
  GitHub API call for the latest release.
- `prefers-reduced-motion` turns the animations and the idle demo off.
  Everything works from the keyboard, and the layout fits 375 px wide
  screens without sideways scrolling.

## Downloads

`site/js/release.js` reads
`https://api.github.com/repos/HERRERA99/OpenPedal/releases/latest` and points
the buttons at `OpenPedal-*-x64.msi`, `OpenPedal-*-portable.zip` and
`SHA256SUMS`. It also shows the version, date and MSI size. If the call
fails (offline, rate limit of 60 requests an hour per visitor), the buttons
keep their fallback link to the latest release page. A new release
therefore needs no change to the site.

## Languages

English is written in `index.html`, so the page reads well without
JavaScript and for search engines. Spanish is in `site/js/i18n.js`, keyed by
`data-i18n` (element content) and `data-i18n-attr="attr:key;…"`
(attributes). The language comes from `?lang=en|es`, then the visitor's last
choice, then the browser's languages. Tests fail when a key has no Spanish
text, when a Spanish string is unused, or when the inline markup differs.

## Images

The page uses images that already exist in the repository, and the build
copies them in: `assets/logo.svg`, two PNG icons, `assets/ui-icons/*.svg` and
the screenshots in `docs/images/`. Regenerating the screenshots for the app
docs therefore also updates the website.

## Build, test and preview

```powershell
node --test "site/tests/*.test.mjs"
python -I tools/build_site.py
python -I -m http.server 8765 --bind 127.0.0.1 --directory target/site
```

`build_site.py` writes `target/site` (or `--out DIR`) and fails if any local
`src`/`href` or screenshot tab points to a missing file. The ES modules need
an HTTP server, so opening `index.html` as a file does not work. CI runs the
tests and the build on every pull request (`site` job).

## Deploying

Pushes to `main` that touch the site, the images or the build script deploy
it, and so does running the *Website* workflow by hand. One-time setup in
the repository: **Settings → Pages → Build and deployment → Source: GitHub
Actions**.

A custom domain can be added later in the same settings page. Add a
`site/CNAME` file with the domain so it survives deploys.
