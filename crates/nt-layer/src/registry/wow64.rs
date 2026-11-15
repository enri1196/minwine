//! The 32-bit registry view (D305): which keys `KEY_WOW64_32KEY` redirects.
//! The list is Microsoft Learn's "Registry Keys Affected by WOW64" (Windows
//! 7 and later): `HKLM\SOFTWARE` is redirected to `SOFTWARE\Wow6432Node`
//! except the shared keys below it, and the `CLSID`, `DirectShow`,
//! `Interface`, `Media Type` and `MediaFoundation` keys of both `Classes`
//! are redirected to `Classes\Wow6432Node`. A subkey takes its nearest
//! listed ancestor's behaviour. Native run r3 of M9 Task 19 measured the
//! cases it tried and agrees.

use registry::HiveKind;

use super::HiveRef;

/// The 32-bit view's node below `SOFTWARE` and below `Classes`.
pub const NODE: &str = "Wow6432Node";

/// Keys below `HKLM\SOFTWARE` that are shared (not redirected).
const SHARED: &[&str] = &[
    r"Classes",
    r"Clients",
    r"Microsoft\COM3",
    r"Microsoft\Cryptography\Calais\Current",
    r"Microsoft\Cryptography\Calais\Readers",
    r"Microsoft\Cryptography\Services",
    r"Microsoft\CTF\SystemShared",
    r"Microsoft\CTF\TIP",
    r"Microsoft\DFS",
    r"Microsoft\Driver Signing",
    r"Microsoft\EnterpriseCertificates",
    r"Microsoft\EventSystem",
    r"Microsoft\MSMQ",
    r"Microsoft\Non-Driver Signing",
    r"Microsoft\Notepad\DefaultFonts",
    r"Microsoft\OLE",
    r"Microsoft\RAS",
    r"Microsoft\RPC",
    r"Microsoft\Shared Tools\MSInfo",
    r"Microsoft\SystemCertificates",
    r"Microsoft\TermServLicensing",
    r"Microsoft\TransactionServer",
    r"Microsoft\Windows\CurrentVersion\App Paths",
    r"Microsoft\Windows\CurrentVersion\Control Panel\Cursors\Schemes",
    r"Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers",
    r"Microsoft\Windows\CurrentVersion\Explorer\DriveIcons",
    r"Microsoft\Windows\CurrentVersion\Explorer\KindMap",
    r"Microsoft\Windows\CurrentVersion\Group Policy",
    r"Microsoft\Windows\CurrentVersion\Policies",
    r"Microsoft\Windows\CurrentVersion\PreviewHandlers",
    r"Microsoft\Windows\CurrentVersion\Setup",
    r"Microsoft\Windows\CurrentVersion\Telephony\Locations",
    r"Microsoft\Windows NT\CurrentVersion\Console",
    r"Microsoft\Windows NT\CurrentVersion\FontDpi",
    r"Microsoft\Windows NT\CurrentVersion\FontLink",
    r"Microsoft\Windows NT\CurrentVersion\FontMapper",
    r"Microsoft\Windows NT\CurrentVersion\Fonts",
    r"Microsoft\Windows NT\CurrentVersion\FontSubstitutes",
    r"Microsoft\Windows NT\CurrentVersion\Gre_Initialize",
    r"Microsoft\Windows NT\CurrentVersion\Image File Execution Options",
    r"Microsoft\Windows NT\CurrentVersion\Language Pack",
    r"Microsoft\Windows NT\CurrentVersion\NetworkCards",
    r"Microsoft\Windows NT\CurrentVersion\Perflib",
    r"Microsoft\Windows NT\CurrentVersion\Ports",
    r"Microsoft\Windows NT\CurrentVersion\Print",
    r"Microsoft\Windows NT\CurrentVersion\ProfileList",
    r"Microsoft\Windows NT\CurrentVersion\Time Zones",
    r"Policies",
    r"RegisteredApplications",
];

/// `Classes` subkeys that are redirected (in both `Classes`).
const CLASSES_REDIRECTED: &[&str] = &["CLSID", "DirectShow", "Interface", "Media Type", "MediaFoundation"];

fn eq(a: &[u16], b: &str) -> bool {
    registry::tree::eq_fold(a, &b.encode_utf16().collect::<Vec<_>>())
}

fn starts_with(path: &[Vec<u16>], prefix: &str) -> bool {
    let parts: Vec<&str> = prefix.split('\\').collect();
    parts.len() <= path.len() && parts.iter().zip(path).all(|(p, c)| eq(c, p))
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// A `Classes` path (below a `Classes` key) in the 32-bit view.
fn classes(path: &[Vec<u16>]) -> Vec<Vec<u16>> {
    match path.first() {
        Some(first) if CLASSES_REDIRECTED.iter().any(|r| eq(first, r)) => {
            let mut out = vec![utf16(NODE)];
            out.extend(path.iter().cloned());
            out
        }
        _ => path.to_vec(),
    }
}

/// The physical path within `hive` of the logical (64-bit) `path` seen in
/// the 32-bit view.
pub fn map(hive: HiveRef, path: &[Vec<u16>]) -> Vec<Vec<u16>> {
    match hive {
        HiveRef::Store(HiveKind::Machine) => {
            let Some(first) = path.first() else { return Vec::new() };
            if !eq(first, "SOFTWARE") {
                return path.to_vec();
            }
            let rest = &path[1..];
            // An explicit Wow6432Node path is already physical.
            if rest.first().is_some_and(|c| eq(c, NODE)) {
                return path.to_vec();
            }
            if rest.first().is_some_and(|c| eq(c, "Classes")) {
                let mut out = path[..2].to_vec();
                out.extend(classes(&rest[1..]));
                return out;
            }
            if SHARED.iter().any(|s| starts_with(rest, s)) {
                return path.to_vec();
            }
            let mut out = vec![first.clone(), utf16(NODE)];
            out.extend(rest.iter().cloned());
            out
        }
        HiveRef::Store(HiveKind::Classes) => classes(path),
        _ => path.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Vec<Vec<u16>> {
        s.split('\\').filter(|c| !c.is_empty()).map(utf16).collect()
    }

    fn show(v: &[Vec<u16>]) -> String {
        v.iter().map(|c| String::from_utf16_lossy(c)).collect::<Vec<_>>().join("\\")
    }

    #[test]
    fn the_cases_r3_measured() {
        let m = HiveRef::Store(HiveKind::Machine);
        for (logical, physical) in [
            ("SOFTWARE", r"SOFTWARE\Wow6432Node"),
            (r"SOFTWARE\Classes", r"SOFTWARE\Classes"),
            (r"SOFTWARE\Classes\CLSID", r"SOFTWARE\Classes\Wow6432Node\CLSID"),
            (r"SOFTWARE\Classes\Interface", r"SOFTWARE\Classes\Wow6432Node\Interface"),
            (r"SOFTWARE\Microsoft", r"SOFTWARE\Wow6432Node\Microsoft"),
            (
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
                r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Run",
            ),
            (r"SOFTWARE\Microsoft\Cryptography", r"SOFTWARE\Wow6432Node\Microsoft\Cryptography"),
            ("SYSTEM", "SYSTEM"),
            (r"SOFTWARE\WOW6432Node", r"SOFTWARE\WOW6432Node"),
            // Shared, with a subkey.
            (
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\x",
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\x",
            ),
            (r"software\classes\clsid\{x}", r"software\classes\Wow6432Node\clsid\{x}"),
        ] {
            assert_eq!(show(&map(m, &p(logical))), physical, "{logical}");
        }
        let c = HiveRef::Store(HiveKind::Classes);
        assert_eq!(show(&map(c, &p(r"CLSID\{x}"))), r"Wow6432Node\CLSID\{x}");
        assert_eq!(show(&map(c, &p(".txt"))), ".txt");
        assert_eq!(show(&map(HiveRef::Store(HiveKind::User), &p("Software"))), "Software");
    }
}
