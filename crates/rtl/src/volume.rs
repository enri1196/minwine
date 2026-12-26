//! Volume GUID paths of minwine's drives (D882), for
//! `GetVolumeNameForVolumeMountPointW` and `GetVolumePathNamesForVolumeNameW`.
//!
//! minwine has two drives, C: and Z: (D97), each its own volume, and no
//! mount manager (mounted folders: D1304). Each drive's volume GUID is derived from its letter, so it
//! is the same in every call, process and prefix: two FNV-1a 64 passes over
//! `<letter>:minwine-volume`, shaped as a version 4, RFC 4122 variant GUID.
//! The path is Learn's form, `\\?\Volume{GUID}\`, with lowercase digits as
//! Learn's examples show them.

/// The drive letters minwine maps, as `GetLogicalDrives` reports them.
pub const DRIVES: [u8; 2] = *b"CZ";

/// Units of `\\?\Volume{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}\`, without
/// the NUL. With it, 50: Learn's "reasonable size" for the buffer.
pub const GUID_PATH_LEN: usize = 49;

const PREFIX: &[u8; 11] = b"\\\\?\\Volume{";

/// FNV-1a 64 of `bytes` from `seed`.
fn fnv1a(seed: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(seed, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The upper-case letter of `drive` if minwine maps it.
pub fn mapped(drive: u16) -> Option<u8> {
    let up = u8::try_from(drive).ok()?.to_ascii_uppercase();
    DRIVES.contains(&up).then_some(up)
}

/// The volume GUID of a drive, in text order (the bytes the 32 hex digits
/// spell, left to right).
pub fn guid(drive: u8) -> [u8; 16] {
    let label = [drive, b':', b'm', b'i', b'n', b'w', b'i', b'n', b'e', b'-', b'v', b'o', b'l', b'u', b'm', b'e'];
    let hi = fnv1a(0xcbf2_9ce4_8422_2325, &label);
    let lo = fnv1a(hi, &label);
    // The version nibble (the high one of the seventh byte) is 4; the
    // variant bits (the top two of the ninth byte) are 10.
    let g = (u128::from(hi) << 64) | u128::from(lo);
    let g = (g & !(0xF << 76)) | (0x4 << 76);
    let g = (g & !(0x3 << 62)) | (0x2 << 62);
    g.to_be_bytes()
}

/// Where each byte's two digits start inside the braces.
const DIGITS: [usize; 16] = [0, 2, 4, 6, 9, 11, 14, 16, 19, 21, 24, 26, 28, 30, 32, 34];

/// `\\?\Volume{GUID}\` of a drive, without the NUL.
pub fn guid_path(drive: u8) -> [u16; GUID_PATH_LEN] {
    let hex = |n: u8| u16::from(b"0123456789abcdef"[usize::from(n)]);
    let mut p = [0u16; GUID_PATH_LEN];
    for (i, &b) in PREFIX.iter().enumerate() {
        p[i] = u16::from(b);
    }
    let body = PREFIX.len();
    for i in [8, 13, 18, 23] {
        p[body + i] = u16::from(b'-');
    }
    for (b, &at) in guid(drive).iter().zip(DIGITS.iter()) {
        p[body + at] = hex(b >> 4);
        p[body + at + 1] = hex(b & 0xF);
    }
    p[GUID_PATH_LEN - 2] = u16::from(b'}');
    p[GUID_PATH_LEN - 1] = u16::from(b'\\');
    p
}

/// The device a drive's symbolic link `\??\X:` names, as the namespace
/// maps it (`nt-layer`'s `Root::device_prefix`), without the NUL.
pub fn device(drive: u8) -> &'static [u8] {
    if drive == b'C' { b"\\Device\\HarddiskVolume1" } else { b"\\Device\\HarddiskVolume2" }
}

/// The drive a DOS device name (no NUL) is: `X:`, without the backslash.
pub fn drive_of_device_name(mut units: impl Iterator<Item = u16>) -> Option<u8> {
    let drive = mapped(units.next()?)?;
    (units.next() == Some(u16::from(b':')) && units.next().is_none()).then_some(drive)
}

/// The drive whose volume GUID path `units` (no NUL) is: Learn's form with
/// its trailing backslash. `Volume` and the hex digits compare without
/// regard to ASCII case, as object names do (inferred).
pub fn drive_of_guid_path(units: impl Iterator<Item = u16> + Clone) -> Option<u8> {
    DRIVES.iter().copied().find(|&d| {
        let mut u = units.clone();
        guid_path(d).iter().all(|&c| u.next().map(fold) == Some(fold(c))) && u.next().is_none()
    })
}

/// Whether `units` (no NUL) has the form of a volume GUID path,
/// `\\?\Volume{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}\`, whatever its GUID.
pub fn is_guid_path_form(units: impl Iterator<Item = u16>) -> bool {
    let body = PREFIX.len();
    let mut n = 0;
    for (i, c) in units.enumerate() {
        let ok = match i {
            _ if i < body => fold(c) == fold(u16::from(PREFIX[i])),
            _ if [8, 13, 18, 23].contains(&(i - body)) => c == u16::from(b'-'),
            _ if i < GUID_PATH_LEN - 2 => u8::try_from(c).is_ok_and(|b| b.is_ascii_hexdigit()),
            _ if i == GUID_PATH_LEN - 2 => c == u16::from(b'}'),
            _ => i == GUID_PATH_LEN - 1 && c == u16::from(b'\\'),
        };
        if !ok {
            return false;
        }
        n = i + 1;
    }
    n == GUID_PATH_LEN
}

/// The DOS device names minwine has besides its drives' and volumes', and the
/// objects they lead to (D1304; the names and targets are those Microsoft's
/// WinObj shows of a Windows desktop, not documented ones).
pub const DEVICES: [(&str, &str); 6] = [
    ("CON", r"\Device\ConDrv\Console"),
    ("CONIN$", r"\Device\ConDrv\CurrentIn"),
    ("CONOUT$", r"\Device\ConDrv\CurrentOut"),
    ("MAILSLOT", r"\Device\Mailslot"),
    ("NUL", r"\Device\Null"),
    ("PIPE", r"\Device\NamedPipe"),
];

/// The object one of minwine's own DOS device names (no NUL) leads to: a
/// drive's, a volume's, or one of [`DEVICES`].
pub fn own_device(name: &[u16]) -> Option<&'static str> {
    let is = |n: &str| name.len() == n.len() && name.iter().zip(n.bytes()).all(|(&u, b)| fold(u) == fold(b.into()));
    if let Some((_, target)) = DEVICES.iter().find(|(n, _)| is(n)) {
        return Some(target);
    }
    let volume = |d: &u8| {
        let path = guid_path(*d);
        let n = &path[4..GUID_PATH_LEN - 1];
        n.len() == name.len() && n.iter().zip(name).all(|(&a, &b)| fold(a) == fold(b))
    };
    let drive = drive_of_device_name(name.iter().copied()).or_else(|| DRIVES.iter().copied().find(volume))?;
    Some(if drive == b'C' { r"\Device\HarddiskVolume1" } else { r"\Device\HarddiskVolume2" })
}

/// The drive whose volume's device a DOS device name was given for: the
/// device's name itself, or the drive's or the volume's in `\??\`; a
/// separator at the end is as none.
pub fn drive_of_target(target: &[u16]) -> Option<u8> {
    let target = target.strip_suffix(&[u16::from(b'\\')]).unwrap_or(target);
    let begins = |p: &str| {
        let (head, rest) = target.split_at_checked(p.len())?;
        head.iter().zip(p.bytes()).all(|(&u, b)| fold(u) == fold(b.into())).then_some(rest)
    };
    let whole = |d: &u8| begins(own_device(&[(*d).into(), b':'.into()])?).filter(|r| r.is_empty()).map(|_| *d);
    DRIVES.iter().find_map(whole).or_else(|| {
        let object = own_device(begins(r"\??\")?)?;
        DRIVES.into_iter().find(|&d| device(d) == object.as_bytes())
    })
}

fn fold(c: u16) -> u16 {
    if (u16::from(b'A')..=u16::from(b'Z')).contains(&c) { c + 32 } else { c }
}

/// The longest of `folders` (`C:\mnt\`, each with its
/// separator) that `path` is, or is in.
pub fn mounted_folder<'a>(path: &[u16], folders: impl Iterator<Item = &'a [u16]>) -> Option<&'a [u16]> {
    let sep = u16::from(b'\\');
    let is_in = |f: &&[u16]| {
        let mut p = path.iter().copied().chain((path.last() != Some(&sep)).then_some(sep));
        f.iter().all(|&c| p.next().map(crate::case::upcase) == Some(crate::case::upcase(c)))
    };
    folders.filter(is_in).max_by_key(|f| f.len())
}

/// What a mount point string names, before any file system lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountPoint {
    /// A mapped drive's root, `X:\` or `\\?\X:\`, or its volume GUID path.
    Volume(u8),
    /// Empty, or without Learn's required trailing backslash.
    NoTrailingBackslash,
    /// Any other path: a folder that may or may not exist.
    Other,
}

/// Classify a `GetVolumeNameForVolumeMountPointW` argument (no NUL).
pub fn mount_point(units: impl Iterator<Item = u16> + Clone) -> MountPoint {
    if units.clone().last() != Some(u16::from(b'\\')) {
        return MountPoint::NoTrailingBackslash;
    }
    if let Some(d) = drive_of_guid_path(units.clone()) {
        return MountPoint::Volume(d);
    }
    let mut s = [0u16; 8];
    let mut n = 0;
    for c in units {
        if n == s.len() {
            return MountPoint::Other;
        }
        s[n] = c;
        n += 1;
    }
    let root = |r: &[u16]| match r {
        [d, c, b] if *c == u16::from(b':') && *b == u16::from(b'\\') => mapped(*d),
        _ => None,
    };
    let extended = n == 7 && s[..4] == [0x5c, 0x5c, 0x3f, 0x5c];
    let found = match n {
        3 => root(&s[..3]),
        7 if extended => root(&s[4..7]),
        _ => None,
    };
    found.map_or(MountPoint::Other, MountPoint::Volume)
}

/// `GetVolumePathNamesForVolumeNameW`'s list for a drive: `X:\`, its NUL
/// and the list's closing NUL.
pub fn path_names(drive: u8) -> [u16; 5] {
    [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0, 0]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> impl Iterator<Item = u16> + Clone + '_ {
        s.encode_utf16()
    }

    fn text(p: &[u16]) -> std::string::String {
        std::string::String::from_utf16(p).unwrap()
    }

    extern crate std;

    #[test]
    fn a_dos_device_name_is_a_drive_without_a_backslash() {
        let of = |s: &str| drive_of_device_name(s.encode_utf16());
        assert_eq!(of("C:"), Some(b'C'));
        assert_eq!(of("z:"), Some(b'Z'));
        for bad in ["", "C", "C:\\", "D:", ":C"] {
            assert_eq!(of(bad), None, "{bad}");
        }
        assert_eq!(device(b'C'), b"\\Device\\HarddiskVolume1");
        assert_eq!(device(b'Z'), b"\\Device\\HarddiskVolume2");
    }

    #[test]
    fn each_drive_has_a_fixed_version_4_guid_path() {
        let c = text(&guid_path(b'C'));
        let z = text(&guid_path(b'Z'));
        assert_eq!(c.len(), GUID_PATH_LEN);
        assert!(c.starts_with("\\\\?\\Volume{") && c.ends_with("}\\"), "{c}");
        assert_ne!(c, z);
        // Version 4, variant 10: the digit after the second dash is 4, the
        // one after the third is 8 to b.
        let body = &c[11..47];
        assert_eq!(&body[14..15], "4");
        assert!(matches!(&body[19..20], "8" | "9" | "a" | "b"), "{body}");
        assert!(body.bytes().all(|b| b == b'-' || b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        // Pinned: a change would give programs a different volume.
        assert_eq!(c, "\\\\?\\Volume{f337767f-14f3-4bb2-b222-e24168967b5d}\\");
        assert_eq!(z, "\\\\?\\Volume{884abbfd-a64b-4ae3-b52d-fd82bf20c6e5}\\");
        assert_eq!(guid_path(b'C'), guid_path(b'C'));
    }

    #[test]
    fn guid_paths_map_back_to_their_drive() {
        for d in DRIVES {
            let p = guid_path(d);
            assert_eq!(drive_of_guid_path(p.iter().copied()), Some(d));
            let upper: std::vec::Vec<u16> =
                p.iter().map(|&c| if (97..=122).contains(&c) { c - 32 } else { c }).collect();
            assert_eq!(drive_of_guid_path(upper.iter().copied()), Some(d), "case is ignored");
            assert_eq!(drive_of_guid_path(p[..GUID_PATH_LEN - 1].iter().copied()), None, "trailing backslash");
            assert_eq!(mount_point(p.iter().copied()), MountPoint::Volume(d));
        }
        assert_eq!(drive_of_guid_path(w("\\\\?\\Volume{00000000-0000-0000-0000-000000000000}\\")), None);
        assert!(is_guid_path_form(w("\\\\?\\volume{0000000A-0000-0000-0000-00000000000f}\\")));
        assert!(is_guid_path_form(guid_path(b'Z').iter().copied()));
        assert!(!is_guid_path_form(w("\\\\?\\Volume{00000000-0000-0000-0000-000000000000}")));
        assert!(!is_guid_path_form(w("\\\\?\\Volume{00000000-0000-0000-0000-000000000000}\\x")));
        assert!(!is_guid_path_form(w("\\\\?\\Volume{00000000x0000-0000-0000-000000000000}\\")));
        assert!(!is_guid_path_form(w("\\\\?\\Volume{0000000g-0000-0000-0000-000000000000}\\")));
        assert!(!is_guid_path_form(w("C:\\")));
        assert!(!is_guid_path_form(w("")));
        assert_eq!(drive_of_guid_path(w("C:\\")), None);
        assert_eq!(drive_of_guid_path(w("")), None);
    }

    #[test]
    fn minwines_own_names_lead_to_their_objects() {
        let of = |s: &str| own_device(&w(s).collect::<std::vec::Vec<u16>>());
        assert_eq!(of("nul"), Some(r"\Device\Null"));
        assert_eq!(of("CONIN$"), Some(r"\Device\ConDrv\CurrentIn"));
        assert_eq!(of("c:"), Some(r"\Device\HarddiskVolume1"));
        assert_eq!(of("volume{884ABBFD-a64b-4ae3-b52d-fd82bf20c6e5}"), Some(r"\Device\HarddiskVolume2"));
        for none in ["", "NU", "NULL", "D:", "C:\\", "Volume{884abbfd-a64b-4ae3-b52d-fd82bf20c6e6}"] {
            assert_eq!(of(none), None, "{none}");
        }
        let target = |s: &str| drive_of_target(&w(s).collect::<std::vec::Vec<u16>>());
        for z in [r"\device\harddiskvolume2", r"\Device\HarddiskVolume2\", r"\??\Z:", r"\??\z:\"] {
            assert_eq!(target(z), Some(b'Z'), "{z}");
        }
        assert_eq!(target(r"\??\Volume{f337767f-14f3-4bb2-b222-e24168967b5d}"), Some(b'C'));
        for none in ["", r"\Device", r"\Device\HarddiskVolume2\x", r"\??\Z:\x", r"\??\NUL", r"\Device\HarddiskVolume20"]
        {
            assert_eq!(target(none), None, "{none}");
        }
    }

    #[test]
    fn a_path_is_in_the_longest_mounted_folder() {
        type V = std::vec::Vec<u16>;
        let folders: std::vec::Vec<V> =
            [r"C:\mnt\", r"C:\mnt\in\", r"C:\other\"].iter().map(|s| w(s).collect()).collect();
        let of = |s: &str| {
            let path: V = w(s).collect();
            mounted_folder(&path, folders.iter().map(V::as_slice)).map(text)
        };
        assert_eq!(of(r"c:\MNT\x").as_deref(), Some(r"C:\mnt\"));
        assert_eq!(of(r"C:\mnt").as_deref(), Some(r"C:\mnt\"));
        assert_eq!(of(r"C:\mnt\in\x\y").as_deref(), Some(r"C:\mnt\in\"));
        assert_eq!(of(r"C:\mnt2\x"), None);
        assert_eq!(of(r"C:\"), None);
        assert_eq!(of(""), None);
    }

    #[test]
    fn mount_points_are_drive_roots_guid_paths_or_folders() {
        assert_eq!(mount_point(w("C:\\")), MountPoint::Volume(b'C'));
        assert_eq!(mount_point(w("c:\\")), MountPoint::Volume(b'C'));
        assert_eq!(mount_point(w("Z:\\")), MountPoint::Volume(b'Z'));
        assert_eq!(mount_point(w("\\\\?\\C:\\")), MountPoint::Volume(b'C'));
        assert_eq!(mount_point(w("C:")), MountPoint::NoTrailingBackslash);
        assert_eq!(mount_point(w("C:\\Windows")), MountPoint::NoTrailingBackslash);
        assert_eq!(mount_point(w("")), MountPoint::NoTrailingBackslash);
        assert_eq!(mount_point(w("Q:\\")), MountPoint::Other);
        assert_eq!(mount_point(w("C:\\Windows\\")), MountPoint::Other);
        assert_eq!(mount_point(w("\\\\.\\C:\\")), MountPoint::Other);
        assert_eq!(mount_point(w("\\\\?\\Volume{00000000-0000-0000-0000-000000000000}\\")), MountPoint::Other);
    }

    #[test]
    fn path_names_are_a_double_nul_terminated_list() {
        assert_eq!(path_names(b'Z'), [90, 58, 92, 0, 0]);
        assert_eq!(mapped(u16::from(b'z')), Some(b'Z'));
        assert_eq!(mapped(u16::from(b'D')), None);
        assert_eq!(mapped(0x143), None);
    }
}
