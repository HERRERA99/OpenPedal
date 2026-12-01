//! Pure conversions from domain values to what the UI displays.

use openpedal_core::{CompiledCurve, ResponseCurve, Smoothing};
use openpedal_storage::Theme;
use std::fmt::Write as _;

/// Size of the curve editor's view box.
pub const VIEWBOX: f32 = 100.0;

/// SVG path data (for Slint's `Path.commands`) drawing `curve` in a
/// `VIEWBOX`-sized square with y pointing up.
pub fn curve_svg_path(curve: &CompiledCurve, samples: usize) -> String {
    let mut s = String::with_capacity(samples * 14);
    for (i, p) in curve.sample(samples).iter().enumerate() {
        let cmd = if i == 0 { 'M' } else { 'L' };
        let _ = write!(
            s,
            "{cmd} {:.2} {:.2} ",
            p[0] * VIEWBOX,
            (1.0 - p[1]) * VIEWBOX
        );
    }
    s.trim_end().to_owned()
}

/// Percentage text, e.g. `57 %` (rounded, clamped to 0–100).
pub fn percent(v: f32) -> String {
    let v = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    };
    format!("{:.0} %", v * 100.0)
}

/// Latency text in milliseconds with two decimals.
pub fn latency_ms(us: u32) -> String {
    format!("{:.2} ms", f64::from(us) / 1000.0)
}

/// UI kind of a curve: 0 = points (editable), 1 = gamma.
pub fn curve_kind(curve: &ResponseCurve) -> i32 {
    match curve {
        ResponseCurve::Gamma { .. } => 1,
        _ => 0,
    }
}

/// Smoothing filter kinds in the editor: 0 = off, 1 = EMA, 2 = One Euro,
/// 3 = median of 3.
pub fn smoothing_kind(s: Smoothing) -> i32 {
    match s {
        Smoothing::None => 0,
        Smoothing::Ema { .. } => 1,
        Smoothing::OneEuro { .. } => 2,
        Smoothing::Median3 => 3,
    }
}

/// Speed coefficient of the One Euro filters created from the editor.
pub const ONE_EURO_BETA: f32 = 2.0;
/// One Euro cut-off at rest for slider 0 (10 Hz) and 0.95 (≈ 0.32 Hz):
/// `10^(1 − 1.5 · amount / 0.95)`.
const ONE_EURO_DECADES: f32 = 1.5;

/// Smoothing slider value (`0` = off … `0.95` = heavy) from a config.
pub fn smoothing_amount(s: Smoothing) -> f32 {
    match s {
        Smoothing::None | Smoothing::Median3 => 0.0,
        Smoothing::Ema { alpha } => (1.0 - alpha).clamp(0.0, 0.95),
        Smoothing::OneEuro { min_cutoff_hz, .. } => {
            ((1.0 - min_cutoff_hz.max(1e-3).log10()) * 0.95 / ONE_EURO_DECADES).clamp(0.0, 0.95)
        }
    }
}

/// Smoothing config from the filter kind and the slider value. Choosing a
/// filter with the slider at 0 starts it at a medium setting.
pub fn smoothing_from(kind: i32, amount: f32) -> Smoothing {
    let a = amount.clamp(0.0, 0.95);
    let a = if a < 0.005 { 0.5 } else { a };
    match kind {
        1 => Smoothing::Ema { alpha: 1.0 - a },
        2 => Smoothing::OneEuro {
            min_cutoff_hz: 10f32.powf(1.0 - ONE_EURO_DECADES * a / 0.95),
            beta: ONE_EURO_BETA,
        },
        3 => Smoothing::Median3,
        _ => Smoothing::None,
    }
}

/// Settings combo index of a theme: 0 = dark, 1 = light, 2 = system.
pub fn theme_index(theme: Theme) -> i32 {
    match theme {
        Theme::Dark => 0,
        Theme::Light => 1,
        Theme::System => 2,
    }
}

/// Inverse of [`theme_index`]; unknown indices fall back to dark.
pub fn theme_from_index(i: i32) -> Theme {
    match i {
        1 => Theme::Light,
        2 => Theme::System,
        _ => Theme::Dark,
    }
}

/// Value of `name` in `reg query` output (`    name    REG_SZ    value`).
/// The value may contain spaces; it is everything after the type column.
pub fn parse_reg_query(output: &str, name: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        if !parts.next()?.eq_ignore_ascii_case(name) {
            return None;
        }
        let ty = parts.next()?;
        if !ty.starts_with("REG_") {
            return None;
        }
        let rest: Vec<&str> = parts.collect();
        (!rest.is_empty()).then(|| rest.join(" "))
    })
}

/// Parses a `REG_DWORD` as printed by `reg query` (`0x1`) or plain decimal.
pub fn parse_reg_dword(v: &str) -> Option<u32> {
    let v = v.trim();
    match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => v.parse().ok(),
    }
}

/// Index of the next (`step = 1`) or previous (`-1`) item in a list of `n`,
/// wrapping around; the first item when nothing is selected.
pub fn cycle_index(current: Option<usize>, n: usize, step: isize) -> usize {
    match current {
        Some(i) if n > 0 => (i as isize + step).rem_euclid(n as isize) as usize,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycling_wraps_around() {
        assert_eq!(cycle_index(Some(0), 3, 1), 1);
        assert_eq!(cycle_index(Some(2), 3, 1), 0);
        assert_eq!(cycle_index(Some(0), 3, -1), 2);
        assert_eq!(cycle_index(None, 3, -1), 0);
        assert_eq!(cycle_index(Some(5), 0, 1), 0);
    }

    #[test]
    fn linear_path() {
        let p = curve_svg_path(&ResponseCurve::Linear.compile().unwrap(), 3);
        assert_eq!(p, "M 0.00 100.00 L 50.00 50.00 L 100.00 0.00");
    }

    #[test]
    fn path_has_requested_points() {
        let p = curve_svg_path(&ResponseCurve::Gamma { gamma: 2.0 }.compile().unwrap(), 64);
        assert_eq!(p.matches('L').count(), 63);
        assert!(p.starts_with("M 0.00 100.00"));
        assert!(p.ends_with("100.00 0.00"));
    }

    #[test]
    fn percent_formatting() {
        assert_eq!(percent(0.0), "0 %");
        assert_eq!(percent(0.574), "57 %");
        assert_eq!(percent(1.5), "100 %");
        assert_eq!(percent(f32::NAN), "0 %");
    }

    #[test]
    fn latency_formatting() {
        assert_eq!(latency_ms(0), "0.00 ms");
        assert_eq!(latency_ms(1234), "1.23 ms");
    }

    #[test]
    fn curve_kinds() {
        assert_eq!(curve_kind(&ResponseCurve::Linear), 0);
        assert_eq!(curve_kind(&ResponseCurve::Gamma { gamma: 1.0 }), 1);
    }

    #[test]
    fn smoothing_round_trip() {
        assert_eq!(smoothing_amount(Smoothing::None), 0.0);
        let s = smoothing_from(1, 0.3);
        assert_eq!(s, Smoothing::Ema { alpha: 0.7 });
        assert!((smoothing_amount(s) - 0.3).abs() < 1e-6);
        assert_eq!(smoothing_from(1, 2.0), Smoothing::Ema { alpha: 1.0 - 0.95 });
        assert!(smoothing_from(1, 0.95).validate().is_ok());
    }

    #[test]
    fn filter_kinds_round_trip() {
        assert_eq!(smoothing_from(0, 0.7), Smoothing::None);
        assert_eq!(smoothing_from(3, 0.7), Smoothing::Median3);
        assert_eq!(smoothing_kind(Smoothing::Median3), 3);
        assert_eq!(smoothing_from(1, 0.0), Smoothing::Ema { alpha: 0.5 });
        for a in [0.1_f32, 0.5, 0.95] {
            let s = smoothing_from(2, a);
            assert_eq!(smoothing_kind(s), 2);
            assert!(s.validate().is_ok());
            assert!((smoothing_amount(s) - a).abs() < 1e-4, "{a}: {s:?}");
        }
        let Smoothing::OneEuro {
            min_cutoff_hz,
            beta,
        } = smoothing_from(2, 0.95)
        else {
            panic!()
        };
        assert!((min_cutoff_hz - 0.316).abs() < 0.01);
        assert_eq!(beta, ONE_EURO_BETA);
    }

    #[test]
    fn theme_index_round_trips() {
        for t in [Theme::Dark, Theme::Light, Theme::System] {
            assert_eq!(theme_from_index(theme_index(t)), t);
        }
        assert_eq!(theme_from_index(-1), Theme::Dark);
        assert_eq!(theme_from_index(9), Theme::Dark);
    }

    #[test]
    fn parses_reg_query_output() {
        let out = "\r\nHKEY_CURRENT_USER\\Control Panel\\International\r\n    LocaleName    REG_SZ    es-ES\r\n\r\n";
        assert_eq!(parse_reg_query(out, "LocaleName").as_deref(), Some("es-ES"));
        let dw = "    AppsUseLightTheme    REG_DWORD    0x0\r\n";
        assert_eq!(
            parse_reg_query(dw, "AppsUseLightTheme").as_deref(),
            Some("0x0")
        );
        let spaced = "    Name    REG_SZ    a b c\n";
        assert_eq!(parse_reg_query(spaced, "Name").as_deref(), Some("a b c"));
        assert_eq!(parse_reg_query(out, "Missing"), None);
        assert_eq!(
            parse_reg_query("    LocaleName    REG_SZ\n", "LocaleName"),
            None
        );
        // The key path line mentions the name but is not a value line.
        assert_eq!(parse_reg_query("HKEY\\LocaleName\n", "LocaleName"), None);
    }

    #[test]
    fn parses_reg_dwords() {
        assert_eq!(parse_reg_dword("0x0"), Some(0));
        assert_eq!(parse_reg_dword("0x1"), Some(1));
        assert_eq!(parse_reg_dword(" 0X1F "), Some(31));
        assert_eq!(parse_reg_dword("7"), Some(7));
        assert_eq!(parse_reg_dword("0xZZ"), None);
        assert_eq!(parse_reg_dword(""), None);
    }
}
