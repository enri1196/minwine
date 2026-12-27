//! icacls against native run 50122810967 (D951): each case of the run on
//! an object of `<B>\g\` (the grant, deny, remove, merge, replace and
//! trustee cases, with the display after each) and the command-line error
//! cases, run over an in-memory file system, compared with what Windows
//! printed, the exit code it returned and the DACL it left.

extern crate std;

use std::collections::BTreeMap;
use std::string::{String, ToString};
use std::vec::Vec;
use std::{format, vec};

use crate::acl::{Ace, Acl, Sid};
use crate::engine::{self, Entry, System};
use crate::perm;

const EVIDENCE: &str = include_str!("../../../docs/m11-evidence/icacls/run-50122810967/m11_icacls_probe-stdout.txt");
/// What `<B>` stood for in the run: its length sets the indentation.
const BASE: &str = "C:\\ProgramData\\MinwineIcacls";

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn sid_bytes(s: &Sid) -> Vec<u8> {
    s.0[..s.1].to_vec()
}

/// An ACL's bytes from SDDL `D:` text.
fn dacl_of(sddl: &str) -> (u16, Vec<u8>) {
    let u = w(sddl);
    let mut sd = vec![0u8; 4096];
    let n = rtl::sddl::convert(&|i| u[i], u.len(), &mut |o, b| sd[o..o + b.len()].copy_from_slice(b)).unwrap();
    sd.truncate(n);
    let control = u16::from_le_bytes([sd[2], sd[3]]);
    let o = u32::from_le_bytes([sd[16], sd[17], sd[18], sd[19]]) as usize;
    let size = usize::from(u16::from_le_bytes([sd[o + 2], sd[o + 3]]));
    (control, sd[o..o + size].to_vec())
}

#[derive(Clone)]
struct Obj {
    dir: bool,
    control: u16,
    /// The whole DACL, inherited entries included.
    dacl: Vec<u8>,
    /// The entries inherited from the parent.
    inherited: Vec<u8>,
    sacl: Option<Vec<u8>>,
    /// Its name as created.
    name: Vec<u16>,
}

const FILE_INHERITED: &str = "D:AI(A;ID;FA;;;SY)(A;ID;FA;;;BA)(A;ID;0x1200a9;;;BU)";
const DIR_INHERITED: &str =
    "D:AI(A;OICIID;FA;;;SY)(A;OICIID;FA;;;BA)(A;OICIIOID;GA;;;CO)(A;OICIID;0x1200a9;;;BU)(A;CIID;DCLCRPCR;;;BU)";

impl Obj {
    fn new(dir: bool) -> Obj {
        let (control, dacl) = dacl_of(if dir { DIR_INHERITED } else { FILE_INHERITED });
        Obj { dir, control, dacl: dacl.clone(), inherited: dacl, sacl: None, name: Vec::new() }
    }
}

#[derive(Default)]
struct Fake {
    objects: BTreeMap<Vec<u16>, Obj>,
    out: Vec<u8>,
    err: Vec<u8>,
    found: Vec<(Vec<u16>, bool)>,
}

/// `*` and `?` matching, for the fake's directory listing.
fn glob(p: &[u16], s: &[u16]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some((&0x2A, rest)) => (0..=s.len()).any(|i| glob(rest, &s[i..])),
        Some((&c, rest)) => s.split_first().is_some_and(|(&d, srest)| (c == 0x3F || c == d) && glob(rest, srest)),
    }
}

fn upper(p: &[u16]) -> Vec<u16> {
    p.iter().map(|&u| if (97..=122).contains(&u) { u - 32 } else { u }).collect()
}

impl Fake {
    fn get(&self, path: &[u16]) -> Result<&Obj, u32> {
        let mut p = upper(path);
        if p.len() > 3 && p.last() == Some(&u16::from(b'\\')) {
            p.pop();
        }
        if let Some(o) = self.objects.get(&p) {
            return Ok(o);
        }
        let parent = p.iter().rposition(|&u| u == u16::from(b'\\')).map(|i| p[..i].to_vec()).unwrap_or_default();
        if self.objects.get(&parent).is_some_and(|o| o.dir) { Err(2) } else { Err(3) }
    }
}

impl System for Fake {
    type Data = Vec<u8>;

    fn out(&mut self, b: &[u8]) {
        self.out.extend_from_slice(b);
    }

    fn err(&mut self, b: &[u8]) {
        self.err.extend_from_slice(b);
    }

    fn sid_of_name(&mut self, name: &[u16]) -> Result<Sid, u32> {
        let (s, _) = rtl::account::by_name(name).ok_or(1332u32)?;
        let mut out = ([0u8; 68], s.1);
        out.0[..s.1].copy_from_slice(&s.0[..s.1]);
        Ok(out)
    }

    fn sid_of_string(&mut self, s: &[u16]) -> Result<Sid, u32> {
        let (b, n) = rtl::sidstr::parse(s, None)?;
        let mut out = ([0u8; 68], n);
        out.0[..n].copy_from_slice(&b[..n]);
        Ok(out)
    }

    fn name_of_sid(&mut self, sid: &[u8], out: &mut dyn FnMut(u16)) -> Result<(), u32> {
        let a = rtl::account::by_sid(sid).ok_or(1332u32)?;
        if !a.domain.is_empty() {
            a.domain.encode_utf16().for_each(&mut *out);
            out(u16::from(b'\\'));
        }
        a.name.encode_utf16().for_each(out);
        Ok(())
    }

    fn machine_domain(&mut self) -> Option<Sid> {
        None
    }

    fn attributes(&mut self, path: &[u16]) -> Result<bool, u32> {
        self.get(path).map(|o| o.dir)
    }

    fn security(&mut self, path: &[u16], info: u32, sd: &mut [u8]) -> Result<usize, u32> {
        let o = self.get(path)?.clone();
        let mut control = 0x8000u16;
        let mut tail = Vec::new();
        let (mut sacl_at, mut dacl_at) = (0u32, 0u32);
        if info & engine::LABEL != 0
            && let Some(s) = &o.sacl
        {
            control |= 0x10;
            sacl_at = 20 + tail.len() as u32;
            tail.extend_from_slice(s);
        }
        if info & engine::DACL != 0 {
            control |= 0x4 | (o.control & 0x1400);
            dacl_at = 20 + tail.len() as u32;
            tail.extend_from_slice(&o.dacl);
        }
        let mut b = vec![1, 0];
        b.extend(control.to_le_bytes());
        b.extend([0u8; 8]);
        b.extend(sacl_at.to_le_bytes());
        b.extend(dacl_at.to_le_bytes());
        b.extend(tail);
        sd[..b.len()].copy_from_slice(&b);
        Ok(b.len())
    }

    fn set_security(
        &mut self,
        path: &[u16],
        info: u32,
        _owner: Option<&[u8]>,
        dacl: Option<&[u8]>,
        sacl: Option<&[u8]>,
    ) -> Result<(), u32> {
        self.get(path)?;
        let mut p = upper(path);
        if p.len() > 3 && p.last() == Some(&u16::from(b'\\')) {
            p.pop();
        }
        let o = self.objects.get_mut(&p).unwrap();
        if let Some(d) = dacl {
            let given = Acl::decode(d).unwrap();
            if info & engine::PROTECTED_DACL != 0 {
                o.dacl = d.to_vec();
                o.control = 0x1400;
            } else {
                // Windows: the explicit entries given, then what the parent
                // passes down again.
                let mut all = Acl::default();
                for a in given.iter().filter(|a| !a.inherited()) {
                    all.push(*a).unwrap();
                }
                for a in Acl::decode(&o.inherited).unwrap().iter() {
                    all.push(*a).unwrap();
                }
                let mut buf = [0u8; 8192];
                let n = all.encode(&mut buf);
                o.dacl = buf[..n].to_vec();
                o.control = 0x0400;
            }
        }
        if info & engine::LABEL != 0 {
            o.sacl = sacl.filter(|s| !Acl::decode(s).unwrap().is_empty()).map(<[u8]>::to_vec);
        }
        Ok(())
    }

    fn find_first(&mut self, pattern: &[u16], e: &mut Entry) -> Result<u64, u32> {
        let p = upper(pattern);
        let at = p.iter().rposition(|&u| u == u16::from(b'\\')).unwrap();
        let (dir, pat) = (&p[..at], &p[at + 1..]);
        self.found = self
            .objects
            .iter()
            .filter(|(k, _)| k.len() > at && &k[..at] == dir && k[at] == u16::from(b'\\'))
            .filter(|(k, _)| !k[at + 1..].contains(&u16::from(b'\\')) && glob(pat, &k[at + 1..]))
            .map(|(_, o)| (o.name.clone(), o.dir))
            .collect();
        self.found.reverse();
        if self.find_next(0, e) { Ok(1) } else { Err(2) }
    }

    fn find_next(&mut self, _h: u64, e: &mut Entry) -> bool {
        let Some((name, dir)) = self.found.pop() else { return false };
        e.name[..name.len()].copy_from_slice(&name);
        e.len = name.len();
        e.dir = dir;
        true
    }

    fn find_close(&mut self, _h: u64) {}

    fn create_file(&mut self, _path: &[u16]) -> Result<(), u32> {
        Err(3)
    }

    fn write_file(&mut self, _units: &[u16]) {}

    fn read_file(&mut self, _path: &[u16]) -> Result<Vec<u8>, u32> {
        Err(2)
    }
}

/// A case of the run: its command, exit code, output lines (`o|...|LF`
/// or `|CRLF`), error lines and the SDDL it left (`sd` line).
#[derive(Debug, Default)]
struct Case {
    name: String,
    cmd: String,
    exit: u32,
    out: Vec<String>,
    err: Vec<String>,
    sd: Option<String>,
}

fn cases() -> Vec<Case> {
    let mut all: Vec<Case> = Vec::new();
    for line in EVIDENCE.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(n) = line.strip_prefix("== case ") {
            all.push(Case { name: n.into(), ..Case::default() });
            continue;
        }
        let Some(c) = all.last_mut() else { continue };
        if let Some(x) = line.strip_prefix("  cmd icacls") {
            c.cmd = x.trim_start().into();
        } else if let Some(x) = line.strip_prefix("  exit ") {
            c.exit = x.parse().unwrap();
        } else if let Some(x) = line.strip_prefix("  o|") {
            c.out.push(x.into());
        } else if let Some(x) = line.strip_prefix("  e|") {
            c.err.push(x.into());
        } else if let Some(x) = line.strip_prefix("  sd ") {
            c.sd = x.split_once(' ').map(|(_, s)| s.to_string());
        }
    }
    all
}

/// Lines as the probe wrote them: `text|LF` or `text|CRLF`.
fn lines(b: &[u8]) -> Vec<String> {
    let text: String = b.iter().map(|&c| char::from(c)).collect();
    let mut out = Vec::new();
    let mut rest = text.as_str();
    while let Some(i) = rest.find('\n') {
        let line = &rest[..i];
        out.push(match line.strip_suffix('\r') {
            Some(l) => format!("{l}|CRLF"),
            None => format!("{line}|LF"),
        });
        rest = &rest[i + 1..];
    }
    out
}

/// Run `cmd` (the probe's command after `icacls`) on `fake`.
fn run(fake: &mut Fake, cmd: &str) -> u32 {
    let line = w(&format!("icacls {}", cmd.replace("<B>", BASE)));
    let mut buf = vec![0u16; line.len() + 16];
    let mut ranges = [(0usize, 0usize); 64];
    let n = crate::cmd::split(&line, &mut buf, &mut ranges);
    let args: Vec<&[u16]> = ranges[1..n].iter().map(|&(s, e)| &buf[s..e]).collect();
    engine::run(fake, &args)
}

fn dacl_text(fake: &Fake, path: &str) -> String {
    let o = fake.get(&w(&path.replace("<B>", BASE))).unwrap();
    let mut sd = vec![1, 0];
    sd.extend((0x8004u16 | o.control).to_le_bytes());
    sd.extend([0u8; 12]);
    sd.extend(20u32.to_le_bytes());
    sd.extend(&o.dacl);
    let mut out = Vec::new();
    rtl::sddl::format(&sd, engine::DACL, None, &mut [0], &mut |u| out.push(u)).unwrap();
    String::from_utf16(&out).unwrap()
}

/// The `<B>\g\` object a command names, and whether the run showed it as
/// a directory.
fn objects() -> BTreeMap<String, bool> {
    let mut m = BTreeMap::new();
    for c in cases() {
        if let Some(first) = c.out.first()
            && let Some(rest) = first.strip_prefix("<B>\\g\\")
            && let Some((name, ace)) = rest.split_once(' ')
        {
            let _ = ace;
            m.entry(name.to_string()).or_insert(c.out.iter().any(|l| l.contains("(I)(OI)(CI)")));
        }
    }
    m
}

#[test]
fn the_grant_deny_and_remove_cases_of_run_50122810967() {
    let mut fake = Fake::default();
    let g = format!("{BASE}\\g");
    fake.objects.insert(upper(&w(&g)), Obj::new(true));
    for (name, dir) in objects() {
        fake.objects.insert(upper(&w(&format!("{g}\\{name}"))), Obj { name: w(&name), ..Obj::new(dir) });
    }
    let mut checked = 0;
    let mut failures = Vec::new();
    for c in cases() {
        if !c.cmd.starts_with("\"<B>\\g\\") || c.cmd.contains("<U") || c.cmd.contains("<C") {
            continue;
        }
        let obj = c.cmd.split('"').nth(1).unwrap().replace("<B>", BASE);
        // Objects never displayed: the directories' names say so.
        let dir = c.sd.as_deref().is_some_and(|s| s.contains("OICIID")) || obj.contains("-dir");
        let last = w(obj.rsplit('\\').next().unwrap());
        fake.objects.entry(upper(&w(&obj))).or_insert_with(|| Obj { name: last, ..Obj::new(dir) });
        // `CREATOR OWNER` granted on a file reads back as the owner, and the
        // user's own name is the runner's: neither is icacls's doing.
        let skip = c.out.iter().any(|l| l.contains("<USER>")) || c.cmd.contains("who5.txt");
        fake.out.clear();
        fake.err.clear();
        let exit = run(&mut fake, &c.cmd);
        let out: Vec<String> = lines(&fake.out).iter().map(|l| l.replace(BASE, "<B>")).collect();
        let err: Vec<String> = lines(&fake.err).iter().map(|l| l.replace(BASE, "<B>")).collect();
        let mut problems = Vec::new();
        if exit != c.exit {
            problems.push(format!("exit {exit} != {}", c.exit));
        }
        if out != c.out {
            problems.push(format!("out {out:?}\n   != {:?}", c.out));
        }
        if err != c.err {
            problems.push(format!("err {err:?}\n   != {:?}", c.err));
        }
        if let Some(want) = &c.sd {
            let obj = c.cmd.split('"').nth(1).unwrap();
            let want_d = want.find("D:").map(|i| &want[i..]).unwrap_or("");
            let want_d = want_d.find("S:").map_or(want_d, |i| &want_d[..i]);
            let got = dacl_text(&fake, obj);
            if got != want_d {
                problems.push(format!("dacl {got}\n   != {want_d}"));
            }
        }
        checked += 1;
        if !problems.is_empty() && !skip {
            failures.push(format!("{} [{}]: {}", c.name, c.cmd, problems.join("; ")));
        }
    }
    assert!(checked > 150, "{checked} cases");
    assert!(failures.is_empty(), "{} of {checked} cases differ:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn the_command_line_errors_of_run_50122810967() {
    let mut fake = Fake::default();
    fake.objects.insert(upper(&w(BASE)), Obj::new(true));
    fake.objects.insert(upper(&w(&format!("{BASE}\\err.txt"))), Obj::new(false));
    let mut failures = Vec::new();
    let mut checked = 0;
    for c in cases() {
        let usage = c.name.starts_with("usage-");
        let error = c.name.starts_with("error-") && c.cmd.contains("err.txt") || c.cmd.starts_with('/');
        let lists = c.cmd.contains("/t") && !c.cmd.contains("/t /grant");
        if !(usage || error) || c.name.contains("missing") || lists {
            continue;
        }
        fake.out.clear();
        fake.err.clear();
        let exit = run(&mut fake, &c.cmd);
        let out: Vec<String> = lines(&fake.out).iter().map(|l| l.replace(BASE, "<B>")).collect();
        let err: Vec<String> = lines(&fake.err).iter().map(|l| l.replace(BASE, "<B>")).collect();
        checked += 1;
        if (exit, &out, &err) != (c.exit, &c.out, &c.err) {
            failures.push(format!(
                "{} [{}]: exit {exit}/{}; out {out:?}\n  want {:?}\n  err {err:?}\n  want {:?}",
                c.name, c.cmd, c.exit, c.out, c.err
            ));
        }
    }
    assert!(checked > 30, "{checked} cases");
    assert!(failures.is_empty(), "{} of {checked} cases differ:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn masks_are_written_as_the_run_showed_them() {
    let mut checked = 0;
    for c in cases() {
        let Some(hex) = c.name.strip_prefix("mask-") else { continue };
        let mask = u32::from_str_radix(hex, 16).unwrap();
        let first = &c.out[0];
        let got = {
            let mut s = String::new();
            perm::format(mask, &mut |t| s.push_str(t));
            if s.is_empty() { s } else { format!("({s})") }
        };
        let shown = first.split_once("BUILTIN\\Users:").unwrap().1.trim_end_matches("|LF");
        assert_eq!(got, shown, "{}", c.name);
        checked += 1;
    }
    assert!(checked > 50);
}

#[test]
fn the_c_runtime_splits_the_sony_command_into_one_name() {
    // Run 50122810967, `sony-exact`: `\"` is a literal quote.
    let line =
        w(r#"icacls "C:\PD\Sony Interactive Entertainment Inc\4.00.00.15\" /q /grant *S-1-5-32-545:(OI)(CI)(WO,W,D)"#);
    let mut buf = vec![0u16; 256];
    let mut ranges = [(0, 0); 8];
    let n = crate::cmd::split(&line, &mut buf, &mut ranges);
    assert_eq!(n, 2);
    let (s, e) = ranges[1];
    assert_eq!(
        String::from_utf16(&buf[s..e]).unwrap(),
        r#"C:\PD\Sony Interactive Entertainment Inc\4.00.00.15" /q /grant *S-1-5-32-545:(OI)(CI)(WO,W,D)"#
    );
    let line = w(r#"x a\\"b c" d\e "f""g" \\\"h"#);
    let n = crate::cmd::split(&line, &mut buf, &mut ranges);
    let got: Vec<String> = ranges[1..n].iter().map(|&(s, e)| String::from_utf16(&buf[s..e]).unwrap()).collect();
    assert_eq!(got, [r"a\b c", r"d\e", r#"f"g"#, r#"\"h"#]);
}

#[test]
fn acl_edits_keep_the_canonical_order() {
    let sid = |a: u8, subs: &[u32]| {
        let (b, n) = rtl::sid::encode([0, 0, 0, 0, 0, a], subs);
        b[..n].to_vec()
    };
    let (users, everyone) = (sid(5, &[32, 545]), sid(1, &[0]));
    let mut acl = Acl::default();
    acl.push(Ace::new(0, perm::ID, perm::FULL, &sid(5, &[18]))).unwrap();
    acl.deny(&everyone, 0, 0x0010_0116).unwrap();
    acl.grant(&users, 0, 0x0012_0089).unwrap();
    acl.grant(&users, 0, 0x0010_0116).unwrap();
    assert_eq!(acl.len(), 3);
    assert_eq!(acl.get(1).unwrap().mask(), 0x0012_0089 | 0x0010_0116, "merged into the explicit allow");
    assert!(acl.canonical());
    // A grant of what a deny holds takes it out of the deny (SYNCHRONIZE kept,
    // then the deny with nothing else goes).
    acl.grant(&everyone, 0, 0x0010_0116).unwrap();
    assert_eq!(acl.iter().filter(|a| a.ty() == crate::acl::DENIED).count(), 0);
    acl.remove_sid(&users, true, false);
    assert!(acl.iter().all(|a| a.sid() != users.as_slice()));
    let mut bad = Acl::default();
    bad.push(Ace::new(0, 0, 1, &users)).unwrap();
    bad.push(Ace::new(1, 0, 1, &users)).unwrap();
    assert!(!bad.canonical());
    let _ = sid_bytes;
}
