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
const I386: u16 = 0x14C;
const AMD64: u16 = 0x8664;

/// The type of a file whose bytes `read` gives: `false` where the file does
/// not have them. `None` for one that is no program: a DLL, an empty file, a
/// program for another processor. `extension` is the file name's, which alone
/// tells a `.com` or `.exe` file without a header, and a `.pif` one *(the last
/// inferred)*. The rest is native run 52106714478's (D1416).
pub fn of(extension: &[u16], mut read: impl FnMut(u64, &mut [u8]) -> bool) -> Option<u32> {
    let mut mz = [0u8; 2];
    if !read(0, &mut mz) || &mz != b"MZ" {
        if !read(0, &mut mz[..1]) {
            return None;
        }
        let is = |s: &str| {
            extension.len() == s.len()
                && extension
                    .iter()
                    .zip(s.bytes())
                    .all(|(&a, b)| u8::try_from(a).is_ok_and(|a| a.eq_ignore_ascii_case(&b)))
        };
        return if is("com") || is("exe") {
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
            // Its target system, at 0x36, is 2 for Windows; any other runs as
            // a DOS program. That there is such a header is told by where the
            // DOS header has its relocations, 0x40 or later.
            let (mut relocations, mut system) = ([0u8; 2], [0u8; 1]);
            let windows = read(0x18, &mut relocations)
                && u16::from_le_bytes(relocations) >= 0x40
                && read(at + 0x36, &mut system)
                && system[0] == 2;
            Some(if windows { WOW } else { DOS })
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
    let (machine, sections, optional) = (word(4), word(4 + 2), word(4 + 16));
    let (characteristics, magic, subsystem) = (word(4 + 18), word(24), word(24 + 68));
    if characteristics & IMAGE_FILE_DLL != 0 {
        return None;
    }
    // The file has all of its sections.
    let table = at + 24 + u64::from(optional);
    for i in 0..u64::from(sections) {
        let mut data = [0u8; 8];
        if !read(table + 40 * i + 16, &mut data) {
            return None;
        }
        let [size, start] =
            [0, 4].map(|k| u64::from(u32::from_le_bytes([data[k], data[k + 1], data[k + 2], data[k + 3]])));
        if size != 0 && !read(start + size - 1, &mut [0u8]) {
            return None;
        }
    }
    match (machine, magic) {
        (I386, 0x10B) if subsystem == SUBSYSTEM_POSIX_CUI => Some(POSIX),
        (I386, 0x10B) => Some(WIN32),
        (AMD64, 0x20B) => Some(WIN64),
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

    fn pe(machine: u16, characteristics: u16, magic: u16, subsystem: u16) -> Vec<u8> {
        let mut h = vec![0u8; 24 + 240 + 40];
        h[..4].copy_from_slice(b"PE\0\0");
        h[4..6].copy_from_slice(&machine.to_le_bytes());
        h[6] = 1;
        h[20] = 240;
        // The section's data, right after its header.
        h[264 + 16] = 0x10;
        h[264 + 20..264 + 24].copy_from_slice(&(0x40 + 304u32).to_le_bytes());
        h[22..24].copy_from_slice(&characteristics.to_le_bytes());
        h[24..26].copy_from_slice(&magic.to_le_bytes());
        h[92..94].copy_from_slice(&subsystem.to_le_bytes());
        h.extend_from_slice(&[0xC3; 0x10]);
        with(&h)
    }

    #[test]
    fn programs() {
        assert_eq!(ask("exe", &pe(I386, 2, 0x10B, 3)), Some(WIN32));
        assert_eq!(ask("dat", &pe(AMD64, 2, 0x20B, 2)), Some(WIN64));
        assert_eq!(ask("exe", &pe(I386, 2, 0x10B, 7)), Some(POSIX));
        assert_eq!(ask("exe", &pe(AMD64, 0x2002, 0x20B, 2)), None);
        assert_eq!(ask("exe", &pe(I386, 2, 0x107, 2)), None);
        // For arm64, arm and ia64, with the other header, for no processor.
        for (machine, magic) in [(0xAA64, 0x20B), (0x1C4, 0x10B), (0x200, 0x20B), (AMD64, 0x10B), (0, 0x10B)] {
            assert_eq!(ask("exe", &pe(machine, 2, magic, 3)), None, "{machine:#x}");
        }
        let whole = pe(AMD64, 2, 0x20B, 2);
        for cut in [0x60, 0x40 + 270, whole.len() - 0x10, whole.len() - 1] {
            assert_eq!(ask("exe", &whole[..cut]), None, "{cut:#x}");
        }
    }

    #[test]
    fn older_programs() {
        let mut ne = vec![0u8; 0x40];
        ne[..2].copy_from_slice(b"NE");
        let mut kind = |system: u8, relocations: u8| {
            ne[0x36] = system;
            let mut f = with(&ne);
            f[0x18] = relocations;
            ask("exe", &f)
        };
        for system in [0, 1, 3, 4, 5] {
            assert_eq!(kind(system, 0x40), Some(DOS), "{system}");
        }
        assert_eq!(kind(2, 0x40), Some(WOW));
        // Its case `m11_b_p07_program`.
        assert_eq!(kind(2, 0), Some(DOS));
        // A library is one too.
        ne[0x0D] = 0x80;
        let mut library = with(&ne);
        library[0x18] = 0x40;
        library[0x40 + 0x36] = 2;
        assert_eq!(ask("dll", &library), Some(WOW));
        for second in ["", "??", "LE", "LX", "NE"] {
            assert_eq!(ask("txt", &with(second.as_bytes())), Some(DOS), "{second}");
        }
        assert_eq!(ask("exe", b"MZ"), Some(DOS));
        let mut far = with(b"");
        far[0x3C..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(ask("exe", &far), Some(DOS));
    }

    #[test]
    fn by_name() {
        assert_eq!(ask("COM", b"\xB4\x4C\xCD\x21"), Some(DOS));
        assert_eq!(ask("com", b"\xC3"), Some(DOS));
        assert_eq!(ask("exe", b"\xC3"), Some(DOS));
        assert_eq!(ask("bat", b"\xC3"), None);
        assert_eq!(ask("pif", b"\0"), Some(PIF));
        assert_eq!(ask("txt", b"text"), None);
        for empty in ["exe", "com", "pif", "txt", ""] {
            assert_eq!(ask(empty, b""), None, "{empty}");
        }
    }
}
