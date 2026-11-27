//! Device drivers: turn raw HID reports into raw axis values.

use openpedal_core::{AxisId, RawRange};
use thiserror::Error;

use crate::bits;
use crate::definition::{AxisDefinition, Capabilities, DeviceDefinition};
use crate::descriptor::{self, DescriptorError, ReportLayout};

/// Static description of a driver's device.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceDescriptor {
    /// Device definition id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Vendor.
    pub vendor: String,
    /// Axes in decode order.
    pub axes: Vec<AxisDescriptor>,
    /// Capabilities.
    pub capabilities: Capabilities,
    /// Whether the definition still holds unverified values.
    pub placeholder: bool,
}

/// One decoded axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisDescriptor {
    /// Logical id.
    pub id: AxisId,
    /// Native logical range.
    pub native: RawRange,
}

/// Latest raw value per axis, indexed like [`DeviceDescriptor::axes`].
///
/// Allocated once per session and reused, so decoding does not allocate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxisFrame {
    /// `None` until the axis has been seen in a report.
    pub values: Vec<Option<i32>>,
}

impl AxisFrame {
    /// A frame for `n` axes with no values yet.
    pub fn new(n: usize) -> Self {
        Self {
            values: vec![None; n],
        }
    }
}

/// Errors decoding a single report.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DecodeError {
    /// The report is shorter than the layout requires.
    #[error("report too short for axis `{axis}` ({len} bytes)")]
    ShortReport {
        /// Axis that could not be read.
        axis: AxisId,
        /// Report length in bytes.
        len: usize,
    },
    /// Empty report.
    #[error("empty report")]
    Empty,
}

/// Errors creating a driver.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DriverError {
    /// The report descriptor could not be parsed.
    #[error("invalid report descriptor: {0}")]
    Descriptor(#[from] DescriptorError),
    /// An axis could not be located.
    #[error(
        "axis `{axis}` (usage page {page:#06x}, usage {usage:#06x}) not found in the report descriptor"
    )]
    AxisNotFound {
        /// Axis.
        axis: AxisId,
        /// Usage page searched.
        page: u16,
        /// Usage searched.
        usage: u16,
    },
    /// No descriptor was available and the definition has no explicit layout.
    #[error("axis `{0}` needs a report descriptor or an explicit offset_bits/bits layout")]
    NoLayout(AxisId),
}

/// Decodes reports of one device.
pub trait DeviceDriver: Send {
    /// Static information about the device.
    fn descriptor(&self) -> &DeviceDescriptor;

    /// Decodes one input report into `frame`.
    ///
    /// Returns how many axes were updated (0 for reports that carry none of
    /// the configured axes, e.g. another report id).
    fn decode(&mut self, report: &[u8], frame: &mut AxisFrame) -> Result<usize, DecodeError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ResolvedAxis {
    report_id: u8,
    bit_offset: usize,
    bit_size: usize,
    signed: bool,
}

/// Driver for devices fully described by a [`DeviceDefinition`].
#[derive(Debug, Clone)]
pub struct GenericHidDriver {
    descriptor: DeviceDescriptor,
    axes: Vec<ResolvedAxis>,
    uses_report_ids: bool,
}

impl GenericHidDriver {
    /// Creates a driver from a definition and the device's report
    /// descriptor (if the OS could provide one).
    ///
    /// Explicit `offset_bits`/`bits` in the definition take precedence over
    /// the descriptor.
    pub fn new(
        def: &DeviceDefinition,
        report_descriptor: Option<&[u8]>,
    ) -> Result<Self, DriverError> {
        // The descriptor is only needed for axes without an explicit layout,
        // so a broken descriptor cannot defeat a complete explicit override
        // (review R20).
        let needs_descriptor = def
            .axes
            .iter()
            .any(|a| a.offset_bits.is_none() || a.bits.is_none());
        let layout = match report_descriptor {
            Some(d) if needs_descriptor && !d.is_empty() => Some(descriptor::parse(d)?),
            _ => None,
        };
        let mut axes = Vec::with_capacity(def.axes.len());
        let mut descs = Vec::with_capacity(def.axes.len());
        let mut explicit_ids = false;
        for a in &def.axes {
            let (resolved, native) = resolve_axis(a, layout.as_ref())?;
            explicit_ids |= a.offset_bits.is_some() && resolved.report_id != 0;
            axes.push(resolved);
            descs.push(AxisDescriptor { id: a.id, native });
        }
        let uses_report_ids = layout.as_ref().is_some_and(|l| l.uses_report_ids) || explicit_ids;
        Ok(Self {
            descriptor: DeviceDescriptor {
                id: def.id.clone(),
                name: def.name.clone(),
                vendor: def.vendor.clone(),
                axes: descs,
                capabilities: def.capabilities.clone(),
                placeholder: def.placeholder,
            },
            axes,
            uses_report_ids,
        })
    }

    /// Whether reports start with a report-id byte.
    pub fn uses_report_ids(&self) -> bool {
        self.uses_report_ids
    }
}

fn resolve_axis(
    a: &AxisDefinition,
    layout: Option<&ReportLayout>,
) -> Result<(ResolvedAxis, RawRange), DriverError> {
    if let (Some(offset), Some(bits)) = (a.offset_bits, a.bits) {
        let native = match (a.logical_min, a.logical_max) {
            (Some(lo), Some(hi)) => RawRange::new(lo, hi),
            _ if a.signed => {
                // i64 math so bits = 32 cannot overflow (review R19).
                let half = 1i64 << (bits - 1);
                RawRange::new(
                    i32::try_from(-half).unwrap_or(i32::MIN),
                    i32::try_from(half - 1).unwrap_or(i32::MAX),
                )
            }
            _ => RawRange::unsigned_bits(bits as u32),
        };
        return Ok((
            ResolvedAxis {
                report_id: a.report_id.unwrap_or(0),
                bit_offset: offset,
                bit_size: bits,
                signed: a.signed,
            },
            native,
        ));
    }
    let usage = a.hid_usage.ok_or(DriverError::NoLayout(a.id))?;
    let layout = layout.ok_or(DriverError::NoLayout(a.id))?;
    let f = layout
        .find_input(a.hid_usage_page, usage)
        .ok_or(DriverError::AxisNotFound {
            axis: a.id,
            page: a.hid_usage_page,
            usage,
        })?;
    Ok((
        ResolvedAxis {
            report_id: f.report_id,
            bit_offset: f.bit_offset,
            bit_size: f.bit_size,
            signed: f.is_signed(),
        },
        RawRange::new(f.logical_min, f.logical_max),
    ))
}

impl DeviceDriver for GenericHidDriver {
    fn descriptor(&self) -> &DeviceDescriptor {
        &self.descriptor
    }

    fn decode(&mut self, report: &[u8], frame: &mut AxisFrame) -> Result<usize, DecodeError> {
        if report.is_empty() {
            return Err(DecodeError::Empty);
        }
        let (id, payload) = if self.uses_report_ids {
            (report[0], &report[1..])
        } else {
            (0, report)
        };
        if frame.values.len() != self.axes.len() {
            *frame = AxisFrame::new(self.axes.len());
        }
        let mut updated = 0;
        for (i, ax) in self.axes.iter().enumerate() {
            if ax.report_id != id {
                continue;
            }
            let v = bits::extract(payload, ax.bit_offset, ax.bit_size, ax.signed).ok_or(
                DecodeError::ShortReport {
                    axis: self.descriptor.axes[i].id,
                    len: report.len(),
                },
            )?;
            frame.values[i] = Some(v);
            updated += 1;
        }
        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptor::build_simple_axes_descriptor;

    fn def(extra_axes: &str) -> DeviceDefinition {
        DeviceDefinition::from_toml(&format!(
            r#"
schema_version = 1
[device]
id = "t"
name = "T"
vendor = "V"
[[device.match]]
vid = 1
pid = 2
{extra_axes}
"#
        ))
        .unwrap()
    }

    fn usage_axes() -> DeviceDefinition {
        def(r#"
[[axes]]
id = "throttle"
hid_usage = 0x32
[[axes]]
id = "brake"
hid_usage = 0x35
"#)
    }

    #[test]
    fn decodes_by_usage_from_descriptor() {
        let desc = build_simple_axes_descriptor(&[0x35, 0x32]);
        let mut d = GenericHidDriver::new(&usage_axes(), Some(&desc)).unwrap();
        assert!(!d.uses_report_ids());
        assert_eq!(d.descriptor().axes[0].native, RawRange::new(0, 65535));
        let mut f = AxisFrame::new(2);
        // brake (0x35) first in report = 0x1111, throttle (0x32) = 0x2222
        let n = d.decode(&[0x11, 0x11, 0x22, 0x22], &mut f).unwrap();
        assert_eq!(n, 2);
        assert_eq!(f.values, vec![Some(0x2222), Some(0x1111)]);
    }

    #[test]
    fn missing_usage_is_an_error() {
        let desc = build_simple_axes_descriptor(&[0x30]);
        assert!(matches!(
            GenericHidDriver::new(&usage_axes(), Some(&desc)),
            Err(DriverError::AxisNotFound { usage: 0x32, .. })
        ));
    }

    #[test]
    fn no_descriptor_and_no_layout_is_an_error() {
        assert!(matches!(
            GenericHidDriver::new(&usage_axes(), None),
            Err(DriverError::NoLayout(AxisId::Throttle))
        ));
        assert!(matches!(
            GenericHidDriver::new(&usage_axes(), Some(&[])),
            Err(DriverError::NoLayout(_))
        ));
    }

    #[test]
    fn invalid_descriptor_is_an_error() {
        assert!(matches!(
            GenericHidDriver::new(&usage_axes(), Some(&[0x05])),
            Err(DriverError::Descriptor(_))
        ));
    }

    #[test]
    fn explicit_layout_overrides_descriptor() {
        let d = def(r#"
[[axes]]
id = "throttle"
hid_usage = 0x32
offset_bits = 4
bits = 12
"#);
        // Descriptor says Z is at offset 0/16 bits, but explicit layout wins.
        let desc = build_simple_axes_descriptor(&[0x32]);
        let mut drv = GenericHidDriver::new(&d, Some(&desc)).unwrap();
        assert_eq!(drv.descriptor().axes[0].native, RawRange::new(0, 4095));
        let mut f = AxisFrame::new(1);
        drv.decode(&[0xC0, 0xAB], &mut f).unwrap();
        assert_eq!(f.values[0], Some(0xABC));
    }

    #[test]
    fn explicit_signed_and_logical_range() {
        let d = def(r#"
[[axes]]
id = "clutch"
offset_bits = 0
bits = 8
signed = true
[[axes]]
id = "brake"
offset_bits = 8
bits = 8
logical_min = 10
logical_max = 200
"#);
        let mut drv = GenericHidDriver::new(&d, None).unwrap();
        assert_eq!(drv.descriptor().axes[0].native, RawRange::new(-128, 127));
        assert_eq!(drv.descriptor().axes[1].native, RawRange::new(10, 200));
        let mut f = AxisFrame::new(2);
        drv.decode(&[0xFE, 0x64], &mut f).unwrap();
        assert_eq!(f.values, vec![Some(-2), Some(100)]);
    }

    #[test]
    fn explicit_signed_32_bit_does_not_overflow() {
        let d = def(r#"
[[axes]]
id = "clutch"
offset_bits = 0
bits = 32
signed = true
[[axes]]
id = "brake"
offset_bits = 32
bits = 32
"#);
        let mut drv = GenericHidDriver::new(&d, None).unwrap();
        assert_eq!(
            drv.descriptor().axes[0].native,
            RawRange::new(i32::MIN, i32::MAX)
        );
        assert_eq!(drv.descriptor().axes[1].native, RawRange::new(0, i32::MAX));
        let mut f = AxisFrame::new(2);
        drv.decode(&[0xFF, 0xFF, 0xFF, 0xFF, 1, 0, 0, 0], &mut f)
            .unwrap();
        assert_eq!(f.values, vec![Some(-1), Some(1)]);
    }

    #[test]
    fn complete_explicit_layout_ignores_broken_descriptor() {
        let d = def(r#"
[[axes]]
id = "throttle"
offset_bits = 0
bits = 8
"#);
        let mut drv = GenericHidDriver::new(&d, Some(&[0x05])).unwrap();
        let mut f = AxisFrame::new(1);
        drv.decode(&[0x42], &mut f).unwrap();
        assert_eq!(f.values[0], Some(0x42));
    }

    #[test]
    fn report_ids_filter_reports() {
        let d = def(r#"
[[axes]]
id = "throttle"
offset_bits = 0
bits = 8
report_id = 2
"#);
        let mut drv = GenericHidDriver::new(&d, None).unwrap();
        assert!(drv.uses_report_ids());
        let mut f = AxisFrame::new(1);
        assert_eq!(drv.decode(&[1, 0x55], &mut f).unwrap(), 0);
        assert_eq!(f.values[0], None);
        assert_eq!(drv.decode(&[2, 0x55], &mut f).unwrap(), 1);
        assert_eq!(f.values[0], Some(0x55));
    }

    #[test]
    fn short_and_empty_reports() {
        let desc = build_simple_axes_descriptor(&[0x32, 0x35]);
        let mut d = GenericHidDriver::new(&usage_axes(), Some(&desc)).unwrap();
        let mut f = AxisFrame::new(2);
        assert_eq!(d.decode(&[], &mut f), Err(DecodeError::Empty));
        assert!(matches!(
            d.decode(&[1, 2, 3], &mut f),
            Err(DecodeError::ShortReport { .. })
        ));
    }

    #[test]
    fn frame_is_resized_if_mismatched() {
        let desc = build_simple_axes_descriptor(&[0x32, 0x35]);
        let mut d = GenericHidDriver::new(&usage_axes(), Some(&desc)).unwrap();
        let mut f = AxisFrame::new(0);
        d.decode(&[0, 1, 0, 2], &mut f).unwrap();
        assert_eq!(f.values.len(), 2);
    }

    #[test]
    fn descriptor_copies_definition_metadata() {
        let desc = build_simple_axes_descriptor(&[0x32, 0x35]);
        let d = GenericHidDriver::new(&usage_axes(), Some(&desc)).unwrap();
        let dd = d.descriptor();
        assert_eq!(
            (dd.id.as_str(), dd.name.as_str(), dd.vendor.as_str()),
            ("t", "T", "V")
        );
        assert!(!dd.placeholder);
    }
}
