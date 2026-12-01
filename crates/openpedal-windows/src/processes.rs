//! Names of the running programs, for per-game profiles
//! (`docs/game-profiles.md`).
//!
//! One Toolhelp snapshot lists every process of the machine. It needs no
//! extra rights and takes about a millisecond, so the app can poll it every
//! couple of seconds on the UI thread.

use std::collections::BTreeSet;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

use crate::WindowsError;

/// Executable file names of the running processes, lower-case
/// (`acc.exe`).
pub fn running_exe_names() -> Result<BTreeSet<String>, WindowsError> {
    Ok(snapshot()?.into_iter().map(|(_, name)| name).collect())
}

/// Programs the user could pick as a game: running processes this user
/// can query that live outside the Windows folder, as
/// `(lower-case exe name, full path)`, sorted by name, one entry per name.
/// OpenPedal itself is left out.
pub fn running_programs() -> Result<Vec<(String, String)>, WindowsError> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let me = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_lowercase()));
    let mut out: Vec<(String, String)> = Vec::new();
    for (pid, name) in snapshot()? {
        if Some(&name) == me.as_ref() || out.iter().any(|(n, _)| *n == name) {
            continue;
        }
        // Processes of other users and protected ones cannot be opened:
        // they are not games the user started.
        let Some(path) = image_path(pid) else {
            continue;
        };
        if is_user_program(&path, &windir) {
            out.push((name, path));
        }
    }
    out.sort();
    Ok(out)
}

/// Whether a program path is outside the Windows folder.
fn is_user_program(path: &str, windir: &str) -> bool {
    let p = path.to_lowercase();
    let dir = windir.to_lowercase();
    let dir = dir.trim_end_matches('\\');
    !(p.starts_with(dir) && p[dir.len()..].starts_with('\\'))
}

/// Full path of a process image, if this user may query it.
fn image_path(pid: u32) -> Option<String> {
    // SAFETY: plain call; a null handle is checked below.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = u32::try_from(buf.len()).unwrap_or(0);
    // SAFETY: `h` is a valid process handle; `buf` holds `len` u16s, the
    // call writes at most that many and stores the length in `len`.
    let ok = unsafe {
        QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &raw mut len)
    };
    // SAFETY: `h` came from OpenProcess and is closed once.
    unsafe { CloseHandle(h) };
    let len = usize::try_from(len).ok()?.min(buf.len());
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len]))
}

/// `(pid, lower-case exe name)` of every process.
fn snapshot() -> Result<Vec<(u32, String)>, WindowsError> {
    // SAFETY: plain call; the returned handle is checked and closed below.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return Err(WindowsError::Io {
            context: "listing running programs".into(),
            source: std::io::Error::last_os_error(),
        });
    }
    let mut out = Vec::new();
    // SAFETY: PROCESSENTRY32W is plain data; all-zero is a valid value.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).unwrap_or(u32::MAX);
    // SAFETY: `snap` is a valid snapshot handle and `entry` has its size
    // field set, as both functions require.
    let mut ok = unsafe { Process32FirstW(snap, &raw mut entry) } != 0;
    while ok {
        let name = exe_name(&entry.szExeFile);
        if !name.is_empty() {
            out.push((entry.th32ProcessID, name));
        }
        // SAFETY: as above.
        ok = unsafe { Process32NextW(snap, &raw mut entry) } != 0;
    }
    // SAFETY: `snap` came from CreateToolhelp32Snapshot and is closed once.
    unsafe { CloseHandle(snap) };
    Ok(out)
}

/// Decodes a NUL-terminated UTF-16 file name, lower-case.
fn exe_name(raw: &[u16]) -> String {
    let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..len]).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_nul_terminated_names() {
        let mut raw = [0u16; 16];
        for (i, c) in "ACC.exe".encode_utf16().enumerate() {
            raw[i] = c;
        }
        raw[10] = u16::from(b'x'); // garbage after the terminator
        assert_eq!(exe_name(&raw), "acc.exe");
        assert_eq!(exe_name(&[]), "");
        let full: Vec<u16> = "a.exe".encode_utf16().collect();
        assert_eq!(exe_name(&full), "a.exe");
    }

    #[test]
    fn windows_folder_programs_are_not_user_programs() {
        let w = r"C:\Windows";
        assert!(!is_user_program(r"C:\Windows\System32\svchost.exe", w));
        assert!(!is_user_program(r"C:\WINDOWS\explorer.exe", r"c:\windows\"));
        assert!(is_user_program(r"C:\WindowsApps\x.exe", w));
        assert!(is_user_program(r"D:\Steam\steamapps\common\acc\acc.exe", w));
    }

    #[test]
    fn lists_this_test_process() {
        let names = running_exe_names().unwrap();
        let me = std::env::current_exe().unwrap();
        let me = me.file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(names.contains(&me), "{me} not in {} names", names.len());
    }

    #[test]
    fn running_programs_skip_windows_and_self() {
        let progs = running_programs().unwrap();
        assert!(progs.iter().all(|(n, _)| n != "svchost.exe"));
        let me = std::env::current_exe().unwrap();
        let me = me.file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(progs.iter().all(|(n, _)| *n != me));
        assert!(progs.windows(2).all(|w| w[0].0 < w[1].0), "sorted, unique");
    }
}
