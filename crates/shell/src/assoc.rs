//! The association functions' rules (D740 item 5, D1324): which key under
//! `HKEY_CLASSES_ROOT` an association string names, which verb a query
//! without one uses, which program a command starts, and what Learn says of an
//! extension's perceived type and danger.

use core::ops::Range;

use crate::text::Text;

/// What `pszAssoc` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `.ext`: the class is the key's default value (its ProgID).
    Extension,
    /// `{GUID}`: `CLSID\{GUID}`.
    Clsid,
    /// An executable's name with `ASSOCF_OPEN_BYEXENAME`:
    /// `Applications\name`.
    Executable,
    /// Anything else: a ProgID, the class itself.
    ProgId,
    /// A URI with `ASSOCF_IS_FULL_URI`: its scheme is the class.
    Uri,
}

pub const ASSOCF_INIT_NOREMAPCLSID: u32 = 0x1;
pub const ASSOCF_OPEN_BYEXENAME: u32 = 0x2;
pub const ASSOCF_INIT_DEFAULTTOSTAR: u32 = 0x4;
pub const ASSOCF_INIT_DEFAULTTOFOLDER: u32 = 0x8;
pub const ASSOCF_NOUSERSETTINGS: u32 = 0x10;
pub const ASSOCF_NOTRUNCATE: u32 = 0x20;
pub const ASSOCF_VERIFY: u32 = 0x40;
pub const ASSOCF_REMAPRUNDLL: u32 = 0x80;
pub const ASSOCF_IGNOREBASECLASS: u32 = 0x200;
pub const ASSOCF_INIT_IGNOREUNKNOWN: u32 = 0x400;
pub const ASSOCF_IS_FULL_URI: u32 = 0x4000;
pub const ASSOCF_PER_MACHINE_ONLY: u32 = 0x8000;
/// `HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION)`.
pub const NO_ASSOCIATION: u32 = 0x8007_0483;

/// The kind of `assoc` (doc: the four forms of `pszAssoc`).
pub fn kind(assoc: &(impl Text + ?Sized), flags: u32) -> Kind {
    if flags & ASSOCF_OPEN_BYEXENAME != 0 {
        Kind::Executable
    } else if flags & ASSOCF_IS_FULL_URI != 0 {
        Kind::Uri
    } else if assoc.at(0) == u16::from(b'.') {
        Kind::Extension
    } else if assoc.at(0) == u16::from(b'{') {
        Kind::Clsid
    } else {
        Kind::ProgId
    }
}

/// The first verb of a `shell` key's default value, a comma-separated
/// list (inferred): its length in units.
pub fn first_verb(list: &[u16]) -> usize {
    list.iter().position(|&c| c == u16::from(b',') || c == u16::from(b' ')).unwrap_or(list.len())
}

/// Whether `a` ends with the ASCII text `end`, whatever the case.
fn ends(a: &[u16], end: &str) -> bool {
    a.len() >= end.len() && same(&a[a.len() - end.len()..], end)
}

/// Whether `a` is the ASCII text `b`, whatever the case.
fn same(a: &[u16], b: &str) -> bool {
    a.len() == b.len() && a.iter().zip(b.bytes()).all(|(&x, y)| x < 128 && (x as u8).eq_ignore_ascii_case(&y))
}

/// The last part of a path.
pub fn file_name(path: &[u16]) -> &[u16] {
    let start = path.iter().rposition(|&c| c == 0x5C || c == 0x2F).map_or(0, |i| i + 1);
    &path[start..]
}

/// Where the program of a command is: what stands in quotes, or what ends
/// with the first `.exe` or `.dll` before a space, a comma or the end ("the
/// first .exe or .dll in a command string", Learn), or the first word. An
/// unquoted path with spaces is thus found whole.
fn first_program(command: &[u16]) -> Range<usize> {
    let from = command.iter().position(|&c| c != 0x20).unwrap_or(command.len());
    let text = &command[from..];
    if text.first() == Some(&0x22) {
        let n = text[1..].iter().position(|&c| c == 0x22).unwrap_or(text.len() - 1);
        return from + 1..from + 1 + n;
    }
    let edge = |i: usize| text.get(i).is_none_or(|&c| c == 0x20 || c == 0x2C);
    let word = (0..=text.len()).find(|&i| text.get(i).is_none_or(|&c| c == 0x20)).unwrap_or(text.len());
    let n = (4..=text.len()).find(|&i| edge(i) && (ends(&text[..i], ".exe") || ends(&text[..i], ".dll")));
    from..from + n.unwrap_or(word)
}

/// The program that `command` starts; with `remap`, a DLL that rundll32 runs
/// in its place (`ASSOCF_REMAPRUNDLL`).
pub fn program(command: &[u16], remap: bool) -> Range<usize> {
    let first = first_program(command);
    let name = file_name(&command[first.clone()]);
    let is_host = ["rundll32.exe", "rundll32", "rundll.exe", "rundll"].iter().any(|h| same(name, h));
    if !remap || !is_host {
        return first;
    }
    let rest = (first.end + usize::from(command.get(first.end) == Some(&0x22))).min(command.len());
    let target = first_program(&command[rest..]);
    if target.is_empty() { first } else { rest + target.start..rest + target.end }
}

/// The part of a URI before its colon.
pub fn scheme(uri: &(impl Text + ?Sized)) -> usize {
    (0..uri.len()).find(|&i| uri.at(i) == 0x3A).unwrap_or(uri.len())
}

/// Where a string of `ASSOCSTR` is in the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The verb's command.
    Command,
    /// The program of the verb's command.
    Executable,
    /// The class's `FriendlyTypeName`, or its default value.
    DocName,
    /// The name of the program of the verb's command.
    AppName,
    /// A named value of the class.
    Value(&'static str),
    /// The default value of a subkey of the class.
    Subkey(&'static str),
    /// The value `pszExtra` of a subkey of the class.
    ExtraValue(&'static str),
    /// The default value of the subkey `pszExtra` of a subkey of the class.
    ExtraSubkey(&'static str),
    /// A value of a subkey of the verb.
    Verb(&'static str, &'static str),
    /// The default value of the verb's `ddeexec`, or of a subkey of it.
    Dde(&'static str),
    /// The class's own name.
    Name,
    /// A string that minwine does not know a place for.
    Unknown,
}

/// The place of string `what`; `None` for a number that is none of
/// `ASSOCSTR`'s. Learn names the values of 11 to 13, 17 and 18 and the DDE
/// keys, and the names of the others are the registry's own.
pub fn place(what: u32) -> Option<Place> {
    Some(match what {
        1 => Place::Command,
        2 => Place::Executable,
        3 => Place::DocName,
        4 => Place::AppName,
        5 => Place::Value("NoOpen"),
        6 => Place::ExtraValue("ShellNew"),
        7 => Place::Dde(""),
        8 => Place::Dde("\\ifexec"),
        9 => Place::Dde("\\application"),
        10 => Place::Dde("\\topic"),
        11 => Place::Value("InfoTip"),
        12 => Place::Value("QuickTip"),
        13 => Place::Value("TileInfo"),
        14 => Place::Value("Content Type"),
        15 => Place::Subkey("DefaultIcon"),
        16 => Place::ExtraSubkey("shellex"),
        17 => Place::Verb("DropTarget", "Clsid"),
        18 => Place::Verb("command", "DelegateExecute"),
        20 => Place::Name,
        // ASSOCSTR_SUPPORTED_URI_PROTOCOLS, _APPID, _APPPUBLISHER and
        // _APPICONREFERENCE: of the user's default programs.
        19 | 21..=23 => Place::Unknown,
        _ => return None,
    })
}

/// `PERCEIVED_TYPE_UNSPECIFIED`.
pub const UNSPECIFIED: i32 = -2;
const CUSTOM: i32 = -3;
/// The names of `PERCEIVED_TYPE_TEXT` (1) and those after it.
const PERCEIVED: [&str; 10] =
    ["text", "image", "audio", "video", "compressed", "document", "system", "application", "gamemedia", "contacts"];

/// The `PERCEIVED` that a `PerceivedType` value names, a name that is none of
/// Learn's list being the program's own.
pub fn perceived_name(name: &[u16]) -> i32 {
    PERCEIVED.iter().position(|p| same(name, p)).map_or(CUSTOM, |i| i as i32 + 1)
}

/// The type that minwine knows an extension by itself, with its name. Windows'
/// own list is not published: these are the formats of the parts of Windows
/// that minwine has (GDI+, Media Foundation, the loader, the command
/// interpreter), so the list is inferred.
pub fn perceived_builtin(ext: &[u16]) -> Option<(i32, &'static str)> {
    let kind = match () {
        () if any(ext, &[".txt"]) => 1,
        () if any(ext, &[".bmp", ".gif", ".ico", ".jpeg", ".jpg", ".png", ".tif", ".tiff"]) => 2,
        () if any(ext, &[".aac", ".m4a", ".mid", ".mp3", ".wav", ".wma"]) => 3,
        () if any(ext, &[".avi", ".m4v", ".mov", ".mp4", ".mpeg", ".mpg", ".wmv"]) => 4,
        () if any(ext, &[".cab", ".zip"]) => 5,
        () if any(ext, &[".dll", ".sys"]) => 7,
        () if any(ext, &[".bat", ".cmd", ".com", ".exe", ".msi"]) => 8,
        () => return None,
    };
    Some((kind, PERCEIVED[kind as usize - 1]))
}

/// `FTA_AlwaysUnsafe` of a class's `EditFlags`.
pub const FTA_ALWAYS_UNSAFE: u32 = 0x0002_0000;

/// The extensions of files that run code: the examples of
/// `SaferiIsExecutableFileType`'s page (which says that it is not the whole
/// list), then the kinds of file that hold programs and installations for
/// Windows' own interpreters (inferred).
const DANGEROUS: [&str; 20] = [
    ".bat", ".cmd", ".com", ".exe", ".js", ".lnk", ".pif", ".pl", ".shs", ".url", ".vbs", //
    ".dll", ".hta", ".jse", ".msi", ".msp", ".ps1", ".reg", ".scr", ".wsf",
];

pub fn dangerous() -> impl Iterator<Item = &'static str> {
    DANGEROUS.into_iter()
}

pub fn is_dangerous(ext: &[u16]) -> bool {
    any(ext, &DANGEROUS)
}

/// Whether a class is named like Windows' own of such an extension: Learn's
/// example is `exefile` of `.exe`, and the others are inferred from it.
pub fn is_dangerous_class(class: &[u16]) -> bool {
    ends(class, "file") && dangerous().any(|e| same(&class[..class.len() - 4], &e[1..]))
}

fn any(ext: &[u16], of: &[&str]) -> bool {
    of.iter().any(|e| same(ext, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    #[test]
    fn kinds_and_verbs() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(kind(&w(".txt")[..], 0), Kind::Extension);
        assert_eq!(kind(&w("{00000000-0000-0000-0000-000000000000}")[..], 0), Kind::Clsid);
        assert_eq!(kind(&w("txtfile")[..], 0), Kind::ProgId);
        assert_eq!(kind(&w("notepad.exe")[..], ASSOCF_OPEN_BYEXENAME), Kind::Executable);
        assert_eq!(first_verb(&w("edit,open")), 4);
        assert_eq!(first_verb(&w("open")), 4);
    }

    #[test]
    fn programs_of_commands() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let of = |s: &str, remap| {
            let c = w(s);
            std::string::String::from_utf16(&c[program(&c, remap)]).unwrap()
        };
        assert_eq!(of(r#""C:\my app\view.exe" "%1""#, false), r"C:\my app\view.exe");
        assert_eq!(of(r"C:\my app\view.exe %1", false), r"C:\my app\view.exe");
        assert_eq!(of("  view.exe", false), "view.exe");
        assert_eq!(of("view %1", false), "view");
        assert_eq!(of("", false), "");
        assert_eq!(of("\"", false), "");
        assert_eq!(of("\"open", false), "open");
        assert_eq!(of(r"rundll32.exe C:\a\b.dll,Entry %1", false), "rundll32.exe");
        assert_eq!(of(r"rundll32.exe C:\a\b.dll,Entry %1", true), r"C:\a\b.dll");
        assert_eq!(of(r#""C:\s\RUNDLL32.EXE" "C:\a b\c.dll",Entry"#, true), r"C:\a b\c.dll");
        assert_eq!(of("rundll32.exe", true), "rundll32.exe");
        assert_eq!(of("\"rundll32", true), "rundll32");
        assert_eq!(file_name(&w(r"a\b/c.exe")), w("c.exe"));
        assert_eq!(scheme(&w("http://x")[..]), 4);
        assert_eq!(scheme(&w("http")[..]), 4);
        assert_eq!(kind(&w("http:x")[..], ASSOCF_IS_FULL_URI), Kind::Uri);
    }

    #[test]
    fn places_and_types() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(place(0), None);
        assert_eq!(place(24), None);
        assert_eq!(place(u32::MAX), None);
        assert_eq!(place(21), Some(Place::Unknown));
        assert_eq!(place(7), Some(Place::Dde("")));
        assert!((1..24).all(|i| place(i).is_some()));
        assert_eq!(perceived_name(&w("Video")), 4);
        assert_eq!(perceived_name(&w("contacts")), 10);
        assert_eq!(perceived_name(&w("orchard")), CUSTOM);
        assert_eq!(perceived_builtin(&w(".PNG")), Some((2, "image")));
        assert_eq!(perceived_builtin(&w(".orchard")), None);
        assert_eq!(perceived_builtin(&[]), None);
        assert!(is_dangerous(&w(".ExE")) && !is_dangerous(&w("exe")) && !is_dangerous(&w(".txt")));
        assert!(
            is_dangerous_class(&w("ExeFile")) && !is_dangerous_class(&w("txtfile")) && !is_dangerous_class(&w("file"))
        );
        // A unit whose low byte is a letter of the list is not that letter.
        assert!(!is_dangerous(&[0x2E, 0x165, 0x178, 0x165]));
    }
}
