/// Encodes PNG-compressed icon images into a Windows `.ico` container.
///
/// Entries must have sizes in `1..=256` and be ordered strictly ascending.
pub fn build_ico(entries: &[(u32, &[u8])]) -> Result<Vec<u8>, String> {
    if entries.is_empty() {
        return Err("ICO must contain at least one image".to_string());
    }
    let count = u16::try_from(entries.len())
        .map_err(|_| format!("too many ICO entries: {}", entries.len()))?;

    let mut prev_size = 0u32;
    let mut payload_total = 0usize;
    for &(size, png) in entries {
        if !(1..=256).contains(&size) {
            return Err(format!("ICO entry size {size} is outside 1..=256"));
        }
        if size <= prev_size {
            return Err(format!(
                "ICO entries must be strictly ascending (got {size} after {prev_size})"
            ));
        }
        if png.is_empty() {
            return Err(format!("ICO entry for size {size} has empty PNG data"));
        }
        prev_size = size;
        payload_total = payload_total
            .checked_add(png.len())
            .ok_or_else(|| "ICO total payload size overflow".to_string())?;
    }

    let header_len = 6usize + 16 * entries.len();
    let total_len = header_len
        .checked_add(payload_total)
        .ok_or_else(|| "ICO total file size overflow".to_string())?;
    let mut out = Vec::with_capacity(total_len);

    // ICONDIR: reserved (0), type (1 = icon), image count.
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset =
        u32::try_from(header_len).map_err(|_| "ICO header offset overflow".to_string())?;
    for &(size, png) in entries {
        // Windows ICO encodes 256 px as 0 in the 1-byte width/height fields.
        let dim = if size == 256 { 0u8 } else { size as u8 };
        let data_len = u32::try_from(png.len())
            .map_err(|_| format!("ICO entry for size {size} exceeds u32 length"))?;

        out.push(dim);
        out.push(dim);
        out.push(0); // color count (0 when >= 8 bpp)
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // color planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());

        offset = offset
            .checked_add(data_len)
            .ok_or_else(|| "ICO data offset exceeds u32".to_string())?;
    }

    for &(_, png) in entries {
        out.extend_from_slice(png);
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::build_ico;

    fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }

    #[test]
    fn writes_valid_icondir_and_entries() {
        let p16 = b"png16";
        let p48 = b"png48-data";
        let p256 = b"png256-payload";
        let ico = build_ico(&[(16, p16), (48, p48), (256, p256)]).expect("ICO builds");

        let expected_header = 6 + 3 * 16;
        assert_eq!(
            ico.len(),
            expected_header + p16.len() + p48.len() + p256.len()
        );

        // ICONDIR
        assert_eq!(read_u16_le(&ico, 0), 0);
        assert_eq!(read_u16_le(&ico, 2), 1);
        assert_eq!(read_u16_le(&ico, 4), 3);

        // Entry 0: 16x16
        let e0 = 6;
        assert_eq!(ico[e0], 16);
        assert_eq!(ico[e0 + 1], 16);
        assert_eq!(ico[e0 + 2], 0);
        assert_eq!(ico[e0 + 3], 0);
        assert_eq!(read_u16_le(&ico, e0 + 4), 1);
        assert_eq!(read_u16_le(&ico, e0 + 6), 32);
        assert_eq!(read_u32_le(&ico, e0 + 8), p16.len() as u32);
        assert_eq!(read_u32_le(&ico, e0 + 12), expected_header as u32);

        // Entry 1: 48x48
        let e1 = 6 + 16;
        let off1 = expected_header + p16.len();
        assert_eq!(ico[e1], 48);
        assert_eq!(ico[e1 + 1], 48);
        assert_eq!(read_u16_le(&ico, e1 + 4), 1);
        assert_eq!(read_u16_le(&ico, e1 + 6), 32);
        assert_eq!(read_u32_le(&ico, e1 + 8), p48.len() as u32);
        assert_eq!(read_u32_le(&ico, e1 + 12), off1 as u32);

        // Entry 2: 256x256 encoded as 0x0
        let e2 = 6 + 32;
        let off2 = off1 + p48.len();
        assert_eq!(ico[e2], 0);
        assert_eq!(ico[e2 + 1], 0);
        assert_eq!(read_u16_le(&ico, e2 + 4), 1);
        assert_eq!(read_u16_le(&ico, e2 + 6), 32);
        assert_eq!(read_u32_le(&ico, e2 + 8), p256.len() as u32);
        assert_eq!(read_u32_le(&ico, e2 + 12), off2 as u32);

        // Payloads at offsets
        assert_eq!(&ico[expected_header..off1], p16);
        assert_eq!(&ico[off1..off2], p48);
        assert_eq!(&ico[off2..], p256);
    }

    #[test]
    fn rejects_invalid_entry_sets() {
        assert!(build_ico(&[]).is_err());
        assert!(build_ico(&[(0, b"a")]).is_err());
        assert!(build_ico(&[(257, b"a")]).is_err());
        assert!(build_ico(&[(16, b"")]).is_err());
        assert!(build_ico(&[(32, b"a"), (16, b"b")]).is_err());
        assert!(build_ico(&[(16, b"a"), (16, b"b")]).is_err());
    }
}
