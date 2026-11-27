//! `openpedal` – developer and contributor tool.

use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use openpedal_cli::{Cli, Command, ProbeOptions, format_rows, probe, record, replay_files};
use openpedal_devices::DeviceRegistry;
use openpedal_hid::HidApiBackend;

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Probe {
            descriptor,
            all,
            features,
        } => {
            let backend = HidApiBackend::new()?;
            let opts = ProbeOptions {
                descriptor,
                all,
                features,
            };
            print!(
                "{}",
                probe(&backend, &DeviceRegistry::with_builtins(), opts)?
            );
        }
        Command::Record {
            vid,
            pid,
            seconds,
            output,
        } => {
            let backend = HidApiBackend::new()?;
            eprintln!(
                "Recording {vid:04X}:{pid:04X} for {seconds} s: press each pedal fully, slowly..."
            );
            let rec = record(&backend, vid, pid, Duration::from_secs(seconds))?;
            let file = std::fs::File::create(&output)
                .with_context(|| format!("creating {}", output.display()))?;
            rec.write_to(std::io::BufWriter::new(file))?;
            eprintln!(
                "Saved {} reports to {}",
                rec.reports.len(),
                output.display()
            );
        }
        Command::Replay {
            recording,
            device,
            profile,
            data_dir,
            no_saved_calibration,
            limit,
        } => {
            let root = if no_saved_calibration {
                None
            } else {
                Some(match data_dir {
                    Some(dir) => openpedal_storage::Paths::at(dir),
                    None => openpedal_storage::Paths::resolve()?,
                })
            };
            let rows = replay_files(&recording, &device, profile.as_deref(), root.as_ref())?;
            print!("{}", format_rows(&rows, limit));
        }
        Command::Release { action } => openpedal_cli::release::run(action)?,
    }
    Ok(())
}
