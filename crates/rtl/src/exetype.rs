//! What kind of program a file is (`GetBinaryType`), D1305, from the headers
//! the "PE Format" and the "new executable" formats describe.

/// `SCS_32BIT_BINARY` and the others that are told.
pub const WIN32: u32 = 0;
pub const DOS: u32 = 1;
pub const WOW: u32 = 2;
pub const PIF: u32 = 3;
pub const POSIX: u32 = 4;
pub const OS216: u32 = 5;
pub const WIN64: u32 = 6;

const IMAGE_FILE_DLL: u16 = 0x2000;
const SUBSYSTEM_POSIX_CUI: u16 = 7;

/// The type of a file whose bytes `read` gives: `false` where the file does
/// not have them. `None` for one that is no program, a DLL among them.
/// `extension` is the file name's, which alone tells a `.com` or `.pif` file
/// *(inferred)*.
pub fn of(extension: &[u16], mut read: impl FnMut(u64, &mut [u8]) -> bool) -> Option<u32> {
    let mut mz = [0u8; 2];
    if !read(0, &mut mz) || &mz != b"MZ" {
        let is = |s: &str| {
            extension.len() == s.len()
                && extension
                    .iter()
                    .zip(s.bytes())
                    .all(|(&a, b)| u8::try_from(a).is_ok_and(|a| a.eq_ignore_ascii_case(&b)))
        };
        return if is("com") {
            Some(DOS)
        } else if is("pif") {
            Some(PIF)
        } else {
            None
        };
    }
    // Without a second header (`e_lfanew`) it is a DOS program.
    let mut at = [0u8; 4];
    if !read(0x3C, &mut at) {
        return Some(DOS);
    }
    let at = u64::from(u32::from_le_bytes(at));
    let mut signature = [0u8; 2];
    if at < 0x40 || !read(at, &mut signature) {
        return Some(DOS);
    }
    match &signature {
        b"PE" => pe(at, read),
        b"NE" => {
            // The flags at 0x0C, bit 15 a library; the system at 0x36.
            let mut flags = [0u8; 2];
            let mut system = [0u8; 1];
            if !read(at + 0x0C, &mut flags) || !read(at + 0x36, &mut system) || flags[1] & 0x80 != 0 {
                return None;
            }
            Some(if system[0] == 1 { OS216 } else { WOW })
        }
        _ => Some(DOS),
    }
}

fn pe(at: u64, mut read: impl FnMut(u64, &mut [u8]) -> bool) -> Option<u32> {
    // The signature, the file header and the optional header to its Subsystem.
    let mut h = [0u8; 4 + 20 + 70];
    if !read(at, &mut h) || h[2..4] != [0, 0] {
        return None;
    }
    let word = |i: usize| u16::from_le_bytes([h[i], h[i + 1]]);
    let (characteristics, magic, subsystem) = (word(4 + 18), word(24), word(24 + 68));
    if characteristics & IMAGE_FILE_DLL != 0 {
        return None;
    }
    match magic {
        0x10B if subsystem == SUBSYSTEM_POSIX_CUI => Some(POSIX),
        0x10B => Some(WIN32),
        0x20B => Some(WIN64),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;
    use std::vec::Vec;

    fn ask(name: &str, file: &[u8]) -> Option<u32> {
        let extension: Vec<u16> = name.encode_utf16().collect();
        of(&extension, |at, to| {
            let Ok(at) = usize::try_from(at) else { return false };
            let Some(from) = at.checked_add(to.len()).and_then(|end| file.get(at..end)) else { return false };
            to.copy_from_slice(from);
            true
        })
    }

    fn with(second: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; 0x40];
        f[..2].copy_from_slice(b"MZ");
        f[0x3C] = 0x40;
        f.extend_from_slice(second);
        f
    }

    fn pe(characteristics: u16, magic: u16, subsystem: u16) -> Vec<u8> {
        let mut h = vec![0u8; 24 + 240];
        h[..4].copy_from_slice(b"PE\0\0");
        h[22..24].copy_from_slice(&characteristics.to_le_bytes());
        h[24..26].copy_from_slice(&magic.to_le_bytes());
        h[92..94].copy_from_slice(&subsystem.to_le_bytes());
        with(&h)
    }

    #[test]
    fn programs() {
        assert_eq!(ask("exe", &pe(2, 0x10B, 3)), Some(WIN32));
        assert_eq!(ask("dat", &pe(2, 0x20B, 2)), Some(WIN64));
        assert_eq!(ask("exe", &pe(2, 0x10B, 7)), Some(POSIX));
        assert_eq!(ask("exe", &pe(0x2002, 0x20B, 2)), None);
        assert_eq!(ask("exe", &pe(2, 0x107, 2)), None);
        assert_eq!(ask("exe", &pe(2, 0x20B, 2)[..0x60]), None);
    }

    #[test]
    fn older_programs() {
        let mut ne = vec![0u8; 0x40];
        ne[..2].copy_from_slice(b"NE");
        ne[0x36] = 2;
        assert_eq!(ask("exe", &with(&ne)), Some(WOW));
        ne[0x36] = 1;
        assert_eq!(ask("exe", &with(&ne)), Some(OS216));
        ne[0x0D] = 0x80;
        assert_eq!(ask("dll", &with(&ne)), None);
        assert_eq!(ask("exe", &with(&ne[..0x10])), None);
        assert_eq!(ask("exe", &with(b"")), Some(DOS));
        assert_eq!(ask("exe", &with(b"??")), Some(DOS));
        assert_eq!(ask("exe", b"MZ"), Some(DOS));
        let mut far = with(b"");
        far[0x3C..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(ask("exe", &far), Some(DOS));
    }

    #[test]
    fn by_name() {
        assert_eq!(ask("COM", b"\xB4\x4C\xCD\x21"), Some(DOS));
        assert_eq!(ask("pif", b""), Some(PIF));
        assert_eq!(ask("txt", b"text"), None);
        assert_eq!(ask("", b""), None);
    }
}
