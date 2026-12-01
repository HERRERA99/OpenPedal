//! `--screenshot DIR`: renders each page and saves it as PNG, then quits.
//! Used for documentation and visual checks of the UI without a human.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

use crate::AppWindow;

/// Pages captured, as `(page index, file name, open calibration wizard)`.
pub const SHOTS: &[(i32, &str, bool)] = &[
    (0, "01-devices.png", false),
    (1, "02-editor.png", false),
    (1, "03-calibration.png", true),
    (2, "04-profiles.png", false),
    (3, "05-setup.png", false),
    (4, "06-settings.png", false),
    (5, "07-games.png", false),
    (6, "08-practice.png", false),
];

/// Encodes an RGBA buffer as PNG.
pub fn encode_png(buf: &SharedPixelBuffer<Rgba8Pixel>, out: &mut Vec<u8>) -> Result<()> {
    let mut enc = png::Encoder::new(out, buf.width(), buf.height());
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header()?;
    w.write_image_data(buf.as_bytes())?;
    Ok(())
}

fn save(buf: &SharedPixelBuffer<Rgba8Pixel>, path: &Path) -> Result<()> {
    let mut bytes = Vec::new();
    encode_png(buf, &mut bytes)?;
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
}

/// Starts the capture sequence. `before_shot(page, calib)` lets the caller
/// prepare state (e.g. open a device) before each capture.
pub fn start(
    ui: &AppWindow,
    dir: PathBuf,
    before_shot: impl Fn(i32, bool) + 'static,
) -> slint::Timer {
    std::fs::create_dir_all(&dir).ok();
    let step = Rc::new(Cell::new(0usize));
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    // Even steps prepare a page, odd steps capture it (one frame later).
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(900),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let s = step.get();
            step.set(s + 1);
            let idx = s / 2;
            let Some(&(page, name, calib)) = SHOTS.get(idx) else {
                let _ = slint::quit_event_loop();
                return;
            };
            if s.is_multiple_of(2) {
                before_shot(page, calib);
                ui.set_page(page);
                ui.window().request_redraw();
            } else {
                match ui.window().take_snapshot() {
                    Ok(buf) => {
                        if let Err(e) = save(&buf, &dir.join(name)) {
                            tracing::error!(error = %e, "screenshot failed");
                        }
                    }
                    Err(e) => tracing::error!(error = %e, "snapshot failed"),
                }
            }
        },
    );
    timer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_valid_png() {
        let buf = SharedPixelBuffer::<Rgba8Pixel>::new(3, 2);
        let mut out = Vec::new();
        encode_png(&buf, &mut out).unwrap();
        assert_eq!(&out[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn shot_names_are_unique() {
        let mut names: Vec<_> = SHOTS.iter().map(|s| s.1).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SHOTS.len());
    }
}
