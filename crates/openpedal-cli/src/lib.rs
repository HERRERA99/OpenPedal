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
}

/// Parses a hex `u16`, with or without a `0x` prefix.
pub fn parse_hex_u16(s: &str) -> Result<u16, String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(t, 16).map_err(|e| format!("invalid hex id `{s}`: {e}"))
}

/// Formats the device list for `probe`.
pub fn probe(
    backend: &dyn HidBackend,
    registry: &DeviceRegistry,
    with_descriptor: bool,
    all: bool,
) -> Result<String> {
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
        if with_descriptor {
            describe(backend, d, &mut out);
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

fn describe(backend: &dyn HidBackend, d: &HidDeviceInfo, out: &mut String) {
    let desc = match backend.open(d).and_then(|r| r.report_descriptor()) {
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
            let features = layout.feature_report_ids();
            if !features.is_empty() {
                let _ = writeln!(out, "      feature reports: {features:?}");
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
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/t3pm-synthetic.oprec")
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
                all: false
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
        let out = probe(&m, &reg, true, false).unwrap();
        assert!(out.contains("[supported: openpedal-simulator]"), "{out}");
        assert!(
            out.contains("Input id=0 page=0x0001 usage=0x0032 bits=16@0"),
            "{out}"
        );
        assert!(!out.contains("kbd"));
        let all = probe(&m, &reg, false, true).unwrap();
        assert!(all.contains("kbd"));
        let empty = probe(&MockHidBackend::new(), &reg, false, false).unwrap();
        assert!(empty.contains("No game controllers found"));
        assert!(empty.contains("No supported device connected"));
        m.set_enumerate_failure(true);
        assert!(probe(&m, &reg, false, false).is_err());
    }

    #[test]
    fn replay_synthetic_t3pm_fixture() {
        let rows = replay_files(&fixture(), &t3pm_def(), None, None).unwrap();
        assert!(rows.len() >= 100, "{}", rows.len());
        // The fixture sweeps the brake from rest to full and back.
        let brake: Vec<f32> = rows
            .iter()
            .filter_map(|r| r.axes.iter().find(|a| a.0 == AxisId::Brake).map(|a| a.2))
            .collect();
        assert!(brake.contains(&0.0));
        assert!(brake.contains(&1.0));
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
        // A narrow brake range saturates much earlier than the native one.
        dc.axes.insert(
            AxisId::Brake,
            openpedal_core::Calibration { min: 0, max: 1000 },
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
             [axes.throttle]\ninvert = true\ndeadzone = { lower = 0.0, upper = 0.0 }\n",
        )
        .unwrap();
        let rows = replay_files(&fixture(), &t3pm_def(), Some(&p), None).unwrap();
        let first = rows[0]
            .axes
            .iter()
            .find(|a| a.0 == AxisId::Throttle)
            .unwrap();
        assert_eq!(first.2, 1.0, "throttle at rest reads 100 % when inverted");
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
