//! The association functions' rules (D740 item 5, D1324, D1467): which key under
//! `HKEY_CLASSES_ROOT` a name means, which verb a query without one uses, which program
//! a command starts, where each string is, and what Windows says of an extension's
//! perceived type and danger. Runs 52351796023 (C43) and 52358195642 (C45) show them.

use core::ops::Range;

/// What `pszAssoc` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named<'a> {
    /// `.ext`, or the path of a file with one: the class is the key's default value.
    /// A path without one, and the dot alone, have no key.
    Extension(&'a [u16]),
    /// `{GUID}`: `CLSID\{GUID}`, whose `ProgID` names a class but is not followed.
    Clsid(&'a [u16]),
    /// An executable's name with `ASSOCF_OPEN_BYEXENAME`: `Applications\name`.
    Executable(&'a [u16]),
    /// Anything else: the class itself, or a protocol's name. An address is none: Windows
    /// finds nothing for `scheme:rest`, whatever the flags for it.
    Class(&'a [u16]),
}

pub const ASSOCF_OPEN_BYEXENAME: u32 = 0x2;
pub const ASSOCF_INIT_DEFAULTTOSTAR: u32 = 0x4;
pub const ASSOCF_INIT_DEFAULTTOFOLDER: u32 = 0x8;
pub const ASSOCF_NOUSERSETTINGS: u32 = 0x10;
pub const ASSOCF_NOTRUNCATE: u32 = 0x20;
pub const ASSOCF_INIT_IGNOREUNKNOWN: u32 = 0x400;
pub const ASSOCF_PER_MACHINE_ONLY: u32 = 0x8000;

/// `HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION)`.
pub const NO_ASSOCIATION: u32 = 0x8007_0483;
/// `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`: a program without a command or a file, and a key
/// that only extensions have.
pub const NOT_FOUND: u32 = 0x8007_0490;
/// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`: a class without the value.
pub const NO_FILE: u32 = 0x8007_0002;
/// `CO_E_APPNOTFOUND`: the program of the command is not there.
pub const NO_PROGRAM: u32 = 0x8004_01F5;

const DOT: u16 = b'.' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// What `assoc` names.
pub fn named(assoc: &[u16], flags: u32) -> Named<'_> {
    if flags & ASSOCF_OPEN_BYEXENAME != 0 {
        return Named::Executable(file_name(assoc));
    }
    match assoc {
        [DOT, ..] => Named::Extension(assoc),
        [0x7B, ..] => Named::Clsid(assoc),
        [_, 0x3A, BACKSLASH, ..] | [BACKSLASH, BACKSLASH, ..] => {
            let name = file_name(assoc);
            let dot = name.iter().rposition(|&c| c == DOT).unwrap_or(name.len());
            Named::Extension(&name[dot..])
        }
        _ => Named::Class(assoc),
    }
}

/// The first verb of a `shell` key's default value, a list: its length in units. When it
/// is not there, no other of the list is tried.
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
    let start = path.iter().rposition(|&c| c == BACKSLASH || c == 0x2F).map_or(0, |i| i + 1);
    &path[start..]
}

/// The last part of a path without its extension.
pub fn stem(path: &[u16]) -> &[u16] {
    let name = file_name(path);
    &name[..name.iter().rposition(|&c| c == DOT).unwrap_or(name.len())]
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

/// The program of a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Where its name is in the command, without quotes; empty for none.
    pub name: Range<usize>,
    pub quoted: bool,
    /// It is the DLL that rundll32 is to run, which stands for rundll32 with or without
    /// `ASSOCF_REMAPRUNDLL`.
    pub hosted: bool,
}

impl Program {
    /// What a query answers when the program is not there.
    pub fn error(&self) -> u32 {
        if self.hosted { NO_FILE } else { NO_PROGRAM }
    }
}

pub fn program(command: &[u16]) -> Program {
    let quoted = |name: &Range<usize>| name.start > 0 && command[name.start - 1] == 0x22;
    let first = first_program(command);
    let name = file_name(&command[first.clone()]);
    if !["rundll32.exe", "rundll32", "rundll.exe", "rundll"].iter().any(|h| same(name, h)) {
        return Program { quoted: quoted(&first), name: first, hosted: false };
    }
    let rest = (first.end + usize::from(command.get(first.end) == Some(&0x22))).min(command.len());
    let target = first_program(&command[rest..]);
    let name = (rest + target.start).min(command.len())..rest + target.end;
    Program { quoted: quoted(&name), name, hosted: true }
}

/// Where a string of `ASSOCSTR` is in the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The verb's command.
    Command,
    /// The program of the verb's command.
    Executable,
    /// The same as it stands in the command, when that has it in quotes, there or not.
    Icon,
    /// The class's `FriendlyTypeName` or default value; `EXT File` for an extension
    /// without a class.
    DocName,
    /// The name of that program: the verb's `FriendlyAppName`, the application's, the
    /// description in the file, or the file's name.
    AppName,
    /// The company in the program's file.
    Publisher,
    /// A value of the class.
    Value(&'static str),
    /// A value of the class for a query without a verb.
    Verbless(&'static str),
    /// The same, with [`TIP`] for a file of any type.
    Tip(&'static str),
    /// A value of the extension's own key.
    OfExtension(&'static str),
    /// The default value of a subkey of the class.
    Subkey(&'static str),
    /// The default value of the subkey `pszExtra` of a subkey of the class.
    ExtraSubkey(&'static str),
    /// A value of a subkey of the verb.
    Verb(&'static str, &'static str),
    /// The DDE application, or the program's name without its extension.
    DdeApplication,
    /// The DDE topic, or `System`.
    DdeTopic,
    /// `file:`, or the name of a protocol with its colon.
    Protocol,
    /// The class's own name.
    Name,
    /// Not a string of a file type's any longer: `E_INVALIDARG`.
    Gone,
}

/// The place of string `what`; `None` for a number that is none of `ASSOCSTR`'s.
pub fn place(what: u32) -> Option<Place> {
    Some(match what {
        1 => Place::Command,
        2 => Place::Executable,
        3 => Place::DocName,
        4 => Place::AppName,
        5 => Place::Verbless("NoOpen"),
        // ASSOCSTR_SHELLNEWVALUE.
        6 => Place::Gone,
        7 => Place::Verb("ddeexec", ""),
        8 => Place::Verb("ddeexec\\ifexec", ""),
        9 => Place::DdeApplication,
        10 => Place::DdeTopic,
        11 => Place::Tip("InfoTip"),
        12 => Place::Tip("QuickTip"),
        13 => Place::Tip("TileInfo"),
        14 => Place::OfExtension("Content Type"),
        15 => Place::Subkey("DefaultIcon"),
        16 => Place::ExtraSubkey("shellex"),
        17 => Place::Verb("DropTarget", "Clsid"),
        18 => Place::Verb("command", "DelegateExecute"),
        19 => Place::Protocol,
        20 => Place::Name,
        21 => Place::Value("AppUserModelID"),
        22 => Place::Publisher,
        23 => Place::Icon,
        _ => return None,
    })
}

/// What Windows' own registry has as `InfoTip`, `QuickTip` and `TileInfo` of every file.
pub const TIP: &str = "prop:System.ItemTypeText;System.Size;System.DateModified";

/// Which value `ASSOCDATA` number `what` is: its name, or the error. `extra` stands for
/// the name wherever one is looked up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Datum {
    /// The value `command` of the verb's command.
    Descriptor,
    /// The class's value of the name `extra`, or of this one.
    Value(&'static str),
    Error(u32),
}

pub fn datum(what: u32, has_extra: bool) -> Datum {
    match what {
        1 => Datum::Descriptor,
        // ASSOCDATA_NOACTIVATEHANDLER, of a drop target.
        2 if !has_extra => Datum::Error(0x8000_4005),
        3 if has_extra => Datum::Value(""),
        5 => Datum::Value("EditFlags"),
        6 => Datum::Value(""),
        2..=4 => Datum::Error(NO_ASSOCIATION),
        _ => Datum::Error(0x8007_0057),
    }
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

/// `PERCEIVEDFLAG_SOFTCODED` of [`Perceived::flags`]: the registry says it.
pub const SOFTCODED: u32 = 0x1;

/// What `AssocGetPerceivedType` answers of an extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Perceived {
    /// The `PERCEIVED` number.
    pub kind: i32,
    /// `PERCEIVEDFLAG_*`.
    pub flags: u32,
}

impl Perceived {
    /// The type's name, `None` for one that has no name.
    pub fn name(&self) -> Option<&'static str> {
        PERCEIVED.get(usize::try_from(self.kind).ok()?.checked_sub(1)?).copied()
    }
}

/// `PERCEIVEDFLAG_HARDCODED`, with what the flags after it say of the formats that parts of
/// Windows read: `_NATIVESUPPORT` (4), `_GDIPLUS` (0x10), `_WMSDK` (0x20), `_ZIPFOLDER` (0x40).
const HARD: u32 = 0x2;
const GDIPLUS: u32 = HARD | 0x14;
const WMSDK: u32 = HARD | 0x24;
const ZIP: u32 = HARD | 0x44;
/// Text of the registry's is native too.
const SOFT_TEXT: u32 = SOFTCODED | 0x4;

/// The types that the shell knows by itself, before the registry (run 52351796023, D1467).
const HARDCODED: [(i32, u32, &[&str]); 9] = [
    (
        2,
        GDIPLUS,
        &[".bmp", ".dib", ".emf", ".gif", ".ico", ".jfif", ".jpe", ".jpeg", ".jpg", ".png", ".tif", ".tiff", ".wmf"],
    ),
    (
        3,
        WMSDK,
        &[
            ".aif", ".aifc", ".aiff", ".au", ".m3u", ".mid", ".midi", ".mp2", ".mp3", ".rmi", ".snd", ".wav", ".wax",
            ".wma",
        ],
    ),
    (4, WMSDK, &[".asf", ".asx", ".avi", ".m1v", ".mpa", ".mpe", ".mpeg", ".mpg", ".wm", ".wmv", ".wmx", ".wvx"]),
    (5, ZIP, &[".zip"]),
    (6, HARD, &[".htm", ".html", ".mht"]),
    (7, HARD, &[".cpl"]),
    (8, HARD, &[".bat", ".cmd", ".com", ".exe", ".hta", ".msi", ".pif", ".reg", ".scr"]),
    // Of no type, with `E_FAIL`.
    (UNSPECIFIED, HARD, &[".lnk"]),
    (UNSPECIFIED, HARD, &[".search-ms"]),
];

/// The types that Windows' own registry gives, which minwine's has no keys for: asked after the
/// registry (the same run).
const DEFAULTS: [(i32, u32, &[&str]); 7] = [
    (
        1,
        SOFT_TEXT,
        &[
            ".asm", ".c", ".cpp", ".cs", ".css", ".csv", ".diz", ".h", ".hxx", ".idl", ".ini", ".java", ".js", ".mak",
            ".py", ".rc", ".sql", ".ts", ".txt", ".xml", ".xsl",
        ],
    ),
    (2, SOFTCODED, &[".dds", ".heic", ".jxr", ".wdp", ".webp"]),
    (3, SOFTCODED, &[".aac", ".flac", ".m4a", ".ogg", ".wpl"]),
    (4, SOFTCODED, &[".3gp", ".m2v", ".m4v", ".mkv", ".mov", ".mp4", ".vob", ".webm"]),
    (5, SOFTCODED, &[".7z", ".bz2", ".cab", ".gz", ".rar", ".tar", ".tgz", ".wmz", ".wsz", ".z"]),
    (6, SOFTCODED, &[".doc", ".docx", ".dot", ".odt", ".ppt", ".rtf", ".wri", ".xls"]),
    (7, SOFTCODED, &[".ocx", ".sys"]),
];

fn listed(ext: &[u16], of: &[(i32, u32, &[&str])]) -> Option<Perceived> {
    of.iter().find(|(_, _, exts)| any(ext, exts)).map(|&(kind, flags, _)| Perceived { kind, flags })
}

/// The type that no registry changes.
pub fn perceived_builtin(ext: &[u16]) -> Option<Perceived> {
    listed(ext, &HARDCODED)
}

/// The type of an extension whose `PerceivedType` the registry does not have.
pub fn perceived_default(ext: &[u16]) -> Option<Perceived> {
    listed(ext, &DEFAULTS)
}

/// The type that a `PerceivedType` value names.
pub fn perceived_registered(name: &[u16]) -> Perceived {
    let kind = perceived_name(name);
    Perceived { kind, flags: if kind == 1 { SOFT_TEXT } else { SOFTCODED } }
}

/// `FTA_AlwaysUnsafe` of a class's `EditFlags`.
pub const FTA_ALWAYS_UNSAFE: u32 = 0x0002_0000;

/// The extensions of files that run code, as Windows' `AssocIsDangerous` answered of 122 of
/// them in run 52351796023 (D1467).
const DANGEROUS: [&str; 100] = [
    ".ade",
    ".adp",
    ".app",
    ".appref-ms",
    ".asp",
    ".bas",
    ".bat",
    ".cer",
    ".chm",
    ".cmd",
    ".cnt",
    ".com",
    ".cpl",
    ".crt",
    ".csh",
    ".der",
    ".exe",
    ".fxp",
    ".gadget",
    ".grp",
    ".hlp",
    ".hpj",
    ".hta",
    ".img",
    ".inf",
    ".ins",
    ".iso",
    ".isp",
    ".its",
    ".js",
    ".jse",
    ".ksh",
    ".library-ms",
    ".lnk",
    ".mad",
    ".maf",
    ".mag",
    ".mam",
    ".maq",
    ".mar",
    ".mas",
    ".mat",
    ".mau",
    ".mav",
    ".maw",
    ".mcf",
    ".mda",
    ".mdb",
    ".mde",
    ".mdt",
    ".mdw",
    ".mdz",
    ".msc",
    ".msh",
    ".mshxml",
    ".msi",
    ".msp",
    ".mst",
    ".msu",
    ".ocx",
    ".ops",
    ".pcd",
    ".pif",
    ".pl",
    ".plg",
    ".prf",
    ".prg",
    ".printerexport",
    ".ps1",
    ".ps1xml",
    ".ps2",
    ".psc1",
    ".psd1",
    ".psm1",
    ".pst",
    ".reg",
    ".scf",
    ".scr",
    ".sct",
    ".settingcontent-ms",
    ".shb",
    ".shs",
    ".theme",
    ".tmp",
    ".url",
    ".vb",
    ".vbe",
    ".vbp",
    ".vbs",
    ".vhd",
    ".vhdx",
    ".vsmacros",
    ".vsw",
    ".webpnp",
    ".website",
    ".ws",
    ".wsc",
    ".wsf",
    ".wsh",
    ".xnk",
];

pub fn dangerous() -> impl Iterator<Item = &'static str> {
    DANGEROUS.into_iter()
}

/// A name without an extension is one, as Windows answers: no text, and only the dot.
pub fn is_dangerous(ext: &[u16]) -> bool {
    matches!(ext, [] | [0x2E]) || any(ext, &DANGEROUS)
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

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn names_and_verbs() {
        let of = |s: &str, flags| match named(&w(s), flags) {
            Named::Extension(n) => std::format!("ext {}", std::string::String::from_utf16(n).unwrap()),
            Named::Clsid(n) => std::format!("clsid {}", std::string::String::from_utf16(n).unwrap()),
            Named::Executable(n) => std::format!("exe {}", std::string::String::from_utf16(n).unwrap()),
            Named::Class(n) => std::format!("class {}", std::string::String::from_utf16(n).unwrap()),
        };
        assert_eq!(of(".txt", 0), "ext .txt");
        assert_eq!(of(r"C:\a.b\c.txt", 0), "ext .txt");
        assert_eq!(of(r"\\host\c.tar.gz", 0), "ext .gz");
        assert_eq!(of(r"C:\a.b\c", 0), "ext ");
        assert_eq!(of("c.txt", 0), "class c.txt");
        assert_eq!(of("{0}", 0), "clsid {0}");
        assert_eq!(of("http://a/b.c", 0), "class http://a/b.c");
        assert_eq!(of(r"D:\x\notepad.exe", ASSOCF_OPEN_BYEXENAME), "exe notepad.exe");
        assert_eq!((first_verb(&w("edit,open")), first_verb(&w("open")), first_verb(&w("a , b"))), (4, 4, 1));
        assert_eq!(
            (stem(&w(r"C:\x.y\cmd.exe")), stem(&w("a.b.dll")), stem(&w("cmd"))),
            (&w("cmd")[..], &w("a.b")[..], &w("cmd")[..])
        );
    }

    #[test]
    fn programs_of_commands() {
        let of = |s: &str| {
            let c = w(s);
            let p = program(&c);
            (std::string::String::from_utf16(&c[p.name]).unwrap(), p.quoted, p.hosted)
        };
        let is = |s: &str, name: &str, quoted, hosted| assert_eq!(of(s), (name.into(), quoted, hosted), "{s}");
        is(r#""C:\my app\view.exe" "%1""#, r"C:\my app\view.exe", true, false);
        is(r"C:\my app\view.exe %1", r"C:\my app\view.exe", false, false);
        is("  view.exe", "view.exe", false, false);
        is("view %1", "view", false, false);
        is("", "", false, false);
        is("\"", "", true, false);
        is("\"open", "open", true, false);
        is(r"rundll32.exe C:\a\b.dll,Entry %1", r"C:\a\b.dll", false, true);
        is(r#""C:\s\RUNDLL32.EXE" "C:\a b\c.dll",Entry"#, r"C:\a b\c.dll", true, true);
        is("rundll32.exe", "", false, true);
        is("rundll32.exe   ", "", false, true);
        is("\"rundll32", "", false, true);
        assert_eq!(file_name(&w(r"a\b/c.exe")), w("c.exe"));
    }

    #[test]
    fn places_and_types() {
        assert_eq!(place(0), None);
        assert_eq!(place(24), None);
        assert_eq!(place(u32::MAX), None);
        assert_eq!(place(6), Some(Place::Gone));
        assert!((1..24).all(|i| place(i).is_some()));
        assert_eq!(perceived_name(&w("Video")), 4);
        assert_eq!(perceived_name(&w("contacts")), 10);
        assert_eq!(perceived_name(&w("orchard")), CUSTOM);
        let png = perceived_builtin(&w(".PNG")).unwrap();
        assert_eq!((png.kind, png.name()), (2, Some("image")));
        assert_eq!(perceived_builtin(&w(".lnk")).unwrap().name(), None);
        assert_eq!(perceived_registered(&w("orchard")).name(), None);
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
