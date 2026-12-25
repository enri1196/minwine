//! Host tests: every refusal and acceptance of D313 (runs r1 to r3), the
//! compiled context's sections and lookups, the policies of D314 and the
//! store of D316.

extern crate std;

use crate::blob::{self, Blob};
use crate::compile::{self, Ident, Source};
use crate::policy::{self, Os};
use crate::schema::{self, Visitor};
use crate::{Error, installed, store, text, xml};
use std::string::{String, ToString};
use std::vec::Vec;

const HDR: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n";
const OPEN: &str = "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">";
const ID: &str =
    "<assemblyIdentity type=\"win32\" name=\"minwine.test\" version=\"1.0.0.0\" processorArchitecture=\"amd64\"/>";
const WIN10: &str = "<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application><supportedOS Id=\"{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}\"/></application></compatibility>";
const WIN81: &str = "<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application><supportedOS Id=\"{1f676c76-80e1-4239-95bb-83d0f6d0da78}\"/></application></compatibility>";
const COMCTL6: &str = "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency>";

fn app(body: &str) -> String {
    let mut s = String::from(HDR);
    s += OPEN;
    s += ID;
    s += body;
    s += "</assembly>";
    s
}

struct Nothing;
impl Visitor<'_> for Nothing {}

fn check(doc: &str) -> Result<(), Error> {
    schema::parse(doc, &mut Nothing)
}

#[test]
fn windows_refusals() {
    let deep = |n: usize| {
        let mut s = String::from(HDR);
        s += OPEN;
        s += "<x:d xmlns:x=\"urn:t\">";
        for _ in 1..n {
            s += "<x:d>";
        }
        for _ in 0..n {
            s += "</x:d>";
        }
        s += "</assembly>";
        s
    };
    let cases: &[(&str, String, Error)] = &[
        ("malformed", format_args(&[HDR, OPEN, ID, "<compatibility>"]), Error::Malformed),
        (
            "no-manifestversion",
            format_args(&[HDR, "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\">", ID, "</assembly>"]),
            Error::ManifestVersion,
        ),
        (
            "manifestversion-2",
            format_args(&[
                HDR,
                "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"2.0\">",
                ID,
                "</assembly>",
            ]),
            Error::ManifestVersion,
        ),
        (
            "wrong-ns",
            format_args(&[HDR, "<assembly xmlns=\"urn:foo\" manifestVersion=\"1.0\">", "</assembly>"]),
            Error::Root,
        ),
        ("no-ns", format_args(&[HDR, "<assembly manifestVersion=\"1.0\">", "</assembly>"]), Error::Root),
        ("dtd", format_args(&[HDR, "<!DOCTYPE assembly [<!ENTITY x \"y\">]>", OPEN, "</assembly>"]), Error::Dtd),
        ("entity", app("<description>&x;</description>"), Error::Entity),
        ("unknown-asmv1", app("<foo/>"), Error::UnknownElement),
        (
            "bad-guid",
            app(
                "<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application><supportedOS Id=\"not-a-guid\"/></application></compatibility>",
            ),
            Error::BadGuid,
        ),
        ("two-roots", format_args(&[&app(""), OPEN, "</assembly>"]), Error::Malformed),
        ("mismatched", format_args(&[HDR, OPEN, "<description></file></assembly>"]), Error::Malformed),
        ("unbound-prefix", format_args(&[HDR, OPEN, "<p:x/></assembly>"]), Error::Malformed),
        ("deep-1637", deep(1637), Error::TooDeep),
    ];
    for (name, doc, want) in cases {
        assert_eq!(check(doc), Err(*want), "{name}");
    }
    assert_eq!(check(&deep(1636)), Ok(()), "1,636 inside <assembly> pass (run r3)");
}

fn format_args(parts: &[&str]) -> String {
    parts.concat()
}

#[test]
fn windows_acceptances() {
    let ok = [
        app(WIN10),
        format_args(&[OPEN, ID, WIN10, "</assembly>"]),
        format_args(&[
            HDR,
            "<asmv1:assembly xmlns:asmv1=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><asmv1:assemblyIdentity name=\"a\"/>",
            WIN10,
            "</asmv1:assembly>",
        ]),
        app("<description>a &amp; b &#x41;</description>"),
        app("<x:foo xmlns:x=\"urn:minwine-probe\"><x:bar a=\"1\"/><x:baz>&amp;</x:baz></x:foo>"),
        format_args(&[
            HDR,
            OPEN,
            "<assemblyIdentity type=\"win32\" name=\"a\" version=\"1.0.0.0\" processorArchitecture=\"x86\"/></assembly>",
        ]),
        app(
            "<trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\"><security><requestedPrivileges><requestedExecutionLevel level=\"asInvoker\" uiAccess=\"false\"/></requestedPrivileges></security></trustInfo>",
        ),
        app("<!-- comment --><?pi data?>"),
    ];
    for doc in &ok {
        assert_eq!(check(doc), Ok(()), "{doc}");
    }
}

#[test]
fn encodings_and_sizes() {
    let doc = app(WIN10);
    let mut scratch = [0u8; 0];
    assert_eq!(text::decode(doc.as_bytes(), &mut scratch), Ok(doc.as_str()));
    let mut bom = vec(&[0xEF, 0xBB, 0xBF]);
    bom.extend_from_slice(doc.as_bytes());
    assert_eq!(text::decode(&bom, &mut scratch), Ok(doc.as_str()));
    for le in [true, false] {
        let mut w = if le { vec(&[0xFF, 0xFE]) } else { vec(&[0xFE, 0xFF]) };
        for u in doc.encode_utf16() {
            w.extend_from_slice(&if le { u.to_le_bytes() } else { u.to_be_bytes() });
        }
        let mut s = std::vec![0u8; text::scratch_len(&w)];
        assert_eq!(text::decode(&w, &mut s), Ok(doc.as_str()));
    }
    assert_eq!(text::decode(&[], &mut scratch), Err(Error::Empty));
    assert_eq!(Error::Empty.win32(), 1006);
    assert_eq!(text::check_size(text::MAX_SIZE), Ok(()));
    assert_eq!(text::check_size(text::MAX_SIZE + 1), Err(Error::TooBig));
    assert_eq!(Error::TooBig.win32(), 14105);
    assert_eq!(text::decode(&[0xFF, 0xFE, 0x00], &mut [0u8; 3]), Err(Error::Encoding));
    assert_eq!(text::decode(&[0xC3], &mut scratch), Err(Error::Encoding));
}

fn vec(b: &[u8]) -> Vec<u8> {
    b.to_vec()
}

#[test]
fn entities_decode() {
    let s: String = xml::chars("a &amp; b &lt;&#65;&#x42;").collect();
    assert_eq!(s, "a & b <AB");
    assert_eq!(xml::check_refs("&bogus;"), Err(Error::Entity));
    assert_eq!(xml::check_refs("&#0;"), Err(Error::Malformed));
    assert_eq!(xml::check_refs("&amp"), Err(Error::Malformed));
}

/// Manifests in memory: index 0 the root; dependencies looked up by name
/// in `others` (the store's naming for store entries).
struct Mem {
    texts: Vec<(String, String, u32)>, // text, dir, flags
    store: Vec<(String, String)>,      // file name, text
    private: Vec<(String, String)>,    // path, text
}

impl Source for Mem {
    fn text(&self, i: usize) -> &str {
        &self.texts[i].0
    }
    fn dir(&self, i: usize) -> &str {
        &self.texts[i].1
    }
    fn manifest_path(&self, i: usize) -> &str {
        if i == 0 { r"C:\app\a.exe" } else { "" }
    }
    fn flags(&self, i: usize) -> u32 {
        self.texts[i].2
    }
    fn load(&mut self, _from: usize, id: &Ident) -> Result<Option<usize>, Error> {
        let mut buf = [0u8; 300];
        if let Some(name) = store::file_name(id, store::AMD64, &mut buf)
            && let Some((_, t)) = self.store.iter().find(|(n, _)| n == name)
        {
            let t = t.clone();
            if let Some(i) = self.texts.iter().position(|x| x.0 == t) {
                return Ok(Some(i));
            }
            self.texts.push((t, store::FILES_DIR.to_string(), blob::ASM_STORE));
            return Ok(Some(self.texts.len() - 1));
        }
        let want = std::format!(r"C:\app\{}.manifest", id.name.as_str());
        if let Some((_, t)) = self.private.iter().find(|(p, _)| *p == want) {
            self.texts.push((t.clone(), r"C:\app".to_string(), blob::ASM_PRIVATE));
            return Ok(Some(self.texts.len() - 1));
        }
        Ok(None)
    }
}

fn mem(root: &str) -> Mem {
    Mem {
        texts: std::vec![(root.to_string(), r"C:\app".to_string(), 0)],
        store: store::FILES.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
        private: Vec::new(),
    }
}

fn build(m: &mut Mem) -> Result<Vec<u8>, Error> {
    let r = compile::roster(m)?;
    let n = compile::compile(m, &r, &mut [])?;
    let mut b = std::vec![0u8; n];
    assert_eq!(compile::compile(m, &r, &mut b)?, n);
    assert_eq!(compile::compile(m, &r, &mut std::vec![0u8; n - 4]), Err(Error::Buffer));
    Ok(b)
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn s16(b: &Blob<'_>, s: blob::Str) -> String {
    String::from_utf16(&b.units(s).collect::<Vec<_>>()).unwrap()
}

#[test]
fn comctl6_compiles_and_resolves() {
    let mut m = mem(&app(&std::format!("{WIN10}{COMCTL6}")));
    let bytes = build(&mut m).unwrap();
    let b = Blob::new(&bytes).unwrap();
    assert_eq!(b.count(blob::S_ASSEMBLY), 2);
    let root = b.assembly(0);
    assert_eq!(root.flags & blob::ASM_ROOT, blob::ASM_ROOT);
    assert_eq!(
        s16(&b, root.identity),
        "minwine.test,processorArchitecture=\"amd64\",type=\"win32\",version=\"1.0.0.0\""
    );
    let cc = b.assembly(1);
    assert_eq!(cc.version, [6, 0, 26100, 8037]);
    assert_eq!(cc.flags, blob::ASM_STORE);
    assert_eq!(
        s16(&b, cc.identity),
        "Microsoft.Windows.Common-Controls,processorArchitecture=\"amd64\",publicKeyToken=\"6595b64144ccf1df\",type=\"win32\",version=\"6.0.26100.8037\""
    );
    let f = b.find(blob::S_DLL, w("COMCTL32.DLL").into_iter()).expect("case folds");
    assert_eq!(f.roster, 2);
    assert_eq!(s16(&b, b.dll_path(&f)), r"C:\Windows\System32\comctl32.dll");
    assert!(b.find(blob::S_DLL, w("comctl32").into_iter()).is_none(), "no default extension");
    let c = b.find(blob::S_CLASS, w("button").into_iter()).unwrap();
    let d = &bytes[c.data.off as usize..];
    let rd = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) as usize;
    let name: Vec<u16> = d[rd(12)..rd(12) + rd(8)].as_chunks::<2>().0.iter().map(|&x| u16::from_le_bytes(x)).collect();
    assert_eq!(String::from_utf16(&name).unwrap(), "6.0.26100.8037!Button");
    assert_eq!(policy::os(Some(&b)), Os::Win10);
}

#[test]
fn missing_and_optional_dependencies() {
    let missing = "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"minwine.nonexistent\" version=\"1.0.0.0\" processorArchitecture=\"amd64\" publicKeyToken=\"0000000000000000\"/></dependentAssembly></dependency>";
    assert_eq!(build(&mut mem(&app(missing))).err(), Some(Error::MissingDependency));
    let optional = missing.replace("<dependency>", "<dependency optional=\"yes\">");
    assert!(build(&mut mem(&app(&optional))).is_ok());
    // 5.82 resolves too (run r1: ext-comctl5 started).
    let v5 = COMCTL6.replace("6.0.0.0", "5.82.0.0");
    let bytes = build(&mut mem(&app(&v5))).unwrap();
    let b = Blob::new(&bytes).unwrap();
    assert_eq!(b.assembly(1).version, [5, 82, 19041, 1]);
    let c = b.find(blob::S_CLASS, w("Button").into_iter()).unwrap();
    assert_eq!(c.roster, 2);
}

#[test]
fn private_assemblies_and_com() {
    let dep = "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Vendor.Lib\" version=\"2.0.0.0\" processorArchitecture=\"amd64\"/></dependentAssembly></dependency>";
    let lib = std::format!(
        "{HDR}{OPEN}<assemblyIdentity type=\"win32\" name=\"Vendor.Lib\" version=\"2.0.0.0\" processorArchitecture=\"amd64\"/><file name=\"vlib.dll\"><comClass clsid=\"{{11111111-2222-3333-4444-555555555555}}\" threadingModel=\"Both\" progid=\"Vendor.Thing.1\"><progid>Vendor.Thing</progid></comClass></file></assembly>"
    );
    let mut m = mem(&app(dep));
    m.private.push((r"C:\app\Vendor.Lib.manifest".to_string(), lib));
    let bytes = build(&mut m).unwrap();
    let b = Blob::new(&bytes).unwrap();
    assert_eq!(b.assembly(1).flags, blob::ASM_PRIVATE);
    let f = b.find(blob::S_DLL, w("vlib.dll").into_iter()).unwrap();
    assert_eq!(s16(&b, b.dll_path(&f)), r"C:\app\vlib.dll");
    let g = schema::parse_guid("{11111111-2222-3333-4444-555555555555}").unwrap();
    let c = b.find_com(&g).unwrap();
    assert_eq!(c.roster, 2);
    assert_eq!(bytes[c.data.off as usize + 20], 3, "Both");
    for p in ["Vendor.Thing.1", "vendor.thing"] {
        let f = b.find(blob::S_PROGID, w(p).into_iter()).unwrap();
        assert_eq!(&bytes[f.data.off as usize..f.data.off as usize + 16], &g);
    }
}

#[test]
fn settings_compat_and_run_level() {
    let body = std::format!(
        "{WIN81}<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application><maxversiontested Id=\"10.0.18362.1\"/></application></compatibility>\
<application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings>\
<activeCodePage xmlns=\"http://schemas.microsoft.com/SMI/2019/WindowsSettings\">UTF-8</activeCodePage>\
<dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">true/pm</dpiAware>\
</windowsSettings></application>\
<trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\"><security><requestedPrivileges><requestedExecutionLevel level=\"requireAdministrator\" uiAccess=\"true\"/></requestedPrivileges></security></trustInfo>"
    );
    let bytes = build(&mut mem(&app(&body))).unwrap();
    let b = Blob::new(&bytes).unwrap();
    let c = b.compat();
    assert_eq!(c.len(), 64);
    assert_eq!(c[16], 1);
    assert_eq!(c[48], 3, "maxversiontested is type 3 (run r1)");
    assert_eq!(u64::from_le_bytes(c[56..64].try_into().unwrap()), 0xa_0000_47ba_0001);
    assert_eq!(policy::os(Some(&b)), Os::Win81);
    assert_eq!(policy::ansi_code_page(Some(&b)), 65001);
    let v = b.setting(&w(schema::WS_2005), &w("dpiAware")).unwrap();
    assert_eq!(s16(&b, v), "true/pm");
    assert!(b.setting(&w(schema::WS_2016), &w("dpiAware")).is_none());
    assert_eq!(b.run_level(), (3, 1));
}

#[test]
fn version_policy() {
    let os_of = |body: &str| {
        let bytes = build(&mut mem(&app(body))).unwrap();
        policy::os(Some(&Blob::new(&bytes).unwrap()))
    };
    assert_eq!(policy::os(None), Os::Win8);
    assert_eq!(os_of(""), Os::Win8);
    let one = |g: &str| {
        std::format!(
            "<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application><supportedOS Id=\"{g}\"/></application></compatibility>"
        )
    };
    for g in [
        "{e2011457-1546-43c5-a5fe-008deee3d3f0}",
        "{35138b9a-5d96-4fbd-8e2d-a2440225f93a}",
        "{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}",
        "{00000000-1111-2222-3333-444444444444}",
    ] {
        assert_eq!(os_of(&one(g)), Os::Win8, "{g}");
    }
    assert_eq!(os_of(&one(policy::WIN81)), Os::Win81);
    assert_eq!(os_of(&one(policy::WIN10)), Os::Win10);
}

#[test]
fn code_page_rule() {
    // Run r1's five values, then the rule's cases.
    for (v, cp) in [
        ("UTF-8", 65001),
        ("utf-8", 65001),
        ("foo", 65001),
        ("Legacy", 1252),
        ("en-US", 1252),
        ("windows-1253", 1252),
        ("", 1252),
        ("LEGACY", 1252),
    ] {
        assert_eq!(policy::code_page_of(v.encode_utf16()), cp, "{v}");
    }
    assert_eq!(policy::ansi_code_page(None), 1252);
}

#[test]
fn store_names_and_blob_validation() {
    let id = |name: &str, v: &str, arch: &str, lang: &str| {
        Ident::of(
            &schema::Identity { name, kind: "win32", version: v, arch, token: "6595B64144CCF1DF", language: lang },
            false,
        )
        .unwrap()
    };
    let mut buf = [0u8; 200];
    assert_eq!(
        store::file_name(&id("Microsoft.Windows.Common-Controls", "6.0.0.0", "*", "*"), store::AMD64, &mut buf),
        Some("amd64_microsoft.windows.common-controls_6595b64144ccf1df_6.0_none.manifest")
    );
    assert_eq!(store::file_name(&id("X", "6.0.0.0", "x86", ""), store::AMD64, &mut buf), None);
    assert_eq!(store::file_name(&id("X", "6.0.0.0", "amd64", "en-us"), store::AMD64, &mut buf), None);
    // A 32-bit process has the x86 assemblies, by either name (D1153).
    for arch in ["x86", "X86", "*"] {
        let name =
            store::file_name(&id("Microsoft.Windows.Common-Controls", "6.0.0.0", arch, "*"), store::X86, &mut buf);
        assert_eq!(name, Some("x86_microsoft.windows.common-controls_6595b64144ccf1df_6.0_none.manifest"));
        assert!(store::FILES.iter().any(|(n, t)| Some(*n) == name && t.contains("processorArchitecture=\"x86\"")));
    }
    assert_eq!(store::file_name(&id("X", "6.0.0.0", "amd64", ""), store::X86, &mut buf), None);
    for (n, t) in store::FILES {
        assert_eq!(check(t), Ok(()), "{n}");
    }
    let bytes = build(&mut mem(&app(""))).unwrap();
    assert!(Blob::new(&bytes).is_ok());
    assert_eq!(Blob::new(&bytes[..bytes.len() - 4]).err(), Some(Error::BadContext));
    let mut bad = bytes.clone();
    bad[0] ^= 1;
    assert_eq!(Blob::new(&bad).err(), Some(Error::BadContext));
    let mut bad = bytes.clone();
    bad[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    bad[20..24].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(Blob::new(&bad).err(), Some(Error::BadContext));
}

#[test]
fn identities_with_entities_and_too_many_dependencies() {
    let body = "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"&#x2a;\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency>";
    assert!(build(&mut mem(&app(body))).is_ok(), "an escaped * still matches");
    let many = COMCTL6.repeat(compile::MAX_DEPENDENCIES + 1);
    assert_eq!(build(&mut mem(&app(&many))).err(), Some(Error::TooMany));
}

/// Every record of the compiled context at its literal offsets, and the
/// whole blob's bytes (D313): the writer (`compile`) and the reader
/// (`Blob`) share no struct today, so a slip made on both sides at once
/// would still round-trip. This pins what each side writes and reads.
#[test]
fn compiled_records_keep_their_bytes() {
    let dep = "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Vendor.Lib\" version=\"2.0.0.0\" processorArchitecture=\"amd64\"/></dependentAssembly></dependency>";
    let lib = std::format!(
        "{HDR}{OPEN}<assemblyIdentity type=\"win32\" name=\"Vendor.Lib\" version=\"2.3.4.5\" processorArchitecture=\"amd64\"/><file name=\"vlib.dll\"><comClass clsid=\"{{11111111-2222-3333-4444-555555555555}}\" threadingModel=\"Free\" progid=\"Vendor.Thing.1\"/></file></assembly>"
    );
    let body = std::format!(
        "{WIN81}<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application><maxversiontested Id=\"10.0.18362.1\"/></application></compatibility>\
<application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings>\
<dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">true/pm</dpiAware>\
</windowsSettings></application>\
<trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\"><security><requestedPrivileges><requestedExecutionLevel level=\"highestAvailable\" uiAccess=\"false\"/></requestedPrivileges></security></trustInfo>{dep}{COMCTL6}"
    );
    let mut m = mem(&app(&body));
    m.private.push((r"C:\app\Vendor.Lib.manifest".to_string(), lib));
    let b = build(&mut m).unwrap();
    let rd = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let text = |o: usize| {
        let (off, len) = (rd(o) as usize, rd(o + 4) as usize);
        assert_eq!(&b[off + len..off + len + 2], &[0, 0], "the NUL after the string");
        String::from_utf16(
            &b[off..off + len].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect::<Vec<_>>(),
        )
        .unwrap()
    };
    // The header: magic, version, total, section count, then each
    // section's table offset and entry count.
    assert_eq!((rd(0), rd(4), rd(8) as usize, rd(12)), (u32::from_le_bytes(*b"mwAC"), 1, b.len(), 8));
    let table = |s: usize| (rd(16 + 8 * s) as usize, rd(20 + 8 * s));
    let counts: Vec<u32> = (0..8).map(|s| table(s).1).collect();
    assert_eq!(counts[..4], [3, 2, 1, 1], "assemblies, compat, settings, run level");
    assert_eq!(table(0).0, 80, "the first table follows the 80-byte header");
    // Tables are consecutive: 48, 32, 24, 8, 20, 20, 40 and 20 bytes per
    // entry.
    let sizes = [48, 32, 24, 8, 20, 20, 40, 20];
    for s in 1..8 {
        assert_eq!(table(s).0, table(s - 1).0 + sizes[s - 1] * table(s - 1).1 as usize, "section {s}");
    }
    // Assembly 2 (Vendor.Lib, private): flags 0, identity 4, directory 12,
    // manifest 20, name 28, the version words 36 and 40, reserved 44.
    let a = table(0).0 + 48;
    assert_eq!(rd(a), blob::ASM_PRIVATE);
    assert!(text(a + 4).starts_with("Vendor.Lib,"));
    assert_eq!(text(a + 12), r"C:\app");
    assert_eq!(text(a + 28), "Vendor.Lib");
    assert_eq!((rd(a + 36), rd(a + 40), rd(a + 44)), (2 << 16 | 3, 4 << 16 | 5, 0));
    assert_eq!(text(table(0).0 + 20), r"C:\app\a.exe", "the root's manifest path");
    // Compatibility: GUID 0, type 16, zero 20, MaxVersionTested 24.
    let c = table(1).0;
    assert_eq!(&b[c..c + 16], &schema::parse_guid(policy::WIN81).unwrap());
    assert_eq!((rd(c + 16), rd(c + 20)), (1, 0));
    assert_eq!((rd(c + 32 + 16), u64::from_le_bytes(b[c + 56..c + 64].try_into().unwrap())), (3, 0xa_0000_47ba_0001));
    // Setting: namespace 0, name 8, value 16.
    let s = table(2).0;
    assert_eq!(
        (text(s), text(s + 8), text(s + 16)),
        (schema::WS_2005.to_string(), "dpiAware".into(), "true/pm".into())
    );
    // Run level: level 0, UI access 4.
    assert_eq!((rd(table(3).0), rd(table(3).0 + 4)), (2, 0));
    // Keyed (DLL): key 0, roster 8, data 12; the data is Windows' DLL
    // redirection (size 20, flags 2, total path length, one segment at 20,
    // the segment's length and offset).
    let (k, n) = table(4);
    let k = (0..n as usize).map(|i| k + 20 * i).find(|&e| text(e) == "vlib.dll").unwrap();
    assert_eq!(rd(k + 8), 2);
    let d = rd(k + 12) as usize;
    assert_eq!(rd(k + 16), 20);
    let path = r"C:\app\vlib.dll".len() as u32 * 2;
    assert_eq!([rd(d), rd(d + 4), rd(d + 8), rd(d + 12), rd(d + 16), rd(d + 20)], [20, 2, path, 1, 20, path]);
    let p = d + rd(d + 24) as usize;
    assert_eq!(&b[p..p + 2], &(b'C' as u16).to_le_bytes());
    // Keyed (window class): the data is Windows' window class redirection
    // (size 24, flags 0, versioned name's length and offset, DLL name's
    // length and offset, both from the data).
    let (k, n) = table(5);
    let k = (0..n as usize).map(|i| k + 20 * i).find(|&e| text(e) == "Button").unwrap();
    let d = rd(k + 12) as usize;
    assert_eq!((rd(d), rd(d + 4)), (24, 0));
    let name: Vec<u16> = b[d + rd(d + 12) as usize..][..rd(d + 8) as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    assert_eq!(String::from_utf16(&name).unwrap(), "6.0.26100.8037!Button");
    assert_eq!(rd(d + 16), "comctl32.dll".len() as u32 * 2);
    assert_eq!(rd(k + 16), rd(d + 20) + rd(d + 16) + 2, "the data runs to the DLL name's NUL");
    // COM server: CLSID 0, roster 16, threading model 20, ProgID 24, DLL 32.
    let e = table(6).0;
    assert_eq!(&b[e..e + 16], &schema::parse_guid("{11111111-2222-3333-4444-555555555555}").unwrap());
    assert_eq!((rd(e + 16), rd(e + 20)), (2, 2), "roster 2, Free");
    assert_eq!((text(e + 24), text(e + 32)), ("Vendor.Thing.1".into(), "vlib.dll".into()));
    // ProgID: key 0, roster 8, data 12 (the CLSID's 16 bytes).
    let e = table(7).0;
    assert_eq!((text(e), rd(e + 8), rd(e + 16)), ("Vendor.Thing.1".into(), 2, 16));
    assert_eq!(&b[rd(e + 12) as usize..][..16], &b[table(6).0..table(6).0 + 16]);
    // And every byte, as the writer laid them out before the records were
    // structs (FNV-1a over the blob).
    let fnv = b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ u64::from(x)).wrapping_mul(0x100_0000_01b3));
    assert_eq!((b.len(), fnv), (6028, 0x9e35_2091_974c_d3e2));
}

/// The store's files in memory, for [`installed::resolve`].
struct Files(Vec<(String, String)>);

impl installed::Store for Files {
    fn list(&mut self, _prefix: &str, f: &mut dyn FnMut(&str)) {
        self.0.iter().for_each(|(n, _)| f(n));
    }
    fn text(&mut self, name: &str, f: &mut dyn FnMut(&str) -> Result<(), Error>) -> Result<(), Error> {
        let (_, t) = self.0.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).ok_or(Error::MissingDependency)?;
        f(t)
    }
}

/// D1195: an entry's name, and which entry a request gets.
#[test]
fn installed_assemblies_and_publisher_policies() {
    const TOKEN: &str = "1fc8b3b9a1e18e3b";
    let entry = |arch: &str, name: &str, v: [u16; 4]| installed::entry_name(arch, name, TOKEN, v).unwrap();
    let crt = entry("x86", "Microsoft.VC90.CRT", [9, 0, 30729, 1]);
    let (head, hash) = crt.as_str().split_at(crt.as_str().len() - 16);
    assert_eq!(head, "x86_microsoft.vc90.crt_1fc8b3b9a1e18e3b_9.0.30729.1_none_");
    assert!(hash.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
    for (arch, name, token) in [("x86", "", TOKEN), ("x86", "A", ""), ("x86", r"..\A", TOKEN), ("x86", "A*", TOKEN)] {
        assert!(installed::entry_name(arch, name, token, [1, 0, 0, 0]).is_none(), "{name}");
    }
    assert!(installed::entry_name("x86", &"n".repeat(210), TOKEN, [1, 0, 0, 0]).is_none(), "no room for the suffix");

    let policy = |ranges: &[(&str, &str)]| {
        let mut b = String::new();
        for (old, new) in ranges {
            b += &std::format!("<bindingRedirect oldVersion=\"{old}\" newVersion=\"{new}\"/>");
        }
        std::format!(
            "{OPEN}<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.VC90.CRT\" \
             processorArchitecture=\"x86\" publicKeyToken=\"{TOKEN}\"/>{b}</dependentAssembly></dependency></assembly>"
        )
    };
    let file = |n: &installed::Name| std::format!("{}.manifest", n.as_str());
    let mut s = Files(std::vec![
        // Windows' own names, whose hash is not ours, are found too.
        ("X86_Microsoft.VC90.CRT_1fc8b3b9a1e18e3b_9.0.21022.8_none_bcb86ed6ac711f91.manifest".into(), String::new()),
        (file(&crt), String::new()),
        (file(&entry("amd64", "Microsoft.VC90.CRT", [9, 0, 40000, 0])), String::new()),
        (
            file(&entry("x86", "policy.9.0.Microsoft.VC90.CRT", [9, 0, 21022, 8])),
            policy(&[("9.0.0.0-9.0.65535.65535", "9.0.21022.8")]),
        ),
        (
            file(&entry("x86", "policy.9.0.Microsoft.VC90.CRT", [9, 0, 30729, 1])),
            policy(&[("9.0.20718.0-9.0.21022.8", "9.0.30729.1"), ("9.0.30201.0", "9.0.30729.1")]),
        ),
    ]);
    let mut ask = |v: &str, arch: &str| {
        let id = schema::Identity {
            name: "Microsoft.VC90.CRT",
            kind: "win32",
            version: v,
            arch: "x86",
            token: "1FC8B3B9A1E18E3B",
            language: "",
        };
        installed::resolve(&mut s, &Ident::of(&id, false).unwrap(), arch).unwrap().map(|n| n.as_str().to_string())
    };
    for v in ["9.0.20718.0", "9.0.21022.8", "9.0.30201.0", "9.0.30729.1"] {
        assert_eq!(ask(v, "x86"), Some(file(&crt)), "{v}: the newest policy's");
    }
    assert_eq!(ask("9.0.25000.0", "x86"), None, "between the ranges, and not installed");
    assert_eq!(ask("9.0.21022.8", "amd64"), None);
    assert_eq!(ask("", "x86"), None);
    assert_eq!(installed::entry_of(&file(&crt)), crt.as_str());
}
