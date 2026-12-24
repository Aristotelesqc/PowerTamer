//! EDID parsing without any Windows call, shared by identity, connector recovery and facts.
//!
//! Identity fields come from the 128-byte base block. Extension blocks are kept as read, because
//! the full EDID counts for change detection (ADR 0011 §1). They are searched only for the HDMI
//! vendor block and for a stated luminance.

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
        (base[..8] == HEADER && sums_to_zero(base)).then_some(Self(bytes))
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
        self.text_descriptor(0xff)
    }

    /// Name the manufacturer gave the monitor.
    pub fn name(&self) -> Option<String> {
        self.text_descriptor(0xfc)
    }

    fn text_descriptor(&self, tag: u8) -> Option<String> {
        let descriptor = self.0[54..126]
            .as_chunks::<18>()
            .0
            .iter()
            .find(|descriptor| descriptor[..5] == [0, 0, 0, tag, 0])?;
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
        // Also in a damaged extension: the block can only add a doubt about the connection, and a
        // doubt lowers the confidence in the identity.
        any_cta_block(self.extensions(), |tag, body| {
            tag == 3 && body.starts_with(&[0x03, 0x0c, 0x00])
        })
    }

    /// Whether the monitor states its peak luminance, in the HDR static metadata block of CTA-861
    /// or in the display parameters block of DisplayID 2. Without it, a luminance Windows reports
    /// is a default.
    pub fn states_luminance(&self) -> bool {
        // Extended tag 6; then the transfer functions, the metadata types and the peak luminance.
        any_cta_block(self.valid_extensions(), |tag, body| {
            tag == 7 && body.first() == Some(&6) && body.get(3).is_some_and(|&peak| peak != 0)
        }) || any_displayid_block(self.valid_extensions(), |tag, body| {
            // Half floats at 21 (full screen) and 23 (a tenth of it).
            let peaks = body.get(21..25).unwrap_or_default().as_chunks::<2>().0;
            tag == 0x21 && peaks.iter().any(|&peak| is_luminance(peak))
        })
    }

    /// Every extension block Windows returned, damaged or not.
    fn extensions(&self) -> impl Iterator<Item = &[u8; BLOCK_SIZE]> {
        self.0[BLOCK_SIZE..].as_chunks::<BLOCK_SIZE>().0.iter()
    }

    /// The extension blocks the EDID says it has. An HDMI 2.1 display may leave the count of the
    /// base block at 1 and give the real one at the start of its first CTA-861 extension.
    fn extension_count(&self) -> usize {
        let counted = usize::from(self.0[126]);
        let overridden = self.extensions().next().filter(|cta| {
            counted != 0
                && cta[0] == 0x02
                && cta[1] >= 3
                && cta[2] >= 7
                // Extended tag 0x78, with at least 2 bytes of content.
                && cta[4] >= 0xe2
                && cta[5] == 0x78
                && cta[6] != 0
                && sums_to_zero(&cta[..])
        });
        overridden.map_or(counted, |cta| usize::from(cta[6]))
    }

    /// The extension blocks that the EDID counts and whose own checksum is right.
    fn valid_extensions(&self) -> impl Iterator<Item = &[u8; BLOCK_SIZE]> {
        self.extensions()
            .take(self.extension_count())
            .filter(|block| sums_to_zero(&block[..]))
    }

    /// Red, green, blue and white point as CIE 1931 `x` and `y`, in 1/1024. `None` when the
    /// monitor leaves one of them out.
    pub fn chromaticities(&self) -> Option<[[u16; 2]; 4]> {
        let bytes = &self.0[25..35];
        // Two bytes hold the low bits of the eight values, which start with the highest ones.
        let low = u16::from_be_bytes([bytes[0], bytes[1]]);
        let value =
            |index: usize| (u16::from(bytes[2 + index]) << 2) | (low >> (14 - 2 * index) & 3);
        let points = [0, 2, 4, 6].map(|index| [value(index), value(index + 1)]);
        points
            .iter()
            .all(|[x, y]| *x != 0 && *y != 0)
            .then_some(points)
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

fn sums_to_zero(bytes: &[u8]) -> bool {
    bytes.iter().copied().fold(0u8, u8::wrapping_add) == 0
}

/// Whether a half float is a finite value above 0. A display writes 0 or 0x8000 (negative zero)
/// for a luminance it does not state.
fn is_luminance(half: [u8; 2]) -> bool {
    // Positive infinity is 0x7c00; NaN and every negative value come after it.
    (1..0x7c00).contains(&u16::from_le_bytes(half))
}

/// Looks for a CTA-861 data block by its tag and content.
fn any_cta_block<'a>(
    extensions: impl Iterator<Item = &'a [u8; BLOCK_SIZE]>,
    found: impl Fn(u8, &[u8]) -> bool,
) -> bool {
    extensions
        .filter(|block| block[0] == 0x02 && block[1] >= 3)
        .any(|block| {
            // Data blocks run from byte 4 to the timing descriptors: tag and length, content.
            let mut data = &block[4..usize::from(block[2]).clamp(4, BLOCK_SIZE - 1)];
            while let Some((&head, rest)) = data.split_first() {
                let Some((body, next)) = rest.split_at_checked(usize::from(head & 0x1f)) else {
                    return false;
                };
                if found(head >> 5, body) {
                    return true;
                }
                data = next;
            }
            false
        })
}

/// Looks for a DisplayID 2 data block by its tag and content.
fn any_displayid_block<'a>(
    extensions: impl Iterator<Item = &'a [u8; BLOCK_SIZE]>,
    found: impl Fn(u8, &[u8]) -> bool,
) -> bool {
    extensions
        .filter(|block| block[0] == 0x70 && block[1] >> 4 == 2)
        .any(|block| {
            // The section starts after the extension tag: 4 bytes, the data blocks, a checksum.
            // The last byte of the extension is not part of it.
            let end = 5 + usize::from(block[2]);
            if end >= BLOCK_SIZE - 1 || !sums_to_zero(&block[1..=end]) {
                return false;
            }
            // Each data block has tag, revision and length.
            let mut data = &block[5..end];
            while let [tag, _, length, rest @ ..] = data {
                let Some((body, next)) = rest.split_at_checked(usize::from(*length)) else {
                    return false;
                };
                if found(*tag, body) {
                    return true;
                }
                data = next;
            }
            false
        })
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
    fn finds_a_stated_luminance_in_either_kind_of_extension() {
        let states = |bytes: &[u8]| Edid::parse(bytes.to_vec()).unwrap().states_luminance();
        // Rewrites the vendor block of the fake CTA extension as an HDR block with this peak.
        let cta = |peak| {
            let mut bytes = FakeEdid::default().hdmi_bytes([6, 5, 1]);
            (bytes[134], bytes[138]) = (0xe5, peak);
            seal(&mut bytes[128..]);
            bytes
        };
        assert!(states(&cta(120)));
        assert!(!states(&cta(0)));
        assert!(!states(&FakeEdid::default().bytes()));

        let peak = [0x00, 0x5c];
        let displayid =
            |version, tag, length, peaks| displayid_bytes(version, tag, length, peaks, 0);
        assert!(states(&displayid(0x20, 0x21, 29, [peak, [0; 2]])));
        assert!(!states(&displayid(0x12, 0x21, 29, [peak; 2])));
        assert!(!states(&displayid(0x20, 0x22, 29, [peak; 2])));
        assert!(!states(&displayid(0x20, 0x21, 255, [peak; 2])));

        // Zero, "do not use", a negative value, infinity and NaN are not a luminance. One usable
        // value of the two is enough.
        for unusable in [0x0000u16, 0x8000, 0xdc00, 0x7c00, 0x7e00, 0xfc00].map(u16::to_le_bytes) {
            assert!(!states(&displayid(0x20, 0x21, 29, [unusable; 2])));
            assert!(states(&displayid(0x20, 0x21, 29, [unusable, peak])));
            assert!(states(&displayid(0x20, 0x21, 29, [peak, unusable])));
        }
    }

    /// A DisplayID extension with an unrelated 2-byte block, then `tag` with these two peaks.
    /// `skew` makes the checksum of the section wrong and leaves the one of the block right.
    fn displayid_bytes(version: u8, tag: u8, length: u8, peaks: [[u8; 2]; 2], skew: u8) -> Vec<u8> {
        let mut bytes = FakeEdid {
            extension: Some(0),
            ..FakeEdid::default()
        }
        .bytes();
        let section = &mut bytes[129..];
        section[..2].copy_from_slice(&[version, 40]);
        section[4..9].copy_from_slice(&[0x20, 0, 2, 1, 1]);
        section[9..12].copy_from_slice(&[tag, 0, length]);
        section[12 + 21..12 + 25].copy_from_slice(peaks.as_flattened());
        let sum = section[..44].iter().copied().fold(0u8, u8::wrapping_add);
        section[44] = skew.wrapping_sub(sum);
        bytes[128] = 0x70;
        seal(&mut bytes[128..]);
        bytes
    }

    #[test]
    fn a_damaged_or_undeclared_extension_states_no_luminance() {
        let parse = |bytes: &[u8]| Edid::parse(bytes.to_vec()).unwrap();
        let mut cta = FakeEdid::default().hdmi_bytes([6, 5, 1]);
        (cta[134], cta[138]) = (0xe5, 120);
        seal(&mut cta[128..]);
        let displayid = displayid_bytes(0x20, 0x21, 29, [[0x00, 0x5c]; 2], 0);
        for valid in [&cta, &displayid] {
            assert!(parse(valid).states_luminance());

            // A changed byte anywhere breaks the checksum of the block.
            let mut damaged = valid.clone();
            damaged[250] ^= 1;
            assert!(!parse(&damaged).states_luminance());
            // The facts of the base block do not depend on it.
            assert_eq!(parse(&damaged).product(), 0x5678);
            assert_eq!(parse(&damaged).text_serial().as_deref(), Some("unit-a"));

            // The base block counts no extension, or a first one that is another block.
            let mut undeclared = valid.clone();
            undeclared[126] = 0;
            seal(&mut undeclared);
            assert!(!parse(&undeclared).states_luminance());
            let mut second = valid.clone();
            second.splice(128..128, [0; 128]);
            assert!(!parse(&second).states_luminance());
            second[126] = 2;
            seal(&mut second);
            assert!(parse(&second).states_luminance());
        }

        // An HDMI 2.1 display counts its extensions in the first one.
        let mut hdmi = FakeEdid::default().hdmi_bytes([6, 5, 1]);
        hdmi[130] = 7;
        hdmi[132..135].copy_from_slice(&[0xe2, 0x78, 2]);
        seal(&mut hdmi[128..]);
        hdmi.extend(&displayid[128..]);
        assert!(parse(&hdmi).states_luminance());
        // It replaces the count of the base block, only where that one is not 0 and it is not 0 itself.
        let mut none = hdmi.clone();
        none[126] = 0;
        seal(&mut none);
        assert!(!parse(&none).states_luminance());
        let mut zero = hdmi.clone();
        zero[126] = 2;
        seal(&mut zero);
        zero[134] = 0;
        seal(&mut zero[128..256]);
        assert!(parse(&zero).states_luminance());
        hdmi[250] ^= 1;
        assert!(!parse(&hdmi).states_luminance());

        let wrong_section = displayid_bytes(0x20, 0x21, 29, [[0x00, 0x5c]; 2], 1);
        assert!(!parse(&wrong_section).states_luminance());
        // A section that would run over the checksum of the block.
        for length in [122, 255] {
            let mut long = displayid.clone();
            long[130] = length;
            seal(&mut long[128..]);
            assert!(!parse(&long).states_luminance());
        }
    }

    #[test]
    fn a_damaged_extension_can_still_raise_a_doubt_about_the_signal() {
        let mut damaged = FakeEdid::default().hdmi_bytes(HDMI_OUI);
        damaged[250] ^= 1;
        assert_eq!(
            Edid::parse(damaged).unwrap().signal_family(),
            Some(SignalFamily::Tmds)
        );
    }

    #[test]
    fn reads_the_name_and_the_chromaticities() {
        let mut bytes = FakeEdid::default().bytes();
        let plain = Edid::parse(bytes.clone()).unwrap();
        assert_eq!((plain.name(), plain.chromaticities()), (None, None));

        bytes[90..95].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        bytes[95..108].copy_from_slice(b"Example 27\n  ");
        // The sRGB primaries and D65, as most monitors write them.
        bytes[25..35]
            .copy_from_slice(&[0xee, 0x91, 0xa3, 0x54, 0x4c, 0x99, 0x26, 0x0f, 0x50, 0x54]);
        seal(&mut bytes);
        let edid = Edid::parse(bytes.clone()).unwrap();
        assert_eq!(edid.name().as_deref(), Some("Example 27"));
        assert_eq!(edid.text_serial().as_deref(), Some("unit-a"));
        assert_eq!(
            edid.chromaticities(),
            Some([[655, 338], [307, 614], [154, 61], [320, 337]])
        );

        // A white point left out.
        (bytes[26], bytes[33]) = (0x90, 0);
        seal(&mut bytes);
        assert_eq!(Edid::parse(bytes).unwrap().chromaticities(), None);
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
