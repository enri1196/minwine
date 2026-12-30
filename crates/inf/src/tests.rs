use std::alloc::Global;
use std::string::String;
use std::vec::Vec;

use crate::copy::{Arch, Destination, copy_style, is_cabinet, style};
use crate::{Bad, Inf, NoMemory, Reason, number};

const ENGLISH: u16 = 0x409;

fn u(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn s(v: &[u16]) -> String {
    String::from_utf16_lossy(v)
}

fn parse(text: &str) -> Inf<Global> {
    Inf::parse(&u(text), ENGLISH, Global).map_err(|b| std::format!("{b:?}")).unwrap()
}

fn bad(text: &str) -> Bad {
    Inf::parse(&u(text), ENGLISH, Global).err().unwrap()
}

/// The directories of the tests: 11 is `C:\s`.
fn dirs(n: u32, out: &mut Vec<u16>) -> Result<bool, NoMemory> {
    if n == 11 {
        out.extend(u(r"C:\s"));
    }
    Ok(n == 11)
}

fn text(inf: &Inf<Global>, section: &str, line: u32, field: u32) -> Option<String> {
    let sec = inf.section_named(section)?;
    inf.text(sec, line, field, &mut dirs).unwrap().map(|t| s(&t))
}

#[test]
fn lines_have_keys_values_and_no_comments() {
    let inf = parse(
        "; a comment\r\n\r\n[Version]\r\nSignature = \"$CHICAGO$\" ; why\r\n  Provider=%MSFT% \r\nAdvancedINF = 2.0\n\
         [Files]\na.dll\nb.dll , src.dll,,0x10\n[empty]\n[strings]\nMSFT = \"Micro \"\"soft\"\"; x\"",
    );
    assert_eq!(inf.sections(), 4);
    assert_eq!(text(&inf, "version", 0, 0).as_deref(), Some("Signature"));
    assert_eq!(text(&inf, "VERSION", 0, 1).as_deref(), Some("$CHICAGO$"));
    assert_eq!(text(&inf, "Version", 1, 1).as_deref(), Some("Micro \"soft\"; x"));
    assert_eq!(text(&inf, "Version", 2, 1).as_deref(), Some("2.0"));
    assert_eq!(text(&inf, "Version", 2, 2), None);
    let files = inf.section_named("files").unwrap();
    assert_eq!(inf.line_count(files), 2);
    assert_eq!(
        (inf.field_count(files, 0), inf.field_count(files, 1), inf.field_count(files, 2)),
        (Some(1), Some(4), None)
    );
    // One value without a key is the key too; several have none.
    assert_eq!(text(&inf, "Files", 0, 0).as_deref(), Some("a.dll"));
    assert_eq!(text(&inf, "Files", 1, 0), None);
    assert_eq!(text(&inf, "Files", 1, 1).as_deref(), Some("b.dll"));
    assert_eq!(text(&inf, "Files", 1, 3).as_deref(), Some(""));
    assert_eq!(text(&inf, "Files", 1, 4).as_deref(), Some("0x10"));
    assert_eq!(inf.line_count(inf.section_named("empty").unwrap()), 0);
    assert_eq!(inf.section_name(3).map(s).as_deref(), Some("strings"));
}

#[test]
fn a_line_goes_on_after_a_backslash_and_a_section_in_parts() {
    let inf = parse("[a]\nx = 1, \\ ; more\r\n   2,\\\r\n 3\nCMD=\"C:\\d\\\"\n[b]\ny=1\n[A]\nz=9\n");
    let a = inf.section_named("a").unwrap();
    assert_eq!(inf.sections(), 2);
    assert_eq!(inf.line_count(a), 3);
    assert_eq!(inf.field_count(a, 0), Some(3));
    assert_eq!(text(&inf, "a", 0, 3).as_deref(), Some("3"));
    assert_eq!(text(&inf, "a", 1, 1).as_deref(), Some(r"C:\d\"));
    assert_eq!(text(&inf, "a", 2, 0).as_deref(), Some("z"));
    // A backslash within a value is one, and a second `=` a character.
    let inf = parse("[a]\nHKLM,Software\\x,\"n\",,a=b\nk = v = w");
    assert_eq!(text(&inf, "a", 0, 2).as_deref(), Some(r"Software\x"));
    assert_eq!(text(&inf, "a", 0, 5).as_deref(), Some("a=b"));
    assert_eq!(text(&inf, "a", 1, 1).as_deref(), Some("v = w"));
}

#[test]
fn a_text_that_is_no_inf_says_why() {
    let of = |reason, line| Bad { reason, line };
    assert_eq!(bad("\r\n;x\r\nkey=1\r\n[a]"), of(Reason::ExpectedSection, 3));
    assert_eq!(bad("[a]\n[b\nx"), of(Reason::BadSection, 2));
    assert_eq!(bad("[a] b"), of(Reason::BadSection, 1));
    let long = std::format!("[{}]", "n".repeat(256));
    assert_eq!(bad(&long), of(Reason::SectionNameTooLong, 1));
    assert_eq!(parse(&std::format!("[{}]", "n".repeat(255))).sections(), 1);
    assert_eq!(parse("").sections(), 0);
}

#[test]
fn strings_come_from_the_language_and_directories_from_the_caller() {
    let inf = parse(
        "[a]\n%key%=%x%,%11%\\f,100%%,%none% %x%,%12%,50%\n[Strings]\nx=plain\nkey=K\n[Strings.0409]\nx=english\n[Strings.0410]\nx=italiano",
    );
    let of = |f| text(&inf, "a", 0, f).unwrap();
    assert_eq!((of(1), of(2), of(3)), ("english".into(), r"C:\s\f".into(), "100%".into()));
    assert_eq!((of(4), of(5), of(6)), ("%none% english".into(), "%12%".into(), "50%".into()));
    assert_eq!(inf.find(0, &u("k"), 0), Some(0));
    let t = |lang| {
        let inf =
            Inf::parse(&u("[Strings]\nx=p\n[Strings.0c0a]\nx=n\n[Strings.040a]\nx=s"), lang, Global).ok().unwrap();
        s(inf.string(&u("X")).unwrap())
    };
    // The language, the neutral form of it, none.
    assert_eq!((t(0xC0A), t(0x80A), t(0x410)), ("n".into(), "s".into(), "p".into()));
}

#[test]
fn a_line_is_found_by_key_and_joined() {
    let inf = parse("[a]\nCopyFiles=x,y\nAddReg=r\ncopyfiles = \"a, b\" , c\nHKLM,\"a\"\"b\"");
    assert_eq!(inf.find(0, &u("COPYFILES"), 0), Some(0));
    assert_eq!(inf.find(0, &u("copyfiles"), 1), Some(2));
    assert_eq!(inf.find(0, &u("copyfiles"), 3), None);
    assert_eq!(inf.find_named("a", "addreg"), Some((0, 1)));
    let line = |i| inf.join(0, i, &mut dirs).unwrap().map(|t| s(&t));
    assert_eq!(line(0).as_deref(), Some("CopyFiles=x,y"));
    assert_eq!(line(2).as_deref(), Some("copyfiles=\"a, b\",c"));
    assert_eq!(line(3).as_deref(), Some("HKLM,\"a\"\"b\""));
    assert_eq!(line(4), None);
}

#[test]
fn numbers_are_decimal_or_hexadecimal() {
    let n = |t: &str| number(&u(t));
    assert_eq!((n("99"), n("-1"), n("+7"), n("0x10")), (Some(99), Some(-1), Some(7), Some(16)));
    assert_eq!((n("0xFFFFFFFF"), n("-2147483648")), (Some(-1), Some(i32::MIN)));
    assert_eq!((n(""), n("x"), n("1a"), n("2147483648"), n("0x")), (None, None, None, None, None));
}

/// The sections of the DirectX runtime's own INFs, in short.
#[test]
fn a_files_source_and_destination_are_found() {
    let inf = parse(
        "[SourceDisksNames]\n99 = %D%,\"JUN2010.cab\",0,,-1\n[SourceDisksNames.x86]\n1 = d,,,\\i386\n[SourceDisksFiles]\n\
         f.dll = 99\n[SourceDisksFiles.x86]\ng.dll = 1,sub\n[DestinationDirs]\nDefaultDestDir = 11\nWow = 10,SysWOW64\n[Strings]\nD=x",
    );
    let wow = inf.destination(Some(&u("wow")));
    assert_eq!(wow.dir, 10);
    let (sec, line) = wow.line.unwrap();
    assert_eq!(inf.raw(sec, line, 2).map(s).as_deref(), Some("SysWOW64"));
    assert_eq!(inf.destination(Some(&u("other"))).dir, 11);
    assert_eq!(inf.destination(None).dir, 11);
    assert_eq!(parse("[a]").destination(None), Destination { dir: 11, line: None });

    let o = inf.origin(&u("F.DLL"), Arch::Amd64).unwrap();
    let (sec, line) = o.disk.unwrap();
    assert!(is_cabinet(inf.raw(sec, line, 2).unwrap()));
    let g = inf.origin(&u("g.dll"), Arch::X86).unwrap();
    assert_eq!(inf.raw(g.file.0, g.file.1, 2).map(s).as_deref(), Some("sub"));
    let (sec, line) = g.disk.unwrap();
    assert_eq!(inf.raw(sec, line, 4).map(s).as_deref(), Some(r"\i386"));
    assert_eq!(inf.origin(&u("g.dll"), Arch::Amd64), None);
    assert!(!is_cabinet(&u("disk1.tag")) && !is_cabinet(&u(".cab")));
}

#[test]
fn an_infs_flags_add_to_the_callers_style() {
    assert_eq!(copy_style(0, style::NEWER), style::NEWER);
    assert_eq!(copy_style(0x4, style::NEWER | style::NOSKIP), style::NOSKIP);
    assert_eq!(copy_style(0x10 | 0x400, 0), style::NOOVERWRITE | style::REPLACEONLY);
}
