//! icacls's commands carried out over a [`System`] (D951): which objects a
//! name stands for, in which order, what each mode does to them, and what
//! is printed, as native run 50122810967 showed them.
//!
//! Output is in the console's OEM code page (437 here; a character it
//! lacks is `?`, as the run showed for CJK names). An object's ACL lines
//! end in LF, every other line in CRLF.

use nt_types::abi::{Acl as AclHeader, Plain, SecurityDescriptorRelative};

use crate::acl::{self, Ace, Acl, Sid};
use crate::cmd::{self, Action, Command, Mode, Refusal};
use crate::msg;
use crate::perm::{self, CI, ID, IO, NP, OI};

/// The longest path handled (`limit icacls-paths`).
pub const MAX_PATH: usize = 2048;
/// The largest security descriptor read.
pub const MAX_SD: usize = 16384;

/// `SECURITY_INFORMATION` bits.
pub const OWNER: u32 = 0x1;
pub const DACL: u32 = 0x4;
pub const LABEL: u32 = 0x10;
pub const PROTECTED_DACL: u32 = 0x8000_0000;
pub const UNPROTECTED_DACL: u32 = 0x2000_0000;

const SE_DACL_PRESENT: u16 = 0x0004;
const SE_SACL_PRESENT: u16 = 0x0010;
const SE_DACL_PROTECTED: u16 = 0x1000;

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_NAME: u32 = 123;
const ERROR_DIRECTORY: u32 = 267;
const ERROR_NONE_MAPPED: u32 = 1332;
const ERROR_INVALID_ACL: u32 = 1336;

/// A directory entry.
#[derive(Debug)]
pub struct Entry {
    pub name: [u16; 260],
    pub len: usize,
    pub dir: bool,
}

impl Default for Entry {
    fn default() -> Self {
        Entry { name: [0; 260], len: 0, dir: false }
    }
}

/// What icacls needs from Windows. Errors are Win32 codes.
pub trait System {
    /// A whole file's bytes.
    type Data: core::ops::Deref<Target = [u8]>;
    /// Bytes for stdout and stderr.
    fn out(&mut self, b: &[u8]);
    fn err(&mut self, b: &[u8]);
    /// `LookupAccountNameW`.
    fn sid_of_name(&mut self, name: &[u16]) -> Result<Sid, u32>;
    /// `ConvertStringSidToSidW`.
    fn sid_of_string(&mut self, s: &[u16]) -> Result<Sid, u32>;
    /// `LookupAccountSidW`, as `domain\name` or `name`.
    fn name_of_sid(&mut self, sid: &[u8], out: &mut dyn FnMut(u16)) -> Result<(), u32>;
    /// The machine's domain SID, for `LA` and `LG`.
    fn machine_domain(&mut self) -> Option<Sid>;
    /// `GetFileAttributesW`: is the object a directory.
    fn attributes(&mut self, path: &[u16]) -> Result<bool, u32>;
    /// `GetNamedSecurityInfoW`: the parts `info` of the object's
    /// self-relative descriptor into `sd`, their size returned.
    fn security(&mut self, path: &[u16], info: u32, sd: &mut [u8]) -> Result<usize, u32>;
    /// `SetNamedSecurityInfoW`.
    fn set_security(
        &mut self,
        path: &[u16],
        info: u32,
        owner: Option<&[u8]>,
        dacl: Option<&[u8]>,
        sacl: Option<&[u8]>,
    ) -> Result<(), u32>;
    /// `FindFirstFileW`, `FindNextFileW`, `FindClose`.
    fn find_first(&mut self, pattern: &[u16], e: &mut Entry) -> Result<u64, u32>;
    fn find_next(&mut self, h: u64, e: &mut Entry) -> bool;
    fn find_close(&mut self, h: u64);
    /// `/save`'s file: created (or truncated), then written to.
    fn create_file(&mut self, path: &[u16]) -> Result<(), u32>;
    fn write_file(&mut self, units: &[u16]);
    /// `/restore`'s file.
    fn read_file(&mut self, path: &[u16]) -> Result<Self::Data, u32>;
}

/// Text on its way to stdout or stderr.
struct Writer {
    buf: [u8; 1024],
    n: usize,
    err: bool,
}

impl Writer {
    fn new(err: bool) -> Writer {
        Writer { buf: [0; 1024], n: 0, err }
    }

    fn byte<S: System>(&mut self, sys: &mut S, b: u8) {
        if self.n == self.buf.len() {
            self.flush(sys);
        }
        self.buf[self.n] = b;
        self.n += 1;
    }

    fn s<S: System>(&mut self, sys: &mut S, s: &str) {
        for b in s.bytes() {
            self.byte(sys, b);
        }
    }

    fn unit<S: System>(&mut self, sys: &mut S, u: u16) {
        self.byte(sys, rtl::cp437::from_unicode(u).unwrap_or(b'?'));
    }

    fn w<S: System>(&mut self, sys: &mut S, units: &[u16]) {
        for &u in units {
            self.unit(sys, u);
        }
    }

    fn num<S: System>(&mut self, sys: &mut S, v: u32) {
        let mut buf = [0u8; 24];
        let s = rtl::sidstr::decimal(u64::from(v), &mut buf);
        self.s(sys, s);
    }

    fn flush<S: System>(&mut self, sys: &mut S) {
        if self.n != 0 {
            if self.err {
                sys.err(&self.buf[..self.n]);
            } else {
                sys.out(&self.buf[..self.n]);
            }
            self.n = 0;
        }
    }
}

/// A path being built.
#[derive(Clone)]
struct Path {
    units: [u16; MAX_PATH],
    len: usize,
}

impl Path {
    fn from(units: &[u16]) -> Option<Path> {
        let mut p = Path { units: [0; MAX_PATH], len: 0 };
        p.push(units)?;
        Some(p)
    }

    fn push(&mut self, units: &[u16]) -> Option<()> {
        let end = self.len + units.len();
        self.units.get_mut(self.len..end)?.copy_from_slice(units);
        self.len = end;
        Some(())
    }

    /// `self` + `\` (unless it ends in one) + `name`.
    fn join(&self, name: &[u16]) -> Option<Path> {
        let mut p = self.clone();
        if p.len != 0 && p.units[p.len - 1] != BS {
            p.push(&[BS])?;
        }
        p.push(name)?;
        Some(p)
    }

    fn get(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

const BS: u16 = b'\\' as u16;

/// A self-relative descriptor's control, DACL (`None` absent,
/// `Some(None)` NULL) and SACL.
#[allow(clippy::type_complexity)]
fn parts(sd: &[u8]) -> (u16, Option<Option<&[u8]>>, Option<&[u8]>) {
    let head = SecurityDescriptorRelative::read_from(sd).unwrap_or_default();
    let control = head.control;
    let part = |o: u32| if o == 0 { None } else { sd.get(o as usize..) };
    let dacl = (control & SE_DACL_PRESENT != 0).then(|| part(head.dacl));
    let sacl = if control & SE_SACL_PRESENT != 0 { part(head.sacl) } else { None };
    (control, dacl, sacl)
}

/// A trustee's SID: `*` and a SID string (which must name an account), or
/// an account name.
fn resolve<S: System>(sys: &mut S, trustee: &[u16]) -> Result<Sid, u32> {
    if let Some(s) = trustee.strip_prefix(&[u16::from(b'*')]) {
        let sid = sys.sid_of_string(s)?;
        sys.name_of_sid(&sid.0[..sid.1], &mut |_| {}).map_err(|_| ERROR_NONE_MAPPED)?;
        return Ok(sid);
    }
    sys.sid_of_name(trustee)
}

/// `/setintegritylevel`'s spec: its flags and level RID.
fn level(spec: &[u16]) -> Option<(u8, u32)> {
    let (f, rest) = perm::flags(spec).ok()?;
    let rid = [("L", 4096), ("Low", 4096), ("M", 8192), ("Medium", 8192), ("H", 12288), ("High", 12288)]
        .iter()
        .find(|(n, _)| perm::eq_ignore_case(rest, n))?
        .1;
    Some((f, rid))
}

/// The flags of a `/grant` or `/deny` spec on an object (run 50122810967,
/// `grant-dir-*`, `grant-combo-*`): on a file, inheritance flags drop the
/// entry; `IO` without `OI` or `CI` drops it; `NP` without them is cleared.
fn applied_flags(flags: u8, is_dir: bool) -> Option<u8> {
    let inherit = flags & (OI | CI) != 0;
    if (!is_dir && inherit) || (flags & IO != 0 && !inherit) {
        return None;
    }
    Some(if inherit { flags } else { flags & !NP })
}

/// What happened to one object.
enum Done {
    Counted,
    Uncounted,
}

struct Run<'r, 'a, S: System> {
    sys: &'r mut S,
    cmd: &'r Command<'a>,
    sids: [Option<Sid>; cmd::MAX_ACTIONS],
    subs: [(Sid, Sid); cmd::MAX_SUBS],
    target: Sid,
    ok: u32,
    failed: u32,
    exit: u32,
    stop: bool,
    found: bool,
    base: usize,
}

/// Run icacls with `args` (without the program name); returns the exit
/// code.
pub fn run<S: System>(sys: &mut S, args: &[&[u16]]) -> u32 {
    let mut out = Writer::new(false);
    let mut err = Writer::new(true);
    let cmd = match cmd::parse(args) {
        Ok(c) => c,
        Err(r) => {
            let code = match r {
                Refusal::Usage(code) => {
                    usage(sys, &mut out);
                    code
                }
                Refusal::FirstParameter => {
                    usage(sys, &mut out);
                    err.s(sys, msg::FIRST_PARAMETER);
                    err.s(sys, "\r\n");
                    ERROR_INVALID_PARAMETER
                }
                Refusal::Invalid(a) => {
                    err.s(sys, "Invalid parameter \"");
                    err.w(sys, a);
                    err.s(sys, "\"\r\n");
                    ERROR_INVALID_PARAMETER
                }
                Refusal::SubstituteAlone => {
                    summary(sys, &mut out, 0, 0);
                    out.s(sys, msg::SUBSTITUTE_ALONE);
                    out.s(sys, "\r\n");
                    u32::MAX
                }
            };
            out.flush(sys);
            err.flush(sys);
            return code;
        }
    };
    let none: Sid = ([0; 68], 0);
    let mut r = Run {
        sys,
        cmd: &cmd,
        sids: [None; cmd::MAX_ACTIONS],
        subs: [(none, none); cmd::MAX_SUBS],
        target: none,
        ok: 0,
        failed: 0,
        exit: 0,
        stop: false,
        found: false,
        base: 0,
    };
    if let Some(code) = r.prepare() {
        return code;
    }
    r.objects();
    if cmd.mode == Mode::FindSid && !r.found {
        r.line_out(&[], msg::NO_SID_FOUND);
    }
    summary(r.sys, &mut out, r.ok, r.failed);
    out.flush(r.sys);
    if r.stop { r.exit } else { 0 }
}

fn usage<S: System>(sys: &mut S, out: &mut Writer) {
    for line in msg::USAGE.lines() {
        out.s(sys, line);
        out.s(sys, "\r\n");
    }
}

fn summary<S: System>(sys: &mut S, out: &mut Writer, ok: u32, failed: u32) {
    out.s(sys, "Successfully processed ");
    out.num(sys, ok);
    out.s(sys, " files; Failed processing ");
    out.num(sys, failed);
    out.s(sys, " files\r\n");
    out.flush(sys);
}

impl<S: System> Run<'_, '_, S> {
    /// `<units><text>` CRLF on stdout.
    fn line_out(&mut self, units: &[u16], text: &str) {
        let mut w = Writer::new(false);
        w.w(self.sys, units);
        w.s(self.sys, text);
        w.s(self.sys, "\r\n");
        w.flush(self.sys);
    }

    /// `<units>: <message>` CRLF on stderr (`<message>` alone without
    /// units).
    fn line_err(&mut self, units: Option<&[u16]>, code: u32) {
        let mut w = Writer::new(true);
        if let Some(u) = units {
            w.w(self.sys, u);
            w.s(self.sys, ": ");
        }
        match msg::error_text(code) {
            Some(t) => w.s(self.sys, t),
            None => {
                w.s(self.sys, "Error ");
                w.num(self.sys, code);
                w.s(self.sys, ".");
            }
        }
        w.s(self.sys, "\r\n");
        w.flush(self.sys);
    }

    /// The summary and `code`, for a command that stops before its
    /// objects.
    fn stop_with(&mut self, ok: u32, failed: u32, code: u32) -> Option<u32> {
        let mut out = Writer::new(false);
        summary(self.sys, &mut out, ok, failed);
        Some(code)
    }

    /// Resolve the trustees and open the files a command needs before its
    /// objects; `Some(exit code)` when it cannot go on.
    fn prepare(&mut self) -> Option<u32> {
        let cmd = self.cmd;
        match cmd.mode {
            Mode::Modify => {
                for (i, a) in cmd.actions().enumerate() {
                    match *a {
                        Action::Grant { trustee, .. } | Action::Deny { trustee, .. } => {
                            match resolve(self.sys, trustee) {
                                Ok(s) => self.sids[i] = Some(s),
                                Err(e) => {
                                    self.line_err(Some(trustee), e);
                                    return self.stop_with(0, 1, e);
                                }
                            }
                        }
                        Action::Remove { trustee, .. } => match resolve(self.sys, trustee) {
                            Ok(s) => self.sids[i] = Some(s),
                            Err(e) => return self.stop_with(0, 0, e),
                        },
                        Action::Integrity(spec) => {
                            if level(spec).is_none() {
                                self.line_err(Some(spec), ERROR_INVALID_PARAMETER);
                                return self.stop_with(0, 1, ERROR_INVALID_PARAMETER);
                            }
                        }
                        Action::Inheritance(_) => {}
                    }
                }
            }
            Mode::SetOwner => match resolve(self.sys, cmd.arg) {
                Ok(s) => self.target = s,
                Err(e) => {
                    self.line_err(None, e);
                    return self.stop_with(0, 0, e);
                }
            },
            Mode::FindSid => match resolve(self.sys, cmd.arg) {
                Ok(s) => self.target = s,
                Err(e) => {
                    self.line_out(&[], msg::NO_SID_FOUND);
                    return self.stop_with(0, 0, e);
                }
            },
            Mode::Save => {
                if self.sys.create_file(cmd.arg).is_err() {
                    let mut w = Writer::new(true);
                    w.s(self.sys, msg::NO_SUCH_FILE);
                    w.s(self.sys, "\r\n");
                    w.flush(self.sys);
                    return self.stop_with(0, 0, ERROR_INVALID_PARAMETER);
                }
                self.base = cmd.name.iter().rposition(|&u| u == BS).map_or(0, |p| p + 1);
            }
            Mode::Restore => {
                for i in 0..cmd.n_subs {
                    let (old, new) = cmd.subs[i];
                    match (resolve(self.sys, old), resolve(self.sys, new)) {
                        (Ok(o), Ok(n)) => self.subs[i] = (o, n),
                        (Err(e), _) | (_, Err(e)) => {
                            self.line_err(None, e);
                            return self.stop_with(0, 0, e);
                        }
                    }
                }
                return Some(self.restore());
            }
            Mode::Display | Mode::Verify | Mode::Reset => {}
        }
        None
    }

    /// Fail on object `path` with `code`.
    fn fail(&mut self, path: &[u16], code: u32) {
        self.line_err(Some(path), code);
        self.failed += 1;
        if !self.cmd.continue_on_error {
            self.stop = true;
            self.exit = code;
        }
    }

    /// The objects the name stands for, in run 50122810967's order.
    fn objects(&mut self) {
        let name = self.cmd.name;
        if name.iter().any(|&u| b"\"<>|".iter().any(|&c| u == u16::from(c))) {
            return self.fail(name, ERROR_INVALID_NAME);
        }
        if name.is_empty() {
            return self.fail(name, ERROR_PATH_NOT_FOUND);
        }
        let split = name.iter().rposition(|&u| u == BS || u == u16::from(b'/')).map_or(0, |p| p + 1);
        let (dir, last) = name.split_at(split);
        let Some(dir) = Path::from(dir) else { return self.fail(name, ERROR_INVALID_NAME) };
        let wild = last.iter().any(|&u| u == u16::from(b'*') || u == u16::from(b'?'));
        if wild {
            return self.pattern(&dir, last, true, name);
        }
        let is_dir = match self.sys.attributes(name) {
            Ok(d) => d,
            Err(e) => return self.fail(name, e),
        };
        if name.last() == Some(&BS) && !is_dir {
            return self.fail(name, ERROR_DIRECTORY);
        }
        if !self.cmd.tree {
            return self.object(name, is_dir);
        }
        if is_dir {
            self.object(name, true);
            if let Some(p) = Path::from(name) {
                self.tree(&p);
            }
        } else {
            self.pattern(&dir, last, true, name);
        }
    }

    /// The entries of directory `dir` (`*`), each processed, then each
    /// subdirectory's the same way.
    fn tree(&mut self, dir: &Path) {
        if self.stop {
            return;
        }
        for pass in 0..2 {
            let Some(pattern) = dir.join(&[u16::from(b'*')]) else { return };
            let mut e = Entry::default();
            let h = match self.sys.find_first(pattern.get(), &mut e) {
                Ok(h) => h,
                Err(code) => {
                    if pass == 0 {
                        self.fail(pattern.get(), code);
                    }
                    return;
                }
            };
            loop {
                let name = &e.name[..e.len];
                let dots = name == [u16::from(b'.')] || name == [u16::from(b'.'); 2];
                if !dots && let Some(child) = dir.join(name) {
                    if pass == 0 {
                        self.object(child.get(), e.dir);
                    } else if e.dir {
                        self.tree(&child);
                    }
                }
                if self.stop || !self.sys.find_next(h, &mut e) {
                    break;
                }
            }
            self.sys.find_close(h);
            if self.stop {
                return;
            }
        }
    }

    /// The entries of `dir` matching `pattern`, then with `/t` those of
    /// every subdirectory. No match at the top is `ERROR_FILE_NOT_FOUND` on
    /// `shown`.
    fn pattern(&mut self, dir: &Path, pattern: &[u16], top: bool, shown: &[u16]) {
        let Some(full) = dir.clone().join_raw(pattern) else { return self.fail(shown, ERROR_INVALID_NAME) };
        let mut e = Entry::default();
        let mut matched = false;
        match self.sys.find_first(full.get(), &mut e) {
            Ok(h) => {
                loop {
                    let name = &e.name[..e.len];
                    let dots = name == [u16::from(b'.')] || name == [u16::from(b'.'); 2];
                    if !dots && let Some(child) = dir.clone().join_raw(name) {
                        matched = true;
                        self.object(child.get(), e.dir);
                    }
                    if self.stop || !self.sys.find_next(h, &mut e) {
                        break;
                    }
                }
                self.sys.find_close(h);
            }
            Err(code) if top && code != ERROR_FILE_NOT_FOUND => return self.fail(shown, code),
            Err(_) => {}
        }
        if top && !matched && !self.stop {
            return self.fail(shown, ERROR_FILE_NOT_FOUND);
        }
        if !self.cmd.tree || self.stop {
            return;
        }
        let Some(all) = dir.clone().join_raw(&[u16::from(b'*')]) else { return };
        let Ok(h) = self.sys.find_first(all.get(), &mut e) else { return };
        loop {
            let name = &e.name[..e.len];
            let dots = name == [u16::from(b'.')] || name == [u16::from(b'.'); 2];
            if e.dir
                && !dots
                && let Some(mut sub) = dir.clone().join_raw(name)
                && sub.push(&[BS]).is_some()
            {
                self.pattern(&sub, pattern, false, shown);
            }
            if self.stop || !self.sys.find_next(h, &mut e) {
                break;
            }
        }
        self.sys.find_close(h);
    }

    /// Carry out the command on one object.
    fn object(&mut self, path: &[u16], is_dir: bool) {
        if self.stop {
            return;
        }
        let r = match self.cmd.mode {
            Mode::Display => self.display(path),
            Mode::Modify => self.modify(path, is_dir),
            Mode::SetOwner => {
                let owner = self.target;
                self.sys.set_security(path, OWNER, Some(&owner.0[..owner.1]), None, None).map(|()| self.processed(path))
            }
            Mode::FindSid => self.find_sid(path),
            Mode::Verify => self.verify(path),
            Mode::Reset => {
                let mut empty = [0u8; 8];
                Acl::default().encode(&mut empty);
                self.sys
                    .set_security(path, DACL | UNPROTECTED_DACL, None, Some(&empty), None)
                    .map(|()| self.processed(path))
            }
            Mode::Save => self.save(path),
            Mode::Restore => Ok(Done::Uncounted),
        };
        match r {
            Ok(Done::Counted) => self.ok += 1,
            Ok(Done::Uncounted) => {}
            Err(code) => self.fail(path, code),
        }
    }

    /// `processed file: <path>`, unless `/q`.
    fn processed(&mut self, path: &[u16]) -> Done {
        if !self.cmd.quiet {
            let mut w = Writer::new(false);
            w.s(self.sys, msg::PROCESSED);
            w.w(self.sys, path);
            w.s(self.sys, "\r\n");
            w.flush(self.sys);
        }
        Done::Counted
    }

    /// An entry's account and notation.
    fn ace_text(&mut self, w: &mut Writer, a: &Ace) {
        let sid = a.sid();
        let mut name = [0u16; 512];
        let mut n = 0;
        let found = self
            .sys
            .name_of_sid(sid, &mut |u| {
                if let Some(slot) = name.get_mut(n) {
                    *slot = u;
                    n += 1;
                }
            })
            .is_ok();
        if found {
            w.w(self.sys, &name[..n]);
        } else {
            let mut n = 0;
            let _ = rtl::sidstr::format(sid, &mut |u| {
                if let Some(slot) = name.get_mut(n) {
                    *slot = u;
                    n += 1;
                }
            });
            w.w(self.sys, &name[..n]);
        }
        w.s(self.sys, ":");
        let f = a.flags();
        for (bit, text) in [(ID, "(I)"), (OI, "(OI)"), (CI, "(CI)"), (NP, "(NP)"), (IO, "(IO)")] {
            if f & bit != 0 {
                w.s(self.sys, text);
            }
        }
        if a.ty() == acl::LABEL {
            let mut first = true;
            w.s(self.sys, "(");
            for (bit, text) in [(1, "NW"), (2, "NR"), (4, "NX")] {
                if a.mask() & bit != 0 {
                    if !first {
                        w.s(self.sys, ",");
                    }
                    first = false;
                    w.s(self.sys, text);
                }
            }
            w.s(self.sys, ")");
            return;
        }
        let deny = a.ty() == acl::DENIED;
        let mapped = perm::map_generic(a.mask()) & !(0x0100_0000 | 0x0200_0000 | 0xE00);
        if deny && mapped == perm::FULL {
            w.s(self.sys, "(N)");
            return;
        }
        if deny {
            w.s(self.sys, "(DENY)");
        }
        let mut text = [0u8; 96];
        let mut tn = 0;
        perm::format(a.mask(), &mut |s| {
            for b in s.bytes() {
                if let Some(slot) = text.get_mut(tn) {
                    *slot = b;
                    tn += 1;
                }
            }
        });
        if tn != 0 {
            w.s(self.sys, "(");
            w.s(self.sys, core::str::from_utf8(&text[..tn]).unwrap_or(""));
            w.s(self.sys, ")");
        }
    }

    fn display(&mut self, path: &[u16]) -> Result<Done, u32> {
        let mut sd = [0u8; MAX_SD];
        let n = self.sys.security(path, DACL | LABEL, &mut sd)?;
        let (_, dacl, sacl) = parts(&sd[..n]);
        let mut w = Writer::new(false);
        w.w(self.sys, path);
        w.s(self.sys, " ");
        let dacl = match dacl {
            Some(Some(d)) => Acl::decode(d).map_err(|_| ERROR_INVALID_ACL)?,
            _ => {
                w.s(self.sys, msg::NO_PERMISSIONS);
                w.s(self.sys, "\n");
                w.flush(self.sys);
                return Ok(Done::Counted);
            }
        };
        let labels = match sacl {
            Some(s) => Acl::decode(s).map_err(|_| ERROR_INVALID_ACL)?,
            None => Acl::default(),
        };
        for (i, a) in dacl.iter().chain(labels.iter().filter(|a| a.ty() == acl::LABEL)).enumerate() {
            if i != 0 {
                for _ in 0..=path.len() {
                    w.byte(self.sys, b' ');
                }
            }
            self.ace_text(&mut w, a);
            w.s(self.sys, "\n");
        }
        // An object with entries ends with an empty line; one without
        // has its name line only.
        w.s(self.sys, "\n");
        w.flush(self.sys);
        Ok(Done::Counted)
    }

    fn modify(&mut self, path: &[u16], is_dir: bool) -> Result<Done, u32> {
        let mut sd = [0u8; MAX_SD];
        let n = self.sys.security(path, DACL, &mut sd)?;
        let (control, dacl, _) = parts(&sd[..n]);
        let mut list = match dacl {
            Some(Some(d)) => Acl::decode(d).map_err(|_| ERROR_INVALID_ACL)?,
            _ => Acl::default(),
        };
        let mut protected = control & SE_DACL_PROTECTED != 0;
        let mut dacl_changed = false;
        let mut label: Option<Option<Ace>> = None;
        let cmd = self.cmd;
        for (i, a) in cmd.actions().enumerate() {
            let sid = self.sids[i];
            let sid = sid.as_ref().map(|s| &s.0[..s.1]);
            let r = match (*a, sid) {
                (Action::Grant { flags, mask, replace, .. }, Some(sid)) => {
                    dacl_changed = true;
                    let mask = mask & !(0x0100_0000 | 0x0200_0000);
                    match applied_flags(flags, is_dir) {
                        Some(f) if mask != 0 && replace => list.grant_replace(sid, f, mask),
                        Some(f) if mask != 0 => list.grant(sid, f, mask),
                        _ => Ok(()),
                    }
                }
                (Action::Deny { flags, mask, .. }, Some(sid)) => {
                    dacl_changed = true;
                    let mask = mask & !(0x0100_0000 | 0x0200_0000);
                    match applied_flags(flags, is_dir) {
                        Some(f) if mask != 0 => list.deny(sid, f, mask),
                        _ => Ok(()),
                    }
                }
                (Action::Remove { allows, denies, .. }, Some(sid)) => {
                    dacl_changed = true;
                    list.remove_sid(sid, allows, denies);
                    Ok(())
                }
                (Action::Inheritance(which), _) => {
                    dacl_changed = true;
                    match which {
                        b'd' => {
                            let copies = list.clone();
                            for c in copies.iter().filter(|c| c.inherited()) {
                                let mut c = *c;
                                c.set_flags(c.flags() & !ID);
                                list.push(c).map_err(|_| ERROR_INVALID_ACL)?;
                            }
                            list.retain(&mut |c| !c.inherited());
                            protected = true;
                        }
                        b'r' => {
                            list.retain(&mut |c| !c.inherited());
                            protected = true;
                        }
                        _ => protected = false,
                    }
                    Ok(())
                }
                (Action::Integrity(spec), _) => {
                    if let Some((f, rid)) = level(spec) {
                        let inherit = f & (OI | CI) != 0;
                        if is_dir || !inherit {
                            let (s, n) = rtl::sid::encode([0, 0, 0, 0, 0, 16], &[rid]);
                            label = Some(if f & IO != 0 && !inherit {
                                None
                            } else {
                                Some(Ace::new(acl::LABEL, f, 1, &s[..n]))
                            });
                        }
                    }
                    Ok(())
                }
                _ => Ok(()),
            };
            r.map_err(|_| ERROR_INVALID_ACL)?;
        }
        if dacl_changed {
            let mut out = Acl::default();
            for a in list.iter() {
                if protected {
                    let mut c = *a;
                    c.set_flags(c.flags() & !ID);
                    out.push(c).map_err(|_| ERROR_INVALID_ACL)?;
                } else if !a.inherited() {
                    out.push(*a).map_err(|_| ERROR_INVALID_ACL)?;
                }
            }
            let mut bytes = [0u8; MAX_SD];
            let n = out.encode(&mut bytes);
            let info = DACL | if protected { PROTECTED_DACL } else { UNPROTECTED_DACL };
            self.sys.set_security(path, info, None, Some(&bytes[..n]), None)?;
        }
        if let Some(l) = label {
            let mut sacl = Acl::default();
            if let Some(a) = l {
                sacl.push(a).map_err(|_| ERROR_INVALID_ACL)?;
            }
            let mut bytes = [0u8; 256];
            let n = sacl.encode(&mut bytes);
            self.sys.set_security(path, LABEL, None, None, Some(&bytes[..n]))?;
        }
        Ok(self.processed(path))
    }

    fn find_sid(&mut self, path: &[u16]) -> Result<Done, u32> {
        let mut sd = [0u8; MAX_SD];
        let n = self.sys.security(path, DACL, &mut sd)?;
        let (_, dacl, _) = parts(&sd[..n]);
        if let Some(Some(d)) = dacl {
            let list = Acl::decode(d).map_err(|_| ERROR_INVALID_ACL)?;
            let target = &self.target.0[..self.target.1];
            if list.iter().any(|a| a.sid() == target) {
                self.found = true;
                let mut w = Writer::new(false);
                w.s(self.sys, "SID Found: ");
                w.w(self.sys, path);
                w.s(self.sys, ".\r\n");
                w.flush(self.sys);
            }
        }
        Ok(Done::Counted)
    }

    fn verify(&mut self, path: &[u16]) -> Result<Done, u32> {
        let mut sd = [0u8; MAX_SD];
        let n = self.sys.security(path, DACL, &mut sd)?;
        let (_, dacl, _) = parts(&sd[..n]);
        let Some(Some(d)) = dacl else {
            self.line_out(path, msg::BAD_LENGTH);
            return Ok(Done::Uncounted);
        };
        let list = Acl::decode(d).map_err(|_| ERROR_INVALID_ACL)?;
        if !list.canonical() {
            self.line_out(path, msg::NOT_CANONICAL);
            return Ok(Done::Uncounted);
        }
        Ok(self.processed(path))
    }

    fn save(&mut self, path: &[u16]) -> Result<Done, u32> {
        let mut sd = [0u8; MAX_SD];
        let n = self.sys.security(path, DACL | LABEL, &mut sd)?;
        let rel = path.get(self.base..).unwrap_or(path);
        self.sys.write_file(rel);
        self.sys.write_file(&[13, 10]);
        let domain = self.sys.machine_domain();
        let domain = domain.as_ref().map(|d| &d.0[..d.1]);
        let mut text = [0u16; 2048];
        let mut tn = 0;
        let sys = &mut *self.sys;
        // Room for conditions of 256 tokens; a longer one is refused.
        let mut words = [0u32; 256 * rtl::condition::WORDS];
        let r = rtl::sddl::format(&sd[..n], DACL | LABEL, domain, &mut words, &mut |u| {
            text[tn] = u;
            tn += 1;
            if tn == text.len() {
                sys.write_file(&text);
                tn = 0;
            }
        });
        r.map_err(|_| ERROR_INVALID_ACL)?;
        self.sys.write_file(&text[..tn]);
        self.sys.write_file(&[13, 10]);
        Ok(self.processed(path))
    }

    /// `/restore`: the file read and checked whole, then each named
    /// object's DACL (and label) set from its line.
    fn restore(&mut self) -> u32 {
        let data = match self.sys.read_file(self.cmd.arg) {
            Ok(d) => d,
            Err(_) => {
                let mut w = Writer::new(true);
                w.s(self.sys, msg::NO_SUCH_FILE);
                w.s(self.sys, "\r\n");
                w.flush(self.sys);
                self.stop_with(0, 0, ERROR_FILE_NOT_FOUND);
                return ERROR_FILE_NOT_FOUND;
            }
        };
        let data: &[u8] = &data;
        let units = |i: usize| u16::from_le_bytes([data[2 * i], data[2 * i + 1]]);
        let total = data.len() / 2;
        let start = usize::from(total > 0 && units(0) == 0xFEFF);
        // The lines, as unit ranges without their CR LF.
        let line_at = |from: usize| -> Option<(usize, usize, usize)> {
            if from >= total {
                return None;
            }
            let mut end = from;
            while end < total && units(end) != 10 {
                end += 1;
            }
            let next = end + 1;
            let end = if end > from && units(end - 1) == 13 { end - 1 } else { end };
            Some((from, end, next))
        };
        // Check every pair first.
        let mut at = start;
        let mut pairs = 0;
        while let Some((_, _, next)) = line_at(at) {
            let Some((s, e, after)) = line_at(next) else { break };
            if !sddl_ok(&|i| units(s + i), e - s) {
                self.line_err(None, ERROR_INVALID_ACL);
                self.stop_with(0, 0, ERROR_INVALID_ACL);
                return ERROR_INVALID_ACL;
            }
            pairs += 1;
            at = after;
        }
        let mut at = start;
        for _ in 0..pairs {
            let Some((ns, ne, next)) = line_at(at) else { break };
            let Some((s, e, after)) = line_at(next) else { break };
            at = after;
            let mut name = [0u16; MAX_PATH];
            let len = (ne - ns).min(MAX_PATH);
            for (i, slot) in name[..len].iter_mut().enumerate() {
                *slot = units(ns + i);
            }
            let Some(target) = Path::from(self.cmd.name).and_then(|p| p.join(&name[..len])) else { continue };
            match self.restore_one(target.get(), &|i| units(s + i), e - s) {
                Ok(()) => {
                    self.processed(target.get());
                    self.ok += 1;
                }
                Err(code) => self.fail(target.get(), code),
            }
            if self.stop {
                break;
            }
        }
        let mut out = Writer::new(false);
        summary(self.sys, &mut out, self.ok, self.failed);
        if self.stop { self.exit } else { 0 }
    }

    fn restore_one(&mut self, target: &[u16], at: &dyn Fn(usize) -> u16, len: usize) -> Result<(), u32> {
        let mut sd = [0u8; MAX_SD];
        let size = rtl::sddl::convert(at, len, &mut |o, b| {
            if let Some(d) = sd.get_mut(o..o + b.len()) {
                d.copy_from_slice(b);
            }
        })
        .map_err(|_| ERROR_INVALID_ACL)?;
        let (control, dacl, sacl) = parts(&sd[..size.min(MAX_SD)]);
        if let Some(Some(d)) = dacl {
            let list = Acl::decode(d).map_err(|_| ERROR_INVALID_ACL)?;
            let mut out = Acl::default();
            for a in list.iter() {
                let mut a = *a;
                if let Some((_, new)) = self.subs[..self.cmd.n_subs].iter().find(|(old, _)| a.sid() == &old.0[..old.1])
                    && (a.ty() == acl::ALLOWED || a.ty() == acl::DENIED)
                {
                    a = Ace::new(a.ty(), a.flags() & !ID, a.mask(), &new.0[..new.1]);
                }
                out.push(a).map_err(|_| ERROR_INVALID_ACL)?;
            }
            let protected = control & SE_DACL_PROTECTED != 0;
            let mut bytes = [0u8; MAX_SD];
            let n = out.encode(&mut bytes);
            let info = DACL | if protected { PROTECTED_DACL } else { UNPROTECTED_DACL };
            self.sys.set_security(target, info, None, Some(&bytes[..n]), None)?;
        }
        if let Some(s) = sacl {
            let n = AclHeader::read_from(s).map_or(0, |h| usize::from(h.acl_size)).min(s.len());
            self.sys.set_security(target, LABEL, None, None, Some(&s[..n]))?;
        }
        Ok(())
    }
}

/// Does the SDDL line parse?
fn sddl_ok(at: &dyn Fn(usize) -> u16, len: usize) -> bool {
    len != 0 && rtl::sddl::convert(at, len, &mut |_, _| {}).is_ok()
}

impl Path {
    /// `self` + `name`, `self` being a directory part (empty, or ending in
    /// a separator).
    fn join_raw(mut self, name: &[u16]) -> Option<Path> {
        self.push(name)?;
        Some(self)
    }
}
