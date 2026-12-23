//! EDID parsing without any Windows call, shared by identity, connector recovery and facts.
//!
//! Identity fields come from the 128-byte base block. Extension blocks are kept as read, because
//! the full EDID counts for change detection (ADR 0011 §1); only the HDMI vendor block is looked
//! up in them.

use crate::monitors::identity::PhysicalSize;

const BLOCK_SIZE: usize = 128;
const HEADER: [u8; 8] = [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00];

/// The EDID Windows holds for a monitor, with a base block that passed its header and checksum.
#[derive(Clone, PartialEq, Eq)]
pub struct Edid(Vec<u8>);

/// Signal family the EDID says it was written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalFamily {
    Analog,
    /// DVI and HDMI, which share their electrical signalling and connect through passive adapters.
    Tmds,
    DisplayPort,
}

impl Edid {
    /// Accepts bytes whose base block has the EDID header and a valid checksum.
    pub fn parse(bytes: Vec<u8>) -> Option<Self> {
        let base = bytes.get(..BLOCK_SIZE)?;
        (base[..8] == HEADER && base.iter().copied().fold(0u8, u8::wrapping_add) == 0)
            .then_some(Self(bytes))
    }

    /// All bytes Windows returned, extension blocks included.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Packed manufacturer ID, in EDID byte order.
    pub fn manufacturer(&self) -> [u8; 2] {
        [self.0[8], self.0[9]]
    }

    pub fn product(&self) -> u16 {
        u16::from_le_bytes([self.0[10], self.0[11]])
    }

    /// Whether this is the model the display configuration API reports for the live target
    /// (manufacturer in the high half, product in the low half). Windows caches the EDID, so a
    /// mismatch means the cached one is not the live one. Drivers expose the manufacturer in
    /// either byte order.
    pub fn matches_ccd_model(&self, model: u32) -> bool {
        let manufacturer = (model >> 16) as u16;
        [manufacturer.to_be_bytes(), manufacturer.to_le_bytes()].contains(&self.manufacturer())
            && model as u16 == self.product()
    }

    /// Numeric serial as written, placeholders included.
    pub fn numeric_serial(&self) -> u32 {
        u32::from_le_bytes([self.0[12], self.0[13], self.0[14], self.0[15]])
    }

    /// Serial string descriptor as written, placeholders included.
    pub fn text_serial(&self) -> Option<String> {
        let descriptor = self.0[54..126]
            .as_chunks::<18>()
            .0
            .iter()
            .find(|descriptor| descriptor[..5] == [0, 0, 0, 0xff, 0])?;
        let text = descriptor[5..].split(|&byte| byte == b'\n').next()?;
        if !text.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            return None;
        }
        // Every byte is ASCII.
        let text = String::from_utf8_lossy(text).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// Manufacture week as written: 0 is unspecified, 0xff makes the year a model year.
    pub fn manufacture_week(&self) -> u8 {
        self.0[16]
    }

    pub fn manufacture_year(&self) -> u16 {
        1990 + u16::from(self.0[17])
    }

    /// The signal the EDID was written for. A digital EDID names its interface since EDID 1.4;
    /// without that, the HDMI vendor block tells an HDMI input. A declared interface wins, because
    /// some DisplayPort inputs carry that block too.
    pub fn signal_family(&self) -> Option<SignalFamily> {
        let input = self.0[20];
        if input & 0x80 == 0 {
            return Some(SignalFamily::Analog);
        }
        let declared = if self.0[18] == 1 && self.0[19] >= 4 {
            input & 0x0f
        } else {
            0
        };
        match declared {
            1..=3 => Some(SignalFamily::Tmds),
            5 => Some(SignalFamily::DisplayPort),
            _ => self.has_hdmi_block().then_some(SignalFamily::Tmds),
        }
    }

    /// Whether a CTA-861 extension holds the HDMI vendor block (OUI 00-0C-03).
    fn has_hdmi_block(&self) -> bool {
        self.0[BLOCK_SIZE..]
            .as_chunks::<BLOCK_SIZE>()
            .0
            .iter()
            .filter(|block| block[0] == 0x02 && block[1] >= 3)
            .any(|block| {
                // Data blocks run from byte 4 to the timing descriptors: tag and length, content.
                let mut data = &block[4..usize::from(block[2]).clamp(4, BLOCK_SIZE - 1)];
                while let Some((&head, rest)) = data.split_first() {
                    let Some((body, next)) = rest.split_at_checked(usize::from(head & 0x1f)) else {
                        return false;
                    };
                    if head >> 5 == 3 && body.starts_with(&[0x03, 0x0c, 0x00]) {
                        return true;
                    }
                    data = next;
                }
                false
            })
    }

    /// Visible image size. Prefers the first detailed timing descriptor (millimetres) when it
    /// agrees with the basic block's centimetres; EDIDs sometimes put an aspect ratio or zero in
    /// either place.
    pub fn physical_size(&self) -> Option<PhysicalSize> {
        let block = &self.0;
        let basic = (block[21] != 0 && block[22] != 0).then(|| PhysicalSize {
            width: u32::from(block[21]) * 10,
            height: u32::from(block[22]) * 10,
        });
        let timing = &block[54..72];
        let detailed = (timing[0] != 0 || timing[1] != 0)
            .then(|| PhysicalSize {
                width: u32::from(timing[12]) | (u32::from(timing[14] & 0xf0) << 4),
                height: u32::from(timing[13]) | (u32::from(timing[14] & 0x0f) << 8),
            })
            .filter(|size| size.width >= 50 && size.height >= 50);
        let near = |mm: u32, cm10: u32| mm.abs_diff(cm10) * 100 <= cm10 * 15;
        match (detailed, basic) {
            (Some(mm), Some(cm)) if near(mm.width, cm.width) && near(mm.height, cm.height) => {
                Some(mm)
            }
            (_, Some(cm)) => Some(cm),
            (mm, None) => mm,
        }
    }
}

/// The content identifies one unit, so it never reaches a log through `{:?}`.
impl std::fmt::Debug for Edid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Edid(..)")
    }
}

/// Fake EDID blocks for tests of every module that reads one.
#[cfg(test)]
pub mod test_support {
    use super::{BLOCK_SIZE, HEADER};

    /// A valid EDID 1.4 base block with chosen identity fields. `extension` appends one block.
    #[derive(Clone)]
    pub struct FakeEdid {
        pub manufacturer: [u8; 2],
        pub product: u16,
        pub numeric_serial: u32,
        pub text_serial: &'static str,
        pub week: u8,
        pub year: u8,
        pub video_input: u8,
        pub extension: Option<u8>,
    }

    impl Default for FakeEdid {
        fn default() -> Self {
            Self {
                manufacturer: [0x12, 0x34],
                product: 0x5678,
                numeric_serial: 0x2345_6789,
                text_serial: "unit-a",
                week: 12,
                year: 34,
                // Digital, interface undefined.
                video_input: 0x80,
                extension: None,
            }
        }
    }

    impl FakeEdid {
        /// The manufacturer and product pair as the display configuration API packs it.
        pub fn ccd_model(&self) -> u32 {
            (u32::from(u16::from_be_bytes(self.manufacturer)) << 16) | u32::from(self.product)
        }

        pub fn bytes(&self) -> Vec<u8> {
            let mut block = vec![0u8; BLOCK_SIZE];
            block[..8].copy_from_slice(&HEADER);
            block[8..10].copy_from_slice(&self.manufacturer);
            block[10..12].copy_from_slice(&self.product.to_le_bytes());
            block[12..16].copy_from_slice(&self.numeric_serial.to_le_bytes());
            (block[16], block[17]) = (self.week, self.year);
            (block[18], block[19]) = (1, 4);
            block[20] = self.video_input;
            if !self.text_serial.is_empty() {
                block[72..77].copy_from_slice(&[0, 0, 0, 0xff, 0]);
                block[77..90].fill(b' ');
                let text = self.text_serial.as_bytes();
                block[77..77 + text.len()].copy_from_slice(text);
                if text.len() < 13 {
                    block[77 + text.len()] = b'\n';
                }
            }
            block[126] = u8::from(self.extension.is_some());
            seal(&mut block);
            if let Some(fill) = self.extension {
                let mut extension = vec![fill; BLOCK_SIZE];
                seal(&mut extension);
                block.extend(extension);
            }
            block
        }

        /// The usual EDID of an HDMI input: revision 1.3, which names no interface, and a CTA-861
        /// extension with a video block followed by the vendor block of `oui`.
        pub fn hdmi_bytes(&self, oui: [u8; 3]) -> Vec<u8> {
            let mut bytes = Self {
                extension: Some(0),
                ..self.clone()
            }
            .bytes();
            bytes[19] = 3;
            seal(&mut bytes);
            bytes[128..136].copy_from_slice(&[2, 3, 12, 0, 0x41, 0x10, 0x65, oui[0]]);
            bytes[136..140].copy_from_slice(&[oui[1], oui[2], 0x10, 0]);
            seal(&mut bytes[128..]);
            bytes
        }
    }

    /// The HDMI vendor identifier, in EDID byte order.
    pub const HDMI_OUI: [u8; 3] = [0x03, 0x0c, 0x00];

    /// Sets the checksum byte so that the block sums to zero.
    pub fn seal(block: &mut [u8]) {
        let sum = block[..BLOCK_SIZE - 1]
            .iter()
            .copied()
            .fold(0u8, u8::wrapping_add);
        block[BLOCK_SIZE - 1] = 0u8.wrapping_sub(sum);
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{FakeEdid, HDMI_OUI, seal};
    use super::*;

    fn parse(fake: &FakeEdid) -> Edid {
        Edid::parse(fake.bytes()).expect("valid EDID")
    }

    #[test]
    fn reads_the_identity_fields_of_the_base_block() {
        let edid = parse(&FakeEdid::default());
        assert_eq!(edid.manufacturer(), [0x12, 0x34]);
        assert_eq!(edid.product(), 0x5678);
        assert_eq!(edid.numeric_serial(), 0x2345_6789);
        assert_eq!(edid.text_serial().as_deref(), Some("unit-a"));
        assert_eq!(edid.manufacture_week(), 12);
        assert_eq!(edid.manufacture_year(), 2024);
    }

    #[test]
    fn rejects_a_short_block_a_wrong_header_and_a_wrong_checksum() {
        let valid = FakeEdid::default().bytes();
        assert_eq!(Edid::parse(valid[..127].to_vec()), None);
        assert_eq!(Edid::parse(Vec::new()), None);

        let mut header = valid.clone();
        header[0] = 1;
        seal(&mut header);
        assert_eq!(Edid::parse(header), None);

        let mut checksum = valid;
        checksum[127] ^= 1;
        assert_eq!(Edid::parse(checksum), None);
    }

    #[test]
    fn a_text_serial_needs_a_printable_descriptor() {
        let none = FakeEdid {
            text_serial: "",
            ..FakeEdid::default()
        };
        assert_eq!(parse(&none).text_serial(), None);

        // The descriptor may use all 13 bytes, without the newline terminator.
        let full = FakeEdid {
            text_serial: "abcdefghijklm",
            ..FakeEdid::default()
        };
        assert_eq!(parse(&full).text_serial().as_deref(), Some("abcdefghijklm"));

        let mut binary = FakeEdid::default().bytes();
        binary[78] = 0x01;
        seal(&mut binary);
        assert_eq!(Edid::parse(binary).unwrap().text_serial(), None);
    }

    #[test]
    fn matches_the_display_configuration_model_in_either_manufacturer_byte_order() {
        let edid = parse(&FakeEdid::default());
        assert!(edid.matches_ccd_model(0x1234_5678));
        assert!(edid.matches_ccd_model(0x3412_5678));
        assert!(!edid.matches_ccd_model(0x1234_5679));
        assert!(!edid.matches_ccd_model(0x1235_5678));
    }

    #[test]
    fn reads_the_signal_family_only_where_the_edid_declares_one() {
        let family = |video_input| {
            parse(&FakeEdid {
                video_input,
                ..FakeEdid::default()
            })
            .signal_family()
        };
        assert_eq!(family(0x0f), Some(SignalFamily::Analog));
        assert_eq!(family(0x80), None);
        assert_eq!(family(0xa1), Some(SignalFamily::Tmds)); // DVI
        assert_eq!(family(0xa2), Some(SignalFamily::Tmds)); // HDMI-a
        assert_eq!(family(0xa3), Some(SignalFamily::Tmds)); // HDMI-b
        assert_eq!(family(0xa4), None); // MDDI
        assert_eq!(family(0xa5), Some(SignalFamily::DisplayPort));

        // Before EDID 1.4 those bits have another meaning.
        let mut old = FakeEdid {
            video_input: 0x81,
            ..FakeEdid::default()
        }
        .bytes();
        old[19] = 3;
        seal(&mut old);
        assert_eq!(Edid::parse(old).unwrap().signal_family(), None);
    }

    #[test]
    fn an_hdmi_vendor_block_names_the_signal_when_the_base_block_does_not() {
        let family = |revision, video_input, oui| {
            let mut bytes = FakeEdid {
                video_input,
                ..FakeEdid::default()
            }
            .hdmi_bytes(oui);
            bytes[19] = revision;
            seal(&mut bytes);
            Edid::parse(bytes).unwrap().signal_family()
        };
        assert_eq!(family(3, 0x80, HDMI_OUI), Some(SignalFamily::Tmds));
        assert_eq!(family(4, 0x80, HDMI_OUI), Some(SignalFamily::Tmds));
        assert_eq!(family(4, 0xa5, HDMI_OUI), Some(SignalFamily::DisplayPort));
        assert_eq!(family(3, 0x80, [0x1a, 0x00, 0x00]), None);
    }

    #[test]
    fn a_malformed_extension_names_no_signal() {
        let valid = FakeEdid::default().hdmi_bytes(HDMI_OUI);
        // The timing offset points past the block, before the data, or inside the vendor block.
        for offset in [0, 3, 8] {
            let mut bytes = valid.clone();
            bytes[130] = offset;
            assert_eq!(
                Edid::parse(bytes).unwrap().signal_family(),
                None,
                "{offset}"
            );
        }
        let mut long = valid.clone();
        (long[130], long[132]) = (0xff, 0x5f);
        long[133..255].fill(0xff);
        assert_eq!(Edid::parse(long).unwrap().signal_family(), None);
        assert_eq!(
            Edid::parse(valid[..200].to_vec()).unwrap().signal_family(),
            None
        );
    }

    #[test]
    fn keeps_extension_blocks_and_never_prints_the_content() {
        let fake = FakeEdid {
            extension: Some(0xab),
            ..FakeEdid::default()
        };
        let edid = parse(&fake);
        assert_eq!(edid.as_bytes(), fake.bytes());
        assert_eq!(edid.as_bytes().len(), 256);
        assert_eq!(format!("{edid:?}"), "Edid(..)");
    }

    #[test]
    fn physical_size_prefers_detailed_timing_millimetres_that_match_the_basic_block() {
        let edid = |cm: (u8, u8), mm: (u32, u32), clock: u8| {
            let mut block = FakeEdid::default().bytes();
            (block[21], block[22]) = cm;
            block[54] = clock;
            block[66] = mm.0 as u8;
            block[67] = mm.1 as u8;
            block[68] = (((mm.0 >> 8) as u8) << 4) | ((mm.1 >> 8) as u8 & 0x0f);
            seal(&mut block);
            Edid::parse(block).unwrap().physical_size()
        };
        let size = |width, height| Some(PhysicalSize { width, height });
        // A 27-inch panel: 60 x 34 cm in the basic block, 597 x 336 mm in the timing.
        assert_eq!(edid((60, 34), (597, 336), 1), size(597, 336));
        // An aspect ratio (16 x 9) in the timing falls back to centimetres.
        assert_eq!(edid((60, 34), (16, 9), 1), size(600, 340));
        // A timing that disagrees with the basic block falls back to centimetres.
        assert_eq!(edid((60, 34), (1600, 900), 1), size(600, 340));
        // No basic size (projectors): the timing alone.
        assert_eq!(edid((0, 0), (597, 336), 1), size(597, 336));
        // No size anywhere, or no timing descriptor.
        assert_eq!(edid((0, 0), (597, 336), 0), None);
    }
}
