//! Bit-field extraction from little-endian HID reports.

/// Extracts `bit_size` bits starting at `bit_offset` (LSB-first, as HID
/// reports are laid out) from `data`.
///
/// Returns `None` if the field extends past the end of `data` or if
/// `bit_size` is 0 or greater than 32. When `signed` is true the value is
/// sign-extended from `bit_size` bits.
pub fn extract(data: &[u8], bit_offset: usize, bit_size: usize, signed: bool) -> Option<i32> {
    if bit_size == 0 || bit_size > 32 {
        return None;
    }
    let end_bit = bit_offset.checked_add(bit_size)?;
    if end_bit > data.len() * 8 {
        return None;
    }
    let first_byte = bit_offset / 8;
    let last_byte = (end_bit - 1) / 8;
    let mut acc: u64 = 0;
    for (i, &b) in data[first_byte..=last_byte].iter().enumerate() {
        acc |= u64::from(b) << (8 * i);
    }
    let shift = bit_offset % 8;
    let mask: u64 = if bit_size == 64 {
        u64::MAX
    } else {
        (1u64 << bit_size) - 1
    };
    let raw = (acc >> shift) & mask;
    if signed && bit_size < 64 && (raw >> (bit_size - 1)) & 1 == 1 {
        // Sign-extend.
        let extended = (raw | !mask) as i64;
        Some(extended as i32)
    } else {
        Some(raw as u32 as i32)
    }
}

/// Writes `value` into `bit_size` bits at `bit_offset` of `data` (used to
/// build synthetic reports for tests and simulation).
///
/// Returns `false` (and leaves `data` untouched) if the field does not fit.
pub fn insert(data: &mut [u8], bit_offset: usize, bit_size: usize, value: i32) -> bool {
    if bit_size == 0 || bit_size > 32 {
        return false;
    }
    let Some(end_bit) = bit_offset.checked_add(bit_size) else {
        return false;
    };
    if end_bit > data.len() * 8 {
        return false;
    }
    let v = u64::from(value as u32);
    for i in 0..bit_size {
        let bit = (v >> i) & 1;
        let pos = bit_offset + i;
        let byte = &mut data[pos / 8];
        let mask = 1u8 << (pos % 8);
        if bit == 1 {
            *byte |= mask;
        } else {
            *byte &= !mask;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn byte_aligned_u8_and_u16() {
        let d = [0x34, 0x12, 0xFF];
        assert_eq!(extract(&d, 0, 8, false), Some(0x34));
        assert_eq!(extract(&d, 0, 16, false), Some(0x1234));
        assert_eq!(extract(&d, 8, 16, false), Some(0xFF12));
    }

    #[test]
    fn unaligned_12_bit_fields() {
        // Two packed 12-bit values: 0xABC and 0x123 → bytes BC 3A 12.
        let d = [0xBC, 0x3A, 0x12];
        assert_eq!(extract(&d, 0, 12, false), Some(0xABC));
        assert_eq!(extract(&d, 12, 12, false), Some(0x123));
    }

    #[test]
    fn single_bits() {
        let d = [0b1010_0101];
        let bits: Vec<i32> = (0..8).map(|i| extract(&d, i, 1, false).unwrap()).collect();
        assert_eq!(bits, vec![1, 0, 1, 0, 0, 1, 0, 1]);
    }

    #[test]
    fn signed_extension() {
        assert_eq!(extract(&[0xFF], 0, 8, true), Some(-1));
        assert_eq!(extract(&[0x80], 0, 8, true), Some(-128));
        assert_eq!(extract(&[0x7F], 0, 8, true), Some(127));
        assert_eq!(extract(&[0x00, 0x80], 0, 16, true), Some(-32768));
        assert_eq!(extract(&[0x0F], 0, 4, true), Some(-1));
        assert_eq!(extract(&[0x0F], 0, 4, false), Some(15));
    }

    #[test]
    fn full_32_bit() {
        let d = [0x78, 0x56, 0x34, 0x12];
        assert_eq!(extract(&d, 0, 32, false), Some(0x1234_5678));
        assert_eq!(extract(&[0xFF; 4], 0, 32, true), Some(-1));
    }

    #[test]
    fn out_of_bounds_and_invalid_size() {
        let d = [0u8; 2];
        assert_eq!(extract(&d, 9, 8, false), None);
        assert_eq!(extract(&d, 0, 0, false), None);
        assert_eq!(extract(&d, 0, 33, false), None);
        assert_eq!(extract(&d, usize::MAX, 1, false), None);
        assert_eq!(extract(&[], 0, 1, false), None);
        assert_eq!(extract(&d, 8, 8, false), Some(0));
    }

    #[test]
    fn insert_rejects_bad_fields() {
        let mut d = [0u8; 2];
        assert!(!insert(&mut d, 10, 8, 1));
        assert!(!insert(&mut d, 0, 0, 1));
        assert!(!insert(&mut d, usize::MAX, 2, 1));
        assert_eq!(d, [0, 0]);
    }

    #[test]
    fn insert_overwrites_existing_bits() {
        let mut d = [0xFF, 0xFF];
        assert!(insert(&mut d, 4, 8, 0));
        assert_eq!(d, [0x0F, 0xF0]);
    }

    proptest! {
        #[test]
        fn insert_then_extract_round_trips(
            offset in 0usize..40,
            size in 1usize..=32,
            value in any::<u32>(),
        ) {
            let mut d = [0u8; 10];
            let masked = if size == 32 { value } else { value & ((1u32 << size) - 1) };
            prop_assert!(insert(&mut d, offset, size, masked as i32));
            prop_assert_eq!(extract(&d, offset, size, false), Some(masked as i32));
        }
    }
}
