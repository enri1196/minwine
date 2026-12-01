//! The native evidence replayed against the pure rules (M9 Task 22, D325).
//!
//! The probe (`tests/guest-progs/m9_shell_probe.c`) ran on Windows and its
//! output is filed unedited under `docs/m9-evidence/`. For every line of
//! the path families, this test rebuilds the probe's buffer on the host,
//! runs the rule and prints the result the way the probe prints it; the
//! line must be the native one. The inputs come from the probe's own
//! source, so both sides use the same list.

use std::collections::BTreeMap;

use shell::cch::{self, MAX_PATH};
use shell::legacy;
use shell::text::{Text, TextMut};

const PROBE: &str = include_str!("../../../tests/guest-progs/m9_shell_probe.c");
const NATIVE: &str = include_str!("../../../docs/m9-evidence/task22-shell-probe-r2-windows/m9_shell_probe-stdout.txt");

/// The probe's `BUF`: MAX_PATH + 32 units.
const BUF: usize = MAX_PATH + 32;
const FILL_W: u16 = 0xAAAA;
const FILL_A: u16 = 0xAA;

/// A C string list of the probe (`static const char *NAME[] = {...};`).
fn c_list(name: &str) -> Vec<Vec<u8>> {
    let start = PROBE.find(&format!("*{name}[] = {{")).unwrap_or_else(|| panic!("no list {name}"));
    let body = &PROBE[start..];
    let body = &body[body.find('{').unwrap() + 1..body.find("};").unwrap()];
    let mut out = Vec::new();
    let b = body.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            let mut s = Vec::new();
            i += 1;
            while b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 1;
                    match b[i] {
                        b'x' => {
                            let mut v = 0u8;
                            let mut k = 0;
                            while k < 2 && b[i + 1].is_ascii_hexdigit() {
                                i += 1;
                                v = v * 16 + (b[i] as char).to_digit(16).unwrap() as u8;
                                k += 1;
                            }
                            s.push(v);
                        }
                        c => s.push(c),
                    }
                } else {
                    s.push(b[i]);
                }
                i += 1;
            }
            out.push(s);
        }
        i += 1;
    }
    out
}

fn native() -> BTreeMap<String, String> {
    NATIVE
        .lines()
        .filter_map(|l| l.strip_prefix("observe "))
        .filter_map(|l| l.split_once(' ').map(|(k, v)| (k.to_string(), v.to_string())))
        .collect()
}

/// A probe buffer: `BUF` units of fill, a string, read past its end as the
/// fill.
#[derive(Clone, Debug)]
struct Buf {
    u: Vec<u16>,
    wide: bool,
}

impl Buf {
    fn new(s: &[u8], wide: bool) -> Buf {
        let mut u = vec![if wide { FILL_W } else { FILL_A }; BUF + 64];
        for (i, &c) in s.iter().enumerate() {
            u[i] = c as u16;
        }
        u[s.len()] = 0;
        Buf { u, wide }
    }

    fn filled(wide: bool) -> Buf {
        Buf { u: vec![if wide { FILL_W } else { FILL_A }; BUF + 64], wide }
    }

    fn fill(&self) -> u16 {
        if self.wide { FILL_W } else { FILL_A }
    }

    /// The probe's `put_wbuf`/`put_abuf`.
    fn show(&self) -> String {
        let f = self.fill();
        let mut n = 0;
        while n < BUF && self.u[n] != 0 && self.u[n] != f {
            n += 1;
        }
        if n == BUF || self.u[n] != 0 {
            return "unterminated".into();
        }
        let mut s = String::from("[");
        for &c in &self.u[..n] {
            if (0x20..0x7f).contains(&c) {
                s.push(c as u8 as char);
            } else if self.wide {
                s.push_str(&format!("\\u{c:04x}"));
            } else {
                s.push_str(&format!("\\x{c:02x}"));
            }
        }
        s.push(']');
        let mut dirty = 0;
        for (i, &u) in self.u.iter().enumerate().take(BUF).skip(n + 1) {
            if u != f {
                dirty = i - n;
            }
        }
        format!("{s} tail={dirty}")
    }
}

impl Text for Buf {
    fn at(&self, i: usize) -> u16 {
        self.u[i]
    }
}

impl TextMut for Buf {
    fn put(&mut self, i: usize, c: u16) {
        self.u[i] = if self.wide { c } else { c & 0xFF };
    }
}

fn ptr(p: Option<usize>) -> String {
    match p {
        None => "null".into(),
        Some(p) if p >= BUF => "other".into(),
        Some(p) => format!("@{p}"),
    }
}

/// One function of the probe's table on one input: its printed line.
fn one(name: &str, input: &[u8], wide: bool) -> Option<String> {
    let mut b = Buf::new(input, wide);
    let r = match name {
        "PathAddBackslash" => ptr(legacy::add_backslash(&mut b)),
        "PathRemoveBackslash" => ptr(Some(legacy::remove_backslash(&mut b, wide))),
        "PathRemoveExtension" => {
            legacy::remove_extension(&mut b);
            "-".into()
        }
        "PathRemoveFileSpec" => (legacy::remove_file_spec(&mut b, wide) as i32).to_string(),
        "PathStripToRoot" => (legacy::strip_to_root(&mut b, wide) as i32).to_string(),
        "PathUnquoteSpaces" => (legacy::unquote_spaces(&mut b) as i32).to_string(),
        "PathQuoteSpaces" => (legacy::quote_spaces(&mut b) as i32).to_string(),
        "PathFindExtension" => return Some(ptr(Some(legacy::find_extension(&b)))),
        "PathFindFileName" => return Some(ptr(Some(legacy::find_file_name(&b)))),
        "PathSkipRoot" => return Some(ptr(legacy::skip_root(&b, wide))),
        "PathGetDriveNumber" => return Some(legacy::drive_number(&b, wide).to_string()),
        "PathIsRelative" => return Some((legacy::is_relative(&b) as i32).to_string()),
        "PathIsRoot" => return Some((legacy::is_root(&b, wide) as i32).to_string()),
        "PathIsUNC" => return Some((legacy::is_unc(&b, wide) as i32).to_string()),
        "PathCanonicalize" => {
            let mut d = Buf::filled(wide);
            let ok = legacy::canonicalize(&mut d, &b, wide);
            return Some(format!("{} {}", ok as i32, d.show()));
        }
        _ => return None,
    };
    Some(format!("{r} {}", b.show()))
}

fn two(name: &str, input: &[u8], arg: &[u8], wide: bool) -> Option<String> {
    let mut b = Buf::new(input, wide);
    let a = Buf::new(arg, wide);
    let r = match name {
        "PathAddExtension" => (legacy::add_extension(&mut b, Some(&a)) as i32).to_string(),
        "PathRenameExtension" => (legacy::rename_extension(&mut b, &a) as i32).to_string(),
        "PathAppend" => (legacy::append(&mut b, Some(&a), wide) as i32).to_string(),
        "PathCombine" => {
            let mut d = Buf::filled(wide);
            let r = legacy::combine(&mut d, Some(&b), Some(&a), wide);
            return Some(format!("{} {}", ptr(r), d.show()));
        }
        _ => return None,
    };
    Some(format!("{r} {}", b.show()))
}

fn longpath(n: usize) -> Vec<u8> {
    let mut d = b"C:\\".to_vec();
    for i in 3..n {
        d.push(if i % 50 == 0 { b'\\' } else { b'a' });
    }
    d
}

/// Compares, and reports every difference at once.
#[derive(Default)]
struct Check {
    bad: Vec<String>,
    count: usize,
}

impl Check {
    fn line(&mut self, nat: &BTreeMap<String, String>, key: &str, mine: Option<String>) {
        let Some(want) = nat.get(key) else { return };
        let Some(mine) = mine else { return };
        if want.starts_with("exception") || want == "missing" {
            return;
        }
        self.count += 1;
        if *want != mine {
            self.bad.push(format!("{key}\n    native: {want}\n    rule:   {mine}"));
        }
    }

    fn done(self, what: &str) {
        assert!(self.count > 0, "{what}: no line compared");
        if !self.bad.is_empty() {
            panic!("{what}: {} of {} lines differ:\n{}", self.bad.len(), self.count, self.bad.join("\n"));
        }
    }
}

const ONE: [&str; 15] = [
    "PathAddBackslash",
    "PathRemoveBackslash",
    "PathRemoveExtension",
    "PathRemoveFileSpec",
    "PathStripToRoot",
    "PathUnquoteSpaces",
    "PathQuoteSpaces",
    "PathFindExtension",
    "PathFindFileName",
    "PathSkipRoot",
    "PathGetDriveNumber",
    "PathIsRelative",
    "PathIsRoot",
    "PathIsUNC",
    "PathCanonicalize",
];

#[test]
fn legacy_helpers_match_the_native_run() {
    let nat = native();
    let inputs = c_list("INPUTS");
    let exts = c_list("EXTS");
    let mores = c_list("MORES");
    assert!(inputs.len() > 70 && exts.len() == 7 && mores.len() == 10);
    let mut c = Check::default();
    for wide in [true, false] {
        let s = if wide { "W" } else { "A" };
        for f in ONE {
            for (i, input) in inputs.iter().enumerate() {
                c.line(&nat, &format!("{f}{s}-{i}"), one(f, input, wide));
            }
        }
        const SUB: [usize; 25] =
            [0, 1, 2, 3, 4, 5, 6, 12, 16, 18, 19, 20, 24, 31, 32, 33, 34, 35, 36, 43, 44, 47, 50, 52, 66];
        for i in SUB {
            for (j, e) in exts.iter().enumerate() {
                for f in ["PathAddExtension", "PathRenameExtension"] {
                    c.line(&nat, &format!("{f}{s}-{i}-{j}"), two(f, &inputs[i], e, wide));
                }
            }
            for (j, m) in mores.iter().enumerate() {
                for f in ["PathAppend", "PathCombine"] {
                    c.line(&nat, &format!("{f}{s}-{i}-{j}"), two(f, &inputs[i], m, wide));
                }
            }
        }
        for (l, len) in [255, 256, 257, 258, 259, 260, 261, 300].into_iter().enumerate() {
            let lp = longpath(len);
            let id = 200 + l;
            for f in ["PathAddBackslash", "PathCanonicalize", "PathQuoteSpaces", "PathFindExtension"] {
                c.line(&nat, &format!("{f}{s}-{id}"), one(f, &lp, wide));
            }
            c.line(&nat, &format!("PathAppend{s}-{id}-1"), two("PathAppend", &lp, b"b", wide));
            c.line(&nat, &format!("PathAppend{s}-{id}-2"), two("PathAppend", &lp, b"", wide));
            c.line(&nat, &format!("PathCombine{s}-{id}-1"), two("PathCombine", &lp, b"b", wide));
            c.line(&nat, &format!("PathAddExtension{s}-{id}-0"), two("PathAddExtension", &lp, b".txt", wide));
            c.line(&nat, &format!("PathRenameExtension{s}-{id}-0"), two("PathRenameExtension", &lp, b".txt", wide));
            c.line(&nat, &format!("PathCombine{s}-{id}-10"), two("PathCombine", b"C:\\", &lp[3..], wide));
        }
        for (id, len) in [(220, 257), (221, 258)] {
            let mut lp = longpath(len);
            lp[10] = b' ';
            c.line(&nat, &format!("PathQuoteSpaces{s}-{id}"), one("PathQuoteSpaces", &lp, wide));
        }
    }
    c.done("legacy helpers");
}

// Keep cch referenced until its own replay is added.
#[allow(dead_code)]
fn _cch() -> usize {
    cch::MAX_CCH
}

// ------------------------------------------------------------ PathCch

/// The probe's PathCch buffer: 40064 units of fill.
const CCH: usize = 40064;

#[derive(Clone, Debug)]
struct Big(Vec<u16>);

impl Big {
    fn new(s: &[u16]) -> Big {
        let mut u = vec![FILL_W; CCH + 8];
        u[..s.len()].copy_from_slice(s);
        u[s.len()] = 0;
        Big(u)
    }
    fn filled() -> Big {
        Big(vec![FILL_W; CCH + 8])
    }
    /// The probe's `put_cbuf`.
    fn show(&self) -> String {
        let u = &self.0;
        let mut n = 0;
        while n < CCH && u[n] != 0 && u[n] != FILL_W {
            n += 1;
        }
        if n == CCH || u[n] != 0 {
            return if u[0] == FILL_W { "untouched".into() } else { "unterminated".into() };
        }
        let mut s = String::new();
        if n > 300 {
            s.push_str(&format!("len={n}"));
        } else {
            s.push('[');
            for &c in &u[..n] {
                if (0x20..0x7f).contains(&c) {
                    s.push(c as u8 as char);
                } else {
                    s.push_str(&format!("\\u{c:04x}"));
                }
            }
            s.push(']');
        }
        let dirty = u[n + 1..CCH].iter().rposition(|&c| c != FILL_W).map_or(0, |p| p + 1);
        format!("{s} tail={dirty}")
    }
}

impl Text for Big {
    fn at(&self, i: usize) -> u16 {
        self.0[i]
    }
}

impl TextMut for Big {
    fn put(&mut self, i: usize, c: u16) {
        self.0[i] = c;
    }
}

fn w(s: &[u8]) -> Vec<u16> {
    s.iter().map(|&b| b as u16).collect()
}

/// The probe's `cch_input`: INPUTS, then long paths.
fn cch_inputs() -> Vec<Vec<u16>> {
    let mut v: Vec<Vec<u16>> = c_list("INPUTS").iter().map(|s| w(s)).collect();
    for l in [259usize, 260, 261, 32767, 32768, 40000] {
        let mut s = vec![b'C' as u16, b':' as u16, b'\\' as u16];
        for k in 3..l {
            s.push(if k % 50 == 0 { b'\\' as u16 } else { b'a' as u16 });
        }
        v.push(s);
    }
    v
}

fn hx(h: u32) -> String {
    format!("{h:#x}")
}

fn off(p: Option<usize>) -> String {
    p.map_or("null".into(), |p| p.to_string())
}

#[test]
fn pathcch_matches_the_native_run() {
    let nat = native();
    let ins = cch_inputs();
    let nin = c_list("INPUTS").len();
    let exts = c_list("EXTS");
    let mores = c_list("MORES");
    let mut c = Check::default();
    type One = fn(&mut Big, usize) -> u32;
    let ones: [(&str, One); 6] = [
        ("PathCchAddBackslash", |t, n| cch::add_backslash(t, n)),
        ("PathCchRemoveBackslash", |t, n| cch::remove_backslash(t, n)),
        ("PathCchRemoveExtension", |t, n| cch::remove_extension(t, n)),
        ("PathCchRemoveFileSpec", |t, n| cch::remove_file_spec(t, n)),
        ("PathCchStripPrefix", |t, n| cch::strip_prefix(t, n)),
        ("PathCchStripToRoot", |t, n| cch::strip_to_root(t, n)),
    ];
    for (name, f) in ones {
        for (i, s) in ins.iter().enumerate() {
            let n = s.len();
            for (sfx, size) in
                [("", MAX_PATH), ("-n2", n + 2), ("-n1", n + 1), ("-n0", n), ("-max", 0x8000), ("-over", 0x8001)]
            {
                let mut b = Big::new(s);
                let h = f(&mut b, size);
                c.line(&nat, &format!("{name}-{i}{sfx}"), Some(format!("{} {}", hx(h), b.show())));
            }
        }
    }
    for (name, add) in [("PathCchAddBackslashEx", true), ("PathCchRemoveBackslashEx", false)] {
        for (i, s) in ins.iter().enumerate().take(nin) {
            let mut b = Big::new(s);
            let (h, end, rem) =
                if add { cch::add_backslash_ex(&mut b, MAX_PATH) } else { cch::remove_backslash_ex(&mut b, MAX_PATH) };
            let end = match end {
                Some(e) => e.to_string(),
                None => "null".into(),
            };
            c.line(&nat, &format!("{name}-{i}"), Some(format!("{} {} end={end} rem={rem}", hx(h), b.show())));
        }
    }
    for (i, s) in ins.iter().enumerate().take(nin) {
        for (j, e) in exts.iter().enumerate() {
            let e = w(e);
            let mut b = Big::new(s);
            let h = cch::add_extension(&mut b, MAX_PATH, &e[..]);
            c.line(&nat, &format!("PathCchAddExtension-{i}-e{j}"), Some(format!("{} {}", hx(h), b.show())));
            let mut b = Big::new(s);
            let h = cch::rename_extension(&mut b, MAX_PATH, &e[..]);
            c.line(&nat, &format!("PathCchRenameExtension-{i}-e{j}"), Some(format!("{} {}", hx(h), b.show())));
        }
    }
    for (i, s) in ins.iter().enumerate() {
        let n = s.len();
        for (z, size) in [MAX_PATH, n + 1, n, 0x8000, 0x8001].into_iter().enumerate() {
            let b = Big::new(s);
            let (h, e) = cch::find_extension(&b, size);
            c.line(&nat, &format!("PathCchFindExtension-{i}-z{z}"), Some(format!("{} ext={}", hx(h), off(e))));
        }
    }
    for (i, s) in ins.iter().enumerate().take(nin) {
        let b = Big::new(s);
        c.line(&nat, &format!("PathCchIsRoot-{i}"), Some((cch::is_root(&b) as i32).to_string()));
        let r = match cch::skip_root(&b) {
            Ok(e) => format!("0x0 end={e}"),
            Err(h) => format!("{} end={}", hx(h), if s.is_empty() { "untouched" } else { "null" }),
        };
        c.line(&nat, &format!("PathCchSkipRoot-{i}"), Some(r));
    }
    const FLAGS: [u32; 12] = [0, 1, 2, 4, 8, 0x10, 0x20, 0x40, 0x11, 0x21, 0x80, 0x6];
    for (i, s) in ins.iter().enumerate() {
        for f in FLAGS {
            if i >= nin && f > 2 && f != 0x11 {
                continue;
            }
            let mut b = Big::filled();
            let h = cch::canonicalize_ex(&mut b, 0x8000, &s[..], f);
            c.line(&nat, &format!("PathCchCanonicalizeEx-{i}-f{f:02x}"), Some(format!("{} {}", hx(h), b.show())));
        }
        let n = s.len();
        for (z, size) in [MAX_PATH, n + 1, n].into_iter().enumerate() {
            let mut b = Big::filled();
            let h = cch::canonicalize_cch(&mut b, size, &s[..]);
            c.line(&nat, &format!("PathCchCanonicalize-{i}-z{z}"), Some(format!("{} {}", hx(h), b.show())));
        }
    }
    const SUB: [usize; 20] = [0, 1, 2, 3, 4, 6, 12, 16, 18, 19, 20, 24, 25, 26, 31, 43, 44, 50, 52, 59];
    const CF: [u32; 5] = [0, 1, 8, 0x20, 0x40];
    for i in SUB {
        for (j, m) in mores.iter().enumerate() {
            let m = w(m);
            let mut b = Big::filled();
            let h = cch::combine_ex(&mut b, MAX_PATH, Some(&ins[i][..]), Some(&m[..]), 0, &mut Big::filled());
            c.line(&nat, &format!("PathCchCombine-{i}-m{j}"), Some(format!("{} {}", hx(h), b.show())));
            let mut b = Big::new(&ins[i]);
            let h = cch::append_ex(&mut b, MAX_PATH, &ins[i][..], Some(&m[..]), 0, &mut Big::filled());
            c.line(&nat, &format!("PathCchAppend-{i}-m{j}"), Some(format!("{} {}", hx(h), b.show())));
            for (k, f) in CF.into_iter().enumerate() {
                let mut b = Big::filled();
                let h = cch::combine_ex(&mut b, MAX_PATH, Some(&ins[i][..]), Some(&m[..]), f, &mut Big::filled());
                c.line(&nat, &format!("PathCchCombineEx-{i}-m{j}f{k}"), Some(format!("{} {}", hx(h), b.show())));
                let mut b = Big::new(&ins[i]);
                let h = cch::append_ex(&mut b, MAX_PATH, &ins[i][..], Some(&m[..]), f, &mut Big::filled());
                c.line(&nat, &format!("PathCchAppendEx-{i}-m{j}f{k}"), Some(format!("{} {}", hx(h), b.show())));
            }
        }
    }
    let ca = w(b"C:\\a");
    let bb = w(b"b");
    type Arg<'a> = (&'a str, Option<&'a [u16]>, Option<&'a [u16]>, usize, u32);
    let args: [Arg; 11] = [
        ("nulla", None, Some(&bb), MAX_PATH, 0),
        ("nullb", Some(&ca), None, MAX_PATH, 0),
        ("nullab", None, None, MAX_PATH, 0),
        ("size0", Some(&ca), Some(&bb), 0, 0),
        ("size5", Some(&ca), Some(&bb), 5, 0),
        ("size6", Some(&ca), Some(&bb), 6, 0),
        ("size7", Some(&ca), Some(&bb), 7, 0),
        ("max", Some(&ca), Some(&bb), 0x8000, 0),
        ("over", Some(&ca), Some(&bb), 0x8001, 0),
        ("badflag", Some(&ca), Some(&bb), MAX_PATH, 0x100),
        ("conflict", Some(&ca), Some(&bb), MAX_PATH, 6),
    ];
    for (t, a, b, n, f) in args {
        let mut o = Big::filled();
        let h = cch::combine_ex(&mut o, n, a, b, f, &mut Big::filled());
        c.line(&nat, &format!("PathCchCombineEx-arg-{t}"), Some(format!("{} {}", hx(h), o.show())));
    }
    let mut a = vec![b'x' as u16; 150];
    a[0] = b'C' as u16;
    a[1] = b':' as u16;
    a[2] = b'\\' as u16;
    let b = vec![b'x' as u16; 150];
    for (t, f) in [("plain", 0), ("allow", 1)] {
        let mut o = Big::filled();
        let h = cch::combine_ex(&mut o, 0x8000, Some(&a[..]), Some(&b[..]), f, &mut Big::filled());
        c.line(&nat, &format!("PathCchCombineEx-long-{t}"), Some(format!("{} {}", hx(h), o.show())));
    }
    c.done("PathCch");
}

// ------------------------------------------------------------ known folders

use shell::hr;
use shell::known::{self, Fixed, PathBuf, Sys};

/// The native runner's system, in the probe's printed form (`%P%` for the
/// profile): its User Shell Folders values as the registry family dumped
/// them, expanded the way the process environment expands them.
struct Runner {
    hkcu: BTreeMap<String, String>,
    hklm: BTreeMap<String, String>,
}

impl Runner {
    fn new(nat: &BTreeMap<String, String>) -> Runner {
        let _ = nat;
        let mut hkcu = BTreeMap::new();
        let mut hklm = BTreeMap::new();
        for l in NATIVE.lines() {
            for (prefix, map) in [("observe hkcu-usf- [", &mut hkcu), ("observe hklm-usf- [", &mut hklm)] {
                if let Some(rest) = l.strip_prefix(prefix) {
                    let (name, rest) = rest.split_once("] ").unwrap();
                    let v = rest.split_once(" [").unwrap().1.trim_end_matches(']');
                    let v = v
                        .replace("%USERPROFILE%", "%P%")
                        .replace("%ProgramData%", "C:\\ProgramData")
                        .replace("%PUBLIC%", "C:\\Users\\Public");
                    map.insert(name.replace("\\u0020", " "), v);
                }
            }
        }
        Runner { hkcu, hklm }
    }
}

impl Sys for Runner {
    fn fixed(&mut self, f: Fixed, out: &mut PathBuf) -> bool {
        let s = match f {
            Fixed::Windows => "C:\\Windows",
            Fixed::ProgramFiles => "C:\\Program Files",
            Fixed::ProgramFilesX86 => "C:\\Program Files (x86)",
            Fixed::CommonFiles => "C:\\Program Files\\Common Files",
            Fixed::CommonFilesX86 => "C:\\Program Files (x86)\\Common Files",
            Fixed::ProgramData => "C:\\ProgramData",
            Fixed::Profile => "%P%",
            Fixed::Public => "C:\\Users\\Public",
            Fixed::UserProfiles => "C:\\Users",
            _ => return false,
        };
        out.clear();
        out.push_str(s)
    }

    fn redirect(&mut self, common: bool, name: &str, out: &mut PathBuf) -> bool {
        let m = if common { &self.hklm } else { &self.hkcu };
        match m.get(name) {
            Some(v) => {
                out.clear();
                out.push_str(v)
            }
            None => false,
        }
    }
}

fn shown(p: &PathBuf) -> String {
    format!("[{}]", String::from_utf16(p.units()).unwrap())
}

#[test]
fn known_folder_paths_match_the_native_run() {
    let nat = native();
    let mut sys = Runner::new(&nat);
    let mut c = Check::default();
    let ids: Vec<(String, String)> =
        nat.keys().filter_map(|k| k.strip_prefix("kf-dontverify-").map(|s| (s.to_string(), k.clone()))).collect();
    assert!(ids.len() > 140);
    for (sym, _) in &ids {
        let Some(i) = known::by_symbol(sym) else {
            // Not a FolderDescriptions entry natively: unknown to Windows too.
            c.line(&nat, &format!("kf-dontverify-{sym}"), Some("0x80070002 null".into()));
            continue;
        };
        for (tag, flags) in [
            ("kf-dontverify", known::kf::DONT_VERIFY),
            ("kf-default", known::kf::DEFAULT_PATH | known::kf::DONT_VERIFY),
            ("kf-noalias", known::kf::NO_ALIAS | known::kf::DONT_VERIFY),
            ("kf-dontunexpand", known::kf::DONT_UNEXPAND | known::kf::DONT_VERIFY),
            ("kf-notparent", known::kf::NOT_PARENT_RELATIVE | known::kf::DONT_VERIFY),
        ] {
            let mut p = PathBuf::new();
            let r = match known::path(i, flags, &mut sys, &mut p) {
                Ok(()) => format!("0x0 {} alloc-extra=0 didalloc=1", shown(&p)),
                Err(h) => format!("{} null", hx(h)),
            };
            c.line(&nat, &format!("{tag}-{sym}"), Some(r));
        }
    }
    // CSIDLs with CSIDL_FLAG_DONT_VERIFY: the path, or the error with the
    // buffer untouched.
    for cs in 0..0x40u32 {
        let r = match known::by_csidl(cs) {
            known::Csidl::Invalid => format!("{} untouched tail=0", hx(hr::E_INVALIDARG)),
            known::Csidl::Virtual => format!("{} untouched tail=0", hx(hr::E_FAIL)),
            known::Csidl::Folder(i) => {
                let mut p = PathBuf::new();
                match known::path(i, known::kf::DONT_VERIFY, &mut sys, &mut p) {
                    Ok(()) => format!("0x0 {} tail=0", shown(&p)),
                    Err(h) => format!("{} untouched tail=0", hx(h)),
                }
            }
        };
        c.line(&nat, &format!("csidl-dontverify-{:04x}", cs | 0x4000), Some(r));
    }
    c.done("known folders");
}
