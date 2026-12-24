//! `shell::lnk` against [MS-SHLLINK] (protocol revision 10.0, 2025-11-21;
//! D748): the structures byte for byte, §3.1's "Shortcut to a File"
//! example as the test vector, and every link read back with a reader
//! written here from the specification alone (it shares no code with the
//! writer).

use shell::known::PathBuf;
use shell::lnk::{self, Str, Target, Volume};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn hex(s: &str) -> Vec<u8> {
    let s: Vec<u8> = s.bytes().filter(u8::is_ascii_hexdigit).collect();
    s.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap()).collect()
}

/// MS-SHLLINK §3.1, bytes 0x0000 to 0x0166: the header, the ID list, the
/// LinkInfo (0x010B), RELATIVE_PATH (0x0147) and WORKING_DIR (0x0157).
const EXAMPLE: &str = "\
4C0000000114020000000000C0000000000000469B00080020000000D0E9EEF21515C901D0E9EEF21515C901D0E9EEF2\
1515C901000000000000000001000000000000000000000000000000BD0014001F50E04FD020EA3A6910A2D808002B30\
309D19002F433A5C0000000000000000000000000000000000000046003100000000002C3969A3100074657374000032\
0007000400EFBE2C3965A32C3969A326000000031E00000000F51E000000000000000000007400650073007400000014\
0048003200000000002C3969A32000612E74787400340007000400EFBE2C3969A32C3969A3260000002D6E0000000096\
010000000000000000000061002E007400780074000000140000003C0000001C000000010000001C0000002D00000000\
0000003B0000001100000003000000818A7A301000000000433A5C746573745C612E747874000007002E005C0061002E\
00740078007400070043003A005C007400650073007400";

/// The example's FILETIME (9/12/08, 8:27:17 PM).
const EXAMPLE_TIME: u64 = 0x01C9_1515_F2EE_E9D0;

const DRIVE_FIXED: u32 = 3;

struct Owned {
    path: Vec<u16>,
    ansi: Vec<u8>,
    exact: bool,
    label: Vec<u16>,
    label_ansi: Vec<u8>,
    label_exact: bool,
    attributes: u32,
    size: u64,
}

impl Owned {
    /// A target whose code page form is Latin-1 where it can be (the test's
    /// stand-in for code page 1252), `?` elsewhere.
    fn new(path: &str) -> Owned {
        let (ansi, exact) = latin1(path);
        Owned {
            path: w(path),
            ansi,
            exact,
            label: Vec::new(),
            label_ansi: Vec::new(),
            label_exact: true,
            attributes: 0x20,
            size: 0,
        }
    }

    fn label(mut self, l: &str) -> Owned {
        let (a, e) = latin1(l);
        self.label = w(l);
        self.label_ansi = a;
        self.label_exact = e;
        self
    }

    fn target(&self) -> Target<'_> {
        Target {
            path: Str { wide: &self.path, ansi: &self.ansi, exact: self.exact },
            attributes: self.attributes,
            creation: EXAMPLE_TIME,
            access: EXAMPLE_TIME + 1,
            write: EXAMPLE_TIME + 2,
            size: self.size,
            volume: Volume {
                drive_type: DRIVE_FIXED,
                serial: 0x307A_8A81,
                label: Str { wide: &self.label, ansi: &self.label_ansi, exact: self.label_exact },
            },
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let t = self.target();
        let n = lnk::size_of(&t).expect("a size");
        let mut b = vec![0xAA; n + 16];
        assert_eq!(lnk::write(&t, &mut b), Some(n));
        // Nothing past the link is touched.
        assert!(b[n..].iter().all(|&x| x == 0xAA));
        b.truncate(n);
        b
    }
}

fn latin1(s: &str) -> (Vec<u8>, bool) {
    let mut exact = true;
    let b = s
        .chars()
        .map(|c| {
            u8::try_from(u32::from(c)).unwrap_or_else(|_| {
                exact = false;
                b'?'
            })
        })
        .collect();
    (b, exact)
}

// ------------------------------------------------------------ the reader

/// What the reader found, by MS-SHLLINK's names.
#[derive(Debug, Default)]
struct Parsed {
    link_flags: u32,
    file_attributes: u32,
    times: [u64; 3],
    file_size: u32,
    icon_index: i32,
    show_command: u32,
    hot_key: u16,
    info: Option<Info>,
    working_dir: Option<String>,
    len: usize,
}

#[derive(Debug, Default)]
struct Info {
    header_size: u32,
    flags: u32,
    drive_type: u32,
    serial: u32,
    label_offset: u32,
    label: String,
    local_base_path: Vec<u8>,
    common_path_suffix: Vec<u8>,
    local_base_path_unicode: Option<String>,
    common_path_suffix_unicode: Option<String>,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// A NUL-terminated code page string at `at`, within `end`.
fn cstr(b: &[u8], at: usize, end: usize) -> Vec<u8> {
    let n = b[at..end].iter().position(|&c| c == 0).expect("a NUL within the structure");
    b[at..at + n].to_vec()
}

/// A NUL-terminated UTF-16 string at `at`, within `end`.
fn wstr(b: &[u8], at: usize, end: usize) -> String {
    let mut u = Vec::new();
    let mut i = at;
    loop {
        assert!(i + 2 <= end, "a NUL within the structure");
        let c = u16_at(b, i);
        if c == 0 {
            return String::from_utf16(&u).unwrap();
        }
        u.push(c);
        i += 2;
    }
}

/// Read a link as MS-SHLLINK §2 lays it out, checking each MUST on the way.
fn parse(b: &[u8]) -> Parsed {
    assert_eq!(u32_at(b, 0), 0x4C, "HeaderSize");
    assert_eq!(b[4..20], hex("0114020000000000C000000000000046"), "LinkCLSID");
    let mut p = Parsed {
        link_flags: u32_at(b, 0x14),
        file_attributes: u32_at(b, 0x18),
        times: [u64_at(b, 0x1C), u64_at(b, 0x24), u64_at(b, 0x2C)],
        file_size: u32_at(b, 0x34),
        icon_index: u32_at(b, 0x38) as i32,
        show_command: u32_at(b, 0x3C),
        hot_key: u16_at(b, 0x40),
        ..Parsed::default()
    };
    assert_eq!((u16_at(b, 0x42), u32_at(b, 0x44), u32_at(b, 0x48)), (0, 0, 0), "Reserved1 to 3");
    // FileAttributesFlags: the reserved bits and everything above O are 0.
    assert_eq!(p.file_attributes & !0x7FB7, 0);
    if p.file_attributes & 0x80 != 0 {
        assert_eq!(p.file_attributes, 0x80, "FILE_ATTRIBUTE_NORMAL alone");
    }
    let mut at = 0x4C;
    if p.link_flags & 0x1 != 0 {
        at += 2 + u16_at(b, at) as usize;
    }
    if p.link_flags & 0x2 != 0 {
        p.info = Some(link_info(&b[at..]));
        at += u32_at(b, at) as usize;
    }
    // StringData in order: NAME, RELATIVE_PATH, WORKING_DIR, ARGUMENTS, ICON.
    for bit in [0x4, 0x8, 0x10, 0x20, 0x40] {
        if p.link_flags & bit == 0 {
            continue;
        }
        let n = u16_at(b, at) as usize;
        let unit = if p.link_flags & 0x80 != 0 { 2 } else { 1 };
        let s = &b[at + 2..at + 2 + n * unit];
        let text = if unit == 2 {
            String::from_utf16(&s.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
        } else {
            String::from_utf8(s.to_vec()).unwrap()
        };
        if bit == 0x10 {
            assert!(n <= 260, "a StringData string is at most 260 characters");
            p.working_dir = Some(text);
        }
        at += 2 + n * unit;
    }
    // ExtraData: blocks of at least 4 bytes until a TerminalBlock < 4.
    loop {
        let size = u32_at(b, at) as usize;
        if size < 4 {
            at += 4;
            break;
        }
        at += size;
    }
    p.len = at;
    p
}

fn link_info(b: &[u8]) -> Info {
    let size = u32_at(b, 0) as usize;
    let header = u32_at(b, 4);
    assert!(header == 0x1C || header >= 0x24, "LinkInfoHeaderSize");
    let flags = u32_at(b, 8);
    let (volume, base, network, suffix) = (u32_at(b, 12), u32_at(b, 16), u32_at(b, 20), u32_at(b, 24));
    assert_eq!(flags & !3, 0, "only A and B are defined");
    assert_eq!(network, 0, "no CommonNetworkRelativeLink");
    for o in [volume, base, suffix] {
        assert!((o as usize) < size, "every offset MUST be less than LinkInfoSize");
    }
    let mut info = Info { header_size: header, flags, ..Info::default() };
    assert_eq!(flags & 1, 1, "VolumeIDAndLocalBasePath");
    let v = &b[volume as usize..size];
    let vsize = u32_at(v, 0) as usize;
    assert!(vsize > 0x10, "VolumeIDSize MUST be greater than 0x10");
    info.drive_type = u32_at(v, 4);
    info.serial = u32_at(v, 8);
    info.label_offset = u32_at(v, 12);
    assert!((info.label_offset as usize) < vsize);
    info.label = if info.label_offset == 0x14 {
        let lu = u32_at(v, 0x10) as usize;
        assert!(lu < vsize);
        wstr(v, lu, vsize)
    } else {
        String::from_utf8(cstr(v, info.label_offset as usize, vsize)).unwrap()
    };
    // The VolumeID ends where the next field starts: no gap, no overlap.
    assert_eq!(volume as usize + vsize, base as usize);
    info.local_base_path = cstr(b, base as usize, size);
    info.common_path_suffix = cstr(b, suffix as usize, size);
    if header >= 0x24 {
        let (bu, su) = (u32_at(b, 28) as usize, u32_at(b, 32) as usize);
        assert!(bu < size && su < size);
        info.local_base_path_unicode = Some(wstr(b, bu, size));
        info.common_path_suffix_unicode = Some(wstr(b, su, size));
    }
    info
}

// ------------------------------------------------------------ tests

#[test]
fn the_specification_example_s_header_link_info_and_working_dir_byte_for_byte() {
    let ex = hex(EXAMPLE);
    assert_eq!(ex.len(), 0x167);
    let mut t = Owned::new("C:\\test\\a.txt");
    t.attributes = 0x20;
    let mut target = t.target();
    target.access = EXAMPLE_TIME;
    target.write = EXAMPLE_TIME;
    let mut b = vec![0; 512];
    let n = lnk::write(&target, &mut b).unwrap();
    b.truncate(n);
    // The header: the example's but for LinkFlags (no ID list, relative
    // path or EnableTargetMetadata: 0x92 for 0x0008009B).
    let mut header = ex[..0x4C].to_vec();
    header[0x14..0x18].copy_from_slice(&0x92u32.to_le_bytes());
    assert_eq!(b[..0x4C], header[..]);
    // The LinkInfo (0x010B, 0x3C bytes): the same bytes.
    assert_eq!(b[0x4C..0x4C + 0x3C], ex[0x10B..0x147]);
    // WORKING_DIR (0x0157): the same bytes.
    assert_eq!(b[0x4C + 0x3C..0x4C + 0x3C + 16], ex[0x157..0x167]);
    // Then the TerminalBlock, and nothing else.
    assert_eq!(b[0x4C + 0x3C + 16..], [0, 0, 0, 0]);
    assert_eq!(n, 0x4C + 0x3C + 16 + 4);
}

#[test]
fn the_header_names_exactly_the_structures_present() {
    let t = Owned::new("C:\\docs\\a.pdf");
    let b = t.bytes();
    let p = parse(&b);
    assert_eq!(p.len, b.len(), "the reader ends where the writer did");
    assert_eq!(p.link_flags, lnk::flags::HAS_LINK_INFO | lnk::flags::HAS_WORKING_DIR | lnk::flags::IS_UNICODE);
    assert_eq!(p.link_flags & lnk::flags::HAS_LINK_TARGET_ID_LIST, 0);
    assert_eq!(p.times, [EXAMPLE_TIME, EXAMPLE_TIME + 1, EXAMPLE_TIME + 2]);
    assert_eq!((p.icon_index, p.show_command, p.hot_key), (0, 1, 0));
    assert_eq!(p.working_dir.as_deref(), Some("C:\\docs"));
    let i = p.info.unwrap();
    assert_eq!((i.header_size, i.flags, i.drive_type, i.serial), (0x1C, 1, DRIVE_FIXED, 0x307A_8A81));
    assert_eq!((i.label_offset, i.label.as_str()), (0x10, ""));
    assert_eq!(i.local_base_path, b"C:\\docs\\a.pdf");
    assert_eq!(i.common_path_suffix, b"");
    assert_eq!(i.local_base_path_unicode, None);
    assert!(lnk::is_shell_link(&b));
}

#[test]
fn a_path_the_code_page_cannot_hold_adds_the_unicode_offsets() {
    let t = Owned::new("C:\\docs\\\u{3b1}\u{3b2}.pdf");
    assert!(!t.exact);
    let b = t.bytes();
    let p = parse(&b);
    assert_eq!(p.len, b.len());
    let i = p.info.unwrap();
    assert_eq!(i.header_size, 0x24);
    assert_eq!(i.local_base_path, b"C:\\docs\\??.pdf");
    assert_eq!(i.local_base_path_unicode.as_deref(), Some("C:\\docs\\\u{3b1}\u{3b2}.pdf"));
    assert_eq!(i.common_path_suffix_unicode.as_deref(), Some(""));
    // The VolumeID right after the 0x24-byte header.
    assert_eq!(u32_at(&b, 0x4C + 12), 0x24);
    assert_eq!(p.working_dir.as_deref(), Some("C:\\docs"));
}

#[test]
fn a_label_the_code_page_cannot_hold_is_stored_in_unicode_at_0x14() {
    let t = Owned::new("C:\\a.txt").label("\u{65e5}\u{672c}");
    let b = t.bytes();
    let i = parse(&b).info.unwrap();
    assert_eq!(i.label_offset, 0x14);
    assert_eq!(i.label, "\u{65e5}\u{672c}");
    // The path itself is exact: the LinkInfo header stays 0x1C.
    assert_eq!(i.header_size, 0x1C);
    let t = Owned::new("C:\\a.txt").label("DATA");
    let i = parse(&t.bytes()).info.unwrap();
    assert_eq!((i.label_offset, i.label.as_str()), (0x10, "DATA"));
}

#[test]
fn a_target_in_a_drive_root_works_in_the_root_and_a_long_folder_has_no_working_dir() {
    let b = Owned::new("C:\\a.pdf").bytes();
    assert_eq!(parse(&b).working_dir.as_deref(), Some("C:\\"));
    let deep = format!("C:\\{}\\b.pdf", "d".repeat(258));
    let b = Owned::new(&deep).bytes();
    let p = parse(&b);
    assert_eq!(p.working_dir, None, "a 261-character folder is not a StringData string");
    assert_eq!(p.link_flags, lnk::flags::HAS_LINK_INFO | lnk::flags::IS_UNICODE);
    assert_eq!(p.info.unwrap().local_base_path, deep.as_bytes());
    let edge = format!("C:\\{}\\b.pdf", "d".repeat(257));
    assert_eq!(parse(&Owned::new(&edge).bytes()).working_dir.map(|s| s.len()), Some(260));
}

#[test]
fn attributes_keep_the_defined_bits_and_normal_alone() {
    assert_eq!(lnk::attributes(0x20), 0x20);
    assert_eq!(lnk::attributes(0x10), 0x10);
    assert_eq!(lnk::attributes(0x80), 0x80);
    assert_eq!(lnk::attributes(0xA0), 0x20, "NORMAL with another bit is dropped");
    assert_eq!(lnk::attributes(0x48), 0, "the reserved bits 0x8 and 0x40");
    assert_eq!(lnk::attributes(0x8_2021), 0x2021, "INTEGRITY_STREAM and up");
    assert_eq!(lnk::attributes(u32::MAX), 0x7F37);
    let mut t = Owned::new("C:\\dir");
    t.attributes = 0x10;
    t.size = 0x1_0000_0005;
    let p = parse(&t.bytes());
    assert_eq!((p.file_attributes, p.file_size), (0x10, 5), "the size's low 32 bits");
}

#[test]
fn size_of_matches_write_and_a_short_buffer_is_refused() {
    for path in ["C:\\a", "C:\\docs\\a.pdf", "Z:\\\u{3b1}\\\u{3b2}", "C:\\x\\y\\z\\w.txt"] {
        let t = Owned::new(path).label("L");
        let target = t.target();
        let n = lnk::size_of(&target).unwrap();
        assert_eq!(t.bytes().len(), n);
        let mut short = vec![0; n - 1];
        assert_eq!(lnk::write(&target, &mut short), None);
        assert_eq!(parse(&t.bytes()).len, n);
    }
}

#[test]
fn every_link_reads_back_to_its_target() {
    for path in ["C:\\a.pdf", "C:\\Users\\me\\Documents\\report 2026.docx", "Z:\\tmp\\\u{e9}t\u{e9}.txt", "C:\\a\\b\\c"]
    {
        let t = Owned::new(path);
        let b = t.bytes();
        let p = parse(&b);
        let i = p.info.unwrap();
        let read =
            i.local_base_path_unicode.clone().unwrap_or_else(|| i.local_base_path.iter().map(|&c| c as char).collect());
        assert_eq!(read, path);
        let parent = &path[..path.rfind('\\').unwrap()];
        let parent = if parent.len() == 2 { format!("{parent}\\") } else { parent.to_string() };
        assert_eq!(p.working_dir.unwrap(), parent);
    }
}

#[test]
fn the_path_rules() {
    let tp = |s: &str| lnk::target_path(&w(s)).map(String::from_utf16_lossy);
    assert_eq!(tp("C:\\a.pdf").as_deref(), Some("C:\\a.pdf"));
    assert_eq!(tp("c:\\dir\\\\").as_deref(), Some("c:\\dir"));
    assert_eq!(tp("C:\\"), None);
    assert_eq!(tp("C:"), None);
    assert_eq!(tp("C:a.pdf"), None);
    assert_eq!(tp("\\\\server\\share\\a.pdf"), None);
    assert_eq!(tp("\\\\?\\C:\\a.pdf"), None);
    assert_eq!(tp("a.pdf"), None);
    let mut out = PathBuf::new();
    assert!(lnk::link_name(&w("C:\\docs\\a.pdf"), &mut out));
    assert_eq!(String::from_utf16_lossy(out.units()), "a.pdf.lnk");
    assert!(lnk::link_name(&w("C:\\docs"), &mut out));
    assert_eq!(String::from_utf16_lossy(out.units()), "docs.lnk");
    assert!(!lnk::link_name(&w("C:\\docs\\"), &mut out));
    assert_eq!(lnk::working_dir(&w("C:\\docs\\a.pdf")), Some(&w("C:\\docs")[..]));
    assert_eq!(lnk::working_dir(&w("C:\\a.pdf")), Some(&w("C:\\")[..]));
    assert_eq!(lnk::extension(&w("C:\\d.x\\a.PDF")), &w(".PDF")[..]);
    assert_eq!(lnk::extension(&w("C:\\d.x\\README")), &[] as &[u16]);
    assert!(lnk::is_exe(&w("C:\\bin\\Setup.EXE")));
    assert!(!lnk::is_exe(&w("C:\\bin\\setup.exe.pdf")));
    assert!(!lnk::is_exe(&w("C:\\bin\\exe")));
    assert!(lnk::has_lnk_suffix(&w("a.pdf.LNK")));
    assert!(!lnk::has_lnk_suffix(&w(".lnk")));
    assert!(!lnk::has_lnk_suffix(&w("desktop.ini")));
}

#[test]
fn is_shell_link_wants_the_size_and_the_clsid() {
    let b = Owned::new("C:\\a.pdf").bytes();
    assert!(lnk::is_shell_link(&b));
    assert!(lnk::is_shell_link(&hex(EXAMPLE)));
    assert!(!lnk::is_shell_link(&b[..0x4B]), "a short file");
    let mut bad = b.clone();
    bad[0] = 0x4D;
    assert!(!lnk::is_shell_link(&bad));
    let mut bad = b.clone();
    bad[19] = 0x47;
    assert!(!lnk::is_shell_link(&bad));
    assert!(!lnk::is_shell_link(b"[.ShellClassInfo]\r\nLocalizedResourceName=@shell32.dll,-21796\r\n........"));
}

// ------------------------------------------------------------ whole links and the reader (D1121)

fn text(t: lnk::Text) -> String {
    match t {
        lnk::Text::Wide(b) => {
            String::from_utf16(&b.as_chunks().0.iter().map(|&c| u16::from_le_bytes(c)).collect::<Vec<_>>()).unwrap()
        }
        lnk::Text::Ansi(b) => b.iter().map(|&c| c as char).collect(),
    }
}

#[test]
fn a_link_with_every_string_reads_back() {
    let t = Owned::new("C:\\Program Files (x86)\\App\\\u{3b1}.exe");
    let (name, dir, args, icon, raw) =
        (w("An app"), w("C:\\work"), w("-a \"b c\""), w("C:\\i.ico"), w("%ProgramFiles%\\App\\\u{3b1}.exe"));
    let app = shell::known::guid(0x9F4C_2855, 0x9F79, 0x4B39, [0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3]);
    let (id, odd) = (w("Vendor.App"), w("odd"));
    let property = |format, id, value| lnk::Property { format, id, value };
    let properties = [
        property(app, 5, lnk::Value::Wide(&id)),
        property(lnk::CLSID, 2, lnk::Value::U32(9)),
        property(app, 8, lnk::Value::Bool(true)),
        property(app, 26, lnk::Value::Clsid(app)),
        property(app, 6, lnk::Value::Wide(&odd)),
    ];
    let link = lnk::Link {
        target: Some(t.target()),
        environment: Some(Str { wide: &raw, ansi: b"%ProgramFiles%\\App\\?.exe", exact: false }),
        name: &name,
        relative_path: &[],
        working_dir: &dir,
        arguments: &args,
        icon_location: &icon,
        icon_index: -3,
        show_command: 7,
        hot_key: 0x641,
        properties: &properties,
    };
    let mut b = vec![0; lnk::size_of_link(&link).unwrap()];
    assert_eq!(lnk::write_link(&link, &mut b), Some(b.len()));
    let r = lnk::read(&b).unwrap();
    assert_eq!((r.header.icon_index, r.header.show_command, r.header.hot_key), (-3, 7, 0x641));
    assert_eq!(text(r.base) + &text(r.suffix), "C:\\Program Files (x86)\\App\\\u{3b1}.exe");
    assert!(!r.network && r.relative_path.is_empty() && r.id_list.is_empty());
    assert_eq!(
        [r.name, r.working_dir, r.arguments, r.icon_location].map(text),
        ["An app", "C:\\work", "-a \"b c\"", "C:\\i.ico"]
    );
    assert_eq!(text(r.environment), "%ProgramFiles%\\App\\\u{3b1}.exe");
    // The properties, gathered by format id.
    let read: Vec<_> = lnk::properties(r.property_store).collect();
    assert_eq!(
        read.iter().map(|p| (p.0 == app, p.1, p.2)).collect::<Vec<_>>(),
        [
            (true, 5, lnk::vt::LPWSTR),
            (true, 8, lnk::vt::BOOL),
            (true, 26, lnk::vt::CLSID),
            (true, 6, lnk::vt::LPWSTR),
            (false, 2, lnk::vt::UI4)
        ]
    );
    assert_eq!(text(lnk::wide_value(read[0].3).unwrap()), "Vendor.App");
    assert_eq!(text(lnk::wide_value(read[3].3).unwrap()), "odd");
    assert_eq!((read[1].3, read[2].3, read[4].3), (&[0xFF, 0xFF, 0, 0][..], &app.to_bytes()[..], &[9, 0, 0, 0][..]));
    // Every cut of the file is refused or reads what is whole: no panic.
    for n in 0..b.len() {
        let _ = lnk::read(&b[..n]);
    }
}

#[test]
fn the_specification_example_reads() {
    let ex = hex(EXAMPLE);
    let r = lnk::read(&ex).unwrap();
    assert_eq!(r.id_list.len(), 0xBD);
    assert_eq!(text(r.base) + &text(r.suffix), "C:\\test\\a.txt");
    assert_eq!((text(r.relative_path).as_str(), text(r.working_dir).as_str()), (".\\a.txt", "C:\\test"));
    assert!(r.name.is_empty() && r.arguments.is_empty() && r.environment.is_empty());
}
