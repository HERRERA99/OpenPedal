//! Library side of the `openpedal` CLI, so commands are unit-testable.
//!
//! * [`probe`] – list HID devices and, optionally, their parsed descriptors.
//! * [`replay`] – decode and process a `.oprec` recording.
//! * [`record`] – capture a device to a `.oprec` file.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use openpedal_core::{AxisConfig, AxisId, AxisPipeline};
use openpedal_devices::{AxisFrame, DeviceDefinition, DeviceRegistry, HidDeviceInfo, descriptor};
use openpedal_hid::HidBackend;
use openpedal_hid::recording::Recording;
use openpedal_storage::{DeviceCalibrations, Profile, resolve};

pub mod release;

/// Command-line interface.
#[derive(Debug, Parser)]
#[command(name = "openpedal", version, about = "OpenPedal device tool")]
pub struct Cli {
    /// Subcommand.
    #[command(subcommand)]
    pub command: Command,
}

/// Subcommands.
#[derive(Debug, Subcommand, PartialEq, Eq)]
pub enum Command {
    /// List HID devices.
    Probe {
        /// Also dump and parse each device's report descriptor.
        #[arg(long)]
        descriptor: bool,
        /// Show every HID interface, not only game controllers.
        #[arg(long)]
        all: bool,
        /// Also read each feature report (GET_FEATURE only, nothing is ever
        /// written to the device). Implies `--descriptor`.
        #[arg(long)]
        features: bool,
    },
    /// Record a device's input reports to a `.oprec` file.
    Record {
        /// Vendor id (hex, e.g. 044F).
        #[arg(long, value_parser = parse_hex_u16)]
        vid: u16,
        /// Product id (hex).
        #[arg(long, value_parser = parse_hex_u16)]
        pid: u16,
        /// Duration in seconds.
        #[arg(long, default_value_t = 10)]
        seconds: u64,
        /// Output file.
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Decode and process a recording with a device definition.
    Replay {
        /// Recording file.
        recording: PathBuf,
        /// Device definition TOML.
        #[arg(long)]
        device: PathBuf,
        /// Optional profile TOML applied on top of the definition defaults.
        #[arg(long)]
        profile: Option<PathBuf>,
        /// OpenPedal data root to read the device-default calibration from
        /// (the app's `--data-dir`). Defaults to the standard location.
        #[arg(long)]
        data_dir: Option<PathBuf>,
        /// Ignore the saved device-default calibration (use native ranges).
        #[arg(long)]
        no_saved_calibration: bool,
        /// Print at most this many rows.
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Maintainer commands for signed update manifests.
    Release {
        /// Release action.
        #[command(subcommand)]
        action: release::ReleaseCommand,
    },
}

/// Parses a hex `u16`, with or without a `0x` prefix.
pub fn parse_hex_u16(s: &str) -> Result<u16, String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(t, 16).map_err(|e| format!("invalid hex id `{s}`: {e}"))
}

/// Formats the device list for `probe`.
/// What `probe` prints besides the device list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProbeOptions {
    /// Dump and parse report descriptors.
    pub descriptor: bool,
    /// List every HID interface, not only game controllers.
    pub all: bool,
    /// Read feature reports (read-only).
    pub features: bool,
}

/// Lists HID devices, marking the supported ones.
pub fn probe(
    backend: &dyn HidBackend,
    registry: &DeviceRegistry,
    opts: ProbeOptions,
) -> Result<String> {
    let all = opts.all;
    let with_descriptor = opts.descriptor || opts.features;
    let devices = backend.enumerate().context("enumerating HID devices")?;
    let mut out = String::new();
    let mut supported = 0;
    let mut shown = 0;
    for d in &devices {
        let def = registry.find(d);
        if !all && !d.is_game_controller() && def.is_none() {
            continue;
        }
        shown += 1;
        supported += usize::from(def.is_some());
        let _ = writeln!(
            out,
            "{:04X}:{:04X}  usage {:04X}:{:04X}  {}{}",
            d.vendor_id,
            d.product_id,
            d.usage_page,
            d.usage,
            d.display_name(),
            def.map(|x| format!("  [supported: {}]", x.id))
                .unwrap_or_default()
        );
        let _ = writeln!(out, "    path: {}", d.path);
        if let Some(sn) = d.serial_number.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = writeln!(out, "    serial: {sn}");
        }
        if with_descriptor {
            describe(backend, d, opts.features, &mut out);
        }
    }
    if shown == 0 {
        out.push_str("No game controllers found. Use --all to list every HID interface.\n");
    }
    if supported == 0 {
        out.push_str("No supported device connected.\n");
    }
    Ok(out)
}

fn describe(backend: &dyn HidBackend, d: &HidDeviceInfo, features: bool, out: &mut String) {
    let reader = match backend.open(d) {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(out, "    descriptor: unavailable ({e})");
            return;
        }
    };
    let desc = match reader.report_descriptor() {
        Ok(desc) => desc,
        Err(e) => {
            let _ = writeln!(out, "    descriptor: unavailable ({e})");
            return;
        }
    };
    let _ = writeln!(
        out,
        "    descriptor ({} bytes): {}",
        desc.len(),
        openpedal_hid::encode_hex(&desc)
    );
    match descriptor::parse(&desc) {
        Ok(layout) => {
            for f in &layout.fields {
                let _ = writeln!(
                    out,
                    "      {:?} id={} page={:#06x} usage={:#06x} bits={}@{} logical={}..={}",
                    f.kind,
                    f.report_id,
                    f.usage_page,
                    f.usage,
                    f.bit_size,
                    f.bit_offset,
                    f.logical_min,
                    f.logical_max
                );
            }
            let ids = layout.feature_report_ids();
            if !ids.is_empty() {
                let _ = writeln!(out, "      feature reports: {ids:?}");
            }
            if features {
                for id in ids {
                    let len = layout.report_len(descriptor::ReportKind::Feature, id);
                    match reader.feature_report(id, len) {
                        Ok(p) => {
                            let _ = writeln!(
                                out,
                                "      feature {id} ({} bytes): {}",
                                p.len(),
                                openpedal_hid::encode_hex(&p)
                            );
                        }
                        Err(e) => {
                            let _ = writeln!(out, "      feature {id}: unreadable ({e})");
                        }
                    }
                }
            }
        }
        Err(e) => {
            let _ = writeln!(out, "      parse error: {e}");
        }
    }
}

/// One processed row of a replay.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayRow {
    /// Timestamp in microseconds.
    pub t_us: u64,
    /// `(axis, raw, output)` for every axis seen so far.
    pub axes: Vec<(AxisId, i32, f32)>,
}

/// Decodes and processes a recording.
pub fn replay(
    rec: &Recording,
    def: &DeviceDefinition,
    configs: &BTreeMap<AxisId, AxisConfig>,
) -> Result<Vec<ReplayRow>> {
    let desc = (!rec.descriptor.is_empty()).then_some(rec.descriptor.as_slice());
    let mut driver = DeviceRegistry::create_driver(def, desc).context("creating driver")?;
    let axes = driver.descriptor().axes.clone();
    let mut pipelines = Vec::with_capacity(axes.len());
    for a in &axes {
        let cfg = configs
            .get(&a.id)
            .cloned()
            .unwrap_or_else(|| def.default_config(a.id));
        pipelines
            .push(AxisPipeline::new(&cfg, a.native).with_context(|| format!("axis {}", a.id))?);
    }
    let mut frame = AxisFrame::new(axes.len());
    let mut rows = Vec::new();
    for (t, report) in &rec.reports {
        if driver.decode(report, &mut frame)? == 0 {
            continue;
        }
        let values = axes
            .iter()
            .zip(pipelines.iter_mut())
            .zip(&frame.values)
            .filter_map(|((a, p), v)| v.map(|raw| (a.id, raw, p.process(raw))))
            .collect();
        rows.push(ReplayRow {
            t_us: *t,
            axes: values,
        });
    }
    Ok(rows)
}

/// Formats replay rows as a table.
pub fn format_rows(rows: &[ReplayRow], limit: usize) -> String {
    let mut out = String::new();
    for r in rows.iter().take(limit) {
        let _ = write!(out, "{:>9.3}s", r.t_us as f64 / 1e6);
        for (a, raw, y) in &r.axes {
            let _ = write!(out, "  {a}={raw:>6} -> {:>5.1}%", y * 100.0);
        }
        out.push('\n');
    }
    if rows.len() > limit {
        let _ = writeln!(out, "... {} more rows", rows.len() - limit);
    }
    out
}

/// Loads a definition, recording and optional profile, then replays.
///
/// `calibration_root` is where the app stores device-default calibrations;
/// with `None` the native ranges are used. Passing the app's root makes the
/// replay resolve exactly like the app (review R40).
pub fn replay_files(
    recording: &Path,
    device: &Path,
    profile: Option<&Path>,
    calibration_root: Option<&openpedal_storage::Paths>,
) -> Result<Vec<ReplayRow>> {
    let def_text =
        std::fs::read_to_string(device).with_context(|| format!("reading {}", device.display()))?;
    let def = DeviceDefinition::from_toml(&def_text)?;
    let rec_file = std::fs::File::open(recording)
        .with_context(|| format!("reading {}", recording.display()))?;
    let rec = Recording::read_from(std::io::BufReader::new(rec_file))?;
    let profile = match profile {
        Some(p) => {
            let text =
                std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?;
            Some(toml::from_str::<Profile>(&text).context("parsing profile")?)
        }
        None => None,
    };
    let calibrations = match calibration_root {
        Some(paths) => DeviceCalibrations::load(paths, &def.id)
            .with_context(|| format!("reading the saved calibration of {}", def.id))?,
        None => DeviceCalibrations::default(),
    };
    let configs = resolve(&def, profile.as_ref(), &calibrations)?;
    replay(&rec, &def, &configs)
}

/// Records a device matching `vid:pid`.
pub fn record(
    backend: &dyn HidBackend,
    vid: u16,
    pid: u16,
    duration: Duration,
) -> Result<Recording> {
    let devices = backend.enumerate()?;
    let Some(info) = devices
        .iter()
        .find(|d| d.vendor_id == vid && d.product_id == pid)
    else {
        bail!("no device {vid:04X}:{pid:04X} connected (run `openpedal probe`)");
    };
    let mut reader = backend.open(info)?;
    Ok(Recording::capture(info.clone(), reader.as_mut(), duration)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_hid::{MockHidBackend, ReadStep, simulated_descriptor};

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/t3pm-real.oprec")
    }
    fn t3pm_def() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../devices/thrustmaster-t3pm.toml")
    }

    #[test]
    fn parses_arguments() {
        let c = Cli::try_parse_from(["openpedal", "probe", "--descriptor"]).unwrap();
        assert_eq!(
            c.command,
            Command::Probe {
                descriptor: true,
                all: false,
                features: false
            }
        );
        let c = Cli::try_parse_from([
            "openpedal",
            "record",
            "--vid",
            "044F",
            "--pid",
            "0x1234",
            "-o",
            "x.oprec",
        ])
        .unwrap();
        assert_eq!(
            c.command,
            Command::Record {
                vid: 0x044F,
                pid: 0x1234,
                seconds: 10,
                output: "x.oprec".into()
            }
        );
        let c =
            Cli::try_parse_from(["openpedal", "replay", "r.oprec", "--device", "d.toml"]).unwrap();
        assert!(matches!(
            c.command,
            Command::Replay {
                limit: 50,
                profile: None,
                ..
            }
        ));
        assert!(
            Cli::try_parse_from([
                "openpedal",
                "record",
                "--vid",
                "zz",
                "--pid",
                "1",
                "-o",
                "x"
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["openpedal"]).is_err());
    }

    #[test]
    fn hex_parsing() {
        assert_eq!(parse_hex_u16("044F"), Ok(0x044F));
        assert_eq!(parse_hex_u16("0xffff"), Ok(0xFFFF));
        assert!(parse_hex_u16("10000").is_err());
        assert!(parse_hex_u16("").is_err());
    }

    #[test]
    fn probe_lists_supported_and_filters() {
        let m = MockHidBackend::new();
        m.add_device(
            HidDeviceInfo {
                path: "sim".into(),
                vendor_id: 0x1209,
                product_id: 0x0001,
                usage_page: 1,
                usage: 4,
                product: Some("Sim".into()),
                ..Default::default()
            },
            simulated_descriptor(),
        );
        m.add_device(
            HidDeviceInfo {
                path: "kbd".into(),
                usage_page: 1,
                usage: 6,
                ..Default::default()
            },
            vec![],
        );
        let reg = DeviceRegistry::with_builtins();
        let desc = ProbeOptions {
            descriptor: true,
            ..Default::default()
        };
        let all = ProbeOptions {
            all: true,
            ..Default::default()
        };
        let out = probe(&m, &reg, desc).unwrap();
        assert!(out.contains("[supported: openpedal-simulator]"), "{out}");
        assert!(
            out.contains("Input id=0 page=0x0001 usage=0x0032 bits=16@0"),
            "{out}"
        );
        assert!(!out.contains("kbd"));
        let all = probe(&m, &reg, all).unwrap();
        assert!(all.contains("kbd"));
        let empty = probe(&MockHidBackend::new(), &reg, ProbeOptions::default()).unwrap();
        assert!(empty.contains("No game controllers found"));
        assert!(empty.contains("No supported device connected"));
        m.set_enumerate_failure(true);
        assert!(probe(&m, &reg, ProbeOptions::default()).is_err());
    }

    #[test]
    fn probe_reads_feature_reports_read_only() {
        // The real T3PM descriptor: one 63-byte feature report without id.
        let hex = "05010905a101093209350936150026ff03350046ff037510950381020600ff0920\
                   150026ff037508952581020921150026ff0375089520910206f0ff0940150026\
                   ff0075089501b1020947150026ff007508953eb102c0";
        let desc: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let m = MockHidBackend::new();
        let info = HidDeviceInfo {
            path: "t3pm".into(),
            vendor_id: 0x044F,
            product_id: 0xB678,
            usage_page: 1,
            usage: 5,
            ..Default::default()
        };
        m.add_device(info, desc);
        let mut payload = vec![0u8; 70];
        payload[0] = 0xAB;
        m.set_feature_report("t3pm", 0, payload);
        let out = probe(
            &m,
            &DeviceRegistry::with_builtins(),
            ProbeOptions {
                features: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(out.contains("feature reports: [0]"), "{out}");
        assert!(!out.contains("serial:"), "no serial, no line");
        assert!(out.contains("feature 0 (63 bytes): ab00"), "{out}");
        let m2 = MockHidBackend::new();
        m2.add_device(
            HidDeviceInfo {
                path: "t3pm".into(),
                usage_page: 1,
                usage: 5,
                ..Default::default()
            },
            (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect(),
        );
        let out = probe(
            &m2,
            &DeviceRegistry::with_builtins(),
            ProbeOptions {
                features: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(out.contains("feature 0: unreadable"), "{out}");
    }

    /// Output of `axis` in every row.
    fn series(rows: &[ReplayRow], axis: AxisId) -> Vec<(i32, f32)> {
        rows.iter()
            .filter_map(|r| r.axes.iter().find(|a| a.0 == axis).map(|a| (a.1, a.2)))
            .collect()
    }

    /// Golden test on a real T3PM capture (M0, `tests/fixtures/t3pm-real.oprec`):
    /// rows 0..349 press only the throttle, 349..438 only the brake, and the
    /// rest are free sweeps (the only clutch movement).
    #[test]
    fn replay_real_t3pm_fixture() {
        let rows = replay_files(&fixture(), &t3pm_def(), None, None).unwrap();
        assert_eq!(rows.len(), 614);
        let (thr, brk, clu) = (
            series(&rows, AxisId::Throttle),
            series(&rows, AxisId::Brake),
            series(&rows, AxisId::Clutch),
        );
        let max = |v: &[(i32, f32)]| v.iter().map(|x| x.1).fold(0.0f32, f32::max);
        // Segment 1: throttle only, pressed to the floor.
        assert_eq!(max(&thr[..349]), 1.0);
        assert_eq!(max(&brk[..349]), 0.0);
        assert_eq!(max(&clu[..349]), 0.0);
        // Segment 2: brake only.
        assert_eq!(max(&brk[349..438]), 1.0);
        assert_eq!(max(&thr[349..438]), 0.0);
        assert_eq!(max(&clu[349..438]), 0.0);
        // Segment 3: the clutch reaches full travel too.
        assert_eq!(max(&clu[438..]), 1.0);
        // Raw values are inverted by the definition: 1023 at rest reads 0,
        // and the clutch's resting ~1005 is inside the lower dead zone.
        assert_eq!(rows.last().unwrap().axes.len(), 3);
        for v in [&thr, &brk, &clu] {
            assert_eq!(v.last().unwrap().1, 0.0, "released at the end");
        }
        assert_eq!(clu[0], (1005, 0.0));
        // Regression pin: the first throttle sample (raw 713).
        assert_eq!(thr[0].0, 713);
        assert!((thr[0].1 - 0.2953).abs() < 1e-3, "{}", thr[0].1);
        let txt = format_rows(&rows, 3);
        assert!(txt.contains("brake="));
        assert!(txt.contains("more rows"));
    }

    #[test]
    fn replay_uses_saved_device_calibration() {
        let d = tempfile::tempdir().unwrap();
        let paths = openpedal_storage::Paths::at(d.path());
        let plain = replay_files(&fixture(), &t3pm_def(), None, Some(&paths)).unwrap();
        let native = replay_files(&fixture(), &t3pm_def(), None, None).unwrap();
        assert_eq!(plain.len(), native.len(), "no saved file: same as native");
        let mut dc = DeviceCalibrations::default();
        // A narrower brake range (the pedal is inverted: 100 = full press)
        // saturates earlier than the native one.
        dc.axes.insert(
            AxisId::Brake,
            openpedal_core::Calibration {
                min: 100,
                max: 1023,
            },
        );
        dc.save(&paths, "thrustmaster-t3pm").unwrap();
        let calibrated = replay_files(&fixture(), &t3pm_def(), None, Some(&paths)).unwrap();
        let max_brake = |rows: &[ReplayRow]| {
            rows.iter()
                .filter_map(|r| r.axes.iter().find(|a| a.0 == AxisId::Brake).map(|a| a.2))
                .fold(0.0f32, f32::max)
        };
        let saturated = |rows: &[ReplayRow]| {
            rows.iter()
                .filter(|r| r.axes.iter().any(|a| a.0 == AxisId::Brake && a.2 >= 1.0))
                .count()
        };
        assert!(max_brake(&calibrated) >= 1.0);
        assert!(saturated(&calibrated) > saturated(&native));
    }

    #[test]
    fn replay_with_profile_override() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("p.toml");
        std::fs::write(
            &p,
            "schema_version = 1\nname = \"inv\"\ndevice = \"thrustmaster-t3pm\"\n\
             created = \"2026-01-01T00:00:00Z\"\nmodified = \"2026-01-01T00:00:00Z\"\n\
             [axes.throttle]\ninvert = false\ndeadzone = { lower = 0.0, upper = 0.0 }\n",
        )
        .unwrap();
        let rows = replay_files(&fixture(), &t3pm_def(), Some(&p), None).unwrap();
        let last = rows
            .last()
            .unwrap()
            .axes
            .iter()
            .find(|a| a.0 == AxisId::Throttle)
            .unwrap();
        assert_eq!(
            (last.1, last.2),
            (1023, 1.0),
            "with the definition's inversion overridden, rest reads 100 %"
        );
        std::fs::write(&p, "schema_version = 1\nname = \"x\"\ndevice = \"other\"\ncreated = \"2026-01-01T00:00:00Z\"\nmodified = \"2026-01-01T00:00:00Z\"\n").unwrap();
        assert!(
            replay_files(&fixture(), &t3pm_def(), Some(&p), None).is_err(),
            "wrong device rejected"
        );
    }

    #[test]
    fn record_from_mock() {
        let m = MockHidBackend::new();
        let info = HidDeviceInfo {
            path: "p".into(),
            vendor_id: 1,
            product_id: 2,
            ..Default::default()
        };
        m.add_device(info, vec![]);
        m.push_reads("p", [ReadStep::Report(vec![7])]);
        let rec = record(&m, 1, 2, Duration::from_millis(20)).unwrap();
        assert_eq!(rec.reports.len(), 1);
        assert!(record(&m, 9, 9, Duration::from_millis(1)).is_err());
    }
}
