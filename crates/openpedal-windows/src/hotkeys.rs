//! System-wide keyboard shortcuts (`docs/user-guide.md`, "Keyboard
//! shortcuts"): switch profile or pause the virtual output without leaving
//! the game.
//!
//! [`parse`] reads combinations such as `Ctrl+Alt+N` (pure, unit-tested).
//! [`HotkeyListener`] registers them with `RegisterHotKey` on a thread of
//! its own, which runs the message loop Windows delivers `WM_HOTKEY` to, and
//! hands the presses over through a channel.

use std::sync::mpsc::{Receiver, channel, sync_channel};
use std::thread::JoinHandle;

use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
};

/// A key combination for `RegisterHotKey`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    /// `MOD_*` flags.
    pub modifiers: u32,
    /// Virtual-key code.
    pub vk: u32,
}

/// Named keys accepted after the modifiers, with their virtual-key codes.
const NAMED: &[(&str, u32)] = &[
    ("pageup", 0x21),
    ("pagedown", 0x22),
    ("end", 0x23),
    ("home", 0x24),
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
    ("insert", 0x2D),
    ("delete", 0x2E),
    ("space", 0x20),
    ("pause", 0x13),
];

/// Parses `Ctrl+Alt+N`, `ctrl + shift + F5`, `Win+Alt+PageDown`… At least
/// Ctrl, Alt or Win is required, so typing in a game is never captured.
pub fn parse(spec: &str) -> Result<Hotkey, String> {
    let mut modifiers = 0;
    let mut key = None;
    for part in spec.split('+').map(str::trim) {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => modifiers |= MOD_CONTROL,
            "alt" => modifiers |= MOD_ALT,
            "shift" => modifiers |= MOD_SHIFT,
            "win" | "windows" => modifiers |= MOD_WIN,
            "" => return Err(format!("`{spec}`: empty key")),
            _ if key.is_some() => return Err(format!("`{spec}`: more than one key")),
            _ => {
                let code =
                    key_code(&lower).ok_or_else(|| format!("`{spec}`: unknown key `{part}`"))?;
                key = Some(code);
            }
        }
    }
    let vk = key.ok_or_else(|| format!("`{spec}`: no key after the modifiers"))?;
    if modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 {
        return Err(format!("`{spec}`: add Ctrl, Alt or Win"));
    }
    Ok(Hotkey { modifiers, vk })
}

fn key_code(lower: &str) -> Option<u32> {
    let b = lower.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) {
        return Some(u32::from(b[0].to_ascii_uppercase()));
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u32>().ok())
        && (1..=24).contains(&n)
    {
        return Some(0x70 + n - 1);
    }
    NAMED
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|&(_, vk)| vk)
}

/// Registered shortcuts; dropping it unregisters them and stops the thread.
pub struct HotkeyListener {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
    presses: Receiver<usize>,
    failed: Vec<usize>,
}

impl std::fmt::Debug for HotkeyListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HotkeyListener")
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl HotkeyListener {
    /// Registers `keys`; presses are reported by their index in `keys`.
    /// A combination another program already owns is listed by
    /// [`failed`](Self::failed) and the others still work.
    pub fn start(keys: &[Hotkey]) -> std::io::Result<Self> {
        let keys = keys.to_vec();
        let (ready_tx, ready_rx) = sync_channel::<(u32, Vec<usize>)>(1);
        let (tx, presses) = channel();
        let thread = std::thread::Builder::new()
            .name("hotkeys".into())
            .spawn(move || {
                // SAFETY: plain calls on this thread; `msg` is a valid MSG.
                // PeekMessageW creates the thread's message queue before
                // anyone can post WM_QUIT to it.
                let thread_id = unsafe { GetCurrentThreadId() };
                let mut msg = MSG::default();
                unsafe { PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE) };
                let mut failed = Vec::new();
                let mut registered = Vec::new();
                for (i, k) in keys.iter().enumerate() {
                    let id = i32::try_from(i + 1).unwrap_or(i32::MAX);
                    // SAFETY: a null HWND ties the hotkey to this thread.
                    let ok = unsafe {
                        RegisterHotKey(std::ptr::null_mut(), id, k.modifiers | MOD_NOREPEAT, k.vk)
                    } != 0;
                    if ok {
                        registered.push(id);
                    } else {
                        failed.push(i);
                    }
                }
                let _ = ready_tx.send((thread_id, failed));
                // SAFETY: `msg` is valid for writes; GetMessageW returns 0
                // on WM_QUIT and -1 on error, ending the loop.
                while unsafe { GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                    if msg.message == WM_HOTKEY
                        && let Some(i) = msg.wParam.checked_sub(1)
                        && tx.send(i).is_err()
                    {
                        break;
                    }
                }
                for id in registered {
                    // SAFETY: unregisters what this thread registered.
                    unsafe { UnregisterHotKey(std::ptr::null_mut(), id) };
                }
            })?;
        let (thread_id, failed) = ready_rx
            .recv()
            .map_err(|_| std::io::Error::other("hotkey thread ended early"))?;
        Ok(Self {
            thread_id,
            thread: Some(thread),
            presses,
            failed,
        })
    }

    /// Indexes of the shortcuts that could not be registered.
    pub fn failed(&self) -> &[usize] {
        &self.failed
    }

    /// Presses since the last call, oldest first.
    pub fn poll(&self) -> Vec<usize> {
        self.presses.try_iter().collect()
    }
}

impl Drop for HotkeyListener {
    fn drop(&mut self) {
        // SAFETY: posting to a thread id we own; harmless if it has ended.
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_combinations() {
        assert_eq!(
            parse("Ctrl+Alt+N"),
            Ok(Hotkey {
                modifiers: MOD_CONTROL | MOD_ALT,
                vk: u32::from(b'N')
            })
        );
        assert_eq!(parse(" ctrl + shift + f5 ").unwrap().vk, 0x74);
        assert_eq!(parse("Win+Alt+PageDown").unwrap().vk, 0x22);
        assert_eq!(parse("Alt+7").unwrap().vk, u32::from(b'7'));
        assert_eq!(
            parse("Control+Windows+Pause").unwrap().modifiers,
            MOD_CONTROL | MOD_WIN
        );
        assert_eq!(parse("Ctrl+F24").unwrap().vk, 0x87);
    }

    #[test]
    fn rejects_unsafe_or_unknown_combinations() {
        for bad in [
            "N",
            "Shift+N",
            "Ctrl+",
            "Ctrl+Alt",
            "Ctrl+N+M",
            "Ctrl+Banana",
            "Ctrl+F25",
            "",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn listener_starts_and_stops() {
        // An unlikely combination, so the test does not clash with the
        // machine it runs on; registering it twice fails the second time.
        let k = parse("Ctrl+Alt+Shift+F23").unwrap();
        let first = HotkeyListener::start(&[k]).unwrap();
        assert!(first.failed().is_empty());
        let second = HotkeyListener::start(&[k, parse("Ctrl+Alt+Shift+F22").unwrap()]).unwrap();
        assert_eq!(second.failed(), &[0]);
        assert!(first.poll().is_empty());
        // What Windows sends on a press reaches poll() as the key's index.
        // SAFETY: posting a plain message to the listener's thread.
        unsafe { PostThreadMessageW(second.thread_id, WM_HOTKEY, 2, 0) };
        let mut got = Vec::new();
        for _ in 0..100 {
            got = second.poll();
            if !got.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(got, [1]);
        drop(first);
        drop(second);
        // After dropping, the combination is free again.
        let again = HotkeyListener::start(&[k]).unwrap();
        assert!(again.failed().is_empty());
    }
}
