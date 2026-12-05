//! What a process's compiled context selects (D314): the version answer
//! and the ANSI code page.

use nt_types::abi::Guid;

use crate::blob::Blob;
use crate::schema;

/// `supportedOS` for Windows 10 and 11.
pub const WIN10: &str = "{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}";
/// `supportedOS` for Windows 8.1.
pub const WIN81: &str = "{1f676c76-80e1-4239-95bb-83d0f6d0da78}";

/// The version `GetVersionEx` and `VerifyVersionInfo` use (run r1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    /// 6.2.9200: no manifest, no element, or only older or unknown GUIDs.
    Win8,
    /// 6.3.9600.
    Win81,
    /// The real version (D9).
    Win10,
}

fn has(blob: &Blob<'_>, guid: &str) -> bool {
    let Some(g) = schema::parse_guid(guid) else { return false };
    // `supportedOS` elements (type 1); the process's blob is ours, whose
    // types are only 1 and 3.
    blob.compat_elements().any(|e| e.id == Guid::from_bytes(g) && e.kind == 1)
}

pub fn os(blob: Option<&Blob<'_>>) -> Os {
    match blob {
        Some(b) if has(b, WIN10) => Os::Win10,
        Some(b) if has(b, WIN81) => Os::Win81,
        _ => Os::Win8,
    }
}

/// The ANSI code page for an `activeCodePage` value (run r1): `Legacy`
/// keeps 1252, a hyphenated name other than `UTF-8` is a locale name and
/// keeps 1252 (every locale minwine has uses 1252), any other nonempty
/// value selects UTF-8.
pub fn code_page_of(value: impl Iterator<Item = u16> + Clone) -> u32 {
    let lower = |u: u16| if (b'A' as u16..=b'Z' as u16).contains(&u) { u + 32 } else { u };
    let trimmed =
        value.clone().filter(|&u| u != b' ' as u16 && u != b'\t' as u16 && u != b'\r' as u16 && u != b'\n' as u16);
    let is = |w: &str| trimmed.clone().map(lower).eq(w.encode_utf16());
    if trimmed.clone().next().is_none() || is("legacy") {
        1252
    } else if is("utf-8") {
        65001
    } else if trimmed.clone().any(|u| u == b'-' as u16) {
        1252
    } else {
        65001
    }
}

/// The process's ANSI code page from its context's `activeCodePage`
/// (2019 WindowsSettings namespace); 1252 without one (D48).
pub fn ansi_code_page(blob: Option<&Blob<'_>>) -> u32 {
    let Some(b) = blob else { return 1252 };
    let (ns, nn) = utf16::<64>(schema::WS_2019);
    let (name, mn) = utf16::<16>("activeCodePage");
    match b.setting(&ns[..nn], &name[..mn]) {
        Some(v) => code_page_of(b.units(v)),
        None => 1252,
    }
}

/// `s` as UTF-16 in a fixed array, with its length.
fn utf16<const N: usize>(s: &str) -> ([u16; N], usize) {
    let mut a = [0u16; N];
    let mut n = 0;
    for u in s.encode_utf16().take(N) {
        a[n] = u;
        n += 1;
    }
    (a, n)
}
