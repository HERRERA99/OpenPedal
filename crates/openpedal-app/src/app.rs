//! Application controller: wires the Slint UI to the engine, storage and
//! Windows integration. All decisions with real logic live in pure modules
//! (`editor`, `curve_edit`, `viewmodel`) that are unit-tested; this module
//! is glue.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use openpedal_core::noise;
use openpedal_core::{
    AxisConfig, AxisId, BackendPreference, Calibration, CalibrationError, Preset, ResponseCurve,
};
use openpedal_devices::catalog::PedalCatalog;
use openpedal_devices::learn::is_learned_id;
use openpedal_devices::{DeviceDefinition, DeviceRegistry, HidDeviceInfo};
use openpedal_engine::{
    ConfigProvider, DeviceTelemetry, Engine, EngineEvent, EngineOptions, HidHideControl,
    SessionCommand, SessionState, VirtualOutputCoordinator,
};
use openpedal_hid::{HidApiBackend, HidBackend, SimulatedBackend};
use openpedal_output::{AxisMapping, AxisMix, BackendKind, NullBackend, OutputLayout, VJoyBackend};
use openpedal_storage::{
    DeviceCalibrations, GameRule, HiddenDevicesLedger, Language, Paths, Profile, ProfileStatus,
    ProfileStore, Settings, Theme, exe_key, resolve,
};
use openpedal_windows::deps::{DepState, DependencyStatus};
use openpedal_windows::hidhide::{CliRunner, HidHide, instance_id_from_path};
use openpedal_windows::installer::{
    self, DriverPackage, HttpsFetcher, InstallOutcome, InstallStep, PowerShell,
};
use openpedal_windows::update::{self, CheckResult, Manifest};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::curve_edit;
use crate::editor::DeviceEditor;
use crate::games::{self, GameSwitcher, UnitView};
use crate::options::Options;
use crate::pedal_setup::{PedalSetup, SetupView};
use crate::practice::{self, BrakeDrill, Trace};
use crate::tray::{self, CloseAction, Tray, TrayAction, TrayTexts};
use crate::viewmodel;
use crate::virtual_worker::{self, ActivateError, VirtualOps, VirtualWorker};
use crate::wizard::{self, Step};
use crate::{
    AppWindow, AttemptBar, AxisLive, CalibRow, CalibState, CurvePoint, DeviceCard, EditorState,
    GameRow, GamesState, HubState, OtherDevice, PedalSetupState, PracticeState, PrefsState,
    ProfileRow, ProfilesState, SetupRow, SetupState, Strings, UpdateState, WizardState,
};

const TICK: Duration = Duration::from_millis(16);
const TOAST_FOR: Duration = Duration::from_secs(4);
const VJOY_DEVICE: u32 = 1;
/// `set-preset` id of the Gamma chip (preset ids are indices in `Preset::ALL`).
const GAMMA_CHIP: i32 = 99;
/// How often the running programs are checked for per-game profiles.
const GAME_POLL: Duration = Duration::from_secs(2);
/// UI callbacks slower than this are logged: the window freezes meanwhile.
const SLOW_UI_ACTION: Duration = Duration::from_millis(100);

/// HidHide over the official CLI, for the coordinator.
struct HidHideAdapter {
    hh: HidHide<CliRunner>,
    exe: PathBuf,
}

impl HidHideControl for HidHideAdapter {
    fn ensure_app_allowed(&self) -> Result<(), String> {
        self.hh
            .ensure_app_allowed(&self.exe)
            .map_err(|e| e.to_string())
    }
    fn hidden_devices(&self) -> Result<Vec<String>, String> {
        self.hh.hidden_devices().map_err(|e| e.to_string())
    }
    fn hide(&self, id: &str) -> Result<(), String> {
        self.hh.hide(id).map_err(|e| e.to_string())
    }
    fn unhide(&self, id: &str) -> Result<(), String> {
        self.hh.unhide(id).map_err(|e| e.to_string())
    }
    fn cloaking(&self) -> Result<bool, String> {
        self.hh.cloaking().map_err(|e| e.to_string())
    }
    fn set_cloaking(&self, on: bool) -> Result<(), String> {
        self.hh.set_cloaking(on).map_err(|e| e.to_string())
    }
}

type Coordinator = VirtualOutputCoordinator<HidHideAdapter, HiddenDevicesLedger>;

impl VirtualOps for Coordinator {
    fn activate(
        &mut self,
        instance: &str,
        backend: &mut dyn openpedal_output::OutputBackend,
        layout: &OutputLayout,
    ) -> Result<(), String> {
        VirtualOutputCoordinator::activate(self, instance, backend, layout)
            .map_err(|e| e.to_string())
    }
    fn release(&mut self, instance: &str) -> Result<(), String> {
        VirtualOutputCoordinator::release(self, instance)
    }
    fn unhide_all(
        &mut self,
        candidates: &[String],
        supported: &dyn Fn(&str) -> bool,
    ) -> Vec<String> {
        // Devices hidden in an earlier run are in the recovery ledger.
        let mut all = candidates.to_vec();
        all.extend(
            self.ledger()
                .entries
                .iter()
                .map(|e| e.instance_path.clone()),
        );
        VirtualOutputCoordinator::unhide_all(self, &all, supported)
    }
}

/// Why an activation was asked for (handed back by the worker).
mod activation {
    /// Nothing more to do.
    pub const PLAIN: u32 = 0;
    /// The user chose "Virtual device": save it as the preference.
    pub const SAVE_PREFERENCE: u32 = 1;
    /// New extra axes: on failure, go back to the previous ones.
    pub const NEW_MIX: u32 = 2;
}

struct Calib {
    path: String,
    results: Option<Vec<(AxisId, Result<Calibration, CalibrationError>)>>,
    /// Settings suggested by the noise check, per axis.
    advice: Vec<(AxisId, noise::Recommendation)>,
}

struct State {
    ui: slint::Weak<AppWindow>,
    engine: Engine,
    /// HID backend shared with the engine (the pedal setup opens devices).
    hid: Arc<dyn HidBackend>,
    registry: DeviceRegistry,
    /// Known pedal sets, to name devices without a definition.
    catalog: PedalCatalog,
    /// Open pedal setup dialog, if any.
    pedal_setup: Option<PedalSetup>,
    paths: Paths,
    store: ProfileStore,
    settings: Settings,
    simulated: bool,
    /// `--screenshot` run: show no data from this machine (running
    /// programs) in the published images.
    screenshot: bool,
    deps: DependencyStatus,
    /// Turns the virtual output on and off off the UI thread; `None` only
    /// during shutdown.
    worker: Option<VirtualWorker<Coordinator>>,
    /// Devices whose virtual output is being turned on.
    activating: BTreeSet<String>,
    /// Activations to undo when they finish (the user switched back).
    cancelled: BTreeSet<String>,
    /// Extra axes to restore if the new ones cannot be used.
    mix_fallback: BTreeMap<String, openpedal_storage::OutputMix>,
    /// What the worker is doing, for the activity indicator.
    busy_label: SharedString,
    selected: Option<String>,
    editors: HashMap<String, DeviceEditor>,
    profile_slugs: Vec<String>,
    drag: Option<usize>,
    calib: Option<Calib>,
    virtual_active: BTreeSet<String>,
    toast_until: Option<Instant>,
    hub_model: Rc<VecModel<DeviceCard>>,
    editor_axes_model: Rc<VecModel<AxisLive>>,
    last_hub_paths: Vec<String>,
    /// System tray icon; `None` in screenshot mode or if it failed.
    tray: Option<Tray>,
    /// Devices whose virtual output is paused from the tray.
    paused: BTreeSet<String>,
    /// Last `(enabled, checked)` pushed to the tray's pause entry.
    tray_pause_shown: Option<(bool, bool)>,
    /// Driver installation running in the background, if any.
    install: Option<InstallJob>,
    /// Current step of the first-run wizard, when it is open.
    wizard: Option<Step>,
    /// A calibration was saved while the wizard was open.
    wizard_calibrated: bool,
    /// Newer release found by the last check.
    update_available: Option<Manifest>,
    /// Update check or download running on a worker thread.
    update_job: Option<std::sync::mpsc::Receiver<UpdateMsg>>,
    /// Per-game profile switching (docs/game-profiles.md).
    games: GameSwitcher,
    /// Last check of the running programs.
    games_polled: Option<Instant>,
    /// Executable names running at the last check.
    games_running: BTreeSet<String>,
    /// Profile slugs behind `GamesState.profile-choices` (after "keep").
    game_profile_slugs: Vec<String>,
    /// `(exe name, path)` behind `GamesState.running-programs`.
    running_programs: Vec<(String, String)>,
    /// Practice page (docs/practice.md): trace, drill and their clock.
    trace: Trace,
    drill: BrakeDrill,
    practice_clock: Instant,
    /// Unit the trace and drill belong to.
    practice_unit: Option<String>,
    /// Registered system-wide shortcuts (next, previous, pause).
    hotkeys: Option<openpedal_windows::hotkeys::HotkeyListener>,
    /// Action (0 next, 1 previous, 2 pause) of each registered shortcut.
    hotkey_slots: Vec<usize>,
}

/// Messages from the update worker thread.
enum UpdateMsg {
    Checked {
        manual: bool,
        result: Result<CheckResult, String>,
    },
    Progress(u64, u64),
    Downloaded(Result<PathBuf, String>),
}

/// Messages from the installation thread.
enum InstallMsg {
    Step(InstallStep),
    Done(Result<InstallOutcome, String>),
}

/// A driver installation running on a worker thread (download, verify,
/// elevated installer), so the UI stays responsive.
struct InstallJob {
    pkg: DriverPackage,
    rx: std::sync::mpsc::Receiver<InstallMsg>,
}

/// Runs the application until the window closes.
// Start-up is a linear sequence of documented steps; splitting it would
// only move the ordering constraints elsewhere.
#[allow(clippy::too_many_lines)]
pub fn run(opts: &Options, paths: Paths) -> Result<()> {
    let settings = match Settings::load(&paths) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, "settings unreadable; using defaults (file left untouched)");
            Settings {
                read_only: true,
                ..Settings::default()
            }
        }
    };
    let mut registry = DeviceRegistry::with_builtins();
    for e in registry.load_dir(&paths.user_devices_dir()) {
        tracing::warn!(error = %e, "ignoring user device definition");
    }
    let deps = openpedal_windows::deps::detect_system();

    // Recovery before any device is opened (review R05/R22).
    let mut coordinator = if opts.simulate {
        None
    } else {
        make_coordinator(&paths, &deps)
    };
    let mut startup_problems = Vec::new();
    if let Some(c) = coordinator.as_mut() {
        startup_problems = c.reconcile();
    }

    let store = ProfileStore::new(paths.clone());
    let provider = make_provider(paths.clone(), store.clone());
    let hid: Arc<dyn HidBackend> = if opts.simulate {
        Arc::new(SimulatedBackend::new())
    } else {
        Arc::new(HidApiBackend::new()?)
    };
    let engine = Engine::start(
        hid.clone(),
        registry.clone(),
        provider,
        EngineOptions::default(),
    );

    let ui = AppWindow::new()?;
    select_language(settings.language);
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    ui.set_simulated(opts.simulate);
    ui.set_lang_index(match settings.language {
        Language::Auto => 0,
        Language::En => 1,
        Language::Es => 2,
    });
    ui.set_system_dark(system_prefers_dark().unwrap_or(true));
    ui.set_theme_index(viewmodel::theme_index(settings.theme));
    ui.set_start_with_windows(settings.start_with_windows);
    ui.set_start_minimized(settings.start_minimized);
    ui.set_check_updates(settings.check_updates);
    ui.set_update_can_install(can_self_update());
    let hub_model = Rc::new(VecModel::<DeviceCard>::default());
    ui.set_devices(ModelRc::from(hub_model.clone()));
    let editor_axes_model = Rc::new(VecModel::<AxisLive>::default());
    ui.set_editor_axes(ModelRc::from(editor_axes_model.clone()));

    let state = Rc::new(RefCell::new(State {
        ui: ui.as_weak(),
        engine,
        hid,
        registry,
        catalog: PedalCatalog::builtin(),
        pedal_setup: None,
        paths,
        store,
        settings,
        simulated: opts.simulate,
        screenshot: opts.screenshot.is_some(),
        deps,
        worker: Some(VirtualWorker::start(coordinator)),
        activating: BTreeSet::new(),
        cancelled: BTreeSet::new(),
        mix_fallback: BTreeMap::new(),
        busy_label: SharedString::new(),
        selected: None,
        editors: HashMap::new(),
        profile_slugs: Vec::new(),
        drag: None,
        calib: None,
        virtual_active: BTreeSet::new(),
        toast_until: None,
        hub_model,
        editor_axes_model,
        last_hub_paths: Vec::new(),
        tray: None,
        paused: BTreeSet::new(),
        tray_pause_shown: None,
        install: None,
        wizard: None,
        wizard_calibrated: false,
        update_available: None,
        update_job: None,
        games: GameSwitcher::default(),
        games_polled: None,
        games_running: BTreeSet::new(),
        game_profile_slugs: Vec::new(),
        running_programs: Vec::new(),
        trace: Trace::default(),
        drill: BrakeDrill::default(),
        practice_clock: Instant::now(),
        practice_unit: None,
        hotkeys: None,
        hotkey_slots: Vec::new(),
    }));
    if opts.screenshot.is_none() {
        state.borrow_mut().restart_hotkeys();
    } else {
        state.borrow().refresh_hotkeys_ui();
    }
    state.borrow_mut().refresh_games_ui();
    state.borrow().refresh_deps_ui();
    if !startup_problems.is_empty() {
        let msg = startup_problems.join("; ");
        state.borrow_mut().toast(&format!("Recovery: {msg}"), true);
    }

    wire_callbacks(&ui, &state);

    let timer = slint::Timer::default();
    {
        let state = state.clone();
        timer.start(slint::TimerMode::Repeated, TICK, move || {
            if let Ok(mut s) = state.try_borrow_mut() {
                s.tick();
            }
        });
    }

    let _shots = opts.screenshot.clone().map(|dir| {
        let st = state.clone();
        crate::screenshot::start(&ui, dir, move |page, calib| {
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            if page == 0 {
                // The simulator brakes to ~97 %: a target it hits makes a
                // representative Practice image.
                s.drill.set_target(0.95, 0.05);
                s.refresh_practice_results();
            }
            if page == 1
                && let Some(path) = s.engine.telemetry().first().map(|t| t.path.clone())
            {
                s.select_device(path);
            }
            if let Some(ui) = s.ui() {
                ui.set_calib_open(false);
                if calib && let Some(path) = s.selected.clone() {
                    let _ = s
                        .engine
                        .send(&path, SessionCommand::StartCalibration(Vec::new()));
                    s.calib = Some(Calib {
                        path,
                        results: None,
                        advice: Vec::new(),
                    });
                    ui.set_calib_step(0);
                    ui.set_calib_open(true);
                }
            }
        })
    });
    if opts.screenshot.is_none() {
        match Tray::new(&tray_texts(&ui)) {
            Ok(t) => state.borrow_mut().tray = Some(t),
            Err(e) => tracing::warn!(error = %e, "tray icon unavailable"),
        }
    }
    {
        let st = state.clone();
        ui.window().on_close_requested(move || {
            let action = st.try_borrow().map_or(CloseAction::Quit, |s| {
                let in_use = !s.virtual_active.is_empty() || !s.paused.is_empty();
                tray::close_action(in_use, s.tray.is_some())
            });
            if action == CloseAction::Quit {
                let _ = slint::quit_event_loop();
            } else {
                // Explain once why the app did not quit (after this
                // callback returns, so the state is not borrowed).
                let st = st.clone();
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Ok(mut s) = st.try_borrow_mut() {
                        s.show_tray_notice_once();
                    }
                });
            }
            slint::CloseRequestResponse::HideWindow
        });
    }
    if wizard::show_on_start(
        state.borrow().settings.first_run_done,
        opts.screenshot.is_some(),
    ) {
        state.borrow_mut().open_wizard();
    }
    let minimized =
        opts.screenshot.is_none() && (opts.minimized || state.borrow().settings.start_minimized);
    if !tray::start_hidden(minimized, state.borrow().tray.is_some()) {
        ui.show()?;
        if minimized {
            ui.window().set_minimized(true);
        }
    }
    // Not `ui.run()`: the app keeps running while its window is hidden in
    // the tray, and quits explicitly (window close or tray menu).
    slint::run_event_loop_until_quit()?;
    let _ = ui.hide();

    // Shutdown: leave virtual mode cleanly so no pedal stays hidden.
    let mut s = state.borrow_mut();
    let active: Vec<String> = s.virtual_active.iter().cloned().collect();
    for path in active {
        s.deactivate_virtual(&path);
    }
    // Wait for the queued releases: no pedal may stay hidden.
    if let Some(w) = s.worker.take() {
        for done in w.finish() {
            if let virtual_worker::Done::Released {
                error: Some(e),
                path,
            } = done
            {
                tracing::error!(%path, error = %e, "pedal not released at shutdown");
            }
        }
    }
    drop(s);
    let s = Rc::try_unwrap(state).ok().map(RefCell::into_inner);
    if let Some(s) = s {
        s.engine.shutdown();
    }
    Ok(())
}

/// Seconds since the Unix epoch.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Only the MSI-installed copy replaces itself; portable and development
/// builds open the release page instead.
fn can_self_update() -> bool {
    match (std::env::current_exe(), update::installed_exe()) {
        (Ok(exe), Some(installed)) => update::is_installed_copy(&exe, &installed),
        _ => false,
    }
}

/// Translated tray texts from the UI's string table.
fn tray_texts(ui: &AppWindow) -> TrayTexts {
    let s = ui.global::<Strings>();
    TrayTexts {
        tooltip: s.get_tray_tooltip().to_string(),
        open: s.get_tray_open().to_string(),
        profile: s.get_tray_profile().to_string(),
        pause: s.get_tray_pause().to_string(),
        quit: s.get_tray_quit().to_string(),
    }
}

fn select_language(lang: Language) {
    let os = std::env::var("LANG").ok().or_else(sys_locale);
    let code = lang.resolve(os.as_deref()).code();
    if let Err(e) = slint::select_bundled_translation(code) {
        tracing::warn!(?e, code, "translation not available");
    }
}

/// OS UI language from the Windows registry (`HKCU\Control Panel\International`).
fn sys_locale() -> Option<String> {
    reg_query(r"Control Panel\International", "LocaleName")
}

/// Whether Windows apps use the dark theme
/// (`AppsUseLightTheme` = 0 under `...\Themes\Personalize`).
fn system_prefers_dark() -> Option<bool> {
    let v = reg_query(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )?;
    viewmodel::parse_reg_dword(&v).map(|light| light == 0)
}

/// Reads one `HKCU` value with `reg query` (read-only, no unsafe, no extra
/// Windows crates in the app).
fn reg_query(path: &str, name: &str) -> Option<String> {
    let out = std::process::Command::new("reg")
        .args(["query", &format!(r"HKCU\{path}"), "/v", name])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    viewmodel::parse_reg_query(&String::from_utf8_lossy(&out.stdout), name)
}

fn make_coordinator(paths: &Paths, deps: &DependencyStatus) -> Option<Coordinator> {
    let cli = deps.hidhide_cli.clone()?;
    let exe = std::env::current_exe().ok()?;
    let ledger = match HiddenDevicesLedger::load(paths) {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(error = %e, "recovery ledger unreadable; virtual mode disabled");
            return None;
        }
    };
    Some(VirtualOutputCoordinator::new(
        HidHideAdapter {
            hh: HidHide::new(CliRunner::new(cli)),
            exe,
        },
        ledger,
    ))
}

/// Initial configuration of a device whose session starts: its default
/// profile (or the definition defaults) plus device calibrations.
fn make_provider(paths: Paths, store: ProfileStore) -> Arc<dyn ConfigProvider> {
    Arc::new(
        move |def: &DeviceDefinition, info: &HidDeviceInfo| -> BTreeMap<AxisId, AxisConfig> {
            let unit = info.unit_key(&def.id);
            let calibs =
                DeviceCalibrations::load_for_unit(&paths, &def.id, &unit).unwrap_or_default();
            let profile = store
                .default_for(&def.id)
                .ok()
                .flatten()
                .and_then(|slug| store.load(&def.id, &slug).ok())
                .map(|l| l.profile);
            resolve(def, profile.as_ref(), &calibs)
                .or_else(|_| resolve(def, None, &calibs))
                .unwrap_or_default()
        },
    )
}

fn axis_name(ui: &AppWindow, id: AxisId) -> SharedString {
    let s = ui.global::<Strings>();
    match id {
        AxisId::Throttle => s.get_throttle(),
        AxisId::Brake => s.get_brake(),
        AxisId::Clutch => s.get_clutch(),
        AxisId::Custom(n) => s.invoke_custom_axis(i32::from(n)),
    }
}

fn axis_color(id: AxisId) -> slint::Color {
    match id {
        AxisId::Throttle => slint::Color::from_rgb_u8(0x3d, 0xdc, 0x84),
        AxisId::Brake => slint::Color::from_rgb_u8(0xff, 0x5c, 0x6c),
        AxisId::Clutch => slint::Color::from_rgb_u8(0x4e, 0xa8, 0xff),
        AxisId::Custom(_) => slint::Color::from_rgb_u8(0xc0, 0x8b, 0xff),
    }
}

fn status_text(ui: &AppWindow, t: &DeviceTelemetry) -> SharedString {
    let s = ui.global::<Strings>();
    match &t.state {
        SessionState::Running => s.get_running(),
        SessionState::Calibrating => s.get_calibrating(),
        SessionState::Stopped => s.get_stopped(),
        SessionState::Error(e) => s.invoke_error(e.into()),
    }
}

fn backend_text(ui: &AppWindow, kind: BackendKind) -> SharedString {
    let s = ui.global::<Strings>();
    match kind {
        BackendKind::Null => s.get_monitor_only(),
        BackendKind::VirtualDevice | BackendKind::OnDevice => s.get_virtual_active(),
    }
}

fn live_axes(ui: &AppWindow, t: &DeviceTelemetry) -> Vec<AxisLive> {
    t.axes
        .iter()
        .filter_map(|a| {
            let id = a.id?;
            Some(AxisLive {
                name: axis_name(ui, id),
                color: axis_color(id),
                raw: a
                    .raw
                    .map_or_else(|| "—".into(), |r| format!("raw {r}").into()),
                input: a.calibrated,
                curve_input: a.curve_input,
                output: a.output,
                output_text: viewmodel::percent(a.output).into(),
            })
        })
        .collect()
}

fn sync_model<T: Clone + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() == rows.len() {
        for (i, r) in rows.into_iter().enumerate() {
            model.set_row_data(i, r);
        }
    } else {
        model.set_vec(rows);
    }
}

impl State {
    fn ui(&self) -> Option<AppWindow> {
        self.ui.upgrade()
    }

    /// Opens the pedal setup for a device without a definition, or one set
    /// up before (docs/device-support.md).
    fn open_pedal_setup(&mut self, path: &str) {
        let info = self
            .engine
            .unsupported_devices()
            .into_iter()
            .find(|d| d.path == path)
            .or_else(|| self.engine.device_info(path));
        let Some(info) = info else { return };
        match PedalSetup::start(self.hid.as_ref(), &info, &self.catalog) {
            Ok(setup) => {
                if let Some(ui) = self.ui() {
                    let st = ui.global::<PedalSetupState>();
                    st.set_device_name(setup.name.clone().into());
                    st.set_known(setup.known);
                    st.set_error(SharedString::new());
                    st.set_open(true);
                }
                self.pedal_setup = Some(setup);
                if let Some(ui) = self.ui() {
                    self.tick_pedal_setup(&ui);
                }
            }
            Err(e) => {
                let msg = self.ui().map_or_else(
                    || e.to_string(),
                    |ui| {
                        ui.global::<Strings>()
                            .invoke_setup_failed(e.to_string().into())
                            .to_string()
                    },
                );
                self.toast(&msg, true);
            }
        }
    }

    fn tick_pedal_setup(&mut self, ui: &AppWindow) {
        let Some(setup) = self.pedal_setup.as_mut() else {
            return;
        };
        let view = setup.tick();
        push_setup_view(ui, &view);
    }

    fn close_pedal_setup(&mut self) {
        self.pedal_setup = None;
        if let Some(ui) = self.ui() {
            ui.global::<PedalSetupState>().set_open(false);
        }
    }

    /// Writes the learned definition to the user's devices folder and hands
    /// it to the engine, which starts using it at once.
    fn save_pedal_setup(&mut self) {
        let Some(setup) = self.pedal_setup.as_ref() else {
            return;
        };
        let name = setup.name.clone();
        let saved = setup
            .build()
            .map_err(|e| e.to_string())
            .and_then(|(id, text)| {
                let def = DeviceDefinition::from_toml(&text).map_err(|e| e.to_string())?;
                let file = self.paths.user_devices_dir().join(format!("{id}.toml"));
                openpedal_storage::atomic::write_atomic(&file, text.as_bytes())
                    .map_err(|e| e.to_string())?;
                tracing::info!(file = %file.display(), "pedal setup saved");
                Ok(def)
            });
        match saved {
            Ok(def) => {
                self.registry.add(def.clone());
                self.engine.add_definition(def);
                self.close_pedal_setup();
                let msg = self.ui().map_or_else(String::new, |ui| {
                    ui.global::<Strings>()
                        .invoke_pedals_saved(name.into())
                        .to_string()
                });
                self.toast(&msg, false);
            }
            Err(e) => {
                let msg = self.ui().map_or_else(
                    || e.clone(),
                    |ui| {
                        ui.global::<Strings>()
                            .invoke_error(e.clone().into())
                            .to_string()
                    },
                );
                self.toast(&msg, true);
            }
        }
    }

    fn toast(&mut self, msg: &str, error: bool) {
        if let Some(ui) = self.ui() {
            ui.set_toast(msg.into());
            ui.set_toast_error(error);
        }
        if error {
            tracing::warn!(msg, "user-visible error");
        }
        self.toast_until = Some(Instant::now() + TOAST_FOR);
    }

    fn selected_telemetry(&self) -> Option<DeviceTelemetry> {
        let path = self.selected.as_ref()?;
        self.engine
            .telemetry()
            .into_iter()
            .find(|t| &t.path == path)
    }

    fn selected_device_id(&self) -> Option<String> {
        self.selected_telemetry().map(|t| t.device_id)
    }

    /// Physical unit of the selected device: the key of its editor and of
    /// its device-default calibration (review R42).
    fn selected_unit(&self) -> Option<String> {
        self.selected_telemetry().map(|t| t.unit)
    }

    // ---------------- periodic update ----------------

    // ---------------- self-update (ADR-0015) ----------------

    /// Starts a daily check when it is due and enabled.
    fn maybe_auto_check(&mut self) {
        if self.update_job.is_some() || self.simulated {
            return;
        }
        let now = unix_now();
        if update::should_check(
            self.settings.check_updates,
            self.settings.last_update_check,
            now,
        ) {
            self.settings.last_update_check = Some(now);
            self.save_settings();
            self.start_update_check(false);
        }
    }

    /// Checks GitHub for a newer release on a worker thread.
    fn start_update_check(&mut self, manual: bool) {
        if self.update_job.is_some() {
            return;
        }
        let Some(ui) = self.ui() else { return };
        let Some(key) = update::public_key() else {
            ui.set_update_status(ui.global::<Strings>().get_update_not_configured());
            return;
        };
        ui.set_update_status(ui.global::<Strings>().get_update_checking());
        let (tx, rx) = std::sync::mpsc::channel();
        let current = env!("CARGO_PKG_VERSION");
        let spawned = std::thread::Builder::new()
            .name("openpedal-update-check".into())
            .spawn(move || {
                let result = update::check(&HttpsFetcher, current, &key).map_err(|e| e.to_string());
                let _ = tx.send(UpdateMsg::Checked { manual, result });
            });
        if spawned.is_ok() {
            self.update_job = Some(rx);
        }
    }

    /// Installed copy: downloads, verifies and installs the update, then
    /// quits so the helper can replace the files. Other copies: opens the
    /// release page.
    fn start_update_install(&mut self) {
        let Some(m) = self.update_available.clone() else {
            return;
        };
        if !can_self_update() {
            self.open_link(&m.notes_url);
            return;
        }
        if self.update_job.is_some() {
            return;
        }
        let dir = self.paths.local_dir().join("downloads");
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("openpedal-update-download".into())
            .spawn(move || {
                let progress_tx = tx.clone();
                let r = update::download(&m, &dir, &HttpsFetcher, &PowerShell, &mut |d, t| {
                    let _ = progress_tx.send(UpdateMsg::Progress(d, t));
                })
                .map_err(|e| e.to_string());
                let _ = tx.send(UpdateMsg::Downloaded(r));
            });
        if spawned.is_ok() {
            self.update_job = Some(rx);
            if let Some(ui) = self.ui() {
                ui.set_update_busy(true);
                ui.set_update_progress(0.0);
            }
        }
    }

    fn poll_update(&mut self, ui: &AppWindow) {
        let Some(rx) = self.update_job.as_ref() else {
            return;
        };
        let mut finished = None;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                UpdateMsg::Progress(done, total) => {
                    let f = if total == 0 {
                        0.0
                    } else {
                        done as f32 / total as f32
                    };
                    ui.set_update_progress(f.clamp(0.0, 1.0));
                    ui.set_update_status(
                        ui.global::<Strings>()
                            .invoke_update_downloading((f * 100.0).round() as i32),
                    );
                }
                other => finished = Some(other),
            }
        }
        let Some(msg) = finished else { return };
        self.update_job = None;
        let s = ui.global::<Strings>();
        match msg {
            UpdateMsg::Checked { manual, result } => match result {
                Ok(CheckResult::Available(m)) => {
                    let skipped =
                        self.settings.skipped_version.as_deref() == Some(m.version.as_str());
                    let text = s.invoke_update_available(m.version.as_str().into());
                    ui.set_update_status(text.clone());
                    ui.set_update_version(m.version.as_str().into());
                    if manual || !skipped {
                        ui.set_update_available(true);
                        if manual {
                            self.toast(&text, false);
                        }
                    }
                    tracing::info!(version = %m.version, "update available");
                    self.update_available = Some(m);
                }
                Ok(CheckResult::UpToDate) => {
                    let text = s.invoke_update_latest(env!("CARGO_PKG_VERSION").into());
                    ui.set_update_status(text.clone());
                    ui.set_update_available(false);
                    if manual {
                        self.toast(&text, false);
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e, "update check failed");
                    let text = s.invoke_update_failed(e.as_str().into());
                    ui.set_update_status(text.clone());
                    if manual {
                        self.toast(&text, true);
                    }
                }
            },
            UpdateMsg::Downloaded(Ok(msi)) => {
                let launched = update::installed_exe()
                    .ok_or_else(|| "LOCALAPPDATA is not set".to_owned())
                    .and_then(|app| {
                        update::launch_installer(&msi, &app, &self.paths.logs_dir())
                            .map_err(|e| e.to_string())
                    });
                match launched {
                    Ok(()) => {
                        tracing::info!("update helper started; quitting");
                        ui.set_update_status(s.get_update_installing());
                        // Quitting runs the normal shutdown, which leaves
                        // virtual mode so no pedal stays hidden.
                        let _ = slint::quit_event_loop();
                    }
                    Err(e) => {
                        ui.set_update_busy(false);
                        self.toast(&s.invoke_update_failed(e.as_str().into()), true);
                    }
                }
            }
            UpdateMsg::Downloaded(Err(e)) => {
                ui.set_update_busy(false);
                let text = s.invoke_update_failed(e.as_str().into());
                ui.set_update_status(text.clone());
                self.toast(&text, true);
            }
            UpdateMsg::Progress(..) => {}
        }
    }

    fn skip_update(&mut self) {
        if let Some(m) = &self.update_available {
            self.settings.skipped_version = Some(m.version.clone());
            self.save_settings();
        }
        if let Some(ui) = self.ui() {
            ui.set_update_available(false);
        }
    }

    /// "Share with OpenPedal": copies the learned definition and opens the
    /// pre-filled "New pedal" issue form (`docs/device-support.md`).
    fn share_learned_pedals(&mut self, path: &str) {
        let Some(t) = self.engine.telemetry().into_iter().find(|t| t.path == path) else {
            return;
        };
        let Some(info) = self.engine.device_info(path) else {
            return;
        };
        let file = self
            .paths
            .user_devices_dir()
            .join(format!("{}.toml", t.device_id));
        let copied = std::fs::read_to_string(&file)
            .map_err(|e| format!("{}: {e}", file.display()))
            .and_then(|text| {
                arboard::Clipboard::new()
                    .and_then(|mut c| c.set_text(text))
                    .map_err(|e| e.to_string())
            });
        if let Err(e) = copied {
            self.toast(&e, true);
            return;
        }
        let url = crate::promote::issue_url(&t.name, &info, env!("CARGO_PKG_VERSION"));
        self.open_link(&url);
        let msg = self.ui().map_or_else(String::new, |ui| {
            ui.global::<Strings>().get_share_pedals_copied().to_string()
        });
        self.toast(&msg, false);
    }

    fn open_link(&mut self, url: &str) {
        if let Err(e) = openpedal_windows::open_url(url) {
            self.toast(&e.to_string(), true);
        }
    }

    /// Opens the bundled third-party notices, or the copy on GitHub.
    fn open_licenses(&mut self) {
        let local = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.join("THIRD-PARTY-NOTICES.txt")))
            .filter(|p| p.exists());
        match local {
            Some(p) => {
                if let Err(e) = std::process::Command::new("notepad.exe").arg(&p).spawn() {
                    self.toast(&e.to_string(), true);
                }
            }
            None => self.open_link(&format!(
                "{}/blob/main/assets/THIRD-PARTY-NOTICES.txt",
                update::REPOSITORY
            )),
        }
    }

    // ---------------- first-run wizard ----------------

    fn wizard_facts(&self) -> wizard::Facts {
        wizard::Facts {
            device_found: self.hub_model.row_count() > 0,
            drivers_ready: self.simulated || self.deps.virtual_ready(),
            installing: self.install.is_some(),
            calibrating: self.calib.is_some(),
        }
    }

    /// Opens the wizard at its first step.
    fn open_wizard(&mut self) {
        self.wizard = Some(Step::Welcome);
        self.wizard_calibrated = false;
        if let Some(ui) = self.ui() {
            ui.set_wizard_open(true);
            self.refresh_wizard(&ui);
        }
    }

    /// Pushes the wizard state to the UI (called every tick while open).
    fn refresh_wizard(&self, ui: &AppWindow) {
        let Some(step) = self.wizard else { return };
        let f = self.wizard_facts();
        ui.set_wizard_step(step.index());
        ui.set_wizard_can_next(wizard::can_advance(step, f));
        ui.set_wizard_device_found(f.device_found);
        ui.set_wizard_drivers_ready(f.drivers_ready);
        ui.set_wizard_calibrated(self.wizard_calibrated);
        // Show the selected pedal set, or the first one found.
        let card = self
            .selected
            .as_ref()
            .and_then(|p| self.hub_model.iter().find(|c| c.path.as_str() == p))
            .or_else(|| self.hub_model.row_data(0));
        if step == Step::Pedals {
            if let Some(c) = card {
                ui.set_wizard_device_name(c.name.clone());
                ui.set_wizard_axes(c.axes.clone());
            } else {
                ui.set_wizard_axes(ModelRc::default());
            }
        }
    }

    fn wizard_next(&mut self) {
        let Some(step) = self.wizard else { return };
        let f = self.wizard_facts();
        match wizard::next(step, f) {
            Some(n) => {
                if n != step
                    && n == Step::Output
                    && let Some(ui) = self.ui()
                {
                    ui.set_wizard_use_virtual(wizard::default_virtual(f));
                }
                // Leaving the pedals step: edit the pedal set that was found.
                if step == Step::Pedals
                    && self.selected.is_none()
                    && let Some(c) = self.hub_model.row_data(0)
                {
                    self.select_device(c.path.to_string());
                }
                self.wizard = Some(n);
            }
            None => self.finish_wizard(),
        }
        if let Some(ui) = self.ui() {
            self.refresh_wizard(&ui);
        }
    }

    fn wizard_back(&mut self) {
        if let Some(step) = self.wizard {
            self.wizard = Some(wizard::back(step, self.wizard_facts()));
            if let Some(ui) = self.ui() {
                self.refresh_wizard(&ui);
            }
        }
    }

    /// Completes the wizard: applies the output choice and never shows it
    /// again at start-up.
    fn finish_wizard(&mut self) {
        let use_virtual = self.ui().is_some_and(|ui| ui.get_wizard_use_virtual());
        if use_virtual && self.wizard_facts().drivers_ready && !self.simulated {
            if self.selected.is_none()
                && let Some(c) = self.hub_model.row_data(0)
            {
                self.select_device(c.path.to_string());
            }
            if let Some(ui) = self.ui() {
                ui.set_backend_index(1);
            }
            self.set_backend(1);
        }
        self.close_wizard();
    }

    fn close_wizard(&mut self) {
        self.wizard = None;
        if !self.settings.first_run_done {
            self.settings.first_run_done = true;
            self.save_settings();
        }
        if let Some(ui) = self.ui() {
            ui.set_wizard_open(false);
        }
    }

    /// Starts the calibration dialog for the selected pedal set.
    fn start_calibration(&mut self) {
        // A second start (e.g. a key reaching the button behind the dialog)
        // must not replace the running session and lose its measurements
        // (inspection R012).
        if self.calib.is_some() {
            return;
        }
        if self.selected.is_none()
            && let Some(c) = self.hub_model.row_data(0)
        {
            self.select_device(c.path.to_string());
        }
        if let Some(path) = self.selected.clone()
            && self
                .engine
                .send(&path, SessionCommand::StartCalibration(Vec::new()))
                .is_ok()
        {
            self.calib = Some(Calib {
                path,
                results: None,
                advice: Vec::new(),
            });
            if let Some(ui) = self.ui() {
                ui.set_calib_step(0);
                ui.set_calib_rows(ModelRc::default());
                ui.set_calib_can_finish(false);
                ui.set_calib_open(true);
            }
        }
    }

    // ---------------- driver installation ----------------

    /// Asks for consent, then downloads, verifies and runs the official
    /// installer of `pkg` on a worker thread (ADR-0014).
    fn start_install(&mut self, pkg: DriverPackage) {
        if self.install.is_some() {
            return;
        }
        let Some(ui) = self.ui() else { return };
        let size_mb = format!("{:.1}", pkg.size as f64 / 1_000_000.0);
        let question = ui
            .global::<Strings>()
            .invoke_install_consent(
                pkg.name.into(),
                pkg.version.into(),
                size_mb.into(),
                pkg.signer_cn.into(),
            )
            .to_string();
        let yes = rfd::MessageDialog::new()
            .set_title("OpenPedal")
            .set_description(question)
            .set_level(rfd::MessageLevel::Info)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes;
        if !yes {
            return;
        }
        let dir = self.paths.local_dir().join("downloads");
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name(format!("openpedal-install-{}", pkg.name))
            .spawn(move || {
                let step_tx = tx.clone();
                let result = installer::install(&pkg, &dir, &HttpsFetcher, &PowerShell, &mut |s| {
                    let _ = step_tx.send(InstallMsg::Step(s));
                });
                let _ = tx.send(InstallMsg::Done(result.map_err(|e| e.to_string())));
            });
        match spawned {
            Ok(_) => {
                tracing::info!(
                    driver = pkg.name,
                    version = pkg.version,
                    "installing driver"
                );
                self.install = Some(InstallJob { pkg, rx });
                ui.set_install_busy(true);
                ui.set_install_progress(0.0);
                ui.set_install_text(
                    ui.global::<Strings>()
                        .invoke_downloading(pkg.name.into(), 0)
                        .clone(),
                );
            }
            Err(e) => self.toast(&e.to_string(), true),
        }
    }

    /// Applies installation progress; on completion re-detects the drivers.
    fn poll_install(&mut self, ui: &AppWindow) {
        let Some(job) = self.install.as_ref() else {
            return;
        };
        let pkg = job.pkg;
        let mut done = None;
        while let Ok(msg) = job.rx.try_recv() {
            let s = ui.global::<Strings>();
            match msg {
                InstallMsg::Step(InstallStep::Downloading { done, total }) => {
                    let f = if total == 0 {
                        0.0
                    } else {
                        done as f32 / total as f32
                    };
                    ui.set_install_progress(f.clamp(0.0, 1.0));
                    ui.set_install_text(
                        s.invoke_downloading(pkg.name.into(), (f * 100.0).round() as i32),
                    );
                }
                InstallMsg::Step(InstallStep::Verifying) => {
                    ui.set_install_progress(-1.0);
                    ui.set_install_text(s.get_verifying());
                }
                InstallMsg::Step(InstallStep::Installing) => {
                    ui.set_install_progress(-1.0);
                    ui.set_install_text(s.invoke_installing(pkg.name.into()));
                }
                InstallMsg::Done(r) => done = Some(r),
            }
        }
        let Some(result) = done else { return };
        self.install = None;
        ui.set_install_busy(false);
        let s = ui.global::<Strings>();
        match result {
            Ok(outcome) => {
                let restart = outcome == InstallOutcome::RestartRequired;
                tracing::info!(driver = pkg.name, restart, "driver installed");
                let msg = if restart {
                    s.invoke_driver_installed_restart(pkg.name.into())
                } else {
                    s.invoke_driver_installed(pkg.name.into())
                };
                self.toast(&msg, false);
                if restart {
                    rfd::MessageDialog::new()
                        .set_title("OpenPedal")
                        .set_description(msg.to_string())
                        .set_level(rfd::MessageLevel::Info)
                        .show();
                }
            }
            Err(e) => {
                tracing::warn!(driver = pkg.name, error = %e, "driver not installed");
                let msg = s.invoke_install_failed(pkg.name.into(), e.into());
                self.toast(&msg, true);
            }
        }
        self.redetect_deps();
    }

    /// Re-reads which drivers are installed and enables HidHide control.
    fn redetect_deps(&mut self) {
        self.deps = openpedal_windows::deps::detect_system();
        if !self.simulated
            && self.worker.as_ref().is_some_and(|w| !w.has_coordinator())
            && let Some(c) = make_coordinator(&self.paths, &self.deps)
            && let Some(w) = self.worker.as_mut()
        {
            w.send(virtual_worker::Op::SetCoordinator(c));
        }
        self.refresh_deps_ui();
    }

    /// Tray clicks, driver install, updates and the wizard, once per tick.
    fn poll_background(&mut self, ui: &AppWindow) {
        self.handle_tray(ui);
        self.poll_install(ui);
        self.poll_update(ui);
        self.maybe_auto_check();
        self.refresh_wizard(ui);
        self.poll_games();
        self.poll_hotkeys();
        self.poll_virtual(ui);
    }

    /// Applies pending tray menu and icon clicks.
    fn handle_tray(&mut self, ui: &AppWindow) {
        for action in self.tray.as_ref().map(Tray::poll).unwrap_or_default() {
            match action {
                TrayAction::Show => {
                    if let Err(e) = ui.show() {
                        tracing::warn!(error = %e, "window could not be shown");
                    }
                    ui.window().set_minimized(false);
                    // Bring it in front of other windows (Slint has no
                    // stable focus API yet).
                    {
                        use slint::winit_030::WinitWindowAccessor as _;
                        ui.window().with_winit_window(
                            slint::winit_030::winit::window::Window::focus_window,
                        );
                    }
                }
                TrayAction::SelectProfile(i) => self.select_profile(i),
                TrayAction::TogglePause => self.toggle_pause(),
                TrayAction::Quit => {
                    let _ = slint::quit_event_loop();
                }
            }
        }
        let state = tray::pause_menu_state(self.virtual_active.len(), self.paused.len());
        if self.tray_pause_shown != Some(state)
            && let Some(t) = self.tray.as_ref()
        {
            t.set_pause_state(state.0, state.1);
            self.tray_pause_shown = Some(state);
        }
    }

    /// Pauses every virtual output (the pedals become visible to games
    /// again) or resumes the paused ones. The saved backend preference is
    /// not changed.
    fn toggle_pause(&mut self) {
        let key = if self.paused.is_empty() {
            let active: Vec<String> = self.virtual_active.iter().cloned().collect();
            for path in active {
                self.deactivate_virtual(&path);
                self.paused.insert(path);
            }
            "paused"
        } else {
            let paused = std::mem::take(&mut self.paused);
            let present: Vec<(String, String)> = self
                .engine
                .telemetry()
                .into_iter()
                .map(|t| (t.path, t.device_id))
                .collect();
            for path in paused {
                if let Some((_, dev)) = present.iter().find(|(p, _)| *p == path) {
                    let dev = dev.clone();
                    self.activate_virtual(&path, &dev);
                }
            }
            "resumed"
        };
        if let Some(ui) = self.ui() {
            if let Some(sel) = self.selected.as_ref() {
                ui.set_backend_index(i32::from(self.virtual_active.contains(sel)));
            }
            let s = ui.global::<Strings>();
            let msg = if key == "paused" {
                s.get_paused()
            } else {
                s.get_resumed()
            };
            self.toast(&msg, false);
        }
    }

    /// Shows, once per installation, why closing kept the app in the tray.
    fn show_tray_notice_once(&mut self) {
        if self.settings.tray_notice_shown {
            return;
        }
        self.settings.tray_notice_shown = true;
        self.save_settings();
        let text = self
            .ui()
            .map(|ui| ui.global::<Strings>().get_tray_notice().to_string())
            .unwrap_or_default();
        rfd::MessageDialog::new()
            .set_title("OpenPedal")
            .set_description(text)
            .set_level(rfd::MessageLevel::Info)
            .show();
    }

    /// "Other controllers" on the Devices page: devices without a
    /// definition, named from the catalogue when known.
    fn refresh_other_devices(&self, ui: &AppWindow) {
        let others: Vec<OtherDevice> = self
            .engine
            .unsupported_devices()
            .iter()
            .map(|d| {
                let known = self.catalog.find(d);
                OtherDevice {
                    path: d.path.clone().into(),
                    name: known
                        .map_or_else(|| d.display_name(), |k| k.name.clone())
                        .into(),
                    ids: format!("{:04X}:{:04X}", d.vendor_id, d.product_id).into(),
                    known: known.is_some(),
                }
            })
            .collect();
        let current = ui.get_other_devices();
        if current.row_count() != others.len()
            || others
                .iter()
                .enumerate()
                .any(|(i, o)| current.row_data(i).is_none_or(|c| c.path != o.path))
        {
            ui.set_other_devices(ModelRc::new(VecModel::from(others)));
        }
    }

    fn tick(&mut self) {
        while let Ok(ev) = self.engine.events().try_recv() {
            self.on_event(ev);
        }
        let Some(ui) = self.ui() else { return };
        self.poll_background(&ui);
        let all = self.engine.telemetry();
        // Hub
        let cards: Vec<DeviceCard> = all
            .iter()
            .map(|t| DeviceCard {
                path: t.path.clone().into(),
                name: t.name.clone().into(),
                status: status_text(&ui, t),
                healthy: !matches!(t.state, SessionState::Error(_)),
                backend: backend_text(&ui, t.backend),
                placeholder: t.placeholder,
                learned: is_learned_id(&t.device_id),
                axes: ModelRc::new(VecModel::from(live_axes(&ui, t))),
            })
            .collect();
        let paths: Vec<String> = all.iter().map(|t| t.path.clone()).collect();
        if paths == self.last_hub_paths {
            for (i, c) in cards.into_iter().enumerate() {
                self.hub_model.set_row_data(i, c);
            }
        } else {
            self.hub_model.set_vec(cards);
            self.last_hub_paths = paths;
        }
        self.refresh_other_devices(&ui);
        self.tick_pedal_setup(&ui);
        // Selected device
        if self.selected.is_none()
            && let Some(first) = all.first()
        {
            self.select_device(first.path.clone());
        }
        if let Some(t) = self.selected_telemetry() {
            {
                ui.set_has_device(true);
                ui.set_device_status(
                    format!(
                        "{} · {}",
                        status_text(&ui, &t),
                        backend_text(&ui, t.backend)
                    )
                    .into(),
                );
                ui.set_latency_text(viewmodel::latency_ms(t.latency.p99_us).into());
                ui.set_device_placeholder(t.placeholder);
                sync_model(&self.editor_axes_model, live_axes(&ui, &t));
                self.tick_practice(&ui, &t);
                ui.set_backend_index(i32::from(
                    t.backend != BackendKind::Null || self.activating.contains(&t.path),
                ));
                ui.global::<EditorState>()
                    .set_backend_busy(self.activating.contains(&t.path));
                if ui.get_calib_open() && ui.get_calib_step() == 0 {
                    let rows: Vec<CalibRow> = t
                        .calibration
                        .iter()
                        .map(|c| CalibRow {
                            name: axis_name(&ui, c.axis),
                            color: axis_color(c.axis),
                            progress: c.progress,
                            range: c
                                .extremes
                                .map_or_else(String::new, |(a, b)| format!("{a} – {b}"))
                                .into(),
                            ok: c.progress >= 1.0,
                        })
                        .collect();
                    ui.set_calib_can_finish(rows.iter().any(|r| r.ok));
                    ui.set_calib_rows(ModelRc::new(VecModel::from(rows)));
                }
            }
        } else {
            if self.selected.is_some()
                && !all.iter().any(|t| Some(&t.path) == self.selected.as_ref())
            {
                self.selected = None;
            }
            ui.set_has_device(false);
        }
        if let Some(until) = self.toast_until
            && Instant::now() >= until
        {
            ui.set_toast(SharedString::new());
            self.toast_until = None;
        }
    }

    fn on_event(&mut self, ev: EngineEvent) {
        match ev {
            EngineEvent::DeviceArrived { path, device_id } => {
                // The first pedal set becomes the selected one, so the
                // editor and the tray's profile menu work right away.
                if self.selected.is_none() {
                    self.select_device(path.clone());
                }
                // Re-apply unsaved edits after a reconnect.
                let unit = self
                    .engine
                    .device_info(&path)
                    .map_or_else(|| device_id.clone(), |i| i.unit_key(&device_id));
                if let Some(ed) = self.editors.get(&unit) {
                    let _ = self
                        .engine
                        .send(&path, SessionCommand::ApplyConfigs(ed.configs().clone()));
                }
                if self.settings.backend_for(&device_id) == BackendPreference::Virtual
                    && !self.paused.contains(&path)
                {
                    self.activate_virtual(&path, &device_id);
                }
            }
            EngineEvent::DeviceRemoved { path } => {
                if self.virtual_active.contains(&path) {
                    self.deactivate_virtual(&path);
                }
                if self.calib.as_ref().is_some_and(|c| c.path == path)
                    && let Some(ui) = self.ui()
                {
                    ui.set_calib_open(false);
                    self.calib = None;
                }
            }
            EngineEvent::SessionFailed { path, error }
            | EngineEvent::BackendFailed { path, error } => {
                // The session no longer publishes to vJoy (it fell back to
                // monitor-only or stopped): give the pedal back to games
                // and clear ownership, so virtual mode can be re-enabled
                // (review R32).
                if self.virtual_active.contains(&path) {
                    self.deactivate_virtual(&path);
                    if self.selected.as_deref() == Some(path.as_str())
                        && let Some(ui) = self.ui()
                    {
                        ui.set_backend_index(0);
                    }
                }
                let msg = self.ui().map_or_else(
                    || error.clone(),
                    |ui| {
                        ui.global::<Strings>()
                            .invoke_error(error.as_str().into())
                            .to_string()
                    },
                );
                self.toast(&msg, true);
            }
            EngineEvent::ConfigRejected { axis, error, .. } => {
                self.toast(&format!("{axis}: {error}"), true);
            }
            EngineEvent::CalibrationFinished {
                path,
                results,
                noise,
            } => {
                let advice = self.noise_advice(&results, &noise);
                if let Some(c) = self.calib.as_mut()
                    && c.path == path
                {
                    c.results = Some(results.clone());
                    c.advice = advice;
                    if let Some(ui) = self.ui() {
                        let rows: Vec<CalibRow> = results
                            .iter()
                            .map(|(axis, r)| CalibRow {
                                name: axis_name(&ui, *axis),
                                color: axis_color(*axis),
                                progress: if r.is_ok() { 1.0 } else { 0.3 },
                                range: match r {
                                    Ok(c) => format!("{} – {}", c.min, c.max),
                                    Err(e) => e.to_string(),
                                }
                                .into(),
                                ok: r.is_ok(),
                            })
                            .collect();
                        ui.set_calib_rows(ModelRc::new(VecModel::from(rows)));
                        ui.set_calib_step(1);
                        self.show_noise_advice();
                    }
                }
            }
            EngineEvent::BackendChanged { .. } | EngineEvent::EnumerationFailed(_) => {}
        }
    }

    // ---------------- selection & editor ----------------

    fn select_device(&mut self, path: String) {
        self.selected = Some(path);
        let Some(dev) = self.selected_device_id() else {
            return;
        };
        let unit = self.selected_unit().unwrap_or_else(|| dev.clone());
        if !self.editors.contains_key(&unit)
            && let Some(def) = self.registry.get(&dev).cloned()
        {
            let slug = self.store.default_for(&dev).ok().flatten().or_else(|| {
                self.store.list(&dev).ok().and_then(|l| {
                    l.into_iter()
                        .find(|e| e.status == ProfileStatus::Ok)
                        .map(|e| e.slug)
                })
            });
            self.load_editor(&def, slug);
        }
        self.refresh_profiles();
        self.refresh_editor();
        self.refresh_mix_ui();
    }

    /// Shows the extra axes of the selected device.
    fn refresh_mix_ui(&self) {
        let (Some(ui), Some(dev)) = (self.ui(), self.selected_device_id()) else {
            return;
        };
        let mix = self.settings.mix_for(&dev);
        let st = ui.global::<SetupState>();
        st.set_mix_combined(mix.combined);
        st.set_mix_rudder(mix.rudder);
    }

    /// Changes the extra axes of the selected device and, if its virtual
    /// output is on, restarts it so they take effect.
    fn change_mix(&mut self, f: impl FnOnce(&mut openpedal_storage::OutputMix)) {
        let (Some(dev), Some(path)) = (self.selected_device_id(), self.selected.clone()) else {
            return;
        };
        let before = self.settings.mix_for(&dev);
        let mut mix = before;
        f(&mut mix);
        self.settings.set_mix(&dev, mix);
        if self.virtual_active.contains(&path) || self.activating.contains(&path) {
            // Restart the output with the new axes; if they cannot be used
            // (e.g. disabled in vJoy), the previous ones come back.
            self.deactivate_virtual(&path);
            self.mix_fallback.insert(path.clone(), before);
            self.request_activation(&path, &dev, activation::NEW_MIX);
        }
        self.save_settings();
        self.refresh_mix_ui();
    }

    fn load_editor(&mut self, def: &DeviceDefinition, slug: Option<String>) {
        let unit = self.selected_unit().unwrap_or_else(|| def.id.clone());
        self.load_editor_for(&unit, def, slug);
    }

    /// Loads a profile (or a new unsaved one) into the editor of one
    /// physical unit and sends it to the unit's sessions.
    #[allow(clippy::needless_pass_by_value)]
    fn load_editor_for(&mut self, unit: &str, def: &DeviceDefinition, slug: Option<String>) {
        let unit = unit.to_owned();
        let calibs =
            DeviceCalibrations::load_for_unit(&self.paths, &def.id, &unit).unwrap_or_default();
        let loaded = match slug.as_ref().map(|s| self.store.load(&def.id, s)) {
            Some(Ok(l)) => Some(l),
            Some(Err(e)) => {
                // E.g. a profile from a newer version this one cannot read:
                // explain, and keep the active configuration (review R43).
                self.toast(&e.to_string(), true);
                if self.editors.contains_key(&unit) {
                    return;
                }
                None
            }
            None => None,
        };
        let new_name = self.ui().map_or_else(
            || "Default".into(),
            |ui| ui.global::<Strings>().get_new_profile().to_string(),
        );
        let (slug, profile, ro) = match loaded {
            Some(l) => (Some(l.slug), l.profile, l.read_only),
            None => (None, Profile::new(new_name, def.id.clone()), false),
        };
        match DeviceEditor::new(def.clone(), calibs.clone(), slug, profile, ro) {
            Ok(ed) => {
                self.editors.insert(unit.clone(), ed);
            }
            Err(e) => {
                self.toast(&e.to_string(), true);
                let fresh = Profile::new("Default", def.id.clone());
                if let Ok(ed) = DeviceEditor::new(def.clone(), calibs, None, fresh, false) {
                    self.editors.insert(unit.clone(), ed);
                }
            }
        }
        self.push_configs(&unit);
    }

    fn editor_mut(&mut self) -> Option<&mut DeviceEditor> {
        let unit = self.selected_unit()?;
        self.editors.get_mut(&unit)
    }

    fn editor(&self) -> Option<&DeviceEditor> {
        let unit = self.selected_unit()?;
        self.editors.get(&unit)
    }

    fn selected_axis(&self) -> Option<AxisId> {
        let ui = self.ui()?;
        let ed = self.editor()?;
        ed.axes()
            .get(usize::try_from(ui.get_selected_axis()).ok()?)
            .copied()
    }

    /// Sends the edited configuration to the sessions of one physical unit
    /// (every unit of the model when it has no serial).
    fn push_configs(&self, unit: &str) {
        let Some(ed) = self.editors.get(unit) else {
            return;
        };
        for t in self.engine.telemetry().iter().filter(|t| t.unit == unit) {
            let _ = self
                .engine
                .send(&t.path, SessionCommand::ApplyConfigs(ed.configs().clone()));
        }
    }

    fn edit(&mut self, f: impl FnOnce(&mut AxisConfig)) {
        let Some(axis) = self.selected_axis() else {
            return;
        };
        let Some(unit) = self.selected_unit() else {
            return;
        };
        let result = self.editor_mut().map(|ed| ed.edit(axis, f));
        match result {
            Some(Ok(true)) => self.push_configs(&unit),
            Some(Err(e)) => self.toast(&e.to_string(), true),
            _ => {}
        }
        self.refresh_editor();
    }

    fn refresh_editor(&self) {
        let (Some(ui), Some(ed), Some(axis)) = (self.ui(), self.editor(), self.selected_axis())
        else {
            if let Some(ui) = self.ui()
                && self.editor().is_some()
                && ui.get_selected_axis() != 0
            {
                ui.set_selected_axis(0);
            }
            return;
        };
        let Some(cfg) = ed.config(axis) else { return };
        ui.set_device_name(ed.definition().name.clone().into());
        if let Ok(curve) = cfg.curve.compile() {
            ui.set_curve_path(viewmodel::curve_svg_path(&curve, 96).into());
        }
        let pts: Vec<CurvePoint> = cfg
            .curve
            .control_points()
            .unwrap_or_default()
            .iter()
            .map(|p| CurvePoint { x: p[0], y: p[1] })
            .collect();
        ui.set_curve_points(ModelRc::new(VecModel::from(pts)));
        ui.set_curve_kind(viewmodel::curve_kind(&cfg.curve));
        ui.set_preset_index(match &cfg.curve {
            ResponseCurve::Linear => 0,
            ResponseCurve::Preset { name } => Preset::ALL
                .iter()
                .position(|p| p == name)
                .map_or(-1, |i| i as i32),
            _ => -1,
        });
        if let ResponseCurve::Gamma { gamma } = cfg.curve {
            ui.set_gamma(gamma);
        }
        ui.set_dz_lower(cfg.deadzone.lower);
        ui.set_dz_upper(cfg.deadzone.upper);
        ui.set_out_min(cfg.output.min);
        ui.set_out_max(cfg.output.max);
        ui.set_invert(cfg.invert);
        ui.set_smoothing(viewmodel::smoothing_amount(cfg.smoothing));
        ui.global::<EditorState>()
            .set_smoothing_kind(viewmodel::smoothing_kind(cfg.smoothing));
        let rate = ed.definition().capabilities.polling_rate_hz.unwrap_or(500) as f32;
        let lat = cfg.smoothing.estimated_latency_ms(rate);
        ui.set_smoothing_latency(if lat <= 0.0 {
            ui.global::<Strings>().get_off()
        } else {
            format!("+{lat:.1} ms").into()
        });
        ui.set_can_undo(ed.can_undo());
        ui.set_can_redo(ed.can_redo());
        ui.set_dirty(ed.is_dirty());
        ui.set_read_only(ed.is_read_only());
    }

    fn refresh_profiles(&mut self) {
        let Some(ui) = self.ui() else { return };
        let Some(dev) = self.selected_device_id() else {
            return;
        };
        let list = self.store.list(&dev).unwrap_or_default();
        let default = self.store.default_for(&dev).ok().flatten();
        let current = self.editor().and_then(|e| e.slug().map(ToOwned::to_owned));
        let mut names: Vec<SharedString> = list.iter().map(|e| e.name.clone().into()).collect();
        let mut index = list.iter().position(|e| Some(&e.slug) == current.as_ref());
        if current.is_none() {
            let unsaved = self
                .editor()
                .map_or_else(String::new, |e| format!("{} *", e.profile().name));
            names.push(unsaved.into());
            index = Some(names.len() - 1);
        }
        ui.set_profile_names(ModelRc::new(VecModel::from(names)));
        ui.set_profile_index(index.map_or(-1, |i| i as i32));
        let rows: Vec<ProfileRow> = list
            .iter()
            .map(|e| ProfileRow {
                name: e.name.clone().into(),
                is_default: Some(&e.slug) == default.as_ref(),
                read_only: e.status == ProfileStatus::ReadOnly,
                corrupt: matches!(e.status, ProfileStatus::Corrupt(_)),
            })
            .collect();
        ui.set_profiles(ModelRc::new(VecModel::from(rows)));
        if ui.get_profile_selected() >= list.len() as i32 {
            ui.set_profile_selected(-1);
        }
        if let Some(t) = self.tray.as_mut() {
            let names: Vec<String> = list.iter().map(|e| e.name.clone()).collect();
            let current = list.iter().position(|e| Some(&e.slug) == current.as_ref());
            t.set_profiles(&names, current);
        }
        self.profile_slugs = list.into_iter().map(|e| e.slug).collect();
        self.refresh_games_ui();
    }

    fn save(&mut self) {
        let (Some(dev), Some(unit)) = (self.selected_device_id(), self.selected_unit()) else {
            return;
        };
        let Some(ed) = self.editors.get(&unit) else {
            return;
        };
        let mut profile = ed.build_profile();
        let slug = ed.slug().map(ToOwned::to_owned);
        let result = match slug {
            Some(s) => self.store.save(&s, &mut profile).map(|()| s),
            None => self.store.create(&profile).inspect(|s| {
                if self.store.default_for(&dev).ok().flatten().is_none() {
                    let _ = self.store.set_default(&dev, Some(s));
                }
            }),
        };
        match result {
            Ok(slug) => {
                if let Some(ed) = self.editors.get_mut(&unit) {
                    ed.mark_saved(slug, profile);
                }
                let msg = self.ui().map_or_else(String::new, |ui| {
                    ui.global::<Strings>().get_saved().to_string()
                });
                self.toast(&msg, false);
            }
            Err(e) => self.toast(&e.to_string(), true),
        }
        self.refresh_profiles();
        self.refresh_editor();
    }

    fn select_profile(&mut self, index: usize) {
        let Some(dev) = self.selected_device_id() else {
            return;
        };
        let Some(slug) = self.profile_slugs.get(index).cloned() else {
            return;
        };
        let Some(def) = self.registry.get(&dev).cloned() else {
            return;
        };
        if self.editor().is_some_and(DeviceEditor::is_dirty) {
            let msg = self.ui().map_or_else(String::new, |ui| {
                ui.global::<Strings>().get_unsaved_discarded().to_string()
            });
            self.toast(&msg, false);
        }
        self.load_editor(&def, Some(slug));
        self.refresh_profiles();
        self.refresh_editor();
    }

    // ---------------- curve editing ----------------

    fn current_points(&self) -> Option<Vec<[f32; 2]>> {
        let axis = self.selected_axis()?;
        let cfg = self.editor()?.config(axis)?;
        match cfg.curve {
            ResponseCurve::Gamma { .. } => None,
            ref c => c.control_points(),
        }
    }

    fn set_points(&mut self, pts: Vec<[f32; 2]>) {
        self.edit(|c| c.curve = curve_edit::curve_from_points(pts));
    }

    // ---------------- noise check (docs/signal-pipeline.md) ----------------

    /// Settings suggested for each measured axis of the selected unit.
    fn noise_advice(
        &self,
        results: &[(AxisId, Result<Calibration, CalibrationError>)],
        noise: &[(AxisId, noise::NoiseReport)],
    ) -> Vec<(AxisId, noise::Recommendation)> {
        let Some(ed) = self.editor() else {
            return Vec::new();
        };
        results
            .iter()
            .filter_map(|(axis, r)| {
                let cal = r.as_ref().ok()?;
                let report = noise.iter().find(|(a, _)| a == axis)?.1;
                let current = ed.config(*axis)?;
                Some((*axis, noise::recommend(&report, cal.max - cal.min, current)))
            })
            .collect()
    }

    /// Shows the noise check in the calibration dialog.
    fn show_noise_advice(&self) {
        let (Some(ui), Some(c)) = (self.ui(), self.calib.as_ref()) else {
            return;
        };
        let s = ui.global::<Strings>();
        let pct = |v: f32| format!("{:.1}", v * 100.0);
        let mut lines: Vec<SharedString> = Vec::new();
        for (axis, rec) in &c.advice {
            if rec.is_empty() {
                continue;
            }
            let name = axis_name(&ui, *axis);
            let mut line = match rec.smoothing {
                Some(openpedal_core::Smoothing::Median3) => s.invoke_noise_spikes(name).to_string(),
                _ => s
                    .invoke_noise_jitter(name, pct(rec.jitter_fraction).into())
                    .to_string(),
            };
            if let Some(dz) = rec.deadzone_lower {
                line.push(' ');
                line.push_str(&s.invoke_noise_deadzone(pct(dz).into()));
            }
            match rec.smoothing {
                Some(openpedal_core::Smoothing::Median3) => {
                    line.push(' ');
                    line.push_str(&s.get_noise_median());
                }
                Some(_) => {
                    line.push(' ');
                    line.push_str(&s.get_noise_one_euro());
                }
                None => {}
            }
            lines.push(line.into());
        }
        let can_apply = !lines.is_empty();
        if lines.is_empty() && !c.advice.is_empty() {
            lines.push(s.get_noise_clean());
        }
        let st = ui.global::<CalibState>();
        st.set_advice(ModelRc::new(VecModel::from(lines)));
        st.set_can_apply_advice(can_apply);
    }

    /// Applies the noise check's suggestions to the selected unit's editor.
    fn apply_noise_advice(&mut self) {
        let Some(unit) = self.selected_unit() else {
            return;
        };
        let advice = self
            .calib
            .as_mut()
            .map(|c| std::mem::take(&mut c.advice))
            .unwrap_or_default();
        let mut errors = Vec::new();
        if let Some(ed) = self.editors.get_mut(&unit) {
            for (axis, rec) in &advice {
                if rec.is_empty() {
                    continue;
                }
                let r = ed.edit(*axis, |c| {
                    if let Some(dz) = rec.deadzone_lower {
                        c.deadzone.lower = dz;
                    }
                    if let Some(s) = rec.smoothing {
                        c.smoothing = s;
                    }
                });
                if let Err(e) = r {
                    errors.push(format!("{axis}: {e}"));
                }
            }
        }
        self.push_configs(&unit);
        self.refresh_editor();
        if let Some(ui) = self.ui() {
            ui.global::<CalibState>().set_can_apply_advice(false);
        }
        if errors.is_empty() {
            let msg = self.ui().map_or_else(String::new, |ui| {
                ui.global::<Strings>().get_noise_applied().to_string()
            });
            self.toast(&msg, false);
        } else {
            self.toast(&errors.join("; "), true);
        }
    }

    // ---------------- calibration ----------------

    /// Persists the wizard's results where the user chose, and reports
    /// success only once they are on disk (review R39). On failure the
    /// wizard stays open with its results, so the user can retry.
    fn save_calibration(&mut self, to_profile: bool) {
        let Some(c) = self.calib.take() else { return };
        let results = c.results.clone().unwrap_or_default();
        let Some(unit) = self.selected_unit() else {
            return;
        };
        let measured: Vec<(AxisId, Calibration)> = results
            .iter()
            .filter_map(|(a, r)| r.as_ref().ok().map(|cal| (*a, *cal)))
            .collect();
        let close = |s: &mut Self| {
            if let Some(ui) = s.ui() {
                ui.set_calib_open(false);
            }
        };
        if measured.is_empty() {
            close(self);
            let msg = self
                .ui()
                .map(|ui| ui.global::<Strings>().get_calib_failed())
                .unwrap_or_default();
            self.toast(&msg, true);
            return;
        }
        let saved = if to_profile {
            if let Some(ed) = self.editors.get_mut(&unit) {
                for (axis, cal) in &measured {
                    ed.pin_calibration(*axis, *cal);
                }
            }
            self.save();
            self.editors.get(&unit).is_some_and(|ed| !ed.is_dirty())
        } else {
            let mut dc = self
                .editors
                .get(&unit)
                .map(|ed| ed.device_calibrations().clone())
                .unwrap_or_default();
            for (axis, cal) in &measured {
                dc.axes.insert(*axis, *cal);
            }
            // Saved under the unit key: other units of the model keep theirs.
            match dc.save(&self.paths, &unit) {
                Ok(()) => {
                    if let Some(ed) = self.editors.get_mut(&unit) {
                        for (axis, cal) in &measured {
                            ed.set_device_calibration(*axis, *cal);
                        }
                    }
                    true
                }
                Err(e) => {
                    self.toast(&e.to_string(), true);
                    false
                }
            }
        };
        self.push_configs(&unit);
        if saved {
            self.wizard_calibrated |= self.wizard.is_some();
            close(self);
            let msg = self
                .ui()
                .map(|ui| ui.global::<Strings>().get_calib_saved())
                .unwrap_or_default();
            self.toast(&msg, false);
        } else {
            self.calib = Some(c);
        }
        self.refresh_editor();
    }

    // ---------------- virtual output ----------------

    /// Turns the virtual output on for a device (in the background; the
    /// result arrives in [`poll_virtual`](Self::poll_virtual)).
    fn activate_virtual(&mut self, path: &str, device_id: &str) {
        self.request_activation(path, device_id, activation::PLAIN);
    }

    fn request_activation(&mut self, path: &str, device_id: &str, tag: u32) {
        let refuse = |s: &mut Self, msg: SharedString| {
            s.toast(&msg, true);
            if let Some(ui) = s.ui() {
                ui.set_backend_index(0);
            }
        };
        // The simulator does not own the hardware mutex, so it must not
        // touch the real virtual device (review R38).
        if self.simulated {
            let msg = self
                .ui()
                .map(|ui| ui.global::<Strings>().get_sim_no_virtual())
                .unwrap_or_default();
            return refuse(self, msg);
        }
        // One vJoy device: one pedal set at a time (review R33).
        if self
            .virtual_active
            .iter()
            .chain(self.activating.iter())
            .any(|p| p != path)
        {
            let msg = self
                .ui()
                .map(|ui| ui.global::<Strings>().get_one_virtual())
                .unwrap_or_default();
            return refuse(self, msg);
        }
        if self.activating.contains(path) && !self.cancelled.contains(path) {
            return;
        }
        let axes: Vec<AxisId> = self
            .registry
            .get(device_id)
            .map(|d| d.axes.iter().map(|a| a.id).collect())
            .unwrap_or_default();
        let mix = self.settings.mix_for(device_id);
        let backend = VJoyBackend::with_dll(
            VJOY_DEVICE,
            AxisMapping::default(),
            self.deps.vjoy_dll.clone(),
        )
        .with_mix(AxisMix {
            combined: mix.combined,
            rudder: mix.rudder,
        });
        self.cancelled.remove(path);
        self.activating.insert(path.to_owned());
        self.busy_label = self
            .ui()
            .map(|ui| ui.global::<Strings>().get_busy_activating())
            .unwrap_or_default();
        if let Some(w) = self.worker.as_mut() {
            w.send(virtual_worker::Op::Activate {
                path: path.to_owned(),
                device_id: device_id.to_owned(),
                instance: instance_id_from_path(path),
                layout: OutputLayout { axes },
                backend: Box::new(backend),
                tag,
            });
        }
    }

    /// Gives a device back to games: its session stops publishing at once,
    /// and HidHide unhides it in the background.
    fn deactivate_virtual(&mut self, path: &str) {
        let _ = self.engine.send(
            path,
            SessionCommand::SetBackend {
                backend: Box::new(NullBackend),
                already_open: false,
            },
        );
        if self.activating.contains(path) {
            // Still being turned on: undo it when it finishes.
            self.cancelled.insert(path.to_owned());
        }
        if self.virtual_active.remove(path) {
            self.busy_label = self
                .ui()
                .map(|ui| ui.global::<Strings>().get_busy_releasing())
                .unwrap_or_default();
            if let Some(w) = self.worker.as_mut() {
                w.send(virtual_worker::Op::Release {
                    path: path.to_owned(),
                    instance: instance_id_from_path(path),
                });
            }
        }
    }

    /// Applies what the virtual output worker finished, and shows its
    /// activity.
    fn poll_virtual(&mut self, ui: &AppWindow) {
        let done = self
            .worker
            .as_mut()
            .map(VirtualWorker::poll)
            .unwrap_or_default();
        for d in done {
            match d {
                virtual_worker::Done::Activated {
                    path,
                    device_id,
                    result,
                    tag,
                } => self.activation_done(&path, &device_id, result, tag),
                virtual_worker::Done::Released { error, .. } => {
                    if let Some(e) = error {
                        self.toast(&e, true);
                    }
                }
                virtual_worker::Done::UnhiddenAll { problems } => {
                    if problems.is_empty() {
                        let msg = ui.global::<Strings>().get_unhidden().to_string();
                        self.toast(&msg, false);
                    } else {
                        self.toast(&problems.join("; "), true);
                    }
                }
            }
        }
        let pending = self.worker.as_ref().map_or(0, VirtualWorker::pending);
        let busy = if pending > 0 {
            self.busy_label.clone()
        } else {
            SharedString::new()
        };
        if ui.get_busy() != busy {
            ui.set_busy(busy);
        }
    }

    fn activation_done(
        &mut self,
        path: &str,
        device_id: &str,
        result: Result<Box<dyn openpedal_output::OutputBackend>, ActivateError>,
        tag: u32,
    ) {
        self.activating.remove(path);
        let cancelled = self.cancelled.remove(path);
        let fallback = self.mix_fallback.remove(path);
        let release = |s: &mut Self| {
            if let Some(w) = s.worker.as_mut() {
                w.send(virtual_worker::Op::Release {
                    path: path.to_owned(),
                    instance: instance_id_from_path(path),
                });
            }
        };
        let error = match result {
            Ok(backend) if cancelled => {
                // The user switched back meanwhile: undo it.
                drop(backend);
                release(self);
                return;
            }
            Ok(backend) => {
                let sent = self.engine.send(
                    path,
                    SessionCommand::SetBackend {
                        backend,
                        already_open: true,
                    },
                );
                match sent {
                    Ok(()) => {
                        self.virtual_active.insert(path.to_owned());
                        if tag == activation::SAVE_PREFERENCE {
                            self.settings
                                .backends
                                .insert(device_id.to_owned(), BackendPreference::Virtual);
                            self.save_settings();
                            let msg = self.ui().map_or_else(String::new, |ui| {
                                ui.global::<Strings>().get_virtual_on().to_string()
                            });
                            self.toast(&msg, false);
                        }
                        return;
                    }
                    // The session is gone and dropped the backend: undo
                    // the hiding so the pedal is not orphaned (R32).
                    Err(e) => {
                        release(self);
                        e.to_string()
                    }
                }
            }
            Err(_) if cancelled => return,
            Err(ActivateError::NeedsSetup) => self.ui().map_or_else(String::new, |ui| {
                ui.global::<Strings>().get_needs_setup().to_string()
            }),
            Err(ActivateError::NotHideable) => format!("cannot hide device {path}"),
            Err(ActivateError::Failed(e)) => e,
        };
        self.toast(&error, true);
        if self.selected.as_deref() == Some(path)
            && let Some(ui) = self.ui()
        {
            ui.set_backend_index(0);
        }
        if tag == activation::NEW_MIX
            && let Some(before) = fallback
        {
            // Keep the pedals working with the previous extra axes.
            self.settings.set_mix(device_id, before);
            self.save_settings();
            self.refresh_mix_ui();
            self.request_activation(path, device_id, activation::PLAIN);
        }
    }

    fn set_backend(&mut self, index: i32) {
        let Some(path) = self.selected.clone() else {
            return;
        };
        let Some(dev) = self.selected_device_id() else {
            return;
        };
        // An explicit choice in the editor ends a tray pause for this device.
        self.paused.remove(&path);
        if index == 1 {
            if !self.simulated && !self.deps.virtual_ready() {
                let msg = self.ui().map_or_else(String::new, |ui| {
                    ui.global::<Strings>().get_needs_setup().to_string()
                });
                self.toast(&msg, true);
                if let Some(ui) = self.ui() {
                    ui.set_backend_index(0);
                }
                return;
            }
            if !self.virtual_active.contains(&path) {
                // The preference is saved once the output is really on.
                self.request_activation(&path, &dev, activation::SAVE_PREFERENCE);
            }
        } else {
            self.deactivate_virtual(&path);
            self.settings
                .backends
                .insert(dev, BackendPreference::MonitorOnly);
            self.save_settings();
        }
    }

    // ---------------- practice (docs/practice.md) ----------------

    /// Feeds the trace and the brake drill with the selected device, and
    /// redraws the Practice page while it is shown.
    fn tick_practice(&mut self, ui: &AppWindow, t: &DeviceTelemetry) {
        let output = |id: AxisId| t.axes.iter().find(|a| a.id == Some(id)).map(|a| a.output);
        let brake = output(AxisId::Brake);
        let throttle = output(AxisId::Throttle).unwrap_or(0.0);
        let p = ui.global::<PracticeState>();
        p.set_has_brake(brake.is_some());
        let Some(brake) = brake else { return };
        if self.practice_unit.as_deref() != Some(t.unit.as_str()) {
            self.practice_unit = Some(t.unit.clone());
            self.trace.clear();
            self.drill.reset();
            self.refresh_practice_results();
        }
        let now = self.practice_clock.elapsed().as_secs_f32();
        self.trace.push(now, throttle, brake);
        if self.drill.update(now, brake).is_some() {
            self.refresh_practice_results();
        }
        if ui.get_page() == 6 {
            let width = 100.0 * p.get_chart_aspect();
            p.set_throttle_path(self.trace.path(now, false, width).into());
            p.set_brake_path(self.trace.path(now, true, width).into());
            p.set_brake(brake);
            p.set_throttle(throttle);
            p.set_pressing(self.drill.pressing());
            p.set_throttle_color(axis_color(AxisId::Throttle));
            p.set_brake_color(axis_color(AxisId::Brake));
        }
    }

    /// Pushes the last press, recent presses and statistics.
    fn refresh_practice_results(&self) {
        let Some(ui) = self.ui() else { return };
        let p = ui.global::<PracticeState>();
        let seconds = |s: Option<f32>| s.map_or_else(|| "—".to_owned(), |s| format!("{s:.2} s"));
        let last = self.drill.attempts().last().copied();
        p.set_has_last(last.is_some());
        if let Some(a) = last {
            p.set_last_hit(a.hit);
            p.set_last_peak(viewmodel::percent(a.peak).into());
            p.set_last_error(practice::signed_points(a.error).into());
            p.set_last_time(seconds(a.time_to_band).into());
        }
        let bars: Vec<AttemptBar> = self
            .drill
            .attempts()
            .map(|a| AttemptBar {
                peak: a.peak,
                hit: a.hit,
            })
            .collect();
        p.set_attempts(ModelRc::new(VecModel::from(bars)));
        let st = self.drill.stats();
        p.set_stat_count(i32::try_from(st.count).unwrap_or(i32::MAX));
        p.set_stat_hits(i32::try_from(st.hits).unwrap_or(i32::MAX));
        let points = |v: f32| {
            if st.count == 0 {
                "—".to_owned()
            } else {
                format!("{:.1}", v * 100.0)
            }
        };
        p.set_stat_error(points(st.mean_abs_error).into());
        p.set_stat_consistency(points(st.consistency).into());
        p.set_stat_time(seconds(st.mean_time_to_band).into());
        p.set_target(self.drill.target());
        p.set_tolerance(self.drill.tolerance());
    }

    // ---------------- keyboard shortcuts ----------------

    /// Shows the shortcut settings on the Settings page.
    fn refresh_hotkeys_ui(&self) {
        let Some(ui) = self.ui() else { return };
        let p = ui.global::<PrefsState>();
        let h = &self.settings.hotkeys;
        p.set_hotkeys_enabled(h.enabled);
        p.set_hotkeys_next(h.next_profile.as_str().into());
        p.set_hotkeys_previous(h.previous_profile.as_str().into());
        p.set_hotkeys_pause(h.pause.as_str().into());
    }

    /// (Re)registers the shortcuts from the settings; reports the ones that
    /// are invalid or taken by another program.
    fn restart_hotkeys(&mut self) {
        use openpedal_windows::hotkeys::{HotkeyListener, parse};
        self.hotkeys = None; // unregisters the previous ones
        self.refresh_hotkeys_ui();
        let h = self.settings.hotkeys.clone();
        if !h.enabled {
            return;
        }
        let specs = [&h.next_profile, &h.previous_profile, &h.pause];
        let mut keys = Vec::new();
        let mut slots = Vec::new();
        let mut bad: Vec<String> = Vec::new();
        for (i, spec) in specs.iter().enumerate() {
            match parse(spec) {
                Ok(k) => {
                    keys.push(k);
                    slots.push(i);
                }
                Err(e) => bad.push(e),
            }
        }
        match HotkeyListener::start(&keys) {
            Ok(l) => {
                bad.extend(l.failed().iter().map(|&i| specs[slots[i]].clone()));
                // Presses report indexes in `keys`; map them back to actions.
                self.hotkey_slots = slots;
                self.hotkeys = Some(l);
            }
            Err(e) => bad.push(e.to_string()),
        }
        if !bad.is_empty() {
            let msg = self.ui().map_or_else(String::new, |ui| {
                ui.global::<Strings>()
                    .invoke_hotkey_taken(bad.join(", ").into())
                    .to_string()
            });
            self.toast(&msg, true);
        }
    }

    /// Runs the actions of the shortcuts pressed since the last tick.
    fn poll_hotkeys(&mut self) {
        let presses = self
            .hotkeys
            .as_ref()
            .map(openpedal_windows::hotkeys::HotkeyListener::poll)
            .unwrap_or_default();
        for i in presses {
            match self.hotkey_slots.get(i) {
                Some(0) => self.cycle_profile(1),
                Some(1) => self.cycle_profile(-1),
                Some(2) => self.toggle_pause(),
                _ => {}
            }
        }
    }

    /// Switches the selected pedal set to the next (`1`) or previous (`-1`)
    /// profile. Never discards unsaved changes.
    fn cycle_profile(&mut self, step: isize) {
        let n = self.profile_slugs.len();
        if n == 0 {
            return;
        }
        if self.editor().is_some_and(DeviceEditor::is_dirty) {
            let msg = self.ui().map_or_else(String::new, |ui| {
                ui.global::<Strings>().get_hotkey_unsaved().to_string()
            });
            self.toast(&msg, true);
            return;
        }
        let current = self
            .editor()
            .and_then(DeviceEditor::slug)
            .and_then(|s| self.profile_slugs.iter().position(|x| x == s));
        self.select_profile(viewmodel::cycle_index(current, n, step));
        let name = self
            .editor()
            .map(|e| e.profile().name.clone())
            .unwrap_or_default();
        let msg = self.ui().map_or_else(String::new, |ui| {
            ui.global::<Strings>()
                .invoke_hotkey_profile(name.into())
                .to_string()
        });
        self.toast(&msg, false);
    }

    // ---------------- per-game profiles (docs/game-profiles.md) ----------------

    /// Connected units as the game switcher sees them (one per unit).
    fn unit_views(&self) -> Vec<UnitView> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for t in self.engine.telemetry() {
            if t.placeholder || !seen.insert(t.unit.clone()) {
                continue;
            }
            let (current, dirty) = match self.editors.get(&t.unit) {
                Some(ed) => (ed.slug().map(ToOwned::to_owned), ed.is_dirty()),
                // No editor yet: the session runs the device's default.
                None => (self.store.default_for(&t.device_id).ok().flatten(), false),
            };
            out.push(UnitView {
                unit: t.unit,
                device: t.device_id,
                current,
                dirty,
            });
        }
        out
    }

    /// Checks the running programs every [`GAME_POLL`] and switches
    /// profiles when a configured game starts or stops.
    fn poll_games(&mut self) {
        if self.games_polled.is_some_and(|t| t.elapsed() < GAME_POLL) {
            return;
        }
        self.games_polled = Some(Instant::now());
        let running = if self.settings.games.is_empty() {
            BTreeSet::new()
        } else {
            match openpedal_windows::processes::running_exe_names() {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!(error = %e, "cannot list running programs");
                    return;
                }
            }
        };
        let before = self.games.active_game().map(ToOwned::to_owned);
        let units = self.unit_views();
        let actions = self.games.poll(
            &self.settings.games,
            self.settings.auto_switch,
            &running,
            &units,
        );
        let mut message: Option<(String, bool)> = None;
        for action in actions {
            if let Some(m) = self.run_game_action(action) {
                message = Some(m);
            }
        }
        let changed = before.as_deref() != self.games.active_game()
            || self.settings.games.iter().any(|g| {
                let k = exe_key(&g.exe);
                running.contains(&k) != self.games_running.contains(&k)
            });
        self.games_running = running;
        if changed {
            self.refresh_games_ui();
        }
        if let Some((msg, error)) = message {
            self.toast(&msg, error);
        }
    }

    /// Makes one profile change; returns the message to show.
    fn run_game_action(&mut self, action: games::Action) -> Option<(String, bool)> {
        match action {
            games::Action::Apply {
                unit,
                device,
                slug,
                game,
            } => {
                let profile = self.load_unit_profile(&unit, &device, Some(slug))?;
                tracing::info!(%game, %unit, %profile, "game profile applied");
                let ui = self.ui()?;
                let msg = ui
                    .global::<Strings>()
                    .invoke_game_applied(game.into(), profile.into());
                Some((msg.to_string(), false))
            }
            games::Action::Restore { unit, device, slug } => {
                let slug = slug.or_else(|| self.store.default_for(&device).ok().flatten());
                let profile = self.load_unit_profile(&unit, &device, slug)?;
                tracing::info!(%unit, %profile, "profile restored after the game");
                let ui = self.ui()?;
                let msg = ui.global::<Strings>().invoke_game_restored(profile.into());
                Some((msg.to_string(), false))
            }
            games::Action::Blocked { game, .. } => {
                let ui = self.ui()?;
                let msg = ui.global::<Strings>().invoke_game_blocked(game.into());
                Some((msg.to_string(), true))
            }
        }
    }

    /// Loads a profile on a unit (selected or not) and refreshes the
    /// views. Returns the name of the profile now in use.
    fn load_unit_profile(
        &mut self,
        unit: &str,
        device: &str,
        slug: Option<String>,
    ) -> Option<String> {
        let def = self.registry.get(device).cloned()?;
        self.load_editor_for(unit, &def, slug);
        self.refresh_profiles();
        self.refresh_editor();
        self.editors.get(unit).map(|e| e.profile().name.clone())
    }

    /// Pushes the game list, profile choices and status to the Games page.
    fn refresh_games_ui(&mut self) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<GamesState>();
        let strings = ui.global::<Strings>();
        let dev = self.selected_device_id();
        let list = dev
            .as_ref()
            .and_then(|d| self.store.list(d).ok())
            .unwrap_or_default();
        let mut choices: Vec<SharedString> = vec![strings.get_keep_current()];
        choices.extend(list.iter().map(|e| SharedString::from(e.name.as_str())));
        self.game_profile_slugs = list.into_iter().map(|e| e.slug).collect();
        let active = self.games.active_game();
        let first_running = self
            .settings
            .games
            .iter()
            .position(|r| self.games_running.contains(&exe_key(&r.exe)));
        let rows: Vec<GameRow> = self
            .settings
            .games
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let profile_index = dev
                    .as_ref()
                    .and_then(|d| r.profiles.get(d))
                    .and_then(|slug| self.game_profile_slugs.iter().position(|s| s == slug))
                    .and_then(|p| i32::try_from(p + 1).ok())
                    .unwrap_or(0);
                GameRow {
                    name: r.name.clone().into(),
                    exe: r.exe.clone().into(),
                    profile_index,
                    running: self.games_running.contains(&exe_key(&r.exe)),
                    active: active.is_some() && first_running == Some(i),
                }
            })
            .collect();
        g.set_profile_choices(ModelRc::new(VecModel::from(choices)));
        g.set_games(ModelRc::new(VecModel::from(rows)));
        let (status, on) = match active {
            Some(name) => (strings.invoke_game_running(name.into()), true),
            None if !self.settings.auto_switch => (strings.get_games_off(), false),
            None => (strings.get_games_idle(), false),
        };
        g.set_status(status);
        g.set_status_active(on);
        g.set_auto_switch(self.settings.auto_switch);
    }

    /// Lists the running programs for the "Add a game" picker.
    fn refresh_running_programs(&mut self) {
        if self.screenshot {
            return;
        }
        self.running_programs = openpedal_windows::processes::running_programs()
            .inspect_err(|e| tracing::warn!(error = %e, "cannot list running programs"))
            .unwrap_or_default();
        if let Some(ui) = self.ui() {
            let names: Vec<SharedString> = self
                .running_programs
                .iter()
                .map(|(name, path)| {
                    // The file name as written on disk ("AC2-Win64-Shipping.exe").
                    let shown = std::path::Path::new(path)
                        .file_name()
                        .map_or_else(|| name.clone(), |f| f.to_string_lossy().into_owned());
                    SharedString::from(shown)
                })
                .collect();
            ui.global::<GamesState>()
                .set_running_programs(ModelRc::new(VecModel::from(names)));
        }
    }

    /// Adds a game by executable path or name.
    fn add_game(&mut self, path: &str) {
        let rule = GameRule::for_exe(path);
        if rule.exe.is_empty() {
            return;
        }
        if let Some(i) = self.settings.game_index(&rule.exe) {
            let msg = self.ui().map_or_else(String::new, |ui| {
                ui.global::<Strings>()
                    .invoke_game_exists(self.settings.games[i].name.as_str().into())
                    .to_string()
            });
            self.toast(&msg, false);
            return;
        }
        self.settings.games.push(rule);
        self.games_changed();
    }

    /// Saves the game list and re-evaluates it at once.
    fn games_changed(&mut self) {
        self.save_settings();
        self.games_polled = None;
        self.poll_games();
        self.refresh_games_ui();
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save(&self.paths) {
            self.toast(&e.to_string(), true);
        }
    }

    fn refresh_deps_ui(&self) {
        let Some(ui) = self.ui() else { return };
        let s = ui.global::<Strings>();
        let text = |d: &DepState| match d {
            DepState::Installed { version } => format!(
                "{} {}",
                s.get_installed(),
                version.clone().unwrap_or_default()
            ),
            DepState::Missing => s.get_missing().to_string(),
        };
        ui.set_vjoy_status(text(&self.deps.vjoy).trim().into());
        ui.set_hidhide_status(text(&self.deps.hidhide).trim().into());
        ui.set_vjoy_ok(matches!(self.deps.vjoy, DepState::Installed { .. }));
        ui.set_hidhide_ok(
            matches!(self.deps.hidhide, DepState::Installed { .. })
                && self.deps.hidhide_cli.is_some(),
        );
    }

    fn unhide_all(&mut self) {
        let Some(worker) = self.worker.as_mut() else {
            return;
        };
        if !worker.has_coordinator() {
            let msg = self.ui().map_or_else(String::new, |ui| {
                ui.global::<Strings>().get_needs_setup().to_string()
            });
            self.toast(&msg, true);
            return;
        }
        let candidates: Vec<String> = self
            .engine
            .telemetry()
            .iter()
            .filter_map(|t| instance_id_from_path(&t.path))
            .collect();
        let defs = self.registry.definitions().to_vec();
        let supported = move |id: &str| {
            openpedal_windows::hidhide::vid_pid_from_instance_id(id).is_some_and(|(v, p)| {
                defs.iter()
                    .any(|d| d.matches.iter().any(|m| m.vid == v && m.pid == p))
            })
        };
        // Sessions stop publishing at once; HidHide runs on the worker.
        self.virtual_active.clear();
        self.cancelled.extend(self.activating.iter().cloned());
        for t in self.engine.telemetry() {
            let _ = self.engine.send(
                &t.path,
                SessionCommand::SetBackend {
                    backend: Box::new(NullBackend),
                    already_open: false,
                },
            );
        }
        let label = self
            .ui()
            .map(|ui| ui.global::<Strings>().get_busy_unhiding())
            .unwrap_or_default();
        self.busy_label = label;
        if let Some(w) = self.worker.as_mut() {
            w.send(virtual_worker::Op::UnhideAll {
                candidates,
                supported: Box::new(supported),
            });
        }
    }

    fn write_diagnostics(&mut self) {
        use std::fmt::Write as _;
        let mut d = String::new();
        let _ = writeln!(d, "OpenPedal {}", env!("CARGO_PKG_VERSION"));
        let _ = writeln!(d, "data: {}", self.paths.data_dir().display());
        let _ = writeln!(d, "portable: {}", self.paths.is_portable());
        let _ = writeln!(d, "simulated: {}", self.simulated);
        let _ = writeln!(d, "deps: {:?}", self.deps);
        for t in self.engine.telemetry() {
            let _ = writeln!(
                d,
                "device {} ({}) state={:?} backend={:?} reports={} latency={:?} error={:?}",
                t.name, t.device_id, t.state, t.backend, t.reports, t.latency, t.error
            );
        }
        for o in self.engine.unsupported_devices() {
            let _ = writeln!(
                d,
                "other {:04X}:{:04X} {}",
                o.vendor_id,
                o.product_id,
                o.display_name()
            );
        }
        let _ = writeln!(
            d,
            "virtual output: {:?}  paused: {:?}",
            self.virtual_active, self.paused
        );
        let _ = writeln!(
            d,
            "definitions: {}",
            self.registry
                .definitions()
                .iter()
                .map(|def| def.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        // The archive goes where the user chooses (PRIVACY.md).
        let Some(path) = rfd::FileDialog::new()
            .add_filter("ZIP", &["zip"])
            .set_file_name(format!(
                "openpedal-diagnostics-{}.zip",
                env!("CARGO_PKG_VERSION")
            ))
            .save_file()
        else {
            return;
        };
        let mut parts = Vec::new();
        if let Ok(settings) = std::fs::read(self.paths.settings_file()) {
            parts.push(crate::diagnostics::Part {
                name: "settings.toml".into(),
                data: settings,
            });
        }
        parts.extend(crate::diagnostics::collect_definitions(
            &self.paths.user_devices_dir(),
        ));
        parts.extend(crate::diagnostics::collect_logs(&self.paths.logs_dir()));
        let written = crate::diagnostics::build(&d, &parts, std::time::SystemTime::now())
            .and_then(|zip| openpedal_storage::atomic::write_atomic(&path, &zip));
        match written {
            Ok(()) => {
                let msg = self.ui().map_or_else(String::new, |ui| {
                    ui.global::<Strings>()
                        .invoke_diagnostics_written(path.display().to_string().into())
                        .to_string()
                });
                self.toast(&msg, false);
            }
            Err(e) => self.toast(&e.to_string(), true),
        }
    }
}

#[allow(clippy::too_many_lines)]
fn wire_callbacks(ui: &AppWindow, state: &Rc<RefCell<State>>) {
    macro_rules! on {
        ($global:ident, $setter:ident, |$s:ident $(, $arg:ident)*| $body:block) => {{
            let st = state.clone();
            ui.global::<$global>().$setter(move |$($arg),*| {
                if let Ok(mut guard) = st.try_borrow_mut() {
                    let $s = &mut *guard;
                    // The window cannot repaint while a callback runs: log
                    // the slow ones (they end up in the diagnostics ZIP).
                    let started = Instant::now();
                    $body
                    let took = started.elapsed();
                    if took >= SLOW_UI_ACTION {
                        tracing::warn!(
                            action = stringify!($setter),
                            ms = took.as_millis() as u64,
                            "slow UI action"
                        );
                    }
                }
            });
        }};
    }

    on!(HubState, on_open_device, |s, path| {
        s.select_device(path.to_string());
        if let Some(ui) = s.ui() {
            ui.set_selected_axis(0);
            ui.set_page(1);
        }
        s.refresh_editor();
    });
    on!(HubState, on_setup_pedals, |s, path| {
        s.open_pedal_setup(path.as_str());
    });
    on!(HubState, on_share_pedals, |s, path| {
        s.share_learned_pedals(path.as_str());
    });
    on!(PedalSetupState, on_next, |s| {
        if let Some(p) = s.pedal_setup.as_mut() {
            p.next();
        }
    });
    on!(PedalSetupState, on_back, |s| {
        if let Some(p) = s.pedal_setup.as_mut() {
            p.back();
        }
    });
    on!(PedalSetupState, on_skip, |s| {
        if let Some(p) = s.pedal_setup.as_mut() {
            p.skip();
        }
    });
    on!(PedalSetupState, on_redo, |s| {
        if let Some(p) = s.pedal_setup.as_mut() {
            p.redo();
        }
    });
    on!(PedalSetupState, on_cancel, |s| {
        s.close_pedal_setup();
    });
    on!(PedalSetupState, on_save, |s| {
        s.save_pedal_setup();
    });
    on!(EditorState, on_select_axis, |s, i| {
        if let Some(ui) = s.ui() {
            ui.set_selected_axis(i);
        }
        s.refresh_editor();
    });
    on!(EditorState, on_set_preset, |s, i| {
        let curve = match i {
            0 => ResponseCurve::Linear,
            GAMMA_CHIP => ResponseCurve::Gamma { gamma: 1.5 },
            n => match Preset::ALL.get(usize::try_from(n).unwrap_or(0)) {
                Some(p) => ResponseCurve::Preset { name: *p },
                None => ResponseCurve::Linear,
            },
        };
        s.edit(|c| c.curve = curve);
    });
    on!(EditorState, on_set_gamma, |s, g| {
        s.edit(|c| {
            c.curve = ResponseCurve::Gamma {
                gamma: (g * 100.0).round() / 100.0,
            }
        });
    });
    on!(EditorState, on_set_dz_lower, |s, v| {
        s.edit(|c| c.deadzone.lower = (v * 1000.0).round() / 1000.0);
    });
    on!(EditorState, on_set_dz_upper, |s, v| {
        s.edit(|c| c.deadzone.upper = (v * 1000.0).round() / 1000.0);
    });
    on!(EditorState, on_set_out_min, |s, v| {
        s.edit(|c| c.output.min = (v * 1000.0).round() / 1000.0);
    });
    on!(EditorState, on_set_out_max, |s, v| {
        s.edit(|c| c.output.max = (v * 1000.0).round() / 1000.0);
    });
    on!(EditorState, on_set_invert, |s, v| {
        s.edit(|c| c.invert = v);
    });
    on!(EditorState, on_set_smoothing_kind, |s, k| {
        s.edit(|c| {
            c.smoothing = viewmodel::smoothing_from(k, viewmodel::smoothing_amount(c.smoothing));
        });
    });
    on!(EditorState, on_set_smoothing, |s, v| {
        s.edit(|c| {
            // Moving the slider with no filter starts the EMA.
            let kind = viewmodel::smoothing_kind(c.smoothing).max(1);
            c.smoothing = viewmodel::smoothing_from(kind, v);
        });
    });
    on!(EditorState, on_curve_press, |s, x, y| {
        s.drag = s
            .current_points()
            .and_then(|p| curve_edit::nearest_point(&p, x, y, curve_edit::GRAB_RADIUS));
    });
    on!(EditorState, on_curve_drag, |s, x, y| {
        if let (Some(i), Some(p)) = (s.drag, s.current_points()) {
            let moved = curve_edit::move_point(&p, i, x, y);
            if moved != p {
                s.set_points(moved);
            }
        }
    });
    on!(EditorState, on_curve_release, |s| {
        s.drag = None;
    });
    on!(EditorState, on_curve_add, |s, x, y| {
        if let Some(p) = s
            .current_points()
            .and_then(|p| curve_edit::add_point(&p, x, y))
        {
            s.set_points(p);
        }
    });
    on!(EditorState, on_curve_remove, |s, x, y| {
        if let Some(p) = s.current_points()
            && let Some(i) = curve_edit::nearest_point(&p, x, y, curve_edit::GRAB_RADIUS)
            && let Some(r) = curve_edit::remove_point(&p, i)
        {
            s.set_points(r);
        }
    });
    on!(EditorState, on_undo, |s| {
        let dev = s.selected_unit();
        if s.editor_mut().is_some_and(DeviceEditor::undo)
            && let Some(d) = dev
        {
            s.push_configs(&d);
        }
        s.refresh_editor();
    });
    on!(EditorState, on_redo, |s| {
        let dev = s.selected_unit();
        if s.editor_mut().is_some_and(DeviceEditor::redo)
            && let Some(d) = dev
        {
            s.push_configs(&d);
        }
        s.refresh_editor();
    });
    on!(EditorState, on_revert, |s| {
        let dev = s.selected_unit();
        if let Some(ed) = s.editor_mut() {
            ed.revert();
        }
        if let Some(d) = dev {
            s.push_configs(&d);
        }
        s.refresh_editor();
    });
    on!(EditorState, on_save, |s| {
        s.save();
    });
    on!(EditorState, on_select_profile, |s, i| {
        if let Ok(i) = usize::try_from(i) {
            s.select_profile(i);
        }
    });
    on!(EditorState, on_set_backend, |s, i| {
        s.set_backend(i);
    });

    // calibration
    on!(CalibState, on_calib_start, |s| {
        s.start_calibration();
    });
    on!(WizardState, on_wizard_next, |s| {
        s.wizard_next();
    });
    on!(WizardState, on_wizard_back, |s| {
        s.wizard_back();
    });
    on!(WizardState, on_wizard_skip, |s| {
        s.close_wizard();
    });
    on!(WizardState, on_wizard_calibrate, |s| {
        s.start_calibration();
    });
    on!(WizardState, on_open_wizard, |s| {
        s.open_wizard();
    });
    on!(CalibState, on_calib_finish, |s| {
        if let Some(c) = &s.calib {
            let _ = s.engine.send(&c.path, SessionCommand::FinishCalibration);
        }
    });
    on!(CalibState, on_calib_cancel, |s| {
        if let Some(c) = s.calib.take()
            && c.results.is_none()
        {
            let _ = s.engine.send(&c.path, SessionCommand::CancelCalibration);
        }
        if let Some(ui) = s.ui() {
            ui.set_calib_open(false);
        }
    });
    on!(CalibState, on_calib_save, |s, to_profile| {
        s.save_calibration(to_profile);
    });

    // profiles
    on!(ProfilesState, on_profile_new, |s, name| {
        let Some(dev) = s.selected_device_id() else {
            return;
        };
        match s.store.create(&Profile::new(name.to_string(), dev.clone())) {
            Ok(slug) => {
                if let Some(def) = s.registry.get(&dev).cloned() {
                    s.load_editor(&def, Some(slug));
                }
            }
            Err(e) => s.toast(&e.to_string(), true),
        }
        s.refresh_profiles();
        s.refresh_editor();
    });
    on!(ProfilesState, on_profile_duplicate, |s, i, name| {
        let Some(dev) = s.selected_device_id() else {
            return;
        };
        let Some(slug) = usize::try_from(i)
            .ok()
            .and_then(|i| s.profile_slugs.get(i).cloned())
        else {
            return;
        };
        if let Err(e) = s.store.duplicate(&dev, &slug, &name) {
            s.toast(&e.to_string(), true);
        }
        s.refresh_profiles();
    });
    on!(ProfilesState, on_profile_rename, |s, i, name| {
        let Some(dev) = s.selected_device_id() else {
            return;
        };
        let Some(slug) = usize::try_from(i)
            .ok()
            .and_then(|i| s.profile_slugs.get(i).cloned())
        else {
            return;
        };
        match s.store.rename(&dev, &slug, &name) {
            Ok(new_slug) => {
                if s.settings.rename_game_profile(&dev, &slug, &new_slug) {
                    s.save_settings();
                }
                let editing_it = s.editor().and_then(DeviceEditor::slug) == Some(slug.as_str());
                if editing_it && let Some(def) = s.registry.get(&dev).cloned() {
                    s.load_editor(&def, Some(new_slug));
                }
            }
            Err(e) => s.toast(&e.to_string(), true),
        }
        s.refresh_profiles();
        s.refresh_editor();
    });
    on!(ProfilesState, on_profile_delete, |s, i| {
        let Some(dev) = s.selected_device_id() else {
            return;
        };
        let Some(slug) = usize::try_from(i)
            .ok()
            .and_then(|i| s.profile_slugs.get(i).cloned())
        else {
            return;
        };
        let name = s
            .store
            .list(&dev)
            .ok()
            .and_then(|l| l.into_iter().find(|e| e.slug == slug).map(|e| e.name))
            .unwrap_or_else(|| slug.clone());
        let question = s.ui().map_or_else(
            || format!("Delete profile “{name}”?"),
            |ui| {
                ui.global::<Strings>()
                    .invoke_confirm_delete(name.as_str().into())
                    .to_string()
            },
        );
        let confirmed = rfd::MessageDialog::new()
            .set_title("OpenPedal")
            .set_level(rfd::MessageLevel::Warning)
            .set_description(question)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes;
        if !confirmed {
            return;
        }
        if let Err(e) = s.store.delete(&dev, &slug) {
            s.toast(&e.to_string(), true);
        } else if s.settings.forget_game_profile(&dev, &slug) {
            s.save_settings();
        }
        if s.editor().and_then(DeviceEditor::slug) == Some(slug.as_str())
            && let Some(def) = s.registry.get(&dev).cloned()
        {
            let next = s.store.default_for(&dev).ok().flatten();
            s.load_editor(&def, next);
        }
        s.refresh_profiles();
        s.refresh_editor();
    });
    on!(ProfilesState, on_profile_set_default, |s, i| {
        let Some(dev) = s.selected_device_id() else {
            return;
        };
        let Some(slug) = usize::try_from(i)
            .ok()
            .and_then(|i| s.profile_slugs.get(i).cloned())
        else {
            return;
        };
        if let Err(e) = s.store.set_default(&dev, Some(&slug)) {
            s.toast(&e.to_string(), true);
        }
        s.refresh_profiles();
    });
    on!(ProfilesState, on_profile_export, |s, i| {
        let Some(dev) = s.selected_device_id() else {
            return;
        };
        let Some(slug) = usize::try_from(i)
            .ok()
            .and_then(|i| s.profile_slugs.get(i).cloned())
        else {
            return;
        };
        if let Some(dest) = rfd::FileDialog::new()
            .add_filter("OpenPedal profile", &["toml"])
            .set_file_name(format!("{slug}.toml"))
            .save_file()
        {
            match s.store.export(&dev, &slug, &dest) {
                Ok(()) => {
                    let msg = s.ui().map_or_else(String::new, |ui| {
                        ui.global::<Strings>()
                            .invoke_exported(dest.display().to_string().into())
                            .to_string()
                    });
                    s.toast(&msg, false);
                }
                Err(e) => s.toast(&e.to_string(), true),
            }
        }
    });
    on!(ProfilesState, on_profile_copy_code, |s, i| {
        let Some(dev) = s.selected_device_id() else {
            return;
        };
        let Some(slug) = usize::try_from(i)
            .ok()
            .and_then(|i| s.profile_slugs.get(i).cloned())
        else {
            return;
        };
        let result = s
            .store
            .share_code(&dev, &slug)
            .map_err(|e| e.to_string())
            .and_then(|code| {
                arboard::Clipboard::new()
                    .and_then(|mut c| c.set_text(code))
                    .map_err(|e| e.to_string())
            });
        match result {
            Ok(()) => {
                let msg = s.ui().map_or_else(String::new, |ui| {
                    ui.global::<Strings>().get_code_copied().to_string()
                });
                s.toast(&msg, false);
            }
            Err(e) => s.toast(&e, true),
        }
    });
    on!(ProfilesState, on_profile_paste_code, |s| {
        let text = arboard::Clipboard::new()
            .and_then(|mut c| c.get_text())
            .unwrap_or_default();
        let defs = s.registry.definitions().to_vec();
        match s.store.import_share_code(&text, &defs) {
            Ok(_) => {
                let msg = s.ui().map_or_else(String::new, |ui| {
                    ui.global::<Strings>().get_imported().to_string()
                });
                s.toast(&msg, false);
            }
            Err(openpedal_storage::StorageError::InvalidShareCode(_)) if text.trim().is_empty() => {
                let msg = s.ui().map_or_else(String::new, |ui| {
                    ui.global::<Strings>().get_no_code().to_string()
                });
                s.toast(&msg, true);
            }
            Err(e) => s.toast(&e.to_string(), true),
        }
        s.refresh_profiles();
    });
    on!(ProfilesState, on_profile_import, |s| {
        if let Some(src) = rfd::FileDialog::new()
            .add_filter("OpenPedal profile", &["toml"])
            .pick_file()
        {
            let defs = s.registry.definitions().to_vec();
            match s.store.import(&src, &defs) {
                Ok(_) => {
                    let msg = s.ui().map_or_else(String::new, |ui| {
                        ui.global::<Strings>().get_imported().to_string()
                    });
                    s.toast(&msg, false);
                }
                Err(e) => s.toast(&e.to_string(), true),
            }
            s.refresh_profiles();
        }
    });

    on!(CalibState, on_apply_advice, |s| {
        s.apply_noise_advice();
    });

    on!(PrefsState, on_set_hotkeys, |s, on| {
        s.settings.hotkeys.enabled = on;
        s.save_settings();
        s.restart_hotkeys();
    });

    // extra virtual axes
    on!(SetupState, on_set_mix_combined, |s, on| {
        s.change_mix(|m| m.combined = on);
    });
    on!(SetupState, on_set_mix_rudder, |s, on| {
        s.change_mix(|m| m.rudder = on);
    });

    // practice
    on!(PracticeState, on_set_target, |s, v| {
        let tol = s.drill.tolerance();
        s.drill.set_target(v, tol);
        s.refresh_practice_results();
    });
    on!(PracticeState, on_set_tolerance, |s, v| {
        let target = s.drill.target();
        s.drill.set_target(target, v);
        s.refresh_practice_results();
    });
    on!(PracticeState, on_reset, |s| {
        s.drill.reset();
        s.refresh_practice_results();
    });

    // per-game profiles
    on!(GamesState, on_set_auto_switch, |s, on| {
        s.settings.auto_switch = on;
        s.games_changed();
    });
    on!(GamesState, on_refresh_running, |s| {
        s.refresh_running_programs();
    });
    on!(GamesState, on_add_running, |s, i| {
        let path = usize::try_from(i)
            .ok()
            .and_then(|i| s.running_programs.get(i))
            .map(|(_, p)| p.clone());
        if let Some(path) = path {
            s.add_game(&path);
        }
    });
    on!(GamesState, on_add_browse, |s| {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Program", &["exe"])
            .pick_file()
        {
            s.add_game(&path.to_string_lossy());
        }
    });
    on!(GamesState, on_remove_game, |s, i| {
        if let Some(i) = usize::try_from(i)
            .ok()
            .filter(|&i| i < s.settings.games.len())
        {
            s.settings.games.remove(i);
            s.games_changed();
        }
    });
    on!(GamesState, on_set_game_profile, |s, i, p| {
        let Some(dev) = s.selected_device_id() else {
            return;
        };
        let Some(i) = usize::try_from(i)
            .ok()
            .filter(|&i| i < s.settings.games.len())
        else {
            return;
        };
        let slug = usize::try_from(p)
            .ok()
            .and_then(|p| p.checked_sub(1))
            .and_then(|p| s.game_profile_slugs.get(p).cloned());
        let profiles = &mut s.settings.games[i].profiles;
        match slug {
            Some(slug) => profiles.insert(dev, slug),
            None => profiles.remove(&dev),
        };
        s.games_changed();
    });

    // setup
    on!(UpdateState, on_set_check_updates, |s, on| {
        s.settings.check_updates = on;
        s.save_settings();
        if on {
            s.start_update_check(false);
        }
    });
    on!(UpdateState, on_check_updates_now, |s| {
        s.start_update_check(true);
    });
    on!(UpdateState, on_install_update, |s| {
        s.start_update_install();
    });
    on!(UpdateState, on_skip_update, |s| {
        s.skip_update();
    });
    on!(UpdateState, on_open_release_page, |s| {
        let url = s.update_available.as_ref().map_or_else(
            || format!("{}/releases", update::REPOSITORY),
            |m| m.notes_url.clone(),
        );
        s.open_link(&url);
    });
    on!(UpdateState, on_open_repository, |s| {
        s.open_link(update::REPOSITORY);
    });
    on!(UpdateState, on_open_licenses, |s| {
        s.open_licenses();
    });
    on!(SetupState, on_open_vjoy, |s| {
        if let Err(e) = openpedal_windows::open_url(openpedal_windows::VJOY_RELEASES_URL) {
            s.toast(&e.to_string(), true);
        }
    });
    on!(SetupState, on_open_hidhide, |s| {
        if let Err(e) = openpedal_windows::open_url(openpedal_windows::HIDHIDE_RELEASES_URL) {
            s.toast(&e.to_string(), true);
        }
    });
    on!(SetupState, on_refresh_deps, |s| {
        s.redetect_deps();
    });
    on!(SetupState, on_install_driver, |s, which| {
        let pkg = if which == 0 {
            installer::VJOY
        } else {
            installer::HIDHIDE
        };
        s.start_install(pkg);
    });
    on!(SetupState, on_unhide_all, |s| {
        s.unhide_all();
    });

    // settings
    on!(PrefsState, on_set_language, |s, i| {
        s.settings.language = match i {
            1 => Language::En,
            2 => Language::Es,
            _ => Language::Auto,
        };
        select_language(s.settings.language);
        s.save_settings();
        if let (Some(ui), Some(t)) = (s.ui(), s.tray.as_ref()) {
            t.set_texts(&tray_texts(&ui));
        }
        // Texts built on the Rust side were formatted in the old language.
        s.refresh_deps_ui();
        s.refresh_profiles();
        s.refresh_editor();
    });
    on!(PrefsState, on_set_theme, |s, i| {
        s.settings.theme = viewmodel::theme_from_index(i);
        if s.settings.theme == Theme::System
            && let (Some(ui), Some(dark)) = (s.ui(), system_prefers_dark())
        {
            ui.set_system_dark(dark);
        }
        s.save_settings();
    });
    on!(PrefsState, on_set_autostart, |s, on| {
        let res = std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| {
                openpedal_windows::autostart::set_enabled(
                    &openpedal_windows::autostart::UserRunKey,
                    &exe,
                    on,
                )
                .map_err(|e| e.to_string())
            });
        match res {
            Ok(()) => {
                s.settings.start_with_windows = on;
                s.save_settings();
            }
            Err(e) => {
                s.toast(&e, true);
                if let Some(ui) = s.ui() {
                    ui.set_start_with_windows(!on);
                }
            }
        }
    });
    on!(PrefsState, on_set_start_minimized, |s, on| {
        s.settings.start_minimized = on;
        s.save_settings();
    });
    on!(PrefsState, on_copy_diagnostics, |s| {
        s.write_diagnostics();
    });
}

/// Pushes a pedal setup view to its dialog.
fn push_setup_view(ui: &AppWindow, v: &SetupView) {
    let st = ui.global::<PedalSetupState>();
    let strings = ui.global::<Strings>();
    st.set_step(i32::try_from(v.step).unwrap_or(0));
    st.set_level(v.level);
    st.set_detected(v.detected.clone().unwrap_or_default().into());
    st.set_can_next(v.can_next);
    st.set_can_skip(v.can_skip);
    st.set_error(v.error.clone().unwrap_or_default().into());
    let rows: Vec<SetupRow> = v
        .summary
        .iter()
        .map(|r| SetupRow {
            name: match r.id {
                AxisId::Throttle => strings.get_throttle(),
                AxisId::Brake => strings.get_brake(),
                _ => strings.get_clutch(),
            },
            color: axis_color(r.id),
            axis: r.axis.clone().into(),
            inverted: r.inverted,
        })
        .collect();
    if st.get_rows().row_count() != rows.len() {
        st.set_rows(ModelRc::new(VecModel::from(rows)));
    }
}
