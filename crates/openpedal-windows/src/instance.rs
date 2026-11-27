//! Machine-wide single-instance guard.

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

/// Name of the mutex that marks the process owning pedal hardware.
///
/// It lives in the `Global\` namespace and does not depend on where data is
/// stored, so installed and portable copies exclude each other (review R14).
pub const HARDWARE_OWNER_MUTEX: &str = r"Global\OpenPedal.HardwareOwner";

/// Holds the named mutex while alive. Windows releases it automatically
/// when the process exits, even after a crash.
#[derive(Debug)]
pub struct SingleInstance {
    handle: HANDLE,
}

// SAFETY: a mutex HANDLE is a process-wide kernel object reference; it may
// be closed from any thread.
unsafe impl Send for SingleInstance {}

impl SingleInstance {
    /// Tries to become the hardware owner.
    ///
    /// Returns `Ok(None)` if another process (or an earlier guard in this
    /// process) already holds the mutex.
    pub fn acquire() -> std::io::Result<Option<Self>> {
        Self::acquire_named(HARDWARE_OWNER_MUTEX)
    }

    /// Same as [`acquire`](Self::acquire) with a custom name (tests).
    pub fn acquire_named(name: &str) -> std::io::Result<Option<Self>> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 string that outlives
        // the call; null security attributes request the default descriptor.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        // SAFETY: GetLastError has no preconditions; it must be read right
        // after CreateMutexW.
        let last = unsafe { GetLastError() };
        if handle.is_null() {
            return Err(std::io::Error::from_raw_os_error(last.cast_signed()));
        }
        if last == ERROR_ALREADY_EXISTS {
            // SAFETY: `handle` is a valid handle we own and close exactly once.
            unsafe { CloseHandle(handle) };
            return Ok(None);
        }
        Ok(Some(Self { handle }))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: `handle` came from CreateMutexW and is closed only here.
        unsafe { CloseHandle(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique(tag: &str) -> String {
        format!(
            r"Local\OpenPedal.Test.{tag}.{}.{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        )
    }

    #[test]
    fn second_acquire_fails_until_released() {
        let name = unique("a");
        let first = SingleInstance::acquire_named(&name).unwrap();
        assert!(first.is_some());
        assert!(SingleInstance::acquire_named(&name).unwrap().is_none());
        drop(first);
        assert!(SingleInstance::acquire_named(&name).unwrap().is_some());
    }

    #[test]
    fn different_names_do_not_conflict() {
        let a = SingleInstance::acquire_named(&unique("x")).unwrap();
        let b = SingleInstance::acquire_named(&unique("y")).unwrap();
        assert!(a.is_some() && b.is_some());
    }

    #[test]
    fn invalid_name_is_an_error() {
        // Backslashes beyond the namespace prefix are not allowed in
        // kernel object names.
        assert!(SingleInstance::acquire_named(r"Bogus\Namespace\x").is_err());
    }
}
