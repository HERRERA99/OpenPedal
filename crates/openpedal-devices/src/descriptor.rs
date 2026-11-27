//! A pure-Rust HID report descriptor parser.
//!
//! It walks the descriptor's short items and produces one [`Field`] per
//! *variable* value in Input and Feature reports, with its bit position
//! inside the report payload (the bytes after the optional report-id byte).
//!
//! Supported: Usage Page, Usage (16- and 32-bit/extended), Usage
//! Minimum/Maximum, Logical Minimum/Maximum, Report Size/Count/ID,
//! Push/Pop, Input/Output/Feature, Collection/End Collection, and long items
//! (skipped). Array fields and constant (padding) fields only advance the bit
//! offset.

use thiserror::Error;

/// Maximum Report Count accepted in a single main item.
pub const MAX_REPORT_COUNT: u32 = 1024;
/// Maximum number of variable fields in a whole descriptor.
pub const MAX_FIELDS: usize = 4096;
/// Maximum size of one report payload, in bits (64 KiB).
pub const MAX_REPORT_BITS: usize = 64 * 1024 * 8;

/// Which report type a field belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReportKind {
    /// Device → host data, read continuously.
    Input,
    /// Host → device data.
    Output,
    /// Bidirectional configuration data.
    Feature,
}

/// One variable value inside a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// Report type.
    pub kind: ReportKind,
    /// Report id (0 if the device does not use report ids).
    pub report_id: u8,
    /// Usage page.
    pub usage_page: u16,
    /// Usage id within the page.
    pub usage: u16,
    /// Bit offset inside the report payload (excluding the report-id byte).
    pub bit_offset: usize,
    /// Size in bits.
    pub bit_size: usize,
    /// Logical minimum.
    pub logical_min: i32,
    /// Logical maximum.
    pub logical_max: i32,
}

impl Field {
    /// Whether values should be sign-extended (logical minimum below zero).
    pub fn is_signed(&self) -> bool {
        self.logical_min < 0
    }
}

/// The parsed layout of a device's reports.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReportLayout {
    /// All variable fields, in descriptor order.
    pub fields: Vec<Field>,
    /// Whether the device prefixes reports with a report-id byte.
    pub uses_report_ids: bool,
}

impl ReportLayout {
    /// Finds the first Input field with the given usage.
    pub fn find_input(&self, usage_page: u16, usage: u16) -> Option<&Field> {
        self.fields
            .iter()
            .find(|f| f.kind == ReportKind::Input && f.usage_page == usage_page && f.usage == usage)
    }

    /// Iterates over Input fields.
    pub fn inputs(&self) -> impl Iterator<Item = &Field> {
        self.fields.iter().filter(|f| f.kind == ReportKind::Input)
    }

    /// Payload size in bytes of report `id` of `kind` (without the report-id
    /// byte), from the furthest field end. `0` if the report has no fields.
    pub fn report_len(&self, kind: ReportKind, id: u8) -> usize {
        self.fields
            .iter()
            .filter(|f| f.kind == kind && f.report_id == id)
            .map(|f| f.bit_offset + f.bit_size)
            .max()
            .map_or(0, |bits| bits.div_ceil(8))
    }

    /// Distinct Feature report ids (useful when probing for on-device
    /// configuration support).
    pub fn feature_report_ids(&self) -> Vec<u8> {
        let mut ids: Vec<u8> = self
            .fields
            .iter()
            .filter(|f| f.kind == ReportKind::Feature)
            .map(|f| f.report_id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

/// Errors produced while parsing a descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DescriptorError {
    /// An item claims more data bytes than remain.
    #[error("descriptor truncated at byte {0}")]
    Truncated(usize),
    /// `Pop` without matching `Push`.
    #[error("pop without push at byte {0}")]
    PopWithoutPush(usize),
    /// A field size the parser does not support (> 32 bits for a variable).
    #[error("unsupported report size {size} at byte {at}")]
    UnsupportedSize {
        /// The report size in bits.
        size: u32,
        /// Byte offset of the main item.
        at: usize,
    },
    /// Collection nesting is unbalanced.
    #[error("unbalanced collections")]
    UnbalancedCollections,
    /// The descriptor exceeds a safety limit (field count, report count or
    /// report size). Protects against hostile or corrupt descriptors.
    #[error("descriptor exceeds limit: {0}")]
    LimitExceeded(&'static str),
}

#[derive(Debug, Clone, Copy, Default)]
struct Globals {
    usage_page: u16,
    logical_min: i32,
    logical_max_raw: u32,
    logical_max_size: usize,
    report_size: u32,
    report_count: u32,
    report_id: u8,
}

impl Globals {
    /// Logical maximum, reinterpreted as unsigned when the minimum is
    /// non-negative (descriptors often encode 0xFFFF in 2 bytes, which would
    /// otherwise read as -1).
    fn logical_max(&self) -> i32 {
        let signed = sign_extend(self.logical_max_raw, self.logical_max_size);
        if self.logical_min >= 0 && signed < self.logical_min {
            self.logical_max_raw as i32
        } else {
            signed
        }
    }
}

#[derive(Debug, Default)]
struct Locals {
    usages: Vec<(u16, u16)>,
    usage_min: Option<(u16, u16)>,
    usage_max: Option<(u16, u16)>,
}

fn sign_extend(v: u32, size: usize) -> i32 {
    match size {
        1 => i32::from(v as u8 as i8),
        2 => i32::from(v as u16 as i16),
        _ => v as i32,
    }
}

/// Parses a HID report descriptor.
// A single item-dispatch loop mirrors the HID spec tables; splitting it
// would scatter the parser state.
#[allow(clippy::too_many_lines)]
pub fn parse(desc: &[u8]) -> Result<ReportLayout, DescriptorError> {
    let mut layout = ReportLayout::default();
    let mut g = Globals::default();
    let mut stack: Vec<Globals> = Vec::new();
    let mut locals = Locals::default();
    // Running bit offset per (kind, report id).
    let mut offsets: std::collections::HashMap<(ReportKind, u8), usize> =
        std::collections::HashMap::new();
    let mut depth: i32 = 0;

    let mut i = 0;
    while i < desc.len() {
        let prefix = desc[i];
        let at = i;
        if prefix == 0xFE {
            // Long item: [0xFE, size, tag, data...]
            let size = *desc.get(i + 1).ok_or(DescriptorError::Truncated(at))? as usize;
            i += 3 + size;
            if i > desc.len() {
                return Err(DescriptorError::Truncated(at));
            }
            continue;
        }
        let size = match prefix & 0x03 {
            3 => 4,
            s => s as usize,
        };
        let item_type = (prefix >> 2) & 0x03;
        let tag = prefix >> 4;
        let data_bytes = desc
            .get(i + 1..i + 1 + size)
            .ok_or(DescriptorError::Truncated(at))?;
        let mut value: u32 = 0;
        for (k, b) in data_bytes.iter().enumerate() {
            value |= u32::from(*b) << (8 * k);
        }
        i += 1 + size;

        match item_type {
            // Main items
            0 => {
                let kind = match tag {
                    0x8 => Some(ReportKind::Input),
                    0x9 => Some(ReportKind::Output),
                    0xB => Some(ReportKind::Feature),
                    0xA => {
                        depth += 1;
                        None
                    }
                    0xC => {
                        depth -= 1;
                        if depth < 0 {
                            return Err(DescriptorError::UnbalancedCollections);
                        }
                        None
                    }
                    _ => None,
                };
                if let Some(kind) = kind {
                    if g.report_id != 0 {
                        layout.uses_report_ids = true;
                    }
                    let constant = value & 0x01 != 0;
                    let variable = value & 0x02 != 0;
                    if g.report_count > MAX_REPORT_COUNT {
                        return Err(DescriptorError::LimitExceeded("report count"));
                    }
                    let total = (g.report_size as usize)
                        .checked_mul(g.report_count as usize)
                        .ok_or(DescriptorError::LimitExceeded("report size"))?;
                    let off = offsets.entry((kind, g.report_id)).or_insert(0);
                    let new_off = off
                        .checked_add(total)
                        .filter(|&o| o <= MAX_REPORT_BITS)
                        .ok_or(DescriptorError::LimitExceeded("report size"))?;
                    if !constant && variable && g.report_size > 0 {
                        if layout.fields.len() + g.report_count as usize > MAX_FIELDS {
                            return Err(DescriptorError::LimitExceeded("field count"));
                        }
                        if g.report_size > 32 {
                            return Err(DescriptorError::UnsupportedSize {
                                size: g.report_size,
                                at,
                            });
                        }
                        let usages = expand_usages(&locals, g.report_count as usize, g.usage_page);
                        for (n, (page, usage)) in usages.into_iter().enumerate() {
                            layout.fields.push(Field {
                                kind,
                                report_id: g.report_id,
                                usage_page: page,
                                usage,
                                bit_offset: *off + n * g.report_size as usize,
                                bit_size: g.report_size as usize,
                                logical_min: g.logical_min,
                                logical_max: g.logical_max(),
                            });
                        }
                    }
                    *off = new_off;
                }
                locals = Locals::default();
            }
            // Global items
            1 => match tag {
                0x0 => g.usage_page = value as u16,
                0x1 => g.logical_min = sign_extend(value, size),
                0x2 => {
                    g.logical_max_raw = value;
                    g.logical_max_size = size;
                }
                0x7 => g.report_size = value,
                0x8 => g.report_id = value as u8,
                0x9 => g.report_count = value,
                0xA => stack.push(g),
                0xB => g = stack.pop().ok_or(DescriptorError::PopWithoutPush(at))?,
                _ => {}
            },
            // Local items
            2 => {
                let usage = if size == 4 {
                    ((value >> 16) as u16, value as u16)
                } else {
                    (g.usage_page, value as u16)
                };
                match tag {
                    0x0 => locals.usages.push(usage),
                    0x1 => locals.usage_min = Some(usage),
                    0x2 => locals.usage_max = Some(usage),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(DescriptorError::UnbalancedCollections);
    }
    Ok(layout)
}

/// Builds a minimal joystick report descriptor with one unsigned 16-bit
/// Generic Desktop axis (`0..=65535`) per entry of `usages`, without report
/// ids.
///
/// Used for simulated devices and synthetic test fixtures.
pub fn build_simple_axes_descriptor(usages: &[u16]) -> Vec<u8> {
    let mut d = vec![0x05, 0x01, 0x09, 0x04, 0xA1, 0x01];
    for &u in usages {
        d.extend_from_slice(&[0x0A, u as u8, (u >> 8) as u8]);
    }
    d.extend_from_slice(&[
        0x15,
        0x00,
        0x27,
        0xFF,
        0xFF,
        0x00,
        0x00,
        0x75,
        0x10,
        0x95,
        usages.len() as u8,
        0x81,
        0x02,
        0xC0,
    ]);
    d
}

/// Produces exactly `count` usages from the local state, following the HID
/// rule that the last usage repeats when there are fewer usages than values.
fn expand_usages(locals: &Locals, count: usize, page: u16) -> Vec<(u16, u16)> {
    let mut list = locals.usages.clone();
    if let (Some(min), Some(max)) = (locals.usage_min, locals.usage_max) {
        let (lo, hi) = (min.1.min(max.1), min.1.max(max.1));
        for u in lo..=hi {
            list.push((min.0, u));
            if list.len() >= count {
                break;
            }
        }
    }
    if list.is_empty() {
        list.push((page, 0));
    }
    while list.len() < count {
        let last = *list.last().expect("non-empty");
        list.push(last);
    }
    list.truncate(count);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A typical 3-axis joystick: 3 × 16-bit axes (X, Y, Z), 0..=65535.
    pub(crate) const THREE_AXIS: &[u8] = &[
        0x05, 0x01, // Usage Page (Generic Desktop)
        0x09, 0x04, // Usage (Joystick)
        0xA1, 0x01, // Collection (Application)
        0x09, 0x30, //   Usage (X)
        0x09, 0x31, //   Usage (Y)
        0x09, 0x32, //   Usage (Z)
        0x15, 0x00, //   Logical Minimum (0)
        0x27, 0xFF, 0xFF, 0x00, 0x00, // Logical Maximum (65535)
        0x75, 0x10, //   Report Size (16)
        0x95, 0x03, //   Report Count (3)
        0x81, 0x02, //   Input (Data,Var,Abs)
        0xC0, // End Collection
    ];

    #[test]
    fn parses_three_axis_joystick() {
        let l = parse(THREE_AXIS).unwrap();
        assert!(!l.uses_report_ids);
        assert_eq!(l.fields.len(), 3);
        let z = l.find_input(0x01, 0x32).unwrap();
        assert_eq!(z.bit_offset, 32);
        assert_eq!(z.bit_size, 16);
        assert_eq!((z.logical_min, z.logical_max), (0, 65535));
        assert!(!z.is_signed());
        assert_eq!(l.inputs().count(), 3);
    }

    #[test]
    fn logical_max_two_byte_ffff_is_unsigned() {
        let d = [
            0x05, 0x01, 0xA1, 0x01, 0x09, 0x30, 0x15, 0x00, 0x26, 0xFF, 0xFF, 0x75, 0x10, 0x95,
            0x01, 0x81, 0x02, 0xC0,
        ];
        let f = parse(&d).unwrap().fields[0];
        assert_eq!(f.logical_max, 65535);
    }

    #[test]
    fn signed_logical_range() {
        let d = [
            0x05, 0x01, 0xA1, 0x01, 0x09, 0x30, 0x15, 0x81, // -127
            0x25, 0x7F, // 127
            0x75, 0x08, 0x95, 0x01, 0x81, 0x02, 0xC0,
        ];
        let f = parse(&d).unwrap().fields[0];
        assert_eq!((f.logical_min, f.logical_max), (-127, 127));
        assert!(f.is_signed());
    }

    #[test]
    fn report_ids_and_separate_offsets() {
        let d = [
            0x05, 0x01, 0xA1, 0x01, //
            0x85, 0x01, // Report ID 1
            0x09, 0x30, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02, //
            0x85, 0x02, // Report ID 2
            0x09, 0x31, 0x81, 0x02, //
            0xC0,
        ];
        let l = parse(&d).unwrap();
        assert!(l.uses_report_ids);
        let x = l.find_input(0x01, 0x30).unwrap();
        let y = l.find_input(0x01, 0x31).unwrap();
        assert_eq!((x.report_id, x.bit_offset), (1, 0));
        assert_eq!(
            (y.report_id, y.bit_offset),
            (2, 0),
            "offsets are per report id"
        );
    }

    #[test]
    fn padding_and_buttons_advance_offset() {
        let d = [
            0x05, 0x09, // Usage Page (Button)
            0xA1, 0x01, //
            0x19, 0x01, 0x29, 0x05, // Usage Min 1, Max 5
            0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x05, 0x81, 0x02, // 5 buttons
            0x75, 0x03, 0x95, 0x01, 0x81, 0x01, // 3 bits padding (constant)
            0x05, 0x01, 0x09, 0x30, 0x26, 0xFF, 0x0F, 0x75, 0x0C, 0x95, 0x01, 0x81,
            0x02, // 12-bit X
            0xC0,
        ];
        let l = parse(&d).unwrap();
        assert_eq!(l.fields.len(), 6, "5 buttons + X");
        let x = l.find_input(0x01, 0x30).unwrap();
        assert_eq!((x.bit_offset, x.bit_size, x.logical_max), (8, 12, 4095));
        assert_eq!(l.fields[4].usage, 5);
    }

    #[test]
    fn push_pop_restores_globals() {
        let d = [
            0x05, 0x01, 0xA1, 0x01, //
            0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x01, //
            0xA4, // Push
            0x05, 0x02, 0x09, 0xBB, 0x81, 0x02, // Simulation page, Throttle (0xBB)
            0xB4, // Pop
            0x09, 0x30, 0x81, 0x02, //
            0xC0,
        ];
        let l = parse(&d).unwrap();
        assert_eq!(l.fields[0].usage_page, 0x02);
        assert_eq!(l.fields[0].usage, 0xBB);
        assert_eq!(l.fields[1].usage_page, 0x01, "page restored by pop");
        assert_eq!(l.fields[1].bit_offset, 8);
    }

    #[test]
    fn extended_32_bit_usage() {
        let d = [
            0x05, 0x01, 0xA1, 0x01, //
            0x0B, 0xC4, 0x00, 0x02, 0x00, // Usage (Simulation:Accelerator) extended
            0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02, 0xC0,
        ];
        let f = parse(&d).unwrap().fields[0];
        assert_eq!((f.usage_page, f.usage), (0x02, 0xC4));
    }

    #[test]
    fn feature_reports_are_listed() {
        let d = [
            0x06, 0x00, 0xFF, // Usage Page (Vendor 0xFF00)
            0x09, 0x01, 0xA1, 0x01, //
            0x85, 0x05, 0x09, 0x02, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x04, 0xB1,
            0x02, // Feature, 4 bytes, id 5
            0x85, 0x03, 0x09, 0x03, 0xB1, 0x02, // Feature id 3
            0xC0,
        ];
        let l = parse(&d).unwrap();
        assert_eq!(l.feature_report_ids(), vec![3, 5]);
        assert_eq!(l.inputs().count(), 0);
        assert_eq!(l.fields[0].usage_page, 0xFF00);
    }

    #[test]
    fn last_usage_repeats() {
        let d = [
            0x05, 0x01, 0xA1, 0x01, 0x09, 0x30, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95,
            0x03, 0x81, 0x02, 0xC0,
        ];
        let l = parse(&d).unwrap();
        assert!(l.fields.iter().all(|f| f.usage == 0x30));
        assert_eq!(l.fields[2].bit_offset, 16);
    }

    #[test]
    fn long_items_are_skipped() {
        let mut d = vec![0xFE, 0x02, 0x10, 0xAA, 0xBB];
        d.extend_from_slice(THREE_AXIS);
        assert_eq!(parse(&d).unwrap().fields.len(), 3);
        assert_eq!(
            parse(&[0xFE, 0x05, 0x10, 0x00]),
            Err(DescriptorError::Truncated(0))
        );
        assert_eq!(parse(&[0xFE]), Err(DescriptorError::Truncated(0)));
    }

    #[test]
    fn errors() {
        assert_eq!(parse(&[0x05]), Err(DescriptorError::Truncated(0)));
        assert_eq!(parse(&[0xB4]), Err(DescriptorError::PopWithoutPush(0)));
        assert_eq!(parse(&[0xC0]), Err(DescriptorError::UnbalancedCollections));
        assert_eq!(
            parse(&[0xA1, 0x01]),
            Err(DescriptorError::UnbalancedCollections)
        );
        let too_big = [0x09, 0x30, 0x75, 0x40, 0x95, 0x01, 0x81, 0x02];
        assert!(matches!(
            parse(&too_big),
            Err(DescriptorError::UnsupportedSize { size: 64, .. })
        ));
    }

    #[test]
    fn hostile_counts_are_rejected_without_allocating() {
        // Review R18: Report Count 0xFFFFFFFF.
        let d = [0x75, 0x01, 0x97, 0xFF, 0xFF, 0xFF, 0xFF, 0x81, 0x02];
        assert_eq!(
            parse(&d),
            Err(DescriptorError::LimitExceeded("report count"))
        );
        // Many items that together exceed MAX_FIELDS.
        let mut many = Vec::new();
        many.extend_from_slice(&[0x09, 0x30, 0x75, 0x01, 0x96, 0x00, 0x04]); // count 1024
        for _ in 0..5 {
            many.extend_from_slice(&[0x81, 0x02]);
        }
        assert_eq!(
            parse(&many),
            Err(DescriptorError::LimitExceeded("field count"))
        );
        // Constant padding that grows the report beyond MAX_REPORT_BITS.
        let mut big = vec![0x75, 0x20, 0x96, 0x00, 0x04]; // 32 bits x 1024
        for _ in 0..20 {
            big.extend_from_slice(&[0x81, 0x01]);
        }
        assert_eq!(
            parse(&big),
            Err(DescriptorError::LimitExceeded("report size"))
        );
    }

    #[test]
    fn empty_descriptor_is_empty_layout() {
        assert_eq!(parse(&[]).unwrap(), ReportLayout::default());
    }

    #[test]
    fn simple_axes_descriptor_round_trips() {
        let d = build_simple_axes_descriptor(&[0x32, 0x35, 0x31]);
        let l = parse(&d).unwrap();
        assert_eq!(l.fields.len(), 3);
        assert_eq!(l.find_input(0x01, 0x35).unwrap().bit_offset, 16);
        assert_eq!(l.find_input(0x01, 0x31).unwrap().logical_max, 65535);
        assert_eq!(
            parse(&build_simple_axes_descriptor(&[]))
                .unwrap()
                .fields
                .len(),
            0
        );
    }

    #[test]
    fn expand_usages_cases() {
        let l = Locals {
            usages: vec![],
            usage_min: Some((9, 1)),
            usage_max: Some((9, 3)),
        };
        assert_eq!(expand_usages(&l, 3, 9), vec![(9, 1), (9, 2), (9, 3)]);
        assert_eq!(expand_usages(&l, 4, 9).last(), Some(&(9, 3)));
        assert_eq!(
            expand_usages(&Locals::default(), 2, 1),
            vec![(1, 0), (1, 0)]
        );
        assert_eq!(expand_usages(&Locals::default(), 0, 1).len(), 0);
    }

    #[test]
    fn report_len_of_the_t3pm_descriptor() {
        // Captured from a real T3PM ("T-Pedals", 044F:B678) on 2026-11-27.
        let hex = concat!(
            "05010905a101093209350936150026ff03350046ff037510950381020600ff0920",
            "150026ff037508952581020921150026ff0375089520910206f0ff0940150026",
            "ff0075089501b1020947150026ff007508953eb102c0"
        );
        let d: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let l = parse(&d).unwrap();
        assert_eq!(l.report_len(ReportKind::Input, 0), 6 + 37);
        assert_eq!(l.report_len(ReportKind::Output, 0), 32);
        assert_eq!(l.report_len(ReportKind::Feature, 0), 1 + 62);
        assert_eq!(l.report_len(ReportKind::Feature, 9), 0);
        assert_eq!(l.feature_report_ids(), vec![0]);
    }
}
