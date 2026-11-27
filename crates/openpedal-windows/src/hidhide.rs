//! HidHide control through `HidHideCLI.exe`.
//!
//! The CLI flags used here (`--cloak-on/off/state`, `--dev-hide/unhide/list`,
//! `--app-reg/list`, `--inv-state`) follow the HidHide documentation but have **not been
//! verified against a real installation yet** (open question; see
//! `docs/open-questions.md`). They are isolated in [`Command`] so a fix is a
//! one-line change, and output parsing is lenient.

use std::path::{Path, PathBuf};

use crate::WindowsError;

/// One HidHide CLI operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Turn global cloaking on.
    CloakOn,
    /// Turn global cloaking off.
    CloakOff,
    /// Query global cloaking.
    CloakState,
    /// Add a device instance path to the blacklist.
    DevHide(String),
    /// Remove a device instance path from the blacklist.
    DevUnhide(String),
    /// List blacklisted devices.
    DevList,
    /// Add an application to the allow-list.
    AppReg(PathBuf),
    /// List allowed applications.
    AppList,
    /// Query whether the application list is inverted.
    InvState,
}

impl Command {
    /// Command-line arguments for this operation. Values are passed as
    /// separate arguments (never through a shell), so they need no quoting.
    pub fn args(&self) -> Vec<String> {
        match self {
            Command::CloakOn => vec!["--cloak-on".into()],
            Command::CloakOff => vec!["--cloak-off".into()],
            Command::CloakState => vec!["--cloak-state".into()],
            Command::DevHide(p) => vec!["--dev-hide".into(), p.clone()],
            Command::DevUnhide(p) => vec!["--dev-unhide".into(), p.clone()],
            Command::DevList => vec!["--dev-list".into()],
            Command::AppReg(p) => vec!["--app-reg".into(), p.to_string_lossy().into_owned()],
            Command::AppList => vec!["--app-list".into()],
            Command::InvState => vec!["--inv-state".into()],
        }
    }
}

/// Converts a hidapi device path into the device instance id HidHide uses.
///
/// `\\?\HID#VID_044F&PID_B10A#7&2d1b&0&0000#{4d1e55b2-...}` becomes
/// `HID\VID_044F&PID_B10A\7&2D1B&0&0000`. Returns `None` for paths that are
/// not Windows HID interface paths.
pub fn instance_id_from_path(path: &str) -> Option<String> {
    let rest = path
        .strip_prefix(r"\\?\")
        .or_else(|| path.strip_prefix(r"\\.\"))?;
    let rest = match rest.rfind("#{") {
        Some(i) => &rest[..i],
        None => rest,
    };
    let id = rest.replace('#', "\\").to_ascii_uppercase();
    if id.starts_with(r"HID\") && id.matches('\\').count() >= 2 {
        Some(id)
    } else {
        None
    }
}

/// USB vendor and product id from a HidHide instance id
/// (`HID\VID_044F&PID_B10A\...`). Case-insensitive.
pub fn vid_pid_from_instance_id(id: &str) -> Option<(u16, u16)> {
    let up = id.to_ascii_uppercase();
    let hex_after = |tag: &str| -> Option<u16> {
        let start = up.find(tag)? + tag.len();
        let digits = up.get(start..start + 4)?;
        u16::from_str_radix(digits, 16).ok()
    };
    Some((hex_after("VID_")?, hex_after("PID_")?))
}

/// Extracts values from CLI list output.
///
/// Accepts lines that are bare values, quoted values, or re-entrant
/// commands such as `--dev-hide "HID\VID_..."`.
pub fn parse_list(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| match l.split_once(char::is_whitespace) {
            Some((flag, rest)) if flag.starts_with("--") => rest.trim(),
            _ => l,
        })
        .map(|l| l.trim_matches('"').to_owned())
        .filter(|l| !l.is_empty() && !l.starts_with("--"))
        .collect()
}

/// Parses `--cloak-state` output. Returns `None` if not recognizable.
pub fn parse_cloak_state(output: &str) -> Option<bool> {
    parse_on_off(output, "--cloak-on", "--cloak-off")
}

/// Parses `--inv-state` output. Returns `None` if not recognizable.
pub fn parse_inv_state(output: &str) -> Option<bool> {
    parse_on_off(output, "--inv-on", "--inv-off")
}

fn parse_on_off(output: &str, on_flag: &str, off_flag: &str) -> Option<bool> {
    let o = output.to_ascii_lowercase();
    if o.contains(on_flag) || o.contains("enabled") || o.trim() == "on" {
        Some(true)
    } else if o.contains(off_flag) || o.contains("disabled") || o.trim() == "off" {
        Some(false)
    } else {
        None
    }
}

/// Executes HidHide CLI commands (abstracted for tests).
pub trait Runner: Send + Sync {
    /// Runs one command and returns its stdout.
    fn run(&self, cmd: &Command) -> Result<String, WindowsError>;
}

/// Runs the real `HidHideCLI.exe`.
#[derive(Debug, Clone)]
pub struct CliRunner {
    exe: PathBuf,
}

impl CliRunner {
    /// Uses a specific executable.
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        Self { exe: exe.into() }
    }

    /// Path of the executable.
    pub fn exe(&self) -> &Path {
        &self.exe
    }
}

impl Runner for CliRunner {
    fn run(&self, cmd: &Command) -> Result<String, WindowsError> {
        if !self.exe.exists() {
            return Err(WindowsError::NotInstalled("HidHide"));
        }
        let out = std::process::Command::new(&self.exe)
            .args(cmd.args())
            .output()
            .map_err(|source| WindowsError::Io {
                context: format!("running {}", self.exe.display()),
                source,
            })?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(WindowsError::Tool {
                tool: "HidHideCLI",
                code: out.status.code(),
                stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            })
        }
    }
}

/// High-level HidHide operations used by the engine's coordinator.
#[derive(Debug, Clone)]
pub struct HidHide<R: Runner> {
    runner: R,
}

impl<R: Runner> HidHide<R> {
    /// Wraps a runner.
    pub fn new(runner: R) -> Self {
        Self { runner }
    }

    /// Whether global cloaking is on.
    pub fn cloaking(&self) -> Result<bool, WindowsError> {
        let out = self.runner.run(&Command::CloakState)?;
        parse_cloak_state(&out).ok_or(WindowsError::Tool {
            tool: "HidHideCLI",
            code: None,
            stderr: format!("unrecognized cloak state output: {}", out.trim()),
        })
    }

    /// Turns global cloaking on or off.
    pub fn set_cloaking(&self, on: bool) -> Result<(), WindowsError> {
        self.runner
            .run(if on {
                &Command::CloakOn
            } else {
                &Command::CloakOff
            })
            .map(drop)
    }

    /// Blacklisted device instance ids.
    pub fn hidden_devices(&self) -> Result<Vec<String>, WindowsError> {
        Ok(parse_list(&self.runner.run(&Command::DevList)?)
            .into_iter()
            .map(|s| s.to_ascii_uppercase())
            .collect())
    }

    /// Adds a device to the blacklist.
    pub fn hide(&self, instance_id: &str) -> Result<(), WindowsError> {
        self.runner
            .run(&Command::DevHide(instance_id.to_owned()))
            .map(drop)
    }

    /// Removes a device from the blacklist.
    pub fn unhide(&self, instance_id: &str) -> Result<(), WindowsError> {
        self.runner
            .run(&Command::DevUnhide(instance_id.to_owned()))
            .map(drop)
    }

    /// Ensures `exe` is on the allow-list (no-op if already listed).
    ///
    /// Refuses when HidHide's application list is *inverted*: then the list
    /// names the applications that may **not** see hidden devices, so
    /// registering OpenPedal would blind it while games keep access (review
    /// R34). If the state cannot be read (older CLI), registration proceeds
    /// and a warning is logged.
    pub fn ensure_app_allowed(&self, exe: &Path) -> Result<(), WindowsError> {
        match self
            .runner
            .run(&Command::InvState)
            .map(|o| parse_inv_state(&o))
        {
            Ok(Some(true)) => {
                return Err(WindowsError::Unsupported(
                    "HidHide's application list is inverted (\"inverse application \
                     list\" in the HidHide configuration). Turn that option off to use \
                     OpenPedal's virtual output."
                        .into(),
                ));
            }
            Ok(Some(false)) => {}
            Ok(None) | Err(_) => {
                tracing::warn!("HidHide inverse-list state unknown; assuming normal mode");
            }
        }
        let wanted = exe.to_string_lossy().to_ascii_lowercase();
        let listed = parse_list(&self.runner.run(&Command::AppList)?);
        if listed.iter().any(|a| a.to_ascii_lowercase() == wanted) {
            return Ok(());
        }
        self.runner.run(&Command::AppReg(exe.to_owned())).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeRunner {
        responses: Mutex<Vec<(Command, Result<String, String>)>>,
        log: Mutex<Vec<Command>>,
    }

    impl FakeRunner {
        fn respond(self, cmd: Command, out: Result<&str, &str>) -> Self {
            self.responses
                .lock()
                .unwrap()
                .push((cmd, out.map(str::to_owned).map_err(str::to_owned)));
            self
        }
        fn log(&self) -> Vec<Command> {
            self.log.lock().unwrap().clone()
        }
    }

    impl Runner for FakeRunner {
        fn run(&self, cmd: &Command) -> Result<String, WindowsError> {
            self.log.lock().unwrap().push(cmd.clone());
            let r = self.responses.lock().unwrap();
            match r.iter().find(|(c, _)| c == cmd) {
                Some((_, Ok(s))) => Ok(s.clone()),
                Some((_, Err(e))) => Err(WindowsError::Tool {
                    tool: "HidHideCLI",
                    code: Some(1),
                    stderr: e.clone(),
                }),
                None => Ok(String::new()),
            }
        }
    }

    #[test]
    fn parses_vid_pid_from_instance_ids() {
        assert_eq!(
            vid_pid_from_instance_id(r"HID\VID_044F&PID_B10A\7&2D1B&0&0000"),
            Some((0x044F, 0xB10A))
        );
        assert_eq!(
            vid_pid_from_instance_id(r"hid\vid_1209&pid_0001&col01\1"),
            Some((0x1209, 0x0001))
        );
        assert_eq!(vid_pid_from_instance_id(r"HID\VID_04\1"), None);
        assert_eq!(vid_pid_from_instance_id(r"USB\ROOT_HUB30\4"), None);
        assert_eq!(vid_pid_from_instance_id(r"HID\VID_ZZZZ&PID_0001\1"), None);
    }

    #[test]
    fn parses_inv_state() {
        assert_eq!(parse_inv_state("--inv-on"), Some(true));
        assert_eq!(parse_inv_state("--inv-off\r\n"), Some(false));
        assert_eq!(
            parse_inv_state("Inverse application list: disabled"),
            Some(false)
        );
        assert_eq!(parse_inv_state("???"), None);
    }

    #[test]
    fn inverted_application_list_is_refused() {
        let r = FakeRunner::default().respond(Command::InvState, Ok("--inv-on"));
        let hh = HidHide::new(r);
        let err = hh.ensure_app_allowed(Path::new(r"C:\op.exe")).unwrap_err();
        assert!(matches!(err, WindowsError::Unsupported(_)));
        assert!(
            !hh.runner
                .log()
                .iter()
                .any(|c| matches!(c, Command::AppReg(_))),
            "must not register in inverse mode"
        );
    }

    #[test]
    fn unknown_inverse_state_still_registers() {
        let r = FakeRunner::default().respond(Command::InvState, Err("unknown option"));
        let hh = HidHide::new(r);
        hh.ensure_app_allowed(Path::new(r"C:\op.exe")).unwrap();
        assert!(
            hh.runner
                .log()
                .iter()
                .any(|c| matches!(c, Command::AppReg(_)))
        );
    }

    #[test]
    fn command_args() {
        assert_eq!(Command::CloakOn.args(), ["--cloak-on"]);
        assert_eq!(Command::CloakOff.args(), ["--cloak-off"]);
        assert_eq!(Command::CloakState.args(), ["--cloak-state"]);
        assert_eq!(Command::DevList.args(), ["--dev-list"]);
        assert_eq!(Command::AppList.args(), ["--app-list"]);
        assert_eq!(
            Command::DevHide(r"HID\VID_1&PID_2\3".into()).args(),
            ["--dev-hide", r"HID\VID_1&PID_2\3"]
        );
        assert_eq!(Command::DevUnhide("X".into()).args(), ["--dev-unhide", "X"]);
        assert_eq!(
            Command::AppReg(PathBuf::from(
                r"C:\Program Files\OpenPedal\openpedal-app.exe"
            ))
            .args(),
            ["--app-reg", r"C:\Program Files\OpenPedal\openpedal-app.exe"]
        );
    }

    #[test]
    fn instance_id_conversion() {
        assert_eq!(
            instance_id_from_path(
                r"\\?\hid#vid_044f&pid_b10a#7&2d1b&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
            )
            .as_deref(),
            Some(r"HID\VID_044F&PID_B10A\7&2D1B&0&0000")
        );
        assert_eq!(
            instance_id_from_path(r"\\.\HID#VID_1&PID_2&MI_00#8&AA&0&0000").as_deref(),
            Some(r"HID\VID_1&PID_2&MI_00\8&AA&0&0000")
        );
        assert_eq!(instance_id_from_path("simulated://x"), None);
        assert_eq!(instance_id_from_path(r"\\?\usb#vid_1#x#{g}"), None);
        assert_eq!(instance_id_from_path(r"\\?\hid"), None);
    }

    #[test]
    fn list_parsing_variants() {
        let out =
            "--dev-hide \"HID\\VID_1&PID_2\\3\"\n\n  HID\\VID_4\\5  \n\"C:\\x.exe\"\n--cloak-on\n";
        assert_eq!(
            parse_list(out),
            vec![r"HID\VID_1&PID_2\3", r"HID\VID_4\5", r"C:\x.exe"]
        );
        assert!(parse_list("").is_empty());
    }

    #[test]
    fn cloak_state_parsing() {
        assert_eq!(parse_cloak_state("--cloak-on\n"), Some(true));
        assert_eq!(parse_cloak_state("--cloak-off"), Some(false));
        assert_eq!(parse_cloak_state("Cloaking is ENABLED"), Some(true));
        assert_eq!(parse_cloak_state("disabled"), Some(false));
        assert_eq!(parse_cloak_state("???"), None);
    }

    #[test]
    fn high_level_operations() {
        let r = FakeRunner::default()
            .respond(Command::CloakState, Ok("--cloak-off"))
            .respond(Command::DevList, Ok("--dev-hide \"hid\\vid_1\\a\""))
            .respond(Command::AppList, Ok("\"C:\\OpenPedal\\openpedal-app.exe\""));
        let h = HidHide::new(r);
        assert!(!h.cloaking().unwrap());
        assert_eq!(h.hidden_devices().unwrap(), vec![r"HID\VID_1\A"]);
        h.hide("X").unwrap();
        h.unhide("X").unwrap();
        h.set_cloaking(true).unwrap();
        h.ensure_app_allowed(Path::new(r"C:\OpenPedal\OPENPEDAL-APP.exe"))
            .unwrap();
        let log = h.runner.log();
        assert!(log.contains(&Command::DevHide("X".into())));
        assert!(log.contains(&Command::CloakOn));
        assert!(
            !log.iter().any(|c| matches!(c, Command::AppReg(_))),
            "already allowed"
        );
        h.ensure_app_allowed(Path::new(r"C:\Other.exe")).unwrap();
        assert!(
            h.runner
                .log()
                .iter()
                .any(|c| matches!(c, Command::AppReg(_)))
        );
    }

    #[test]
    fn unrecognized_cloak_state_is_an_error() {
        let h = HidHide::new(FakeRunner::default().respond(Command::CloakState, Ok("huh")));
        assert!(h.cloaking().is_err());
        let failing = HidHide::new(
            FakeRunner::default().respond(Command::DevHide("X".into()), Err("denied")),
        );
        assert!(matches!(failing.hide("X"), Err(WindowsError::Tool { .. })));
    }

    #[test]
    fn cli_runner_reports_missing_exe() {
        let r = CliRunner::new(r"C:\nope\HidHideCLI.exe");
        assert_eq!(r.exe(), Path::new(r"C:\nope\HidHideCLI.exe"));
        assert!(matches!(
            r.run(&Command::CloakState),
            Err(WindowsError::NotInstalled("HidHide"))
        ));
    }
}
