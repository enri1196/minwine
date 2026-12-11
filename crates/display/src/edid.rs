//! A monitor's EDID (D825): what Windows takes from it for a monitor
//! device, read from the host's copy (`/sys/class/drm/card*-*/edid`).
//!
//! - the PnP manufacturer id and product code (the monitor's hardware id,
//!   `DISPLAY\ABC1234`, and `DISPLAYCONFIG_TARGET_DEVICE_NAME`'s
//!   `edidManufactureId` and `edidProductCodeId`);
//! - the monitor name descriptor (`monitorFriendlyDeviceName`);
//! - the timings the monitor lists (EnumDisplaySettings' refresh rates):
//!   the base block's detailed, standard and established timings, CTA-861
//!   extensions' detailed timings and short video descriptors, and
//!   DisplayID type I and type VII detailed timings.
//!
//! An EDID may carry the monitor's serial number. It is private: the bytes
//! are kept in memory to answer the guest's own registry read, as Windows
//! does, and [`Edid`]'s `Debug` never prints them.

use std::sync::Arc;

use nt_types::abi::Plain;

nt_types::abi_struct! {
    #[layout(size = 18, no_padding, plain)]
    /// The base block's first 18 bytes (VESA E-EDID 1.4, section 3.3 to
    /// 3.4): the header, the PnP id (big-endian, three 5-bit letters), the
    /// product code and serial (little-endian), the week and year.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BaseHeader {
        magic: [u8; 8] = 0,
        manufacturer: u16 = 8,
        product: u16 = 10,
        serial: [u8; 4] = 12,
        week: u8 = 16,
        year: u8 = 17,
    }
}

nt_types::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// A DisplayID detailed timing descriptor (type I in 1.x, type VII in
    /// 2.0): the pixel clock less one (24 bits), options, then each
    /// value less one, little-endian.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DisplayIdTiming {
        clock: [u8; 3] = 0,
        options: u8 = 3,
        h_active: u16 = 4,
        h_blank: u16 = 6,
        h_front: u16 = 8,
        h_sync: u16 = 10,
        v_active: u16 = 12,
        v_blank: u16 = 14,
        v_front: u16 = 16,
        v_sync: u16 = 18,
    }
}

/// A timing: active size and refresh rate in millihertz.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Timing {
    pub width: i32,
    pub height: i32,
    pub refresh_mhz: u32,
}

/// A parsed EDID; the bytes are kept for the guest and never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Edid {
    bytes: Arc<[u8]>,
    /// The PnP id, three letters (`ABC`).
    pub manufacturer: [u8; 3],
    /// Bytes 8 and 9 as Windows reads them, little-endian (inferred: Windows'
    /// `edidManufactureId` for "ABC" (bytes 04 43) is 0x4304).
    pub manufacturer_id: u16,
    /// The product code (bytes 10 and 11, little-endian).
    pub product: u16,
    /// The monitor name descriptor (0xFC), trimmed.
    pub name: Option<String>,
    /// Every timing listed, sorted, without repeats.
    pub timings: Vec<Timing>,
}

impl std::fmt::Debug for Edid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Edid")
            .field("bytes", &format_args!("<{} bytes, not shown>", self.bytes.len()))
            .field("manufacturer", &String::from_utf8_lossy(&self.manufacturer))
            .field("product", &format_args!("{:04X}", self.product))
            .field("name", &self.name)
            .field("timings", &self.timings.len())
            .finish()
    }
}

const HEADER: [u8; 8] = [0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0];

/// The CTA-861 VICs a short video descriptor names (CTA-861-G table 1, the
/// progressive formats up to 4K): VIC, width, height, refresh in mHz.
const VICS: &[(u8, i32, i32, u32)] = &[
    (1, 640, 480, 59_940),
    (2, 720, 480, 59_940),
    (3, 720, 480, 59_940),
    (4, 1280, 720, 60_000),
    (16, 1920, 1080, 60_000),
    (17, 720, 576, 50_000),
    (18, 720, 576, 50_000),
    (19, 1280, 720, 50_000),
    (31, 1920, 1080, 50_000),
    (32, 1920, 1080, 24_000),
    (33, 1920, 1080, 25_000),
    (34, 1920, 1080, 30_000),
    (47, 1280, 720, 120_000),
    (63, 1920, 1080, 120_000),
    (64, 1920, 1080, 100_000),
    (93, 3840, 2160, 24_000),
    (94, 3840, 2160, 25_000),
    (95, 3840, 2160, 30_000),
    (96, 3840, 2160, 50_000),
    (97, 3840, 2160, 60_000),
    (117, 3840, 2160, 100_000),
    (118, 3840, 2160, 120_000),
];

/// The established timings I and II (bytes 35 and 36, most significant
/// bit first) and the manufacturer's timing (byte 37, bit 7).
const ESTABLISHED: [(i32, i32, u32); 17] = [
    (720, 400, 70_000),
    (720, 400, 88_000),
    (640, 480, 60_000),
    (640, 480, 67_000),
    (640, 480, 72_000),
    (640, 480, 75_000),
    (800, 600, 56_000),
    (800, 600, 60_000),
    (800, 600, 72_000),
    (800, 600, 75_000),
    (832, 624, 75_000),
    (1024, 768, 87_000),
    (1024, 768, 60_000),
    (1024, 768, 70_000),
    (1024, 768, 75_000),
    (1280, 1024, 75_000),
    (1152, 870, 75_000),
];

fn checksum_ok(block: &[u8]) -> bool {
    block.iter().fold(0u8, |a, &b| a.wrapping_add(b)) == 0
}

/// An 18-byte detailed timing descriptor; `None` for a display descriptor.
fn detailed(d: &[u8]) -> Option<Timing> {
    let clock = u64::from(u16::from_le_bytes([d[0], d[1]])) * 10_000;
    if clock == 0 {
        return None;
    }
    let ha = u64::from(d[2]) | (u64::from(d[4] & 0xF0) << 4);
    let hb = u64::from(d[3]) | (u64::from(d[4] & 0x0F) << 8);
    let va = u64::from(d[5]) | (u64::from(d[7] & 0xF0) << 4);
    let vb = u64::from(d[6]) | (u64::from(d[7] & 0x0F) << 8);
    // An interlaced timing (byte 17, bit 7) is no progressive mode.
    if d[17] & 0x80 != 0 {
        return None;
    }
    timing(ha, va, clock, (ha + hb) * (va + vb))
}

fn timing(w: u64, h: u64, clock_hz: u64, total: u64) -> Option<Timing> {
    if w == 0 || h == 0 || total == 0 {
        return None;
    }
    let mhz = (clock_hz * 1000 + total / 2) / total;
    Some(Timing { width: w as i32, height: h as i32, refresh_mhz: u32::try_from(mhz).ok()? })
}

/// A DisplayID detailed timing (type I, 1.x, 10 kHz units; type VII, 2.0,
/// 1 kHz units): 20 bytes.
fn displayid_timing(t: &[u8], unit_hz: u64) -> Option<Timing> {
    let t = DisplayIdTiming::read_from(t)?;
    let [c0, c1, c2] = t.clock;
    let clock = (u64::from(c0) | u64::from(c1) << 8 | u64::from(c2) << 16) + 1;
    let one = |v: u16| u64::from(v) + 1;
    let (ha, hb, va, vb) = (one(t.h_active), one(t.h_blank), one(t.v_active), one(t.v_blank));
    // Interlaced (options, bit 4): no progressive mode.
    if t.options & 0x10 != 0 {
        return None;
    }
    timing(ha, va, clock * unit_hz, (ha + hb) * (va + vb))
}

impl Edid {
    /// Parse `bytes`; `None` when the base block is not an EDID (header or
    /// checksum). An extension block with a bad checksum is skipped.
    pub fn parse(bytes: &[u8]) -> Option<Edid> {
        if bytes.len() < 128 || bytes[..8] != HEADER || !checksum_ok(&bytes[..128]) {
            return None;
        }
        let b = &bytes[..128];
        let head = BaseHeader::read_from(b)?;
        let id = head.manufacturer.swap_bytes();
        let letter = |s: u16| b'@' + ((id >> s) & 31) as u8;
        let manufacturer = [letter(10), letter(5), letter(0)];
        let mut t: Vec<Timing> = Vec::new();
        let mut name = None;
        for i in 0..4 {
            let d = &b[54 + 18 * i..72 + 18 * i];
            if let Some(x) = detailed(d) {
                t.push(x);
            } else if d[0] == 0 && d[1] == 0 && d[3] == 0xFC {
                let text: Vec<u8> = d[5..18].iter().copied().take_while(|&c| c != b'\n' && c != 0).collect();
                let s = String::from_utf8_lossy(&text).trim().to_string();
                if !s.is_empty() {
                    name = Some(s);
                }
            }
        }
        let est = u32::from(b[35]) << 16 | u32::from(b[36]) << 8 | u32::from(b[37]);
        for (i, &(w, h, r)) in ESTABLISHED.iter().enumerate() {
            if est & (1 << (23 - i)) != 0 {
                t.push(Timing { width: w, height: h, refresh_mhz: r });
            }
        }
        for i in 0..8 {
            let (x, y) = (b[38 + 2 * i], b[39 + 2 * i]);
            if x == 0 || (x, y) == (1, 1) {
                continue;
            }
            let w = (i32::from(x) + 31) * 8;
            // Aspect: 16:10 (EDID 1.3+), 4:3, 5:4, 16:9.
            let h = match y >> 6 {
                0 => w * 10 / 16,
                1 => w * 3 / 4,
                2 => w * 4 / 5,
                _ => w * 9 / 16,
            };
            t.push(Timing { width: w, height: h, refresh_mhz: (u32::from(y & 63) + 60) * 1000 });
        }
        let count = usize::from(b[126]);
        for e in 0..count {
            let Some(x) = bytes.get(128 * (e + 1)..128 * (e + 2)) else { break };
            if !checksum_ok(x) {
                continue;
            }
            match x[0] {
                0x02 => cta(x, &mut t),
                0x70 => displayid(x, &mut t),
                _ => {}
            }
        }
        t.retain(|x| x.width > 0 && x.height > 0 && x.refresh_mhz > 0);
        t.sort_unstable();
        t.dedup();
        Some(Edid {
            bytes: bytes.into(),
            manufacturer,
            manufacturer_id: head.manufacturer,
            product: head.product,
            name,
            timings: t,
        })
    }

    /// The bytes, for the guest's own read of the monitor's `EDID` value.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The hardware id's model part: `ABC1234`.
    pub fn model_id(&self) -> String {
        format!("{}{:04X}", String::from_utf8_lossy(&self.manufacturer), self.product)
    }

    /// The preferred timing: the first detailed timing of the base block.
    pub fn preferred(&self) -> Option<Timing> {
        let b = &self.bytes[..128];
        detailed(&b[54..72])
    }
}

/// A CTA-861 extension: its short video descriptors and detailed timings.
fn cta(x: &[u8], t: &mut Vec<Timing>) {
    let dtd_start = usize::from(x[2]);
    if x[1] >= 3 && dtd_start >= 4 {
        let mut i = 4;
        while i < dtd_start.min(127) {
            let tag = x[i] >> 5;
            let len = usize::from(x[i] & 31);
            if tag == 2 {
                for &v in x.get(i + 1..i + 1 + len).unwrap_or(&[]) {
                    // VICs 1 to 64 carry the native bit in bit 7.
                    let vic = if v & 0x7F <= 64 { v & 0x7F } else { v };
                    if let Some(&(_, w, h, r)) = VICS.iter().find(|e| e.0 == vic) {
                        t.push(Timing { width: w, height: h, refresh_mhz: r });
                    }
                }
            }
            i += 1 + len;
        }
    }
    if dtd_start >= 4 {
        let mut j = dtd_start;
        while j + 18 <= 127 {
            if let Some(d) = detailed(&x[j..j + 18]) {
                t.push(d);
            }
            j += 18;
        }
    }
}

/// A DisplayID extension (1.x or 2.0): its detailed timing blocks.
fn displayid(x: &[u8], t: &mut Vec<Timing>) {
    // x[1] is the DisplayID version, x[2] the payload length after the
    // 5-byte section header (extension tag, version, length, type, count).
    let end = (5 + usize::from(x[2])).min(127);
    let mut i = 5;
    while i + 3 <= end {
        let (tag, len) = (x[i], usize::from(x[i + 2]));
        if tag == 0 && len == 0 {
            break;
        }
        let data = x.get(i + 3..(i + 3 + len).min(end)).unwrap_or(&[]);
        let unit = match tag {
            0x03 => Some(10_000),
            0x22 => Some(1_000),
            _ => None,
        };
        if let Some(unit) = unit {
            for d in data.as_chunks::<20>().0 {
                if let Some(x) = displayid_timing(d, unit) {
                    t.push(x);
                }
            }
        }
        i += 3 + len;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A 1.4 EDID with one extension of each kind: the base block's
    /// preferred 3440x1440 at 59.973 Hz and a name, a CTA block with VIC 16
    /// and a detailed 1920x1080 at 240 Hz, and a DisplayID block with
    /// 3440x1440 at 279.962 Hz (the timings of the D825 desktop's second
    /// monitor; ids and name made up, no serial).
    pub(crate) fn sample() -> Vec<u8> {
        let mut b = vec![0u8; 384];
        b[..8].copy_from_slice(&HEADER);
        // "MWX" product 0x1234.
        let id: u16 = (13 << 10) | (23 << 5) | 24;
        b[8..10].copy_from_slice(&id.to_be_bytes());
        b[10..12].copy_from_slice(&0x1234u16.to_le_bytes());
        b[18] = 1;
        b[19] = 4;
        b[38..54].fill(1);
        // 3440x1440: clock 319.75 MHz, h blank 80, v blank 41 (59.973 Hz).
        let dtd = |clock10k: u16, ha: u16, hb: u16, va: u16, vb: u16| {
            let mut d = [0u8; 18];
            d[0..2].copy_from_slice(&clock10k.to_le_bytes());
            d[2] = ha as u8;
            d[3] = hb as u8;
            d[4] = (((ha >> 8) as u8) << 4) | (hb >> 8) as u8;
            d[5] = va as u8;
            d[6] = vb as u8;
            d[7] = (((va >> 8) as u8) << 4) | (vb >> 8) as u8;
            d
        };
        b[54..72].copy_from_slice(&dtd(31975, 3440, 160, 1440, 41));
        b[72..90].copy_from_slice(&[
            0, 0, 0, 0xFC, 0, b'T', b'e', b's', b't', b' ', b'M', b'o', b'n', b'\n', 32, 32, 32, 32,
        ]);
        b[126] = 2;
        // CTA: one video data block (VIC 16), then a DTD.
        let c = &mut b[128..256];
        c[0] = 2;
        c[1] = 3;
        c[2] = 6;
        c[4] = (2 << 5) | 1;
        c[5] = 16 | 0x80;
        // 1920x1080 at 240 Hz: clock 594 MHz... 2200x1125 total.
        c[6..24].copy_from_slice(&dtd(59400, 1920, 280, 1080, 45));
        // DisplayID 1.3 with one type I timing: 3440x1440, total 3600x1481.
        let d = &mut b[256..384];
        d[0] = 0x70;
        d[1] = 0x13;
        d[2] = 23;
        let clock = 3600u64 * 1481 * 279_962 / 1000 / 10_000 - 1;
        d[5] = 0x03;
        d[7] = 20;
        d[8..11].copy_from_slice(&(clock as u32).to_le_bytes()[..3]);
        d[12..14].copy_from_slice(&3439u16.to_le_bytes());
        d[14..16].copy_from_slice(&159u16.to_le_bytes());
        d[20..22].copy_from_slice(&1439u16.to_le_bytes());
        d[22..24].copy_from_slice(&40u16.to_le_bytes());
        for blk in 0..3 {
            let s = blk * 128;
            let sum = b[s..s + 127].iter().fold(0u8, |a, &x| a.wrapping_add(x));
            b[s + 127] = 0u8.wrapping_sub(sum);
        }
        b
    }

    #[test]
    fn ids_name_and_every_kind_of_timing() {
        let e = Edid::parse(&sample()).unwrap();
        assert_eq!(&e.manufacturer, b"MWX");
        assert_eq!(e.model_id(), "MWX1234");
        assert_eq!(e.product, 0x1234);
        assert_eq!(e.name.as_deref(), Some("Test Mon"));
        let has =
            |w, h, hz: u32| e.timings.iter().any(|t| (t.width, t.height, (t.refresh_mhz + 500) / 1000) == (w, h, hz));
        assert!(has(3440, 1440, 60), "{:?}", e.timings);
        assert!(has(1920, 1080, 60), "VIC 16");
        assert!(has(1920, 1080, 240), "CTA DTD");
        assert!(has(3440, 1440, 280), "DisplayID type I");
        assert_eq!(e.preferred().map(|t| (t.width, t.height)), Some((3440, 1440)));
        // The bytes are never printed.
        let shown = format!("{e:?}");
        assert!(shown.contains("not shown") && !shown.contains("255"), "{shown}");
    }

    #[test]
    fn not_an_edid() {
        assert!(Edid::parse(&[0u8; 128]).is_none());
        let mut b = sample();
        b[127] ^= 1;
        assert!(Edid::parse(&b).is_none(), "a bad base checksum");
        let mut b = sample();
        b[383] ^= 1;
        let e = Edid::parse(&b).unwrap();
        assert!(!e.timings.iter().any(|t| t.refresh_mhz > 270_000), "a bad extension is skipped");
    }
}
