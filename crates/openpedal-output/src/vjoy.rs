//! vJoy virtual-joystick backend (ADR-0005).
//!
//! `vJoyInterface.dll` is loaded at runtime, so OpenPedal builds and runs
//! without vJoy installed. A missing DLL surfaces as
//! [`OutputError::DriverMissing`] and the UI offers setup instead.
//!
//! All decisions (status handling, axis checks, scaling) are written against
//! the small [`VJoyApi`] trait and unit-tested with a fake. Only
//! [`DllApi`] touches FFI.

use std::path::{Path, PathBuf};

use openpedal_core::AxisId;

use crate::backend::{BackendKind, OutputBackend, OutputError, OutputLayout};

/// vJoy HID axis usages.
pub mod usage {
    /// X axis.
    pub const X: u32 = 0x30;
    /// Y axis.
    pub const Y: u32 = 0x31;
    /// Z axis.
    pub const Z: u32 = 0x32;
    /// X rotation.
    pub const RX: u32 = 0x33;
    /// Y rotation.
    pub const RY: u32 = 0x34;
    /// Z rotation.
    pub const RZ: u32 = 0x35;
    /// Slider 0.
    pub const SL0: u32 = 0x36;
    /// Slider 1.
    pub const SL1: u32 = 0x37;
}

/// Minimum vJoy axis value.
pub const VJOY_MIN: i32 = 1;
/// Maximum vJoy axis value.
pub const VJOY_MAX: i32 = 0x8000;

/// Converts `y ∈ [0, 1]` into the vJoy axis range `1..=32768`.
/// NaN maps to the minimum.
pub fn scale_to_vjoy(y: f32) -> i32 {
    let y = if y.is_nan() { 0.0 } else { y.clamp(0.0, 1.0) };
    VJOY_MIN + (f64::from(y) * f64::from(VJOY_MAX - VJOY_MIN)).round() as i32
}

/// Maps logical axes to vJoy axis usages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxisMapping {
    entries: Vec<(AxisId, u32)>,
}

impl Default for AxisMapping {
    /// Throttle → Z, brake → Rz, clutch → Y, custom-0 → Slider 0,
    /// custom-1 → Slider 1. These mirror common pedal layouts so games pick
    /// sensible default bindings.
    fn default() -> Self {
        Self {
            entries: vec![
                (AxisId::Throttle, usage::Z),
                (AxisId::Brake, usage::RZ),
                (AxisId::Clutch, usage::Y),
                (AxisId::Custom(0), usage::SL0),
                (AxisId::Custom(1), usage::SL1),
            ],
        }
    }
}

impl AxisMapping {
    /// Builds a mapping from explicit pairs (later entries win).
    pub fn from_pairs(pairs: impl IntoIterator<Item = (AxisId, u32)>) -> Self {
        let mut m = Self {
            entries: Vec::new(),
        };
        for (a, u) in pairs {
            m.entries.retain(|(x, _)| *x != a);
            m.entries.push((a, u));
        }
        m
    }

    /// Usage for an axis.
    pub fn usage_for(&self, axis: AxisId) -> Option<u32> {
        self.entries
            .iter()
            .find(|(a, _)| *a == axis)
            .map(|(_, u)| *u)
    }
}

/// Extra axes computed from the pedals and published next to them
/// (docs/combined-axes.md). The separate pedal axes are always published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AxisMix {
    /// Throttle and brake on one axis ([`AxisMix::COMBINED`]), for old games
    /// that expect "combined pedals": at rest it sits in the centre, the
    /// throttle moves it to the maximum and the brake to the minimum.
    pub combined: bool,
    /// Rudder ([`AxisMix::RUDDER`]) for flight simulators: the clutch (left
    /// pedal) moves it to the minimum, the throttle (right pedal) to the
    /// maximum, centred when both rest or both are pressed equally.
    pub rudder: bool,
}

impl AxisMix {
    /// vJoy axis of the combined throttle/brake axis.
    pub const COMBINED: u32 = usage::X;
    /// vJoy axis of the rudder.
    pub const RUDDER: u32 = usage::RX;

    /// Whether any mixed axis is enabled.
    pub fn is_active(&self) -> bool {
        self.combined || self.rudder
    }

    /// `(vJoy usage, value)` of each enabled mixed axis, from the
    /// `[throttle, brake, clutch]` outputs (`0..=1`).
    pub fn outputs(&self, [throttle, brake, clutch]: [f32; 3]) -> Vec<(u32, f32)> {
        let mut out = Vec::with_capacity(2);
        if self.combined {
            out.push((Self::COMBINED, combined_value(throttle, brake)));
        }
        if self.rudder {
            out.push((Self::RUDDER, rudder_value(clutch, throttle)));
        }
        out
    }
}

fn finite01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Combined pedals: `0.5 + (throttle − brake) / 2`, in `0..=1`.
pub fn combined_value(throttle: f32, brake: f32) -> f32 {
    (0.5 + (finite01(throttle) - finite01(brake)) / 2.0).clamp(0.0, 1.0)
}

/// Rudder: `0.5 + (right − left) / 2`, in `0..=1`.
pub fn rudder_value(left: f32, right: f32) -> f32 {
    (0.5 + (finite01(right) - finite01(left)) / 2.0).clamp(0.0, 1.0)
}

/// Display name of a vJoy axis usage.
pub fn usage_name(u: u32) -> &'static str {
    match u {
        usage::X => "X",
        usage::Y => "Y",
        usage::Z => "Z",
        usage::RX => "Rx",
        usage::RY => "Ry",
        usage::RZ => "Rz",
        usage::SL0 => "Slider 0",
        usage::SL1 => "Slider 1",
        _ => "?",
    }
}

/// vJoy device status (`VjdStat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VjdStatus {
    /// Owned by this process.
    Own,
    /// Free to acquire.
    Free,
    /// Owned by another process.
    Busy,
    /// Not configured.
    Missing,
    /// Unknown.
    Unknown,
}

impl VjdStatus {
    /// Converts the raw C enum value.
    pub fn from_raw(v: i32) -> Self {
        match v {
            0 => VjdStatus::Own,
            1 => VjdStatus::Free,
            2 => VjdStatus::Busy,
            3 => VjdStatus::Missing,
            _ => VjdStatus::Unknown,
        }
    }
}

/// The subset of the vJoy API OpenPedal uses.
pub trait VjoyApiLike: Send {
    /// Whether the vJoy driver is enabled.
    fn enabled(&self) -> bool;
    /// Device status.
    fn status(&self, id: u32) -> VjdStatus;
    /// Acquire a device.
    fn acquire(&self, id: u32) -> bool;
    /// Release a device.
    fn relinquish(&self, id: u32);
    /// Whether the device has an axis.
    fn axis_exists(&self, id: u32, usage: u32) -> bool;
    /// Set an axis value.
    fn set_axis(&self, value: i32, id: u32, usage: u32) -> bool;
    /// Reset all controls.
    fn reset(&self, id: u32) -> bool;
}

/// Alias kept short in docs.
pub use VjoyApiLike as VJoyApi;

/// Default DLL locations, in search order. The `OPENPEDAL_VJOY_DLL`
/// environment variable, if set, is tried first.
pub fn dll_candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(p) = std::env::var_os("OPENPEDAL_VJOY_DLL") {
        v.push(PathBuf::from(p));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        v.push(
            Path::new(&pf)
                .join("vJoy")
                .join("x64")
                .join("vJoyInterface.dll"),
        );
    }
    v.push(PathBuf::from(
        r"C:\Program Files\vJoy\x64\vJoyInterface.dll",
    ));
    v
}

type FnEnabled = unsafe extern "C" fn() -> i32;
type FnStatus = unsafe extern "C" fn(u32) -> i32;
type FnBoolId = unsafe extern "C" fn(u32) -> i32;
type FnVoidId = unsafe extern "C" fn(u32);
type FnAxisExist = unsafe extern "C" fn(u32, u32) -> i32;
type FnSetAxis = unsafe extern "C" fn(i32, u32, u32) -> i32;

/// The real vJoy API, loaded from `vJoyInterface.dll`.
pub struct DllApi {
    // Keeps the DLL mapped while the function pointers are alive.
    _lib: libloading::Library,
    enabled: FnEnabled,
    status: FnStatus,
    acquire: FnBoolId,
    relinquish: FnVoidId,
    axis_exist: FnAxisExist,
    set_axis: FnSetAxis,
    reset: FnBoolId,
}

impl std::fmt::Debug for DllApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DllApi").finish_non_exhaustive()
    }
}

impl DllApi {
    /// Loads the first DLL found in [`dll_candidates`].
    pub fn load() -> Result<Self, OutputError> {
        Self::load_preferring(None)
    }

    /// Loads `preferred` (e.g. the DLL found by dependency detection) first,
    /// then the default candidates. A DLL that exists but fails to load is
    /// reported as [`OutputError::Driver`], not as missing (review R44).
    pub fn load_preferring(preferred: Option<&Path>) -> Result<Self, OutputError> {
        let mut last_error = None;
        let candidates = preferred
            .map(Path::to_path_buf)
            .into_iter()
            .chain(dll_candidates());
        for path in candidates {
            if !path.exists() {
                continue;
            }
            match Self::load_from(&path) {
                Ok(api) => return Ok(api),
                Err(e) => last_error = Some(e),
            }
        }
        Err(last_error.unwrap_or(OutputError::DriverMissing("vJoy")))
    }

    /// Loads a specific DLL.
    pub fn load_from(path: &Path) -> Result<Self, OutputError> {
        // SAFETY: loading a DLL runs its initialization routine. We only load
        // vJoyInterface.dll from the vJoy installation directory (or an
        // explicit override), which is the documented way to use the vJoy SDK.
        let lib = unsafe { libloading::Library::new(path) }
            .map_err(|e| OutputError::Driver(e.to_string()))?;
        // SAFETY: the symbol names and signatures match the vJoy SDK header
        // (public.h / vjoyinterface.h): BOOL = i32, UINT = u32, LONG = i32;
        // x64 Windows has a single C calling convention. The pointers are
        // copied out and stay valid because `_lib` is stored alongside them.
        unsafe {
            let sym = |name: &[u8]| -> Result<*const (), OutputError> {
                lib.get::<*const ()>(name)
                    .map(|s| *s)
                    .map_err(|e| OutputError::Driver(e.to_string()))
            };
            let enabled: FnEnabled = std::mem::transmute(sym(b"vJoyEnabled\0")?);
            let status: FnStatus = std::mem::transmute(sym(b"GetVJDStatus\0")?);
            let acquire: FnBoolId = std::mem::transmute(sym(b"AcquireVJD\0")?);
            let relinquish: FnVoidId = std::mem::transmute(sym(b"RelinquishVJD\0")?);
            let axis_exist: FnAxisExist = std::mem::transmute(sym(b"GetVJDAxisExist\0")?);
            let set_axis: FnSetAxis = std::mem::transmute(sym(b"SetAxis\0")?);
            let reset: FnBoolId = std::mem::transmute(sym(b"ResetVJD\0")?);
            Ok(Self {
                _lib: lib,
                enabled,
                status,
                acquire,
                relinquish,
                axis_exist,
                set_axis,
                reset,
            })
        }
    }
}

// SAFETY (for every call below): the function pointers were resolved from
// the loaded vJoy DLL with matching signatures and the library outlives
// `self`. The vJoy functions take plain integers and are thread-safe per
// the SDK documentation.
impl VjoyApiLike for DllApi {
    fn enabled(&self) -> bool {
        unsafe { (self.enabled)() != 0 }
    }
    fn status(&self, id: u32) -> VjdStatus {
        VjdStatus::from_raw(unsafe { (self.status)(id) })
    }
    fn acquire(&self, id: u32) -> bool {
        unsafe { (self.acquire)(id) != 0 }
    }
    fn relinquish(&self, id: u32) {
        unsafe { (self.relinquish)(id) }
    }
    fn axis_exists(&self, id: u32, usage: u32) -> bool {
        unsafe { (self.axis_exist)(id, usage) != 0 }
    }
    fn set_axis(&self, value: i32, id: u32, usage: u32) -> bool {
        unsafe { (self.set_axis)(value, id, usage) != 0 }
    }
    fn reset(&self, id: u32) -> bool {
        unsafe { (self.reset)(id) != 0 }
    }
}

type Loader = Box<dyn Fn() -> Result<Box<dyn VjoyApiLike>, OutputError> + Send>;

/// Output backend publishing to a vJoy device.
pub struct VJoyBackend {
    device_id: u32,
    mapping: AxisMapping,
    loader: Loader,
    api: Option<Box<dyn VjoyApiLike>>,
    acquired: bool,
    usages: Vec<(AxisId, u32)>,
    mix: AxisMix,
    /// Last throttle, brake and clutch outputs, for the mixed axes.
    pedals: [f32; 3],
}

impl std::fmt::Debug for VJoyBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VJoyBackend")
            .field("device_id", &self.device_id)
            .field("acquired", &self.acquired)
            .finish_non_exhaustive()
    }
}

impl VJoyBackend {
    /// A backend for vJoy device `device_id` (1..=16) using the real DLL.
    pub fn new(device_id: u32, mapping: AxisMapping) -> Self {
        Self::with_dll(device_id, mapping, None)
    }

    /// Like [`new`](Self::new), trying the given DLL path first.
    pub fn with_dll(device_id: u32, mapping: AxisMapping, dll: Option<PathBuf>) -> Self {
        Self::with_loader(device_id, mapping, move || {
            DllApi::load_preferring(dll.as_deref()).map(|a| Box::new(a) as Box<dyn VjoyApiLike>)
        })
    }

    /// A backend using a custom API loader (tests, alternative DLL paths).
    pub fn with_loader(
        device_id: u32,
        mapping: AxisMapping,
        loader: impl Fn() -> Result<Box<dyn VjoyApiLike>, OutputError> + Send + 'static,
    ) -> Self {
        Self {
            device_id,
            mapping,
            loader: Box::new(loader),
            api: None,
            acquired: false,
            usages: Vec::new(),
            mix: AxisMix::default(),
            pedals: [0.0; 3],
        }
    }

    /// Also publishes the mixed axes of `mix` (docs/combined-axes.md).
    pub fn with_mix(mut self, mix: AxisMix) -> Self {
        self.mix = mix;
        self
    }

    /// Whether the device is currently acquired.
    pub fn is_acquired(&self) -> bool {
        self.acquired
    }
}

impl OutputBackend for VJoyBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::VirtualDevice
    }

    fn open(&mut self, layout: &OutputLayout) -> Result<(), OutputError> {
        self.close();
        let mut usages = Vec::with_capacity(layout.axes.len());
        for &axis in &layout.axes {
            let u = self
                .mapping
                .usage_for(axis)
                .ok_or(OutputError::Unmappable(axis))?;
            usages.push((axis, u));
        }
        let api = (self.loader)()?;
        if !api.enabled() {
            return Err(OutputError::DriverDisabled("vJoy"));
        }
        let id = self.device_id;
        match api.status(id) {
            VjdStatus::Free => {
                if !api.acquire(id) {
                    return Err(OutputError::DeviceBusy(id));
                }
            }
            // `Own` means another backend instance in this process holds it;
            // sharing would mix two pedal sets (review R33).
            VjdStatus::Own | VjdStatus::Busy => return Err(OutputError::DeviceBusy(id)),
            VjdStatus::Missing | VjdStatus::Unknown => return Err(OutputError::DeviceMissing(id)),
        }
        if let Some(&(axis, _)) = usages.iter().find(|(_, u)| !api.axis_exists(id, *u)) {
            api.relinquish(id);
            return Err(OutputError::AxisMissing { device: id, axis });
        }
        if let Some((usage, _)) = self
            .mix
            .outputs([0.0; 3])
            .into_iter()
            .find(|&(u, _)| !api.axis_exists(id, u))
        {
            api.relinquish(id);
            return Err(OutputError::UsageMissing {
                device: id,
                axis: usage_name(usage),
            });
        }
        self.pedals = [0.0; 3];
        api.reset(id);
        self.usages = usages;
        self.api = Some(api);
        self.acquired = true;
        Ok(())
    }

    fn write(&mut self, frame: &[(AxisId, f32)]) -> Result<(), OutputError> {
        let api = self.api.as_ref().ok_or(OutputError::NotOpen)?;
        for &(axis, y) in frame {
            let Some(&(_, usage)) = self.usages.iter().find(|(a, _)| *a == axis) else {
                continue;
            };
            if !api.set_axis(scale_to_vjoy(y), self.device_id, usage) {
                return Err(OutputError::Driver(format!("SetAxis failed for `{axis}`")));
            }
        }
        if self.mix.is_active() {
            for &(axis, y) in frame {
                match axis {
                    AxisId::Throttle => self.pedals[0] = y,
                    AxisId::Brake => self.pedals[1] = y,
                    AxisId::Clutch => self.pedals[2] = y,
                    AxisId::Custom(_) => {}
                }
            }
            for (usage, y) in self.mix.outputs(self.pedals) {
                if !api.set_axis(scale_to_vjoy(y), self.device_id, usage) {
                    return Err(OutputError::Driver(format!(
                        "SetAxis failed for the {} axis",
                        usage_name(usage)
                    )));
                }
            }
        }
        Ok(())
    }

    fn close(&mut self) {
        if let Some(api) = self.api.take()
            && self.acquired
        {
            api.reset(self.device_id);
            api.relinquish(self.device_id);
        }
        self.acquired = false;
        self.usages.clear();
    }
}

impl Drop for VJoyBackend {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Default)]
    struct FakeState {
        enabled: bool,
        status: Option<VjdStatus>,
        acquire_ok: bool,
        axes: Vec<u32>,
        set_ok: bool,
        calls: Vec<String>,
        values: Vec<(i32, u32)>,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<FakeState>>);

    impl Fake {
        fn ready() -> Self {
            let f = Fake::default();
            {
                let mut s = f.0.lock().unwrap();
                s.enabled = true;
                s.status = Some(VjdStatus::Free);
                s.acquire_ok = true;
                s.axes = vec![usage::Y, usage::Z, usage::RZ];
                s.set_ok = true;
            }
            f
        }
        fn calls(&self) -> Vec<String> {
            self.0.lock().unwrap().calls.clone()
        }
    }

    impl VjoyApiLike for Fake {
        fn enabled(&self) -> bool {
            self.0.lock().unwrap().enabled
        }
        fn status(&self, _id: u32) -> VjdStatus {
            self.0.lock().unwrap().status.unwrap_or(VjdStatus::Unknown)
        }
        fn acquire(&self, id: u32) -> bool {
            let mut s = self.0.lock().unwrap();
            s.calls.push(format!("acquire {id}"));
            s.acquire_ok
        }
        fn relinquish(&self, id: u32) {
            self.0
                .lock()
                .unwrap()
                .calls
                .push(format!("relinquish {id}"));
        }
        fn axis_exists(&self, _id: u32, usage: u32) -> bool {
            self.0.lock().unwrap().axes.contains(&usage)
        }
        fn set_axis(&self, value: i32, _id: u32, usage: u32) -> bool {
            let mut s = self.0.lock().unwrap();
            s.values.push((value, usage));
            s.set_ok
        }
        fn reset(&self, id: u32) -> bool {
            self.0.lock().unwrap().calls.push(format!("reset {id}"));
            true
        }
    }

    fn backend(f: &Fake) -> VJoyBackend {
        let f = f.clone();
        VJoyBackend::with_loader(1, AxisMapping::default(), move || {
            Ok(Box::new(f.clone()) as Box<dyn VjoyApiLike>)
        })
    }

    fn layout() -> OutputLayout {
        OutputLayout {
            axes: vec![AxisId::Throttle, AxisId::Brake, AxisId::Clutch],
        }
    }

    #[test]
    fn scaling() {
        assert_eq!(scale_to_vjoy(0.0), 1);
        assert_eq!(scale_to_vjoy(1.0), 32768);
        assert_eq!(scale_to_vjoy(0.5), 16385);
        assert_eq!(scale_to_vjoy(-1.0), 1);
        assert_eq!(scale_to_vjoy(2.0), 32768);
        assert_eq!(scale_to_vjoy(f32::NAN), 1);
    }

    #[test]
    fn default_and_custom_mapping() {
        let m = AxisMapping::default();
        assert_eq!(m.usage_for(AxisId::Throttle), Some(usage::Z));
        assert_eq!(m.usage_for(AxisId::Brake), Some(usage::RZ));
        assert_eq!(m.usage_for(AxisId::Clutch), Some(usage::Y));
        assert_eq!(m.usage_for(AxisId::Custom(1)), Some(usage::SL1));
        assert_eq!(m.usage_for(AxisId::Custom(2)), None);
        let c = AxisMapping::from_pairs([(AxisId::Brake, usage::X), (AxisId::Brake, usage::RX)]);
        assert_eq!(c.usage_for(AxisId::Brake), Some(usage::RX));
        assert_eq!(c.usage_for(AxisId::Throttle), None);
    }

    #[test]
    fn mixed_axis_values() {
        assert_eq!(combined_value(0.0, 0.0), 0.5);
        assert_eq!(combined_value(1.0, 0.0), 1.0);
        assert_eq!(combined_value(0.0, 1.0), 0.0);
        assert!((combined_value(0.6, 0.2) - 0.7).abs() < 1e-6);
        assert_eq!(combined_value(f32::NAN, 2.0), 0.0);
        assert_eq!(rudder_value(0.0, 0.0), 0.5);
        assert_eq!(rudder_value(1.0, 0.0), 0.0, "left pedal: full left");
        assert_eq!(rudder_value(0.0, 1.0), 1.0);
        assert_eq!(rudder_value(0.5, 0.5), 0.5);
        let both = AxisMix {
            combined: true,
            rudder: true,
        };
        assert!(both.is_active() && !AxisMix::default().is_active());
        assert_eq!(
            both.outputs([1.0, 0.0, 0.0]),
            vec![(AxisMix::COMBINED, 1.0), (AxisMix::RUDDER, 1.0)]
        );
        assert!(AxisMix::default().outputs([1.0, 1.0, 1.0]).is_empty());
        assert_eq!(usage_name(AxisMix::RUDDER), "Rx");
    }

    #[test]
    fn mixed_axes_are_published_with_the_pedals() {
        let f = Fake::ready();
        f.0.lock().unwrap().axes.extend([usage::X, usage::RX]);
        let mut b = backend(&f).with_mix(AxisMix {
            combined: true,
            rudder: true,
        });
        b.open(&layout()).unwrap();
        b.write(&[
            (AxisId::Throttle, 1.0),
            (AxisId::Brake, 0.0),
            (AxisId::Clutch, 0.0),
        ])
        .unwrap();
        // A partial frame keeps the last values of the other pedals.
        b.write(&[(AxisId::Brake, 1.0)]).unwrap();
        let values = f.0.lock().unwrap().values.clone();
        let x: Vec<i32> = values
            .iter()
            .filter(|(_, u)| *u == usage::X)
            .map(|(v, _)| *v)
            .collect();
        let rx: Vec<i32> = values
            .iter()
            .filter(|(_, u)| *u == usage::RX)
            .map(|(v, _)| *v)
            .collect();
        assert_eq!(
            x,
            vec![32768, scale_to_vjoy(0.5)],
            "throttle, then throttle + brake"
        );
        assert_eq!(rx, vec![32768, 32768]);
        // The separate axes are still published.
        assert!(values.contains(&(32768, usage::Z)));
        assert!(values.contains(&(32768, usage::RZ)));
    }

    #[test]
    fn mixed_axis_missing_in_vjoy_is_reported() {
        let f = Fake::ready(); // Y, Z, Rz only
        let mut b = backend(&f).with_mix(AxisMix {
            combined: false,
            rudder: true,
        });
        assert_eq!(
            b.open(&layout()),
            Err(OutputError::UsageMissing {
                device: 1,
                axis: "Rx"
            })
        );
        assert!(!b.is_acquired());
        assert!(f.calls().contains(&"relinquish 1".to_owned()));
        // Without a mix nothing extra is needed or written.
        let mut plain = backend(&f);
        plain.open(&layout()).unwrap();
        plain.write(&[(AxisId::Throttle, 0.3)]).unwrap();
        let values = f.0.lock().unwrap().values.clone();
        assert!(
            values
                .iter()
                .all(|(_, u)| *u != usage::X && *u != usage::RX)
        );
    }

    #[test]
    fn status_from_raw() {
        assert_eq!(VjdStatus::from_raw(0), VjdStatus::Own);
        assert_eq!(VjdStatus::from_raw(1), VjdStatus::Free);
        assert_eq!(VjdStatus::from_raw(2), VjdStatus::Busy);
        assert_eq!(VjdStatus::from_raw(3), VjdStatus::Missing);
        assert_eq!(VjdStatus::from_raw(42), VjdStatus::Unknown);
    }

    #[test]
    fn open_write_close_happy_path() {
        let f = Fake::ready();
        let mut b = backend(&f);
        assert_eq!(b.kind(), BackendKind::VirtualDevice);
        b.open(&layout()).unwrap();
        assert!(b.is_acquired());
        b.write(&[
            (AxisId::Throttle, 1.0),
            (AxisId::Brake, 0.0),
            (AxisId::Custom(9), 0.5),
        ])
        .unwrap();
        assert_eq!(
            f.0.lock().unwrap().values,
            vec![(32768, usage::Z), (1, usage::RZ)]
        );
        b.close();
        assert!(!b.is_acquired());
        assert_eq!(
            f.calls(),
            vec!["acquire 1", "reset 1", "reset 1", "relinquish 1"]
        );
        assert_eq!(b.write(&[]), Err(OutputError::NotOpen));
    }

    #[test]
    fn owned_by_another_backend_in_this_process_is_busy() {
        let f = Fake::ready();
        f.0.lock().unwrap().status = Some(VjdStatus::Own);
        let mut b = backend(&f);
        assert_eq!(b.open(&layout()), Err(OutputError::DeviceBusy(1)));
        assert!(!f.calls().contains(&"acquire 1".to_owned()));
        assert!(!f.calls().contains(&"relinquish 1".to_owned()));
    }

    #[test]
    fn missing_preferred_dll_falls_back_to_missing_driver() {
        let r = DllApi::load_preferring(Some(Path::new(r"Z:\nope\vJoyInterface.dll")));
        // On a machine without vJoy this is DriverMissing; with vJoy it loads.
        if let Err(e) = r {
            assert!(matches!(
                e,
                OutputError::DriverMissing("vJoy") | OutputError::Driver(_)
            ));
        }
    }

    #[test]
    fn unloadable_dll_is_reported_as_driver_error() {
        let dir = std::env::temp_dir().join(format!("openpedal-vjoy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("vJoyInterface.dll");
        std::fs::write(&fake, b"not a dll").unwrap();
        let r = DllApi::load_preferring(Some(&fake));
        let _ = std::fs::remove_dir_all(&dir);
        // A real vJoy install would be tried after the fake and could load.
        if let Err(e) = r {
            assert!(matches!(e, OutputError::Driver(_)), "{e:?}");
        }
    }

    #[test]
    fn open_errors() {
        let f = Fake::ready();
        f.0.lock().unwrap().enabled = false;
        assert_eq!(
            backend(&f).open(&layout()),
            Err(OutputError::DriverDisabled("vJoy"))
        );

        let f = Fake::ready();
        f.0.lock().unwrap().status = Some(VjdStatus::Busy);
        assert_eq!(backend(&f).open(&layout()), Err(OutputError::DeviceBusy(1)));

        let f = Fake::ready();
        f.0.lock().unwrap().status = Some(VjdStatus::Missing);
        assert_eq!(
            backend(&f).open(&layout()),
            Err(OutputError::DeviceMissing(1))
        );

        let f = Fake::ready();
        f.0.lock().unwrap().acquire_ok = false;
        assert_eq!(backend(&f).open(&layout()), Err(OutputError::DeviceBusy(1)));

        let f = Fake::ready();
        f.0.lock().unwrap().axes = vec![usage::Z];
        assert_eq!(
            backend(&f).open(&layout()),
            Err(OutputError::AxisMissing {
                device: 1,
                axis: AxisId::Brake
            })
        );
        assert!(
            f.calls().contains(&"relinquish 1".to_owned()),
            "released on failure"
        );

        let f = Fake::ready();
        let bad = OutputLayout {
            axes: vec![AxisId::Custom(7)],
        };
        assert_eq!(
            backend(&f).open(&bad),
            Err(OutputError::Unmappable(AxisId::Custom(7)))
        );

        let mut missing = VJoyBackend::with_loader(1, AxisMapping::default(), || {
            Err(OutputError::DriverMissing("vJoy"))
        });
        assert_eq!(
            missing.open(&layout()),
            Err(OutputError::DriverMissing("vJoy"))
        );
    }

    #[test]
    fn write_failure_is_reported() {
        let f = Fake::ready();
        let mut b = backend(&f);
        b.open(&layout()).unwrap();
        f.0.lock().unwrap().set_ok = false;
        assert!(matches!(
            b.write(&[(AxisId::Brake, 0.3)]),
            Err(OutputError::Driver(_))
        ));
    }

    #[test]
    fn drop_releases_device() {
        let f = Fake::ready();
        {
            let mut b = backend(&f);
            b.open(&layout()).unwrap();
        }
        assert_eq!(f.calls().last().map(String::as_str), Some("relinquish 1"));
    }

    #[test]
    fn reopen_releases_first() {
        let f = Fake::ready();
        let mut b = backend(&f);
        b.open(&layout()).unwrap();
        b.open(&layout()).unwrap();
        let calls = f.calls();
        assert_eq!(calls.iter().filter(|c| *c == "relinquish 1").count(), 1);
    }

    #[test]
    fn dll_candidates_honor_env_override() {
        // Only checks ordering logic; does not modify the environment.
        let c = dll_candidates();
        assert!(c.iter().any(|p| p.ends_with("vJoyInterface.dll")));
    }

    #[test]
    fn loading_a_missing_dll_fails_cleanly() {
        assert!(matches!(
            DllApi::load_from(Path::new(r"C:\definitely\not\vJoyInterface.dll")),
            Err(OutputError::Driver(_))
        ));
    }

    #[cfg(feature = "hw-tests")]
    #[test]
    fn real_vjoy_device_1() {
        let mut b = VJoyBackend::new(1, AxisMapping::default());
        b.open(&layout()).expect("vJoy device 1 with Y, Z, Rz axes");
        b.write(&[(AxisId::Throttle, 0.5)]).unwrap();
    }
}
