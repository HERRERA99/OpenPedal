//! "Share with OpenPedal" for pedal sets set up in the app
//! (`docs/device-support.md`): opens the "New pedal" issue form with the
//! short fields filled in. The definition itself goes to the clipboard,
//! because long URLs can be cut when Windows opens them.

use std::fmt::Write as _;

use openpedal_devices::HidDeviceInfo;

/// The repository's "New pedal" issue form.
pub const NEW_PEDAL_ISSUE: &str =
    "https://github.com/HERRERA99/OpenPedal/issues/new?template=new_pedal.yml";

/// Longest URL produced (well under the limits of Windows and browsers).
pub const MAX_URL: usize = 1800;

/// Percent-encodes a query value (RFC 3986 unreserved characters kept).
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(b));
            }
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

/// The issue form URL for a pedal set, with the title, model and device
/// summary filled in. Each field is shortened if needed to stay under
/// [`MAX_URL`].
pub fn issue_url(name: &str, info: &HidDeviceInfo, app_version: &str) -> String {
    let ids = format!("{:04X}:{:04X}", info.vendor_id, info.product_id);
    let clip = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    let name = clip(name, 80);
    let title = format!("New pedal: {name} ({ids})");
    let model = format!("{name}, USB ({ids})");
    let probe = format!(
        "Set up with the in-app pedal setup of OpenPedal {app_version}.\n\
         VID:PID {ids}\n\
         Manufacturer: {}\n\
         Product: {}\n\
         Usage page/usage: {:#06x}/{:#06x}\n\
         (The generated definition is pasted below.)",
        clip(info.manufacturer.as_deref().unwrap_or("-"), 80),
        clip(info.product.as_deref().unwrap_or("-"), 80),
        info.usage_page,
        info.usage,
    );
    let url = format!(
        "{NEW_PEDAL_ISSUE}&title={}&model={}&probe={}",
        encode(&title),
        encode(&model),
        encode(&probe)
    );
    if url.len() <= MAX_URL {
        url
    } else {
        format!(
            "{NEW_PEDAL_ISSUE}&title={}&model={}",
            encode(&title),
            encode(&model)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    fn info() -> HidDeviceInfo {
        HidDeviceInfo {
            vendor_id: 0x0eb7,
            product_id: 0x6205,
            manufacturer: Some("Fanatec".into()),
            product: Some("CSL Pedals & \"LC\"".into()),
            usage_page: 1,
            usage: 4,
            ..HidDeviceInfo::default()
        }
    }

    #[test]
    fn encoding_round_trips() {
        let s = "Pedales ñ & \"x\" 100% / ?=#\n";
        let e = encode(s);
        assert!(
            e.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-._~%".contains(c))
        );
        assert_eq!(decode(&e), s);
    }

    #[test]
    fn issue_url_fills_the_form() {
        let url = issue_url("Fanatec CSL Pedals", &info(), "0.5.0");
        assert!(url.starts_with(NEW_PEDAL_ISSUE));
        assert!(url.len() <= MAX_URL);
        // Safe for openpedal_windows::open_url (no spaces or quotes).
        assert!(!url.contains([' ', '"', '\n']));
        let field = |k: &str| {
            let start = url.find(&format!("&{k}=")).unwrap() + k.len() + 2;
            let end = url[start..].find('&').map_or(url.len(), |i| start + i);
            decode(&url[start..end])
        };
        assert_eq!(field("title"), "New pedal: Fanatec CSL Pedals (0EB7:6205)");
        assert_eq!(field("model"), "Fanatec CSL Pedals, USB (0EB7:6205)");
        let probe = field("probe");
        assert!(probe.contains("OpenPedal 0.5.0"));
        assert!(probe.contains("Product: CSL Pedals & \"LC\""));
    }

    #[test]
    fn very_long_names_are_cut() {
        let mut i = info();
        i.product = Some("x".repeat(5000));
        i.manufacturer = Some("y".repeat(5000));
        let url = issue_url(&"z".repeat(5000), &i, "0.5.0");
        assert!(url.len() <= MAX_URL, "{}", url.len());
    }
}
