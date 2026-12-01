//! Host tests of the CNG configuration (M9 Task 39, D635) against native run
//! r1 of `m9_bcrypt_config_probe` (GitHub run 46716818558, windows-2025,
//! 10.0.26100, built from 8fb8705), read with `include_str!`.
//!
//! The registry starts as r1's first dump (`registry-cfg-*` and
//! `registry-prov-*`); the families `enum`, `resolve`, `registered`, `ctx`,
//! `fn`, `provider` and `child` are replayed as the probe of 8fb8705 runs
//! them, through [`crate::config::ops`], [`crate::config::resolve`] and
//! [`crate::config::ops::deliver`] (bcrypt.dll's two-pass handling), and
//! every line is compared with r1's, token by token. No expected value is
//! typed here: the differences allowed are listed in [`ALLOWED`], each with
//! its reason, and [`compare`]'s rules (padding in `words=`, pointer bytes
//! in `wrote=`).

use crate::config::block::{Block, Kind};
use crate::config::ops::{self, Action, Buffer, Query, deliver};
use crate::config::resolve::{self, Request};
use crate::config::*;
use crate::status::*;
use std::collections::BTreeMap;
use std::format;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

const R1: &str = include_str!(
    "../../../docs/m9-evidence/task39-bcrypt-config-r1-windows/m9_bcrypt_config_probe/m9_bcrypt_config_probe-stdout.txt"
);
/// Native run r2 (GitHub run 46728267302, windows-2025, 10.0.26100, built
/// from 2bec83d; D639).
const R2: &str = include_str!(
    "../../../docs/m9-evidence/task39-bcrypt-config-r2-windows/m9_bcrypt_config_probe/m9_bcrypt_config_probe-stdout.txt"
);

/// One native run: its stdout and whether its probe has r2's additions
/// (Default's flags saved and restored, D635 item 2).
#[derive(Clone, Copy)]
struct Run {
    text: &'static str,
    r2: bool,
}

const RUN1: Run = Run { text: R1, r2: false };
const RUN2: Run = Run { text: R2, r2: true };

// ------------------------------------------------------------ a registry in memory

/// A key: values in creation order, subkeys by upcased name (minwine's
/// registry order, D305).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Node {
    name: W,
    values: Vec<(W, u32, Vec<u8>)>,
    subs: BTreeMap<W, Node>,
}

fn upper(s: &[u16]) -> W {
    s.iter().map(|&u| if (0x61..=0x7a).contains(&u) { u - 0x20 } else { u }).collect()
}

/// Components, each split at backslashes (a name with one is a path, as
/// for the registry calls).
fn split(path: &[&[u16]]) -> Vec<W> {
    path.iter().flat_map(|c| c.split(|&u| u == 0x5c).map(|s| s.to_vec())).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Mem {
    root: Node,
    /// The Schannel policy's `Functions` (D639 item 3).
    policy: Option<(u32, Vec<u8>)>,
}

impl Mem {
    fn node(&self, path: &[&[u16]]) -> Option<&Node> {
        let mut n = &self.root;
        for c in split(path) {
            n = n.subs.get(&upper(&c))?;
        }
        Some(n)
    }
    fn node_mut(&mut self, path: &[&[u16]]) -> Option<&mut Node> {
        let mut n = &mut self.root;
        for c in split(path) {
            n = n.subs.get_mut(&upper(&c))?;
        }
        Some(n)
    }
}

const NF: u32 = OBJECT_NAME_NOT_FOUND;

impl Registry for Mem {
    fn subkeys(&mut self, path: &[&[u16]]) -> Result<Vec<W>, u32> {
        Ok(self.node(path).ok_or(NF)?.subs.values().map(|n| n.name.clone()).collect())
    }
    fn get(&mut self, path: &[&[u16]], name: &[u16]) -> Result<Option<(u32, Vec<u8>)>, u32> {
        let n = self.node(path).ok_or(NF)?;
        Ok(n.values.iter().find(|v| upper(&v.0) == upper(name)).map(|v| (v.1, v.2.clone())))
    }
    fn create(&mut self, path: &[&[u16]]) -> Result<(), u32> {
        let mut n = &mut self.root;
        for c in split(path) {
            n = n.subs.entry(upper(&c)).or_insert_with(|| Node { name: c.clone(), ..Node::default() });
        }
        Ok(())
    }
    fn set(&mut self, path: &[&[u16]], name: &[u16], ty: u32, data: &[u8]) -> Result<(), u32> {
        let n = self.node_mut(path).ok_or(NF)?;
        match n.values.iter_mut().find(|v| upper(&v.0) == upper(name)) {
            Some(v) => {
                v.1 = ty;
                v.2 = data.to_vec();
            }
            None => n.values.push((name.to_vec(), ty, data.to_vec())),
        }
        Ok(())
    }
    fn delete_value(&mut self, path: &[&[u16]], name: &[u16]) -> Result<(), u32> {
        let n = self.node_mut(path).ok_or(NF)?;
        let i = n.values.iter().position(|v| upper(&v.0) == upper(name)).ok_or(NF)?;
        n.values.remove(i);
        Ok(())
    }
    fn values(&mut self, path: &[&[u16]]) -> Result<Vec<(W, u32, Vec<u8>)>, u32> {
        Ok(self.node(path).ok_or(NF)?.values.clone())
    }
    fn policy(&mut self) -> Result<Option<(u32, Vec<u8>)>, u32> {
        Ok(self.policy.clone())
    }
    fn delete_tree(&mut self, path: &[&[u16]]) -> Result<(), u32> {
        let parts = split(path);
        let (last, parent) = parts.split_last().ok_or(NF)?;
        let pr: Vec<&[u16]> = parent.iter().map(|p| &p[..]).collect();
        self.node_mut(&pr).ok_or(NF)?.subs.remove(&upper(last)).map(|_| ()).ok_or(NF)
    }
}

// ------------------------------------------------------------ r1's names and values

/// A name as the probe prints it (`put_name`): `\uXXXX` escapes,
/// `(empty)` for none.
fn unescape(s: &str) -> W {
    if s == "(empty)" {
        return W::new();
    }
    let b = s.as_bytes();
    let mut out = W::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && b.get(i + 1) == Some(&b'u') {
            out.push(u16::from_str_radix(&s[i + 2..i + 6], 16).expect("\\u escape"));
            i += 6;
        } else {
            out.push(u16::from(b[i]));
            i += 1;
        }
    }
    out
}

/// `put_name`.
fn esc(s: &[u16]) -> String {
    if s.is_empty() {
        return "(empty)".to_string();
    }
    s.iter()
        .map(|&c| {
            if c > 0x20 && c < 0x7f && c != u16::from(b'\\') {
                char::from(c as u8).to_string()
            } else {
                format!("\\u{c:04x}")
            }
        })
        .collect()
}

fn hexs(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn ws(s: &str) -> W {
    w(s)
}

/// The value of `key=` in a line's tokens.
fn field<'a>(line: &'a str, key: &str) -> &'a str {
    line.split(' ')
        .find_map(|t| t.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
        .unwrap_or_else(|| panic!("no {key}= in {line}"))
}

/// A string value as the probe prints it, or hex.
fn value_bytes(ty: u32, data: &str) -> Vec<u8> {
    if matches!(ty, 1 | 2 | 7) { unescape(data).iter().flat_map(|u| u.to_le_bytes()).collect() } else { unhex(data) }
}

/// r2's Schannel policy (`registry-policy-value SSL/00010002
/// name=Functions`): the runner's, loaded in every replay so that the
/// 0x10002 lines of r1 and r2 replay (D639 item 3).
fn r2_policy() -> (u32, Vec<u8>) {
    let l = R2.lines().find(|l| l.starts_with("observe registry-policy-value SSL/00010002 name=Functions ")).unwrap();
    let ty: u32 = field(l, "type").parse().unwrap();
    let b = value_bytes(ty, field(l, "data"));
    assert_eq!(b.len(), field(l, "len").parse::<usize>().unwrap());
    (ty, b)
}

/// r1's first dump of both trees (the registry family), as a registry.
fn r1_registry() -> Mem {
    run_registry(R1)
}

/// A run's first dump of both trees (the registry family), as a registry:
/// `Configuration` and `Providers` below the Cryptography key, with r2's
/// Schannel policy.
fn run_registry(text: &str) -> Mem {
    let mut m = Mem { policy: Some(r2_policy()), ..Mem::default() };
    for line in text.lines() {
        let (tree, rest) = if let Some(r) = line.strip_prefix("observe registry-cfg-") {
            (names::CONFIGURATION, r)
        } else if let Some(r) = line.strip_prefix("observe registry-prov-") {
            (names::PROVIDERS, r)
        } else {
            continue;
        };
        let mut t = rest.split(' ');
        let kind = t.next().unwrap();
        let path = t.next().unwrap();
        let mut comps = vec![ws(tree)];
        if path != "(root)" {
            comps.extend(path.split('/').map(unescape));
        }
        let refs: Vec<&[u16]> = comps.iter().map(|c| &c[..]).collect();
        m.create(&refs).unwrap();
        if kind == "value" {
            let name = unescape(field(line, "name"));
            let ty: u32 = field(line, "type").parse().unwrap();
            let len: usize = field(line, "len").parse().unwrap();
            let data = field(line, "data");
            let bytes = value_bytes(ty, data);
            assert_eq!(bytes.len(), len, "{line}");
            m.set(&refs, &name, ty, &bytes).unwrap();
        }
    }
    m
}

// ------------------------------------------------------------ the probe, replayed

const PAT: u32 = 0xA5A5_A5A5;
/// A resolution query; [`P::qcall`] sets its `arguments_ok`.
const RESOLVE: Query = Query::Resolve { arguments_ok: true };
/// Where the replay's "program buffer" lies (no byte of it is 0xCC).
const GOUT: u64 = 0x10_0000_0000;

#[derive(Clone, Default)]
struct Args {
    table: u32,
    ctx: Option<W>,
    iface: u32,
    func: Option<W>,
    prop: Option<W>,
    prov: Option<W>,
    mode: u32,
    flags: u32,
}

#[derive(Clone, Copy, PartialEq)]
enum PP {
    Null,
    Alloc,
    Caller,
}

/// One query's result as the program sees it.
struct Call {
    st: u32,
    /// `*pcbBuffer` after the call.
    cb: u32,
    /// The block written (allocated or into the program's buffer) and how.
    block: Option<Block>,
    action: Action,
}

impl Call {
    fn ok(&self) -> bool {
        self.st == SUCCESS
    }
    /// The program's pointer: a block was allocated.
    fn allocated(&self) -> bool {
        matches!(self.action, Action::Allocate(_))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum D {
    List,
    Cfg,
    Bytes,
    Refs,
    Reg,
}

const MS: &str = "Microsoft Primitive Provider";
const CTX: &str = "MinwineProbe39";
const CTX2: &str = "MinwineProbe39b";
const CTX3: &str = "MinwineProbe39c";
const PROV: &str = "Minwine Probe Provider";
const PROV2: &str = "Minwine Probe Provider 2";
const PROV_IMAGE: &str = "minwine_probe_absent.dll";
const PFN: &str = "MINWINEPROBEHASH";
const IFACES: [u32; 12] = INTERFACES;
const IF_CIPHER: u32 = 1;
const IF_HASH: u32 = 2;
const IF_RNG: u32 = 6;
const IF_KDF: u32 = 7;
const IF_KEM: u32 = 8;

struct P {
    r: Mem,
    a: Args,
    out: Vec<String>,
    cur: String,
    cfg0: Node,
    prov0: Node,
    /// The probe has r2's additions.
    r2: bool,
    /// Default's flags as the run found them (the probe's default_flags0_).
    default_flags0: Option<u32>,
}

fn s(x: &str) -> Option<W> {
    Some(ws(x))
}

fn hx(v: u32) -> String {
    format!("{v:#x}")
}

impl P {
    fn new() -> P {
        P::of(RUN1)
    }

    fn of(run: Run) -> P {
        let r = run_registry(run.text);
        let cfg0 = r.node(&[&ws(names::CONFIGURATION)]).unwrap().clone();
        let prov0 = r.node(&[&ws(names::PROVIDERS)]).unwrap().clone();
        P { r, a: Args::default(), out: Vec::new(), cur: String::new(), cfg0, prov0, r2: run.r2, default_flags0: None }
    }

    /// The probe's save_default_flags.
    fn save_default_flags(&mut self) {
        if self.default_flags0.is_none() {
            let b = ops::context_config(&mut self.r, LOCAL, Some(&ws("Default"))).unwrap();
            self.default_flags0 = Some(rd32(&b, 0));
        }
    }

    /// The probe's restore_default_flags: " default-flags=<status>".
    fn restore_default_flags(&mut self) {
        let v = match self.default_flags0 {
            Some(f) => hx(self.cfgctx(LOCAL, s("Default"), Some((f, 0)))),
            None => "unknown".to_string(),
        };
        self.ks("default-flags", &v);
    }

    // ---------------- output

    fn line(&mut self, fam: &str, a: &str, w: Option<&[u16]>, b: &str) {
        self.flush();
        self.cur = format!("observe {fam}");
        if !a.is_empty() {
            self.cur += &format!("-{a}");
        }
        if let Some(w) = w {
            self.cur += &format!("-{}", esc(w));
        }
        if !b.is_empty() {
            self.cur += &format!("-{b}");
        }
    }
    fn flush(&mut self) {
        if !self.cur.is_empty() {
            self.out.push(core::mem::take(&mut self.cur));
        }
    }
    fn raw(&mut self, t: &str) {
        self.cur += t;
    }
    fn sp(&mut self, k: &str) {
        self.cur += &format!(" {k}=");
    }
    fn kst(&mut self, k: &str, st: u32) {
        self.sp(k);
        self.raw(&hx(st));
    }
    fn kd(&mut self, k: &str, v: u64) {
        self.sp(k);
        self.raw(&v.to_string());
    }
    fn kx(&mut self, k: &str, v: u32) {
        self.sp(k);
        self.raw(&hx(v));
    }
    fn ks(&mut self, k: &str, v: &str) {
        self.sp(k);
        self.raw(v);
    }
    fn kcb(&mut self, k: &str, cb: u32) {
        if cb == PAT { self.ks(k, "untouched") } else { self.kd(k, u64::from(cb)) }
    }

    // ---------------- calls

    fn args(&mut self, table: u32, ctx: Option<W>, iface: u32, func: Option<W>) {
        self.a = Args { table, ctx, iface, func, prop: None, prov: None, mode: mode::UM, flags: 0 };
    }

    fn answer(&mut self, q: Query) -> Result<Block, u32> {
        let a = self.a.clone();
        let r = &mut self.r;
        match q {
            Query::Contexts => ops::enum_contexts(r, a.table),
            Query::ContextConfig => ops::context_config(r, a.table, a.ctx.as_deref()),
            Query::Functions => ops::enum_functions(r, a.table, a.ctx.as_deref(), a.iface),
            Query::FunctionConfig => ops::function_config(r, a.table, a.ctx.as_deref(), a.iface, a.func.as_deref()),
            Query::FunctionProviders => {
                ops::enum_function_providers(r, a.table, a.ctx.as_deref(), a.iface, a.func.as_deref())
            }
            Query::Property => {
                ops::query_property(r, a.table, a.ctx.as_deref(), a.iface, a.func.as_deref(), a.prop.as_deref())
            }
            Query::Resolve { .. } => resolve::resolve(
                r,
                &Request {
                    context: a.ctx.as_deref(),
                    interface: a.iface,
                    function: a.func.as_deref(),
                    provider: a.prov.as_deref(),
                    mode: a.mode,
                    flags: a.flags,
                },
            ),
            Query::Registered => ops::enum_registered(r),
            Query::Registration => ops::query_registration(r, a.prov.as_deref(), a.mode, a.iface),
        }
    }

    /// bcrypt.dll's handling of one query: `pcb` `None` is a NULL
    /// `pcbBuffer` (`STATUS_INVALID_PARAMETER` before anything else).
    fn qcall(&mut self, q: Query, pcb: Option<u32>, pp: PP) -> Call {
        let q = match q {
            Query::Resolve { .. } => {
                Query::Resolve { arguments_ok: resolve::mode_and_flags_ok(self.a.mode, self.a.flags) }
            }
            q => q,
        };
        let Some(cb_in) = pcb else {
            return Call { st: INVALID_PARAMETER, cb: PAT, block: None, action: Action::Nothing };
        };
        let ans = self.answer(q);
        let buf = match pp {
            PP::Null => Buffer::Size,
            PP::Alloc => Buffer::Allocate,
            PP::Caller => Buffer::Caller(cb_in),
        };
        let d = deliver(q, &ans, buf);
        Call { st: d.status, cb: d.size.unwrap_or(cb_in), block: ans.ok(), action: d.action }
    }

    fn klist(&mut self, k: &str, q: Query) {
        let c = self.qcall(q, Some(0), PP::Alloc);
        self.kst(k, c.st);
        if c.ok() {
            let b = c.block.unwrap();
            let names = list_names(&b);
            self.raw(&format!(":{}:", names.len()));
            let joined: Vec<String> = names.iter().map(|n| esc(n)).collect();
            self.raw(&joined.join(","));
        }
    }
    fn kcfgq(&mut self, k: &str, q: Query) {
        let c = self.qcall(q, Some(0), PP::Alloc);
        self.kst(k, c.st);
        if c.ok() {
            let b = c.block.unwrap();
            self.raw(&format!(":{}:{}", hx(rd32(&b, 0)), hx(rd32(&b, 4))));
        }
    }
    fn kstq(&mut self, k: &str, q: Query) {
        let c = self.qcall(q, Some(PAT), PP::Alloc);
        self.kst(k, c.st);
        self.raw(":");
        if c.cb == PAT { self.raw("untouched") } else { self.raw(&c.cb.to_string()) }
    }
    fn kbytesq(&mut self, k: &str, q: Query) {
        let c = self.qcall(q, Some(0), PP::Alloc);
        self.kst(k, c.st);
        if c.ok() {
            let b = c.block.unwrap();
            self.raw(&format!(":{}:{}", c.cb, hexs(&b.bytes[..b.bytes.len().min(512)])));
        }
    }
    fn kresolve(&mut self, k: &str) {
        let c = self.qcall(RESOLVE, Some(0), PP::Alloc);
        self.kst(k, c.st);
        if c.ok() {
            let b = c.block.unwrap();
            let n = rd32(&b, 0);
            self.raw(&format!(":{n}"));
            for i in 0..n.min(16) as usize {
                let r = rd64(&b, rd64(&b, 8) as usize + 8 * i) as usize;
                let f = rstr(&b, rd64(&b, r + 8) as usize);
                let p = rstr(&b, rd64(&b, r + 16) as usize);
                let um = rd64(&b, r + 40) as usize;
                let img = if um != 0 { esc(&rstr(&b, rd64(&b, um) as usize)) } else { "-".to_string() };
                self.raw(&format!(":{}/{}/{}", esc(&f), esc(&p), img));
            }
        }
    }

    /// `kwords` and `kheap` of an allocated block.
    fn kheap_words(&mut self, b: &Block, words: bool) {
        self.kd("heap", u64::from(b.size().max(ops::MIN_BLOCK)));
        if words {
            self.ks("words", &words_of(b));
        }
    }

    fn qalloc(&mut self, tag: &str, q: Query, d: D, words: bool) -> u32 {
        let c = self.qcall(q, Some(0), PP::Alloc);
        self.line(tag, "", None, "");
        self.kst("st", c.st);
        self.kcb("cb", c.cb);
        self.ks("ptr", if c.allocated() { "set" } else { "null" });
        if c.allocated() {
            let b = c.block.unwrap();
            self.kheap_words(&b, words);
            self.decode(d, tag, &b);
        }
        c.st
    }

    /// The bytes of the program's buffer of `n` bytes (filled with 0xCC)
    /// that differ from the fill after the call.
    fn wrote(c: &Call, n: u32) -> u64 {
        let b = c.block.as_ref();
        let mut buf = vec![0xCCu8; n as usize];
        match c.action {
            Action::Write => b.unwrap().write(GOUT, &mut buf),
            Action::Prefix(k) => buf[..k].copy_from_slice(&b.unwrap().bytes[..k]),
            _ => {}
        }
        buf.iter().filter(|&&x| x != 0xCC).count() as u64
    }

    fn qtwo(&mut self, tag: &str, q: Query, d: D) {
        let c1 = self.qcall(q, Some(PAT), PP::Null);
        self.line(tag, "size", None, "");
        self.kst("st", c1.st);
        self.kcb("cb", c1.cb);
        let c2 = self.qcall(q, Some(0), PP::Alloc);
        self.line(tag, "alloc", None, "");
        self.kst("st", c2.st);
        self.kcb("cb", c2.cb);
        self.ks("ptr", if c2.allocated() { "set" } else { "null" });
        if c2.allocated() {
            let b = c2.block.clone().unwrap();
            self.kheap_words(&b, true);
            self.decode(d, tag, &b);
        }
        let n = if c1.cb != PAT && c1.cb != 0 { c1.cb } else { c2.cb };
        if n == 0 {
            return;
        }
        for (k, len) in [("own", n), ("short", n - 1), ("large", n + 64)] {
            let c = self.qcall(q, Some(len), PP::Caller);
            self.line(tag, k, None, "");
            self.kst("st", c.st);
            self.kcb("cb", c.cb);
            if k != "large" {
                self.ks("ptr", "same");
            }
            self.kd("before", 0);
            self.kd("wrote", P::wrote(&c, len));
            self.kd("past", 0);
            if k == "own" && c.ok() && c.cb <= n {
                self.ks("same-layout", "yes");
            }
        }
        let c = self.qcall(q, None, PP::Alloc);
        self.line(tag, "pcb-null", None, "");
        self.kst("st", c.st);
        self.ks("ptr", "null");
        let c = self.qcall(q, Some(PAT), PP::Alloc);
        self.line(tag, "alloc-garbage-cb", None, "");
        self.kst("st", c.st);
        self.kcb("cb", c.cb);
        self.ks("ptr", if c.allocated() { "set" } else { "null" });
    }

    // ---------------- decoders (the probe's dec_*)

    fn rel(b: &Block, at: usize) -> String {
        match rd64(b, at) {
            0 => "null".to_string(),
            v => format!("@{v}"),
        }
    }

    fn names_at(b: &Block, array: usize, n: usize) -> String {
        (0..n)
            .map(|i| {
                let p = rd64(b, array + 8 * i) as usize;
                format!("@{p}:{}", esc(&rstr(b, p)))
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    fn decode(&mut self, d: D, tag: &str, b: &Block) {
        match d {
            D::List => {
                self.line(tag, "list", None, "");
                let n = rd32(b, 0) as usize;
                self.kd("count", n as u64);
                self.ks("array", &P::rel(b, 8));
                self.ks("names", &P::names_at(b, rd64(b, 8) as usize, n));
            }
            D::Cfg => {
                self.line(tag, "cfg", None, "");
                self.kx("flags", rd32(b, 0));
                self.kx("reserved", rd32(b, 4));
            }
            D::Bytes => {
                self.line(tag, "value", None, "");
                self.ks("bytes", &hexs(&b.bytes));
            }
            D::Refs => {
                self.line(tag, "refs", None, "");
                let n = rd32(b, 0) as usize;
                self.kd("count", n as u64);
                self.ks("array", &P::rel(b, 8));
                for i in 0..n {
                    let r = rd64(b, rd64(b, 8) as usize + 8 * i) as usize;
                    self.line(tag, &format!("ref{i}"), None, "");
                    self.ks("at", &format!("@{r}"));
                    self.kx("if", rd32(b, r));
                    let f = rd64(b, r + 8) as usize;
                    self.ks("fn", &format!("@{f}:{}", esc(&rstr(b, f))));
                    let p = rd64(b, r + 16) as usize;
                    self.ks("prov", &format!("@{p}:{}", esc(&rstr(b, p))));
                    let np = rd32(b, r + 24) as usize;
                    self.kd("props", np as u64);
                    self.ks("props-array", &P::rel(b, r + 32));
                    for j in 0..np {
                        let q = rd64(b, rd64(b, r + 32) as usize + 8 * j) as usize;
                        let name = esc(&rstr(b, rd64(b, q) as usize));
                        let cb = rd32(b, q + 8) as usize;
                        let v = rd64(b, q + 16) as usize;
                        let value = if cb <= 256 { hexs(&b.bytes[v..v + cb]) } else { String::new() };
                        self.ks("prop", &format!("@{q}:{name}:{cb}:@{v}:{value}"));
                    }
                    for (k, at) in [("um", r + 40), ("km", r + 48)] {
                        let g = rd64(b, at) as usize;
                        let v = if g == 0 {
                            "null".to_string()
                        } else {
                            let s = rd64(b, g) as usize;
                            format!("@{g}:@{s}:{}:{}", esc(&rstr(b, s)), hx(rd32(b, g + 8)))
                        };
                        self.ks(k, &v);
                    }
                }
            }
            D::Reg => {
                self.line(tag, "reg", None, "");
                let n = rd32(b, 0) as usize;
                self.kd("aliases", n as u64);
                self.ks("alias-array", &P::rel(b, 8));
                for i in 0..n {
                    let p = rd64(b, rd64(b, 8) as usize + 8 * i) as usize;
                    self.ks("alias", &format!("@{p}:{}", esc(&rstr(b, p))));
                }
                self.ks("um", &P::rel(b, 16));
                self.ks("km", &P::rel(b, 24));
                for (which, at) in [("um", 16), ("km", 24)] {
                    let g = rd64(b, at) as usize;
                    if g == 0 {
                        continue;
                    }
                    self.line(tag, which, None, "");
                    self.ks("at", &format!("@{g}"));
                    let s = rd64(b, g) as usize;
                    self.ks("image", &format!("@{s}:{}", esc(&rstr(b, s))));
                    let ni = rd32(b, g + 8) as usize;
                    self.kd("interfaces", ni as u64);
                    self.ks("array", &P::rel(b, g + 16));
                    for i in 0..ni {
                        let f = rd64(b, rd64(b, g + 16) as usize + 8 * i) as usize;
                        self.line(tag, which, None, &format!("if{i}"));
                        self.ks("at", &format!("@{f}"));
                        self.kx("if", rd32(b, f));
                        self.kx("flags", rd32(b, f + 4));
                        let nf = rd32(b, f + 8) as usize;
                        self.kd("functions", nf as u64);
                        self.ks("array", &P::rel(b, f + 16));
                        self.ks("names", &P::names_at(b, rd64(b, f + 16) as usize, nf));
                    }
                }
            }
        }
    }

    // ---------------- the registry, as the probe walks it

    fn regwalk(&mut self, tag: &str, n: &Node, rel: &str) {
        self.line("registry", tag, None, "key");
        self.raw(&format!(" {rel}"));
        self.kd("subkeys", n.subs.len() as u64);
        self.kd("values", n.values.len() as u64);
        for (name, ty, data) in &n.values {
            self.line("registry", tag, None, "value");
            self.raw(&format!(" {rel} name={}", esc(name)));
            self.kd("type", u64::from(*ty));
            self.kd("len", data.len() as u64);
            let shown = if matches!(ty, 1 | 2 | 7) && data.len() % 2 == 0 {
                let units: W = data.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                esc(&units)
            } else {
                assert!(data.len() <= 256);
                hexs(data)
            };
            self.ks("data", &shown);
        }
        for sub in n.subs.values() {
            let r = if rel == "(root)" { esc(&sub.name) } else { format!("{rel}/{}", esc(&sub.name)) };
            self.regwalk(tag, sub, &r);
        }
    }

    fn regtree(&mut self, tag: &str, path: &[&str]) {
        let p: Vec<W> = path.iter().map(|x| ws(x)).collect();
        let refs: Vec<&[u16]> = p.iter().map(|x| &x[..]).collect();
        let n = self.r.node(&refs).cloned().expect("dumped key");
        self.regwalk(tag, &n, "(root)");
    }

    fn cfg_restored(&self) -> bool {
        self.r.node(&[&ws(names::CONFIGURATION)]) == Some(&self.cfg0)
    }
    fn prov_restored(&self) -> bool {
        self.r.node(&[&ws(names::PROVIDERS)]) == Some(&self.prov0)
    }

    // ---------------- the exports that change the configuration

    fn create(&mut self, t: u32, n: Option<W>, cfg: Option<(u32, u32)>) -> u32 {
        st(ops::create_context(&mut self.r, t, n.as_deref(), cfg))
    }
    fn delete(&mut self, t: u32, n: Option<W>) -> u32 {
        st(ops::delete_context(&mut self.r, t, n.as_deref()))
    }
    fn cfgctx(&mut self, t: u32, n: Option<W>, cfg: Option<(u32, u32)>) -> u32 {
        st(ops::configure_context(&mut self.r, t, n.as_deref(), cfg))
    }
    fn addfn(&mut self, t: u32, c: Option<W>, i: u32, f: Option<W>, pos: u32) -> u32 {
        st(ops::add_function(&mut self.r, t, c.as_deref(), i, f.as_deref(), pos))
    }
    fn rmfn(&mut self, t: u32, c: Option<W>, i: u32, f: Option<W>) -> u32 {
        st(ops::remove_function(&mut self.r, t, c.as_deref(), i, f.as_deref()))
    }
    fn cfgfn(&mut self, t: u32, c: Option<W>, i: u32, f: Option<W>, cfg: Option<(u32, u32)>) -> u32 {
        st(ops::configure_function(&mut self.r, t, c.as_deref(), i, f.as_deref(), cfg))
    }
    #[allow(clippy::too_many_arguments)]
    fn setprop(&mut self, t: u32, c: Option<W>, i: u32, f: Option<W>, p: Option<W>, cb: u32, v: Option<&[u8]>) -> u32 {
        // bcrypt.dll reads cbValue bytes of a non-NULL value.
        let v = v.map(|v| &v[..cb as usize]);
        st(ops::set_property(&mut self.r, t, c.as_deref(), i, f.as_deref(), p.as_deref(), v))
    }
    fn addprov(&mut self, t: u32, c: Option<W>, i: u32, f: Option<W>, p: Option<W>, pos: u32) -> u32 {
        st(ops::add_function_provider(&mut self.r, t, c.as_deref(), i, f.as_deref(), p.as_deref(), pos))
    }
    fn rmprov(&mut self, t: u32, c: Option<W>, i: u32, f: Option<W>, p: Option<W>) -> u32 {
        st(ops::remove_function_provider(&mut self.r, t, c.as_deref(), i, f.as_deref(), p.as_deref()))
    }
    fn register(&mut self, n: Option<W>, flags: u32, reg: Option<&Registration>) -> u32 {
        st(ops::register_provider(&mut self.r, n.as_deref(), flags, reg))
    }
    fn unregister(&mut self, n: Option<W>) -> u32 {
        st(ops::unregister_provider(&mut self.r, n.as_deref()))
    }

    fn sweep(&mut self, fam: &str) {
        self.line(fam, "sweep", None, "");
        if self.r2 {
            self.restore_default_flags();
        }
        let v = self.rmprov(LOCAL, s("Default"), IF_HASH, s("SHA256"), s(PROV));
        self.kst("default-sha256-prov", v);
        let v = self.rmprov(LOCAL, s("Default"), IF_HASH, s("SHA256"), s(PROV2));
        self.kst("default-sha256-prov2", v);
        for (i, p) in [PROV, PROV2].into_iter().enumerate() {
            let v = self.rmprov(LOCAL, s("Default"), IF_HASH, s(PFN), s(p));
            self.kst(if i == 1 { "default-pfn-prov2" } else { "default-pfn-prov" }, v);
            let v = self.rmprov(LOCAL, s("Default"), IF_CIPHER, s("MINWINEPROBECIPHER"), s(p));
            self.kst(if i == 1 { "default-pcipher-prov2" } else { "default-pcipher-prov" }, v);
        }
        let v = self.rmfn(LOCAL, s("Default"), IF_HASH, s(PFN));
        self.kst("default-pfn", v);
        let v = self.rmfn(LOCAL, s("Default"), IF_CIPHER, s("MINWINEPROBECIPHER"));
        self.kst("default-pcipher", v);
        for (i, c) in [CTX, CTX2, CTX3].into_iter().enumerate() {
            let v = self.delete(LOCAL, s(c));
            self.kst(["ctx", "ctx2", "ctx3"][i], v);
        }
        let v = self.unregister(s(PROV));
        self.kst("prov", v);
        let v = self.unregister(s(PROV2));
        self.kst("prov2", v);
    }
}

/// The loader as the probe's runs find it (fixture of the test, not an
/// expected value): an image named `version.dll` exists, by bare name or
/// full path, and exports no table (r2's `r2_open` uses Windows'
/// version.dll); any other image is absent (`STATUS_DLL_NOT_FOUND`).
struct FakeLoader;

impl crate::config::open::Loader for FakeLoader {
    fn load(&mut self, image: &[u16]) -> Result<u64, u32> {
        let s = String::from_utf16_lossy(image).to_ascii_lowercase();
        if s == "version.dll" || s.ends_with("\\version.dll") { Ok(1) } else { Err(0xC000_0135) }
    }
    fn export(&mut self, _module: u64, _name: &str) -> Option<u64> {
        None
    }
    fn unload(&mut self, _module: u64) {}
    fn route(
        &mut self,
        _module: u64,
        _f: u64,
        _iface: u32,
        _provider: &[u16],
        _alg: &[u16],
    ) -> crate::config::open::Outcome {
        unreachable!("no image of the fixture exports a table")
    }
    fn chosen(&mut self, _alg: &[u16]) -> Option<crate::config::W> {
        None
    }
    fn choose(&mut self, _alg: &[u16], _provider: &[u16]) {}
}

impl P {
    /// bcrypt.dll's BCryptOpenAlgorithmProvider(alg, prov, 0), the handle
    /// closed again: the status.
    fn open(&mut self, alg: &str, prov: Option<&str>) -> u32 {
        let a = ws(alg);
        let found = crate::open::find_algorithm(|i| a.get(i).copied().unwrap_or(0));
        let class = found.ok().map(|i| crate::tables::ALGS[i].class);
        let primitive = || match found {
            Ok(i) => crate::open::check_flags(i, 0).err().unwrap_or(SUCCESS),
            Err(e) => e,
        };
        let p = prov.map(ws);
        if p.as_deref().is_some_and(|p| crate::open::provider_ok(|i| p.get(i).copied().unwrap_or(0))) {
            return primitive();
        }
        crate::config::open::open_algorithm(&mut self.r, &mut FakeLoader, &a, p.as_deref(), class, primitive)
    }
    fn kopen(&mut self, k: &str, alg: &str, prov: Option<&str>) {
        let v = self.open(alg, prov);
        self.kst(k, v);
    }
    /// bcrypt.dll's BCryptEnumProviders(alg): " k=<status>[:<n>:<names>]".
    fn kenump(&mut self, k: &str, alg: &str) {
        let a = ws(alg);
        let class =
            crate::open::find_algorithm(|i| a.get(i).copied().unwrap_or(0)).ok().map(|i| crate::tables::ALGS[i].class);
        let names = match crate::config::open::enum_names(&mut self.r, &a, class) {
            Some(n) => Ok(n),
            None => match class {
                Some(_) => Ok(vec![ws(crate::tables::PROVIDER)]),
                None => Err(NOT_FOUND),
            },
        };
        match names {
            Ok(n) => {
                let joined: Vec<String> = n.iter().map(|x| esc(x)).collect();
                self.kst(k, SUCCESS);
                self.raw(&format!(":{}:{}", n.len(), joined.join(":")));
            }
            Err(e) => self.kst(k, e),
        }
    }
}

fn st(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(SUCCESS)
}

fn rd32(b: &Block, at: usize) -> u32 {
    u32::from_le_bytes(b.bytes[at..at + 4].try_into().unwrap())
}
fn rd64(b: &Block, at: usize) -> u64 {
    u64::from_le_bytes(b.bytes[at..at + 8].try_into().unwrap())
}
/// The NUL-terminated string at offset `at`.
fn rstr(b: &Block, at: usize) -> W {
    b.bytes[at..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect()
}
/// A list block's names.
fn list_names(b: &Block) -> Vec<W> {
    let n = rd32(b, 0) as usize;
    (0..n).map(|i| rstr(b, rd64(b, rd64(b, 8) as usize + 8 * i) as usize)).collect()
}

/// The probe's `kwords`: each 8-byte word `@<off>` if it is a pointer,
/// else its bytes in hex; a shorter tail in hex.
fn words_of(b: &Block) -> String {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 8 <= b.bytes.len() {
        out.push(if b.pointers.contains(&i) { format!("@{}", rd64(b, i)) } else { hexs(&b.bytes[i..i + 8]) });
        i += 8;
    }
    if i < b.bytes.len() {
        out.push(hexs(&b.bytes[i..]));
    }
    out.join(".")
}

// ------------------------------------------------------------ the families (the probe of 8fb8705)

fn registration_of_prov() -> Registration {
    Registration {
        aliases: vec![ws("MinwineProbeAlias")],
        um: Some(Image {
            image: ws(PROV_IMAGE),
            interfaces: vec![
                Interface { id: IF_HASH, flags: LOCAL, functions: vec![ws(PFN), ws("SHA256")] },
                Interface { id: IF_CIPHER, flags: LOCAL, functions: vec![ws("MINWINEPROBECIPHER")] },
            ],
        }),
        km: None,
    }
}

fn fam_enum(p: &mut P) {
    p.line("begin", "enum", None, "");
    p.raw(" ");
    p.args(LOCAL, None, 0, None);
    p.qtwo("enum-contexts", Query::Contexts, D::List);
    p.line("enum", "contexts-table", None, "");
    for t in [0u32, 2, 3, 4, 0x8000_0001, 0xFFFF_FFFF] {
        p.args(t, None, 0, None);
        p.klist(&hx(t), Query::Contexts);
    }
    p.args(LOCAL, None, 0, None);
    let c = p.qcall(Query::Contexts, Some(0), PP::Alloc);
    let ctxs = list_names(c.block.as_ref().unwrap());
    for ctx in ctxs {
        p.args(LOCAL, Some(ctx.clone()), 0, None);
        p.line("enum", "ctx", Some(&ctx), "");
        p.kcfgq("cfg", Query::ContextConfig);
        for i in IFACES {
            p.args(LOCAL, Some(ctx.clone()), i, None);
            p.line("enum", "ctx", Some(&ctx), &hx(i));
            p.klist("functions", Query::Functions);
            let c = p.qcall(Query::Functions, Some(0), PP::Alloc);
            if !c.ok() {
                continue;
            }
            for f in list_names(c.block.as_ref().unwrap()) {
                p.args(LOCAL, Some(ctx.clone()), i, Some(f.clone()));
                p.line("enum", "fn", Some(&ctx), &hx(i));
                p.raw(&format!("-{}", esc(&f)));
                p.kcfgq("cfg", Query::FunctionConfig);
                p.klist("providers", Query::FunctionProviders);
            }
        }
    }
    p.args(LOCAL, s("Default"), 0, None);
    p.qtwo("enum-ctxcfg", Query::ContextConfig, D::Cfg);
    p.args(LOCAL, s("Default"), IF_HASH, None);
    p.qtwo("enum-functions", Query::Functions, D::List);
    p.args(LOCAL, s("Default"), IF_HASH, s("SHA256"));
    p.qtwo("enum-fncfg", Query::FunctionConfig, D::Cfg);
    p.qtwo("enum-fnprov", Query::FunctionProviders, D::List);
    p.line("enum", "errors", None, "");
    p.args(LOCAL, s("MinwineNoSuchContext"), 0, None);
    p.kcfgq("cfg-unknown", Query::ContextConfig);
    p.args(LOCAL, None, 0, None);
    p.kcfgq("cfg-null", Query::ContextConfig);
    p.args(LOCAL, s(""), 0, None);
    p.kcfgq("cfg-empty", Query::ContextConfig);
    p.args(LOCAL, s("default"), 0, None);
    p.kcfgq("cfg-lowercase", Query::ContextConfig);
    p.args(DOMAIN, s("Default"), 0, None);
    p.kcfgq("cfg-domain", Query::ContextConfig);
    p.args(LOCAL, s("MinwineNoSuchContext"), IF_HASH, None);
    p.klist("functions-unknown-ctx", Query::Functions);
    for i in [0u32, 9, 0x10000, 0x10005, 0xFFFF_FFFF] {
        p.args(LOCAL, s("Default"), i, None);
        p.klist(&format!("functions-if-{}", hx(i)), Query::Functions);
    }
    p.args(LOCAL, s("Default"), IF_HASH, s("MinwineNoSuchFn"));
    p.kcfgq("fncfg-unknown-fn", Query::FunctionConfig);
    p.klist("fnprov-unknown-fn", Query::FunctionProviders);
    p.args(LOCAL, s("Default"), IF_HASH, s("sha256"));
    p.kcfgq("fncfg-lowercase", Query::FunctionConfig);
    p.klist("fnprov-lowercase", Query::FunctionProviders);
    p.args(LOCAL, s("Default"), IF_HASH, None);
    p.kcfgq("fncfg-null-fn", Query::FunctionConfig);
    p.klist("fnprov-null-fn", Query::FunctionProviders);
    p.args(LOCAL, s("Default"), IF_CIPHER, s("SHA256"));
    p.klist("fnprov-wrong-if", Query::FunctionProviders);
    p.args(LOCAL, s("Default"), IF_HASH, s("SHA256"));
    p.a.prop = s("MinwineNoSuchProperty");
    p.kbytesq("prop-unknown", Query::Property);
    p.a.prop = None;
    p.kbytesq("prop-null", Query::Property);
    p.flush();
}

fn fam_resolve(p: &mut P) {
    p.line("begin", "resolve", None, "");
    p.raw(" ");
    p.args(0, None, 0, None);
    p.a.mode = mode::UM;
    p.a.flags = ALL_FUNCTIONS | ALL_PROVIDERS;
    p.qalloc("resolve-all-um", RESOLVE, D::Refs, false);
    p.args(0, None, IF_HASH, s("SHA256"));
    p.qtwo("resolve-sha256", RESOLVE, D::Refs);
    p.a.mode = mode::KM;
    p.qalloc("resolve-sha256-km", RESOLVE, D::Refs, true);
    p.a.mode = mode::MM;
    p.qalloc("resolve-sha256-mm", RESOLVE, D::Refs, true);
    let ap = ALL_PROVIDERS;
    let af = ALL_FUNCTIONS;
    let um = mode::UM;
    type Case = (&'static str, Option<&'static str>, u32, Option<&'static str>, Option<&'static str>, u32, u32);
    let cases: [Case; 32] = [
        ("mode-0", None, IF_HASH, Some("SHA256"), None, 0, 0),
        ("mode-any", None, IF_HASH, Some("SHA256"), None, mode::ANY, 0),
        ("mode-5", None, IF_HASH, Some("SHA256"), None, 5, 0),
        ("flags-all-fn", None, IF_HASH, Some("SHA256"), None, um, af),
        ("flags-all-prov", None, IF_HASH, Some("SHA256"), None, um, ap),
        ("flags-4", None, IF_HASH, Some("SHA256"), None, um, 4),
        ("flags-ffff", None, IF_HASH, Some("SHA256"), None, um, 0xFFFF),
        ("ctx-empty", Some(""), IF_HASH, Some("SHA256"), None, um, 0),
        ("ctx-default", Some("Default"), IF_HASH, Some("SHA256"), None, um, 0),
        ("ctx-lowercase", Some("default"), IF_HASH, Some("SHA256"), None, um, 0),
        ("ctx-unknown", Some("MinwineNoSuchContext"), IF_HASH, Some("SHA256"), None, um, 0),
        ("if0-aes", None, 0, Some("AES"), None, um, 0),
        ("if0-sha256", None, 0, Some("SHA256"), None, um, 0),
        ("if0-rsa", None, 0, Some("RSA"), None, um, ap),
        ("if0-ecdh-p256", None, 0, Some("ECDH_P256"), None, um, ap),
        ("if0-rng", None, 0, Some("RNG"), None, um, 0),
        ("if0-pbkdf2", None, 0, Some("PBKDF2"), None, um, 0),
        ("if0-mlkem", None, 0, Some("ML-KEM"), None, um, ap),
        ("if0-null", None, 0, None, None, um, 0),
        ("if-kdf-all", None, IF_KDF, None, None, um, af),
        ("if-kem-all", None, IF_KEM, None, None, um, af),
        ("if-ksp-all", None, 0x10001, None, None, um, af | ap),
        ("if9", None, 9, Some("SHA256"), None, um, 0),
        ("wrong-if", None, IF_CIPHER, Some("SHA256"), None, um, 0),
        ("fn-lowercase", None, IF_HASH, Some("sha256"), None, um, 0),
        ("fn-unknown", None, IF_HASH, Some("MinwineNoSuchFn"), None, um, 0),
        ("fn-empty", None, IF_HASH, Some(""), None, um, 0),
        ("prov-ms", None, IF_HASH, Some("SHA256"), Some(MS), um, 0),
        ("prov-ms-lowercase", None, IF_HASH, Some("SHA256"), Some("microsoft primitive provider"), um, 0),
        ("prov-unknown", None, IF_HASH, Some("SHA256"), Some("Minwine No Such Provider"), um, 0),
        ("prov-ksp", None, IF_HASH, Some("SHA256"), Some("Microsoft Software Key Storage Provider"), um, 0),
        ("all-hash", None, IF_HASH, None, None, um, af),
    ];
    for (k, ctx, i, f, prov, m, fl) in cases {
        p.args(0, ctx.map(ws), i, f.map(ws));
        p.a.prov = prov.map(ws);
        p.a.mode = m;
        p.a.flags = fl;
        p.line("resolve", k, None, "");
        p.kresolve("r");
    }
    p.args(0, None, IF_HASH, s("MinwineNoSuchFn"));
    let c = p.qcall(RESOLVE, Some(PAT), PP::Null);
    p.line("resolve", "size-not-found", None, "");
    p.kst("st", c.st);
    p.kcb("cb", c.cb);
    p.flush();
}

fn fam_registered(p: &mut P) {
    p.line("begin", "registered", None, "");
    p.raw(" ");
    p.args(0, None, 0, None);
    p.qtwo("registered-list", Query::Registered, D::List);
    let c = p.qcall(Query::Registered, Some(0), PP::Alloc);
    let provs = list_names(c.block.as_ref().unwrap());
    for prov in &provs {
        for m in [mode::ANY, mode::UM, mode::KM, mode::MM] {
            p.line("registered", "prov", Some(prov), &hx(m));
            for i in IFACES {
                p.args(0, None, i, None);
                p.a.prov = Some(prov.clone());
                p.a.mode = m;
                let c = p.qcall(Query::Registration, Some(PAT), PP::Null);
                p.sp(&hx(i));
                p.raw(&hx(c.st));
                p.raw(":");
                if c.cb == PAT { p.raw("untouched") } else { p.raw(&c.cb.to_string()) }
            }
        }
        for i in IFACES {
            p.args(0, None, i, None);
            p.a.prov = Some(prov.clone());
            p.a.mode = mode::ANY;
            let c = p.qcall(Query::Registration, Some(0), PP::Alloc);
            if c.ok() {
                let tag = format!("registered-reg-{}", hx(i));
                p.line("registered", "reg", Some(prov), &hx(i));
                p.kd("cb", u64::from(c.cb));
                let b = c.block.unwrap();
                p.decode(D::Reg, &tag, &b);
            }
        }
    }
    p.args(0, None, IF_HASH, None);
    p.a.prov = s(MS);
    p.a.mode = mode::UM;
    p.qtwo("registered-ms-hash", Query::Registration, D::Reg);
    p.a.mode = mode::MM;
    p.qalloc("registered-ms-hash-mm", Query::Registration, D::Reg, true);
    p.line("registered", "errors", None, "");
    let e: [(&str, Option<&str>, u32, u32); 9] = [
        ("null", None, mode::UM, IF_HASH),
        ("empty", Some(""), mode::UM, IF_HASH),
        ("unknown", Some("Minwine No Such Provider"), mode::UM, IF_HASH),
        ("lowercase", Some("microsoft primitive provider"), mode::UM, IF_HASH),
        ("mode-0", Some(MS), 0, IF_HASH),
        ("mode-5", Some(MS), 5, IF_HASH),
        ("if-0", Some(MS), mode::UM, 0),
        ("if-9", Some(MS), mode::UM, 9),
        ("if-ksp", Some(MS), mode::UM, 0x10001),
    ];
    for (k, prov, m, i) in e {
        p.args(0, None, i, None);
        p.a.prov = prov.map(ws);
        p.a.mode = m;
        let c = p.qcall(Query::Registration, Some(PAT), PP::Alloc);
        p.kst(k, c.st);
    }
    p.flush();
}

const CFG_ROOT: [&str; 2] = [names::CONFIGURATION, names::LOCAL];

fn fam_ctx(p: &mut P) {
    p.line("begin", "ctx", None, "");
    p.raw(" ");
    if p.r2 {
        p.save_default_flags();
    }
    p.sweep("ctx");
    p.line("ctx", "create", None, "");
    let v = p.create(LOCAL, s(CTX), None);
    p.kst("first", v);
    let v = p.create(LOCAL, s(CTX), None);
    p.kst("again", v);
    let v = p.create(LOCAL, s("MINWINEPROBE39"), None);
    p.kst("other-case", v);
    p.args(LOCAL, None, 0, None);
    p.line("ctx", "listed", None, "");
    p.klist("contexts", Query::Contexts);
    p.args(LOCAL, s(CTX), 0, None);
    p.qtwo("ctx-cfg", Query::ContextConfig, D::Cfg);
    p.line("ctx", "empty", None, "");
    for i in IFACES {
        p.args(LOCAL, s(CTX), i, None);
        p.klist(&hx(i), Query::Functions);
    }
    p.regtree("ctx-new", &[CFG_ROOT[0], CFG_ROOT[1], CTX]);
    let c: [(&str, u32, u32); 7] = [
        ("exclusive", EXCLUSIVE, 0),
        ("override", 0x10000, 0),
        ("both", 0x10001, 0),
        ("flag2", 2, 0),
        ("all", 0xFFFF_FFFF, 0),
        ("reserved", 0, 7),
        ("zero", 0, 0),
    ];
    for (k, f, rsv) in c {
        p.line("ctx", "configure", None, k);
        let v = p.cfgctx(LOCAL, s(CTX), Some((f, rsv)));
        p.kst("st", v);
        p.args(LOCAL, s(CTX), 0, None);
        p.kcfgq("then", Query::ContextConfig);
    }
    let ex = Some((EXCLUSIVE, 0));
    p.line("ctx", "configure-errors", None, "");
    let v = p.cfgctx(LOCAL, s(CTX), None);
    p.kst("null-config", v);
    let v = p.cfgctx(LOCAL, s("MinwineNoSuchContext"), ex);
    p.kst("unknown", v);
    let v = p.cfgctx(DOMAIN, s(CTX), ex);
    p.kst("domain", v);
    let v = p.cfgctx(0, s(CTX), ex);
    p.kst("table-0", v);
    let v = p.cfgctx(LOCAL, None, ex);
    p.kst("null-name", v);
    if p.r2 {
        // Added for r2 (D635 item 2): a NULL name configures Default; put it back.
        p.args(LOCAL, s("Default"), 0, None);
        p.kcfgq("default-then", Query::ContextConfig);
        p.restore_default_flags();
        p.kcfgq("default-restored", Query::ContextConfig);
    }
    p.cfgctx(LOCAL, s(CTX), ex);
    p.regtree("ctx-exclusive", &[CFG_ROOT[0], CFG_ROOT[1], CTX]);
    p.line("ctx", "create-config", None, "");
    p.delete(LOCAL, s(CTX2));
    let v = p.create(LOCAL, s(CTX2), Some((0x10001, 0)));
    p.kst("st", v);
    p.args(LOCAL, s(CTX2), 0, None);
    p.kcfgq("then", Query::ContextConfig);
    let v = p.delete(LOCAL, s(CTX2));
    p.kst("delete", v);
    let v = p.create(LOCAL, s(CTX2), Some((0xFFFF_FFFF, 0xFFFF_FFFF)));
    p.kst("all-flags", v);
    p.args(LOCAL, s(CTX2), 0, None);
    p.kcfgq("then", Query::ContextConfig);
    let v = p.delete(LOCAL, s(CTX2));
    p.kst("delete2", v);
    p.line("ctx", "create-errors", None, "");
    let v = p.create(DOMAIN, s(CTX2), None);
    p.kst("domain", v);
    if v == SUCCESS {
        p.delete(DOMAIN, s(CTX2));
    }
    let v = p.create(0, s(CTX2), None);
    p.kst("table-0", v);
    let v = p.create(3, s(CTX2), None);
    p.kst("table-3", v);
    let v = p.create(LOCAL, None, None);
    p.kst("null-name", v);
    let v = p.create(LOCAL, s(""), None);
    p.kst("empty-name", v);
    let v = p.create(LOCAL, s("MinwineProbe39\\sub"), None);
    p.kst("backslash", v);
    if v == SUCCESS {
        p.delete(LOCAL, s("MinwineProbe39\\sub"));
    }
    let long: String = format!("{CTX2}{}", "x".repeat(300));
    let v = p.create(LOCAL, s(&long), None);
    p.kst("long-name", v);
    let v = p.create(LOCAL, s("Default"), None);
    p.kst("default", v);
    p.line("ctx", "delete", None, "");
    let v = p.delete(LOCAL, s(CTX));
    p.kst("first", v);
    let v = p.delete(LOCAL, s(CTX));
    p.kst("again", v);
    p.args(LOCAL, s(CTX), 0, None);
    p.kcfgq("query-after", Query::ContextConfig);
    let v = p.delete(LOCAL, None);
    p.kst("null-name", v);
    let v = p.delete(DOMAIN, s(CTX));
    p.kst("domain", v);
    p.create(LOCAL, s(CTX), None);
    let v = p.addfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), PRIORITY_BOTTOM);
    p.kst("add", v);
    let v = p.delete(LOCAL, s(CTX));
    p.kst("with-function", v);
    p.args(LOCAL, s(CTX), 0, None);
    p.kcfgq("query-after2", Query::ContextConfig);
    p.delete(LOCAL, s(CTX));
    p.line("ctx", "digest", None, "");
    let r = p.cfg_restored();
    p.ks("cfg-restored", if r { "yes" } else { "no" });
    p.flush();
}

fn fn_order(p: &mut P, k: &str) {
    p.args(LOCAL, s(CTX), IF_HASH, None);
    p.klist(k, Query::Functions);
}

fn fam_fn(p: &mut P) {
    p.line("begin", "fn", None, "");
    p.raw(" ");
    p.delete(LOCAL, s(CTX));
    let v = p.create(LOCAL, s(CTX), None);
    p.line("fn", "create-ctx", None, "");
    p.kst("st", v);
    p.line("fn", "add", None, "");
    for (k, f, pos) in [
        ("sha256-bottom", "SHA256", PRIORITY_BOTTOM),
        ("sha384-top", "SHA384", PRIORITY_TOP),
        ("md5-at-1", "MD5", 1),
        ("sha1-at-100", "SHA1", 100),
        ("sha256-again-top", "SHA256", PRIORITY_TOP),
        ("lowercase-bottom", "sha256", PRIORITY_BOTTOM),
    ] {
        let v = p.addfn(LOCAL, s(CTX), IF_HASH, s(f), pos);
        p.kst(k, v);
        fn_order(p, "then");
    }
    p.regtree("fn-added", &[CFG_ROOT[0], CFG_ROOT[1], CTX]);
    p.line("fn", "add-other", None, "");
    let v = p.addfn(LOCAL, s(CTX), IF_HASH, s("MinwineNoSuchAlg"), PRIORITY_BOTTOM);
    p.kst("unknown-alg", v);
    let v = p.addfn(LOCAL, s(CTX), IF_CIPHER, s("SHA256"), PRIORITY_BOTTOM);
    p.kst("hash-name-in-cipher", v);
    for i in IFACES {
        if i == IF_HASH {
            continue;
        }
        let v = p.addfn(LOCAL, s(CTX), i, s("MinwineProbeFn"), PRIORITY_BOTTOM);
        p.kst(&hx(i), v);
    }
    let v = p.addfn(LOCAL, s(CTX), 0, s("MinwineProbeFn"), PRIORITY_BOTTOM);
    p.kst("if-0", v);
    let v = p.addfn(LOCAL, s(CTX), 9, s("MinwineProbeFn"), PRIORITY_BOTTOM);
    p.kst("if-9", v);
    let v = p.addfn(LOCAL, s(CTX), IF_HASH, None, PRIORITY_BOTTOM);
    p.kst("null-fn", v);
    let v = p.addfn(LOCAL, s(CTX), IF_HASH, s(""), PRIORITY_BOTTOM);
    p.kst("empty-fn", v);
    let v = p.addfn(LOCAL, s("MinwineNoSuchContext"), IF_HASH, s("SHA256"), PRIORITY_BOTTOM);
    p.kst("unknown-ctx", v);
    let v = p.addfn(DOMAIN, s(CTX), IF_HASH, s("SHA256"), PRIORITY_BOTTOM);
    p.kst("domain", v);
    p.line("fn", "interfaces", None, "");
    for i in IFACES {
        p.args(LOCAL, s(CTX), i, None);
        p.klist(&hx(i), Query::Functions);
    }
    p.args(LOCAL, s(CTX), IF_HASH, None);
    p.qtwo("fn-enum", Query::Functions, D::List);
    for (k, f, rsv) in [
        ("exclusive", 1u32, 0u32),
        ("override", 0x10000, 0),
        ("flag2", 2, 0),
        ("all", 0xFFFF_FFFF, 0),
        ("reserved", 0, 7),
        ("zero", 0, 0),
    ] {
        p.line("fn", "configure", None, k);
        let v = p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), Some((f, rsv)));
        p.kst("st", v);
        p.args(LOCAL, s(CTX), IF_HASH, s("SHA256"));
        p.kcfgq("then", Query::FunctionConfig);
    }
    let ex = Some((EXCLUSIVE, 0));
    p.line("fn", "configure-errors", None, "");
    let v = p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), None);
    p.kst("null-config", v);
    let v = p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA512"), ex);
    p.kst("fn-not-in-ctx", v);
    p.args(LOCAL, s(CTX), IF_HASH, s("SHA512"));
    p.kcfgq("then", Query::FunctionConfig);
    fn_order(p, "list-then");
    let v = p.cfgfn(LOCAL, s("MinwineNoSuchContext"), IF_HASH, s("SHA256"), ex);
    p.kst("unknown-ctx", v);
    let v = p.cfgfn(LOCAL, s(CTX), IF_CIPHER, s("SHA256"), ex);
    p.kst("wrong-if", v);
    p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), ex);
    p.args(LOCAL, s(CTX), IF_HASH, s("SHA256"));
    p.qtwo("fn-cfg", Query::FunctionConfig, D::Cfg);
    p.regtree("fn-configured", &[CFG_ROOT[0], CFG_ROOT[1], CTX]);
    let v4: [u8; 4] = [1, 2, 3, 4];
    let v9: [u8; 9] = [9, 8, 7, 6, 5, 4, 3, 2, 1];
    let text: Vec<u8> = "text\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    p.line("fn", "property-set", None, "");
    let sha256 = || s("SHA256");
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, sha256(), s("MinwineProp"), 4, Some(&v4));
    p.kst("four", v);
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, sha256(), s("MinwineStr"), text.len() as u32, Some(&text));
    p.kst("string", v);
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, sha256(), s("MinwineEmpty"), 0, Some(&v4));
    p.kst("zero-length", v);
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, sha256(), s("MinwineNullValue"), 4, None);
    p.kst("null-value", v);
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, sha256(), s("MinwineNullZero"), 0, None);
    p.kst("null-zero", v);
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, sha256(), None, 4, Some(&v4));
    p.kst("null-name", v);
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, sha256(), s(""), 4, Some(&v4));
    p.kst("empty-name", v);
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA512"), s("MinwineProp"), 4, Some(&v4));
    p.kst("fn-not-in-ctx", v);
    let v = p.setprop(LOCAL, s("MinwineNoSuchContext"), IF_HASH, sha256(), s("MinwineProp"), 4, Some(&v4));
    p.kst("unknown-ctx", v);
    p.args(LOCAL, s(CTX), IF_HASH, sha256());
    p.a.prop = s("MinwineProp");
    p.qtwo("fn-prop", Query::Property, D::Bytes);
    p.line("fn", "property-get", None, "");
    for pn in
        ["MinwineStr", "MinwineEmpty", "MinwineNullValue", "MinwineNullZero", "minwineprop", "MinwineNoSuchProperty"]
    {
        p.args(LOCAL, s(CTX), IF_HASH, sha256());
        p.a.prop = s(pn);
        let c = p.qcall(Query::Property, Some(0), PP::Alloc);
        p.sp("p");
        p.raw(&format!("{pn}:{}:{}", hx(c.st), c.cb));
        if c.ok() {
            p.raw(&format!(":{}", hexs(&c.block.unwrap().bytes)));
        }
    }
    p.line("fn", "property-replace", None, "");
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, sha256(), s("MinwineProp"), 9, Some(&v9));
    p.kst("nine", v);
    p.args(LOCAL, s(CTX), IF_HASH, sha256());
    p.a.prop = s("MinwineProp");
    p.kbytesq("then", Query::Property);
    p.regtree("fn-properties", &[CFG_ROOT[0], CFG_ROOT[1], CTX]);
    p.line("fn", "property-remove", None, "");
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, sha256(), s("MinwineProp"), 0, None);
    p.kst("null-zero-existing", v);
    p.args(LOCAL, s(CTX), IF_HASH, sha256());
    p.a.prop = s("MinwineProp");
    p.kbytesq("then", Query::Property);
    p.line("fn", "providers", None, "");
    p.args(LOCAL, s(CTX), IF_HASH, sha256());
    p.klist("before", Query::FunctionProviders);
    let v = p.addprov(LOCAL, s(CTX), IF_HASH, sha256(), s(MS), PRIORITY_TOP);
    p.kst("add-ms", v);
    p.klist("then", Query::FunctionProviders);
    let v = p.addprov(LOCAL, s(CTX), IF_HASH, sha256(), s("Minwine No Such Provider"), PRIORITY_TOP);
    p.kst("add-unregistered", v);
    p.klist("then", Query::FunctionProviders);
    let v = p.addprov(LOCAL, s(CTX), IF_HASH, sha256(), s(MS), PRIORITY_TOP);
    p.kst("add-ms-again-top", v);
    p.klist("then", Query::FunctionProviders);
    let v = p.addprov(LOCAL, s(CTX), IF_HASH, s("SHA512"), s(MS), PRIORITY_TOP);
    p.kst("add-fn-not-in-ctx", v);
    p.args(LOCAL, s(CTX), IF_HASH, s("SHA512"));
    p.klist("sha512-then", Query::FunctionProviders);
    fn_order(p, "list-then");
    let v = p.addprov(LOCAL, s(CTX), IF_HASH, sha256(), None, PRIORITY_TOP);
    p.kst("add-null-prov", v);
    let v = p.addprov(LOCAL, s("MinwineNoSuchContext"), IF_HASH, sha256(), s(MS), PRIORITY_TOP);
    p.kst("add-unknown-ctx", v);
    p.args(LOCAL, s(CTX), IF_HASH, sha256());
    p.qtwo("fn-prov", Query::FunctionProviders, D::List);
    p.regtree("fn-providers", &[CFG_ROOT[0], CFG_ROOT[1], CTX]);
    p.line("fn", "resolve", None, "");
    for (k, i, f, fl) in [
        ("sha256", IF_HASH, Some("SHA256"), ALL_PROVIDERS),
        ("sha384-no-providers", IF_HASH, Some("SHA384"), ALL_PROVIDERS),
        ("sha512-not-in-ctx", IF_HASH, Some("SHA512"), ALL_PROVIDERS),
        ("aes-if-not-in-ctx", IF_CIPHER, Some("AES"), ALL_PROVIDERS),
        ("all-hash", IF_HASH, None, ALL_FUNCTIONS | ALL_PROVIDERS),
    ] {
        p.args(0, s(CTX), i, f.map(ws));
        p.a.flags = fl;
        p.kresolve(k);
    }
    let v = p.cfgctx(LOCAL, s(CTX), Some((EXCLUSIVE, 0)));
    p.kst("ctx-exclusive", v);
    for (k, i, f) in [("excl-sha512", IF_HASH, "SHA512"), ("excl-aes", IF_CIPHER, "AES")] {
        p.args(0, s(CTX), i, s(f));
        p.a.flags = ALL_PROVIDERS;
        p.kresolve(k);
    }
    p.cfgctx(LOCAL, s(CTX), Some((0, 0)));
    p.line("fn", "remove", None, "");
    let v = p.rmprov(LOCAL, s(CTX), IF_HASH, sha256(), s(MS));
    p.kst("prov-ms", v);
    p.args(LOCAL, s(CTX), IF_HASH, sha256());
    p.klist("then", Query::FunctionProviders);
    let v = p.rmprov(LOCAL, s(CTX), IF_HASH, sha256(), s(MS));
    p.kst("prov-ms-again", v);
    let v = p.rmprov(LOCAL, s(CTX), IF_HASH, sha256(), s("Minwine No Such Provider"));
    p.kst("prov-unregistered", v);
    let v = p.rmprov(LOCAL, s(CTX), IF_HASH, sha256(), s("Minwine Never Added"));
    p.kst("prov-never-added", v);
    let v = p.rmfn(LOCAL, s(CTX), IF_HASH, s("MD5"));
    p.kst("md5", v);
    fn_order(p, "then");
    let v = p.rmfn(LOCAL, s(CTX), IF_HASH, s("MD5"));
    p.kst("md5-again", v);
    let v = p.rmfn(LOCAL, s(CTX), IF_HASH, s("sha1"));
    p.kst("sha1-lowercase", v);
    fn_order(p, "then");
    let v = p.rmfn(LOCAL, s(CTX), IF_CIPHER, sha256());
    p.kst("wrong-if", v);
    let v = p.rmfn(LOCAL, s("MinwineNoSuchContext"), IF_HASH, sha256());
    p.kst("unknown-ctx", v);
    let v = p.rmfn(LOCAL, s(CTX), IF_HASH, None);
    p.kst("null-fn", v);
    let v = p.rmfn(LOCAL, s(CTX), IF_HASH, sha256());
    p.kst("sha256-with-props", v);
    p.args(LOCAL, s(CTX), IF_HASH, sha256());
    p.a.prop = s("MinwineStr");
    p.kbytesq("prop-after", Query::Property);
    fn_order(p, "then");
    p.regtree("fn-removed", &[CFG_ROOT[0], CFG_ROOT[1], CTX]);
    let v = p.delete(LOCAL, s(CTX));
    p.line("fn", "digest", None, "");
    p.kst("delete", v);
    let r = p.cfg_restored();
    p.ks("cfg-restored", if r { "yes" } else { "no" });
    p.flush();
}

fn fam_provider(p: &mut P) {
    p.line("begin", "provider", None, "");
    p.raw(" ");
    p.unregister(s(PROV));
    let reg = registration_of_prov();
    p.line("provider", "register", None, "");
    let v = p.register(s(PROV), 0, Some(&reg));
    p.kst("first", v);
    let v = p.register(s(PROV), 0, Some(&reg));
    p.kst("again", v);
    let v = p.register(s(PROV), OVERWRITE, Some(&reg));
    p.kst("overwrite", v);
    let v = p.register(s(PROV), 2, Some(&reg));
    p.kst("flags-2", v);
    let v = p.register(s(PROV2), 0, None);
    p.kst("null-reg", v);
    let v = p.register(None, 0, Some(&reg));
    p.kst("null-name", v);
    let v = p.register(s(""), 0, Some(&reg));
    p.kst("empty-name", v);
    let v = p.register(s(PROV2), 0, Some(&Registration::default()));
    p.kst("no-images", v);
    p.regtree("provider-registered", &[names::PROVIDERS, PROV]);
    p.args(0, None, 0, None);
    p.line("provider", "listed", None, "");
    p.klist("providers", Query::Registered);
    for (i, f) in [IF_HASH, IF_CIPHER, IF_RNG].into_iter().enumerate() {
        p.args(0, None, f, None);
        p.a.prov = s(PROV);
        p.a.mode = mode::ANY;
        let tag = ["provider-reg-hash", "provider-reg-cipher", "provider-reg-rng"][i];
        p.qalloc(tag, Query::Registration, D::Reg, i == 0);
    }
    p.args(0, None, IF_HASH, None);
    p.a.prov = s("MinwineProbeAlias");
    p.a.mode = mode::ANY;
    p.qalloc("provider-reg-by-alias", Query::Registration, D::Reg, false);
    p.line("provider", "resolve", None, "");
    p.args(0, None, IF_HASH, s(PFN));
    p.a.flags = ALL_PROVIDERS;
    p.kresolve("registered-only");
    p.args(0, None, IF_HASH, s("SHA256"));
    p.a.flags = ALL_PROVIDERS;
    p.kresolve("sha256-default");
    p.args(0, None, IF_HASH, s("SHA256"));
    p.a.prov = s(PROV);
    p.kresolve("sha256-prov");
    p.create(LOCAL, s(CTX), None);
    let v = p.addfn(LOCAL, s(CTX), IF_HASH, s(PFN), PRIORITY_BOTTOM);
    p.kst("add-fn", v);
    let v = p.addprov(LOCAL, s(CTX), IF_HASH, s(PFN), s(PROV), PRIORITY_TOP);
    p.kst("add-fn-prov", v);
    p.args(0, s(CTX), IF_HASH, s(PFN));
    p.a.flags = ALL_PROVIDERS;
    p.kresolve("in-ctx");
    p.addfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), PRIORITY_BOTTOM);
    let v = p.addprov(LOCAL, s(CTX), IF_HASH, s("SHA256"), s(PROV), PRIORITY_TOP);
    p.kst("add-sha256-prov", v);
    let v = p.addprov(LOCAL, s(CTX), IF_HASH, s("SHA256"), s(MS), PRIORITY_BOTTOM);
    p.kst("add-sha256-ms", v);
    p.args(0, s(CTX), IF_HASH, s("SHA256"));
    p.a.flags = ALL_PROVIDERS;
    p.kresolve("ctx-sha256");
    p.args(0, s(CTX), IF_HASH, s("SHA256"));
    p.kresolve("ctx-sha256-first");
    p.args(0, s(CTX), IF_HASH, s("SHA256"));
    p.a.prov = s(MS);
    p.kresolve("ctx-sha256-ms");
    p.args(0, s(CTX), IF_HASH, s("SHA256"));
    p.a.flags = ALL_PROVIDERS;
    p.qalloc("provider-resolve-ctx", RESOLVE, D::Refs, true);
    p.line("provider", "open", None, "");
    p.kopen("pfn-null", PFN, None);
    p.kopen("pfn-prov", PFN, Some(PROV));
    p.kopen("sha256-prov", "SHA256", Some(PROV));
    p.kopen("sha256-alias", "SHA256", Some("MinwineProbeAlias"));
    p.kenump("enum-pfn", PFN);
    p.kenump("enum-sha256", "SHA256");
    p.line("provider", "unregister", None, "");
    let v = p.unregister(s(PROV));
    p.kst("first", v);
    p.args(LOCAL, s(CTX), IF_HASH, s("SHA256"));
    p.klist("ctx-providers-after", Query::FunctionProviders);
    p.args(0, s(CTX), IF_HASH, s("SHA256"));
    p.a.flags = ALL_PROVIDERS;
    p.kresolve("ctx-sha256-after");
    let v = p.unregister(s(PROV));
    p.kst("again", v);
    let v = p.unregister(None);
    p.kst("null", v);
    let v = p.unregister(s("Minwine No Such Provider"));
    p.kst("unknown", v);
    let v = p.unregister(s("MinwineProbeAlias"));
    p.kst("alias", v);
    p.args(0, None, IF_HASH, None);
    p.a.prov = s(PROV);
    p.a.mode = mode::ANY;
    p.kstq("query-after", Query::Registration);
    p.delete(LOCAL, s(CTX));
    p.line("provider", "digest", None, "");
    let (c, r) = (p.cfg_restored(), p.prov_restored());
    p.ks("cfg-restored", if c { "yes" } else { "no" });
    p.ks("prov-restored", if r { "yes" } else { "no" });
    p.flush();
}

fn child_view(p: &mut P) {
    p.line("child", "view", None, "");
    p.args(LOCAL, None, 0, None);
    p.klist("contexts", Query::Contexts);
    p.args(LOCAL, s(CTX), IF_HASH, None);
    p.klist("functions", Query::Functions);
    p.args(LOCAL, s(CTX), IF_HASH, s("SHA256"));
    p.a.prop = s("MinwineProp");
    let c = p.qcall(Query::Property, Some(0), PP::Alloc);
    p.kst("prop", c.st);
    if c.ok() {
        p.raw(&format!(":{}", hexs(&c.block.unwrap().bytes)));
    }
    p.args(LOCAL, s(CTX), IF_HASH, s("SHA256"));
    p.klist("fn-providers", Query::FunctionProviders);
    p.args(0, None, 0, None);
    p.klist("registered", Query::Registered);
    p.args(0, s(CTX), IF_HASH, s("SHA256"));
    p.a.flags = ALL_PROVIDERS;
    p.kresolve("resolve");
}

fn fam_child(p: &mut P) {
    p.line("begin", "child", None, "");
    p.raw(" ");
    p.delete(LOCAL, s(CTX));
    p.unregister(s(PROV));
    p.line("child", "setup", None, "");
    let v = p.create(LOCAL, s(CTX), None);
    p.kst("ctx", v);
    let v = p.addfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), PRIORITY_BOTTOM);
    p.kst("fn", v);
    let v = p.addfn(LOCAL, s(CTX), IF_HASH, s("SHA384"), PRIORITY_TOP);
    p.kst("fn2", v);
    let v = p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA256"), s("MinwineProp"), 4, Some(&[1, 2, 3, 4]));
    p.kst("prop", v);
    let reg = registration_of_prov();
    let v = p.register(s(PROV), 0, Some(&reg));
    p.kst("prov", v);
    let v = p.addprov(LOCAL, s(CTX), IF_HASH, s("SHA256"), s(PROV), PRIORITY_TOP);
    p.kst("fn-prov", v);
    // The second process reads the same prefix registry.
    p.line("child", "child", None, "");
    p.kd("start", 0);
    child_view(p);
    p.line("child", "child-exit", None, "");
    p.raw(" 0");
    let v = p.rmfn(LOCAL, s(CTX), IF_HASH, s("SHA384"));
    p.line("child", "after-remove", None, "");
    p.kst("st", v);
    p.line("child", "child", None, "");
    p.kd("start", 0);
    child_view(p);
    p.line("child", "child-exit", None, "");
    p.raw(" 0");
    p.delete(LOCAL, s(CTX));
    p.unregister(s(PROV));
    p.line("child", "digest", None, "");
    let (c, r) = (p.cfg_restored(), p.prov_restored());
    p.ks("cfg-restored", if c { "yes" } else { "no" });
    p.ks("prov-restored", if r { "yes" } else { "no" });
    p.flush();
}

/// The probe's r2 family (D635 item 12) but r2_open, which [`fam_r2_open`]
/// replays.
fn fam_r2(p: &mut P) {
    p.line("begin", "r2", None, "");
    p.raw(" ");
    p.delete(LOCAL, s(CTX));
    p.create(LOCAL, s(CTX), None);
    p.addfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), PRIORITY_BOTTOM);
    p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), Some((0, 0)));
    // r2_props.
    let v: Vec<u8> = (1..=16).collect();
    p.line("r2", "prop-sizes", None, "");
    for len in [1u32, 2, 3, 4, 5, 8, 9, 10, 16] {
        let st = p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA256"), s("MinwineLen"), len, Some(&v));
        p.raw(&format!(" {len}:set={}", hx(st)));
        p.args(LOCAL, s(CTX), IF_HASH, s("SHA256"));
        p.a.prop = s("MinwineLen");
        let c = p.qcall(Query::Property, Some(PAT), PP::Null);
        let cb = if c.cb == PAT { "untouched".to_string() } else { c.cb.to_string() };
        p.raw(&format!(":size={}/{cb}", hx(c.st)));
        let c = p.qcall(Query::Property, Some(0), PP::Alloc);
        p.raw(&format!(":alloc={}/{}", hx(c.st), c.cb));
        if c.ok() {
            p.raw(&format!("/heap={}", c.cb.max(ops::MIN_BLOCK)));
        }
        let c = p.qcall(Query::Property, Some(len), PP::Caller);
        p.raw(&format!(":own={}/{}", hx(c.st), c.cb));
    }
    p.delete(LOCAL, s(CTX));
    // r2_failures.
    p.line("r2", "fail-cb", None, "");
    let fail = |p: &mut P, k: &str, q: Query| {
        let c = p.qcall(q, Some(PAT), PP::Alloc);
        let cb = if c.cb == PAT { "untouched".to_string() } else { c.cb.to_string() };
        p.sp(k);
        p.raw(&format!("{}/{cb}", hx(c.st)));
        let c = p.qcall(q, Some(PAT), PP::Null);
        let cb = if c.cb == PAT { "untouched".to_string() } else { c.cb.to_string() };
        p.raw(&format!(":size={}/{cb}", hx(c.st)));
    };
    p.args(0x77, None, 0, None);
    fail(p, "contexts-bad-table", Query::Contexts);
    p.args(LOCAL, s("MinwineNoSuchContext"), 0, None);
    fail(p, "ctxcfg-unknown", Query::ContextConfig);
    p.args(LOCAL, s("MinwineNoSuchContext"), IF_HASH, None);
    fail(p, "functions-unknown", Query::Functions);
    p.args(LOCAL, s("Default"), 9, None);
    fail(p, "functions-if9", Query::Functions);
    p.args(LOCAL, s("Default"), IF_HASH, s("MinwineNoSuchFn"));
    fail(p, "fncfg-unknown", Query::FunctionConfig);
    fail(p, "fnprov-unknown", Query::FunctionProviders);
    p.args(LOCAL, s("Default"), IF_HASH, s("SHA256"));
    p.a.prop = s("MinwineNoSuchProperty");
    fail(p, "prop-unknown", Query::Property);
    p.args(0, None, IF_HASH, s("MinwineNoSuchFn"));
    fail(p, "resolve-unknown", RESOLVE);
    p.args(0, None, IF_HASH, s("SHA256"));
    p.a.mode = 7;
    fail(p, "resolve-mode7", RESOLVE);
    p.args(0, None, IF_HASH, None);
    p.a.prov = s("Minwine No Such Provider");
    p.a.mode = mode::UM;
    fail(p, "reg-unknown", Query::Registration);
    // r2_dataerror.
    let v4 = [1u8, 2, 3, 4];
    let text: Vec<u8> = "text\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    p.delete(LOCAL, s(CTX));
    p.create(LOCAL, s(CTX), None);
    p.line("r2", "resolve-steps", None, "");
    let step = |p: &mut P, k: &str| {
        p.args(0, s(CTX), IF_HASH, s("SHA256"));
        p.a.flags = ALL_PROVIDERS;
        p.kresolve(k);
    };
    let ex = Some((EXCLUSIVE, 0));
    p.addfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), PRIORITY_BOTTOM);
    step(p, "listed");
    p.addprov(LOCAL, s(CTX), IF_HASH, s("SHA256"), s(MS), PRIORITY_TOP);
    step(p, "with-provider");
    p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA256"), s("MinwineProp"), 4, Some(&v4));
    step(p, "with-prop4");
    p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA256"), s("MinwineStr"), text.len() as u32, Some(&text));
    step(p, "with-prop10");
    p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), ex);
    step(p, "fn-exclusive");
    p.cfgctx(LOCAL, s(CTX), ex);
    step(p, "ctx-exclusive");
    p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA256"), s("MinwineProp"), 0, None);
    p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA256"), s("MinwineStr"), 0, None);
    step(p, "props-removed");
    p.rmprov(LOCAL, s(CTX), IF_HASH, s("SHA256"), s(MS));
    step(p, "provider-removed");
    p.addfn(LOCAL, s(CTX), IF_HASH, s("sha256"), PRIORITY_BOTTOM);
    step(p, "listed-lowercase");
    p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA256"), s("MinwineProp"), 4, Some(&v4));
    step(p, "lowercase-prop");
    p.args(0, s(CTX), IF_HASH, s("SHA256"));
    p.a.flags = ALL_PROVIDERS;
    p.qalloc("r2-resolve-props", RESOLVE, D::Refs, true);
    p.args(0, None, IF_CIPHER, s("AES"));
    p.qalloc("r2-resolve-aes", RESOLVE, D::Refs, true);
    p.line("r2", "configure-fn-null", None, "");
    let v = p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), ex);
    p.kst("exclusive", v);
    let v = p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), None);
    p.kst("null", v);
    p.args(LOCAL, s(CTX), IF_HASH, s("SHA256"));
    p.kcfgq("then", Query::FunctionConfig);
    let v = p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA224"), None);
    p.kst("null-absent-fn", v);
    p.args(LOCAL, s(CTX), IF_HASH, s("SHA224"));
    p.kcfgq("then-absent", Query::FunctionConfig);
    p.regtree("r2-ctx", &[CFG_ROOT[0], CFG_ROOT[1], CTX]);
    p.delete(LOCAL, s(CTX));
    fam_r2_open(p);
    p.line("r2", "digest", None, "");
    let (c, r) = (p.cfg_restored(), p.prov_restored());
    p.ks("cfg-restored", if c { "yes" } else { "no" });
    p.ks("prov-restored", if r { "yes" } else { "no" });
    p.flush();
}

/// The probe's r2_open (D636 item 4, D639 item 3): opening through a
/// provider whose image exports no table, by bare name and full path, and
/// one whose full path does not exist.
fn fam_r2_open(p: &mut P) {
    let full = r"C:\Windows\system32\version.dll";
    let absent = r"C:\Windows\system32\version.dll.absent";
    for (k, image) in [("bare-no-tables", "version.dll"), ("full-no-tables", full), ("full-absent", absent)] {
        let reg = Registration {
            aliases: Vec::new(),
            um: Some(Image {
                image: ws(image),
                interfaces: vec![Interface { id: IF_HASH, flags: LOCAL, functions: vec![ws("SHA256")] }],
            }),
            km: None,
        };
        p.unregister(s(PROV2));
        let v = p.register(s(PROV2), 0, Some(&reg));
        p.line("r2", "open", None, k);
        p.kst("register", v);
        if v != SUCCESS {
            continue;
        }
        p.kopen("named", "SHA256", Some(PROV2));
        let v = p.addprov(LOCAL, s("Default"), IF_HASH, s("SHA256"), s(PROV2), PRIORITY_TOP);
        p.kst("add-top", v);
        p.kopen("unnamed", "SHA256", None);
        let v = p.rmprov(LOCAL, s("Default"), IF_HASH, s("SHA256"), s(PROV2));
        p.kst("remove", v);
        let v = p.unregister(s(PROV2));
        p.kst("unregister", v);
    }
}

/// The probe's precedence family (D635 item 7): the probe's provider first
/// for SHA256 in `Default`, opened and enumerated here and in a fresh
/// process (the same registry), then last.
fn fam_precedence(p: &mut P) {
    p.line("begin", "precedence", None, "");
    p.raw(" ");
    p.unregister(s(PROV));
    p.args(LOCAL, s("Default"), IF_HASH, s("SHA256"));
    p.line("precedence", "before", None, "");
    p.klist("providers", Query::FunctionProviders);
    let d0 = p.r.node(&[&ws(names::CONFIGURATION), &ws(names::LOCAL), &ws("Default")]).cloned();
    let reg = registration_of_prov();
    let v = p.register(s(PROV), 0, Some(&reg));
    p.line("precedence", "add", None, "");
    p.kst("register", v);
    let v = p.addprov(LOCAL, s("Default"), IF_HASH, s("SHA256"), s(PROV), PRIORITY_TOP);
    p.kst("add-top", v);
    p.args(LOCAL, s("Default"), IF_HASH, s("SHA256"));
    p.klist("providers", Query::FunctionProviders);
    p.args(0, None, IF_HASH, s("SHA256"));
    p.kresolve("resolve-first");
    p.kopen("open-null", "SHA256", None);
    p.kopen("open-ms", "SHA256", Some(MS));
    p.kopen("open-prov", "SHA256", Some(PROV));
    p.kenump("enum", "SHA256");
    p.line("precedence", "child", None, "");
    p.kd("start", 0);
    p.line("child", "open", None, "");
    p.kopen("sha256", "SHA256", None);
    p.kopen("sha256-ms", "SHA256", Some(MS));
    p.kopen("sha256-prov", "SHA256", Some(PROV));
    p.kenump("enum-sha256", "SHA256");
    p.args(0, None, IF_HASH, s("SHA256"));
    p.kresolve("resolve");
    p.line("precedence", "child-exit", None, "");
    p.raw(" 0");
    p.line("precedence", "remove", None, "");
    let v = p.rmprov(LOCAL, s("Default"), IF_HASH, s("SHA256"), s(PROV));
    p.kst("remove", v);
    p.args(LOCAL, s("Default"), IF_HASH, s("SHA256"));
    p.klist("providers", Query::FunctionProviders);
    let v = p.unregister(s(PROV));
    p.kst("unregister", v);
    let same_default = |p: &P| p.r.node(&[&ws(names::CONFIGURATION), &ws(names::LOCAL), &ws("Default")]).cloned() == d0;
    let d = same_default(p);
    p.ks("default-restored", if d { "yes" } else { "no" });
    p.kopen("open-after", "SHA256", None);
    p.register(s(PROV), 0, Some(&reg));
    p.line("precedence", "bottom", None, "");
    let v = p.addprov(LOCAL, s("Default"), IF_HASH, s("SHA256"), s(PROV), PRIORITY_BOTTOM);
    p.kst("add", v);
    p.args(0, None, IF_HASH, s("SHA256"));
    p.a.flags = ALL_PROVIDERS;
    p.kresolve("resolve");
    let v = p.rmprov(LOCAL, s("Default"), IF_HASH, s("SHA256"), s(PROV));
    p.kst("remove", v);
    let v = p.unregister(s(PROV));
    p.kst("unregister", v);
    let d = same_default(p);
    p.ks("default-restored", if d { "yes" } else { "no" });
    p.flush();
}

// ------------------------------------------------------------ the comparison

/// The differences from r1 minwine keeps, each with its reason: (line key,
/// token key).
const ALLOWED: &[(&str, &str, &str)] = &[
    // D635 item 3: 26100 lists a context the creating process made after
    // the seeded ones; minwine answers the registry's order, as 26100's
    // other processes do (`child-view contexts=...Default,MinwineProbe39,SSL`).
    ("ctx-listed", "contexts", "creating-process order"),
    // 26100 lists a registered provider after the seeded ones, in this
    // process and in another (`child-view registered=...`); minwine answers
    // the registry's order (D635 item 6 says "as contexts"; reported).
    ("provider-listed", "providers", "registration order"),
    ("child-view", "registered", "registration order"),
    // r1's and r2's 0xC000003E resolution, which r2's step-by-step build of
    // the same state never answers (D639 item 3).
    ("fn-resolve", "sha256", "STATUS_DATA_ERROR unexplained"),
    // Padding words 26100 leaves unset (D635 item 5).
    ("registered-ms-hash-own", "same-layout", "padding"),
];

/// Compare our line with r1's, token by token.
fn compare(ours: &str, theirs: &str) -> Result<(), String> {
    let key = theirs.split(' ').nth(1).unwrap_or("");
    let tok = |l: &str| -> Vec<(String, String)> {
        l.split(' ')
            .skip(2)
            .filter(|t| !t.starts_with("sddl="))
            .map(|t| match t.split_once('=') {
                Some((k, v)) => (k.to_string(), v.to_string()),
                None => (t.to_string(), String::new()),
            })
            .collect()
    };
    let (a, b) = (tok(ours), tok(theirs));
    if ours.split(' ').nth(1) != Some(key) {
        return Err(format!("line key: ours {ours}"));
    }
    if a.len() != b.len() {
        return Err(format!("token count:\n ours   {ours}\n theirs {theirs}"));
    }
    for ((ka, va), (kb, vb)) in a.iter().zip(&b) {
        if ka != kb {
            return Err(format!("token {ka} vs {kb}:\n ours   {ours}\n theirs {theirs}"));
        }
        if va == vb || ALLOWED.iter().any(|(l, t, _)| *l == key && t == ka) {
            continue;
        }
        let ok = match ka.as_str() {
            // A pointer byte of r1's buffer that happened to equal the fill.
            "wrote" => vb.parse::<u64>().unwrap() < va.parse::<u64>().unwrap(),
            "words" => words_match(va, vb),
            _ => false,
        };
        if !ok {
            return Err(format!("{ka}:\n ours   {ours}\n theirs {theirs}"));
        }
    }
    Ok(())
}

/// Two `words=` strings agree but where r1 has padding bytes minwine
/// zeroes: each word is the same pointer or the same bytes, or ours is
/// zero where theirs differs (only padding is zero there; the layouts'
/// offsets and every field are checked by the pointer words and the
/// decoded lines).
fn words_match(ours: &str, theirs: &str) -> bool {
    let (a, b): (Vec<&str>, Vec<&str>) = (ours.split('.').collect(), theirs.split('.').collect());
    a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| {
            if x == y {
                return true;
            }
            if x.starts_with('@') || y.starts_with('@') || x.len() != y.len() {
                return false;
            }
            let (xb, yb) = (unhex(x), unhex(y));
            xb.iter().zip(&yb).all(|(p, q)| p == q || *p == 0)
        })
}

/// r1's lines of family `fam`, from its begin line to the next family's.
fn r1_family(fam: &str) -> Vec<&'static str> {
    run_family(R1, fam)
}

/// A run's lines of family `fam`, from its begin line to the next family's.
fn run_family(text: &'static str, fam: &str) -> Vec<&'static str> {
    let begin = format!("observe begin-{fam} ");
    let mut on = false;
    let mut out = Vec::new();
    for l in text.lines() {
        if l.starts_with("observe begin-") {
            on = l == begin;
        }
        if on {
            out.push(l);
        }
    }
    out
}

/// Replay family `fam` of `run` on its first dump, the families `before`
/// first (as the probe runs them), and compare; lines whose key starts with
/// one of `skip` are left out on both sides.
fn check_run(run: Run, before: &[fn(&mut P)], fam: &str, f: fn(&mut P), skip: &[&str]) -> P {
    let mut p = P::of(run);
    run_families(&mut p, before);
    p.out.clear();
    f(&mut p);
    let kept = |l: &str| !skip.iter().any(|k| l.split(' ').nth(1).is_some_and(|x| x.starts_with(k)));
    let theirs: Vec<&str> = run_family(run.text, fam).into_iter().filter(|l| kept(l)).collect();
    let ours: Vec<&String> = p.out.iter().filter(|l| kept(l)).collect();
    let which = if run.r2 { "r2" } else { "r1" };
    assert_eq!(ours.len(), theirs.len(), "{which} {fam}: line count; ours:\n{}", p.out.join("\n"));
    for (o, t) in ours.iter().zip(&theirs) {
        if let Err(e) = compare(o, t) {
            panic!("{which} {fam}: {e}");
        }
    }
    p
}

/// [`check_run`] on r1 with nothing before.
fn check_family(fam: &str, f: fn(&mut P), skip: &[&str]) -> P {
    check_run(RUN1, &[], fam, f, skip)
}

fn run_families(p: &mut P, fams: &[fn(&mut P)]) {
    for f in fams {
        f(p);
    }
}

// ------------------------------------------------------------ the tests

/// The first dump loads whole: both trees, every value at r1's length.
#[test]
fn r1_first_dump_loads() {
    let mut r = r1_registry();
    let ctxs = r.subkeys(&[&ws(names::CONFIGURATION), &ws(names::LOCAL)]).unwrap();
    assert_eq!(ctxs, vec![ws("Default"), ws("SSL")]);
    assert_eq!(r.subkeys(&[&ws(names::PROVIDERS)]).unwrap().len(), 9);
}

/// D635 items 3 and 5: every enumeration and configuration query of the
/// seeded contexts, their blocks, sizes and errors, as r1 `enum-*`.
///
/// Interface 0x10002 (Schannel's cipher suites) replays with r2's policy
/// loaded (D639 item 3): the 10 suites it lists replace the 28 stored.
#[test]
fn enum_family_follows_r1() {
    check_family("enum", fam_enum, &[]);
}

/// D635 item 7: resolutions, their blocks and errors, as r1 `resolve-*`.
#[test]
fn resolve_family_follows_r1() {
    check_family("resolve", fam_resolve, &[]);
}

/// D635 item 6: every registration's sizes in every mode and interface,
/// its block, and the errors, as r1 `registered-*`.
#[test]
fn registered_family_follows_r1() {
    check_family("registered", fam_registered, &[]);
}

/// D635 items 3 and 5: context creation, configuration, deletion and the
/// registry's form, as r1 `ctx-*` and `registry-ctx-*`.
#[test]
fn ctx_family_follows_r1() {
    check_family("ctx", fam_ctx, &[]);
}

/// D635 items 4 and 5: functions, their placement, configuration,
/// properties and providers, and the registry's form, as r1 `fn-*` and
/// `registry-fn-*`. The families before it run first, as in the probe.
#[test]
fn fn_family_follows_r1() {
    let mut p = P::new();
    run_families(&mut p, &[fam_ctx]);
    p.out.clear();
    fam_fn(&mut p);
    let theirs = r1_family("fn");
    assert_eq!(p.out.len(), theirs.len(), "fn: line count; ours:\n{}", p.out.join("\n"));
    for (o, t) in p.out.iter().zip(&theirs) {
        if let Err(e) = compare(o, t) {
            panic!("fn: {e}");
        }
    }
}

/// D635 item 6: registration, its registry form, queries by name and
/// alias, resolution through it, opening and enumerating through it
/// (D639 item 5) and unregistration, as r1 `provider-*`.
#[test]
fn provider_family_follows_r1() {
    let mut p = P::new();
    run_families(&mut p, &[fam_ctx, fam_fn]);
    p.out.clear();
    fam_provider(&mut p);
    let theirs: Vec<&str> = r1_family("provider");
    let ours: Vec<&str> = p.out.iter().map(|s| s.as_str()).collect();
    assert_eq!(ours.len(), theirs.len(), "provider: line count; ours:\n{}", p.out.join("\n"));
    for (o, t) in ours.iter().zip(&theirs) {
        if let Err(e) = compare(o, t) {
            panic!("provider: {e}");
        }
    }
}

/// D631 item 1: a second process sees the configuration the first wrote,
/// as r1 `child-view` (the same prefix registry, no cache).
#[test]
fn child_family_follows_r1() {
    let mut p = P::new();
    run_families(&mut p, &[fam_ctx, fam_fn, fam_provider]);
    p.out.clear();
    fam_child(&mut p);
    let theirs = r1_family("child");
    assert_eq!(p.out.len(), theirs.len(), "child: line count; ours:\n{}", p.out.join("\n"));
    for (o, t) in p.out.iter().zip(&theirs) {
        if let Err(e) = compare(o, t) {
            panic!("child: {e}");
        }
    }
}

/// The three sizing forms on their own (D635 item 5, D639 item 3).
#[test]
fn delivery_forms() {
    let b = crate::config::block::list(0x10002, &[ws("Default"), ws("SSL")]);
    let ok = Ok(b.clone());
    assert_eq!(deliver(Query::Contexts, &ok, Buffer::Size).size, Some(56));
    let d = deliver(Query::Contexts, &ok, Buffer::Allocate);
    assert_eq!((d.status, d.size, d.action), (SUCCESS, Some(56), Action::Allocate(384)));
    let d = deliver(Query::Contexts, &ok, Buffer::Caller(55));
    assert_eq!((d.status, d.action), (BUFFER_TOO_SMALL, Action::Prefix(8)));
    let c = Ok(crate::config::block::config(0, 0x10004));
    assert_eq!(deliver(Query::ContextConfig, &c, Buffer::Caller(7)).action, Action::Prefix(0));
    let e = Err(NOT_FOUND);
    assert_eq!(deliver(Query::Contexts, &e, Buffer::Allocate).size, Some(384));
    assert_eq!(deliver(Query::Property, &e, Buffer::Allocate).size, Some(384));
    assert_eq!(deliver(Query::Property, &e, Buffer::Size).size, None);
    let i = Err(INVALID_PARAMETER);
    assert_eq!(deliver(Query::Contexts, &i, Buffer::Allocate).size, None);
    assert_eq!(deliver(Query::Resolve { arguments_ok: false }, &i, Buffer::Allocate).size, None);
    assert_eq!(deliver(Query::Resolve { arguments_ok: true }, &i, Buffer::Allocate).size, Some(384));
    let p = crate::config::block::property(&[1, 2, 3, 4]);
    assert_eq!((p.size(), p.size_query(), p.kind), (4, 8, Kind::Property));
}

/// List encoding, placement and interface keys.
#[test]
fn lists_names_and_keys() {
    let l = vec![ws("a"), ws("bc")];
    assert_eq!(decode_multi(&encode_multi(&l)), l);
    assert_eq!(encode_multi(&l), [0x61, 0, 0, 0, 0x62, 0, 0x63, 0, 0, 0, 0, 0]);
    assert_eq!(decode_multi(&[]), Vec::<W>::new());
    assert_eq!(interface_key(0x10002), ws("00010002"));
    assert_eq!(parse_interface_key(&ws("00010002")), Some(0x10002));
    assert_eq!(parse_interface_key(&ws("Flags")), None);
    let mut l = vec![ws("SHA384"), ws("MD5"), ws("SHA256"), ws("SHA1")];
    place(&mut l, &ws("sha256"), PRIORITY_BOTTOM);
    assert_eq!(l, vec![ws("SHA384"), ws("MD5"), ws("SHA1"), ws("sha256")]);
    place(&mut l, &ws("X"), 2);
    assert_eq!(l[2], ws("X"));
}

/// D635 item 10: every call r1 makes answers `STATUS_PRIVILEGE_NOT_HELD`
/// and no stub of the table runs.
#[test]
fn set_auditing_interface_follows_r1() {
    let answers: Vec<&str> = r1_family("audit")
        .into_iter()
        .filter(|l| l.starts_with("observe audit-set"))
        .map(|l| l.split(' ').nth(2).unwrap().split_once('=').unwrap().1)
        .collect();
    assert_eq!(answers.len(), 3);
    for a in answers {
        assert_eq!(a, hx(set_auditing_interface()));
    }
    assert!(r1_family("audit").iter().filter(|l| l.starts_with("observe audit-ops")).all(|l| l.ends_with(" stubs=-")));
}

/// D635 item 6: registering a provider with an alias another registration
/// holds collides, and the name is then free (r1 `priv-setup`,
/// `priv-elevated-write register= unregister= delete=`, `priv-undo`; the
/// elevated caller's writes, as minwine's processes make them, D637).
#[test]
fn an_alias_in_use_collides_as_r1_priv() {
    let mut p = P::new();
    // priv_setup.
    p.delete(LOCAL, s(CTX));
    p.delete(LOCAL, s(CTX2));
    p.unregister(s(PROV));
    p.unregister(s(PROV2));
    let mut got = vec![("ctx", p.create(LOCAL, s(CTX), None))];
    p.addfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), PRIORITY_BOTTOM);
    p.addfn(LOCAL, s(CTX), IF_HASH, s("SHA384"), PRIORITY_BOTTOM);
    p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA256"), s("MinwineProp"), 4, Some(&[1, 2, 3, 4]));
    let reg = registration_of_prov();
    got.push(("prov", p.register(s(PROV), 0, Some(&reg))));
    got.push(("fn-prov", p.addprov(LOCAL, s(CTX), IF_HASH, s("SHA256"), s(PROV), PRIORITY_TOP)));
    let setup = r1_family("priv").into_iter().find(|l| l.starts_with("observe priv-setup ")).unwrap();
    for (k, v) in &got {
        assert_eq!(field(setup, k), hx(*v), "{k}");
    }
    // priv_calls' writes, as the elevated caller.
    let ex = Some((EXCLUSIVE, 0));
    let mut w = vec![("create", p.create(LOCAL, s(CTX2), None))];
    w.push(("configure", p.cfgctx(LOCAL, s(CTX), ex)));
    w.push(("add-fn", p.addfn(LOCAL, s(CTX), IF_HASH, s("SHA512"), PRIORITY_BOTTOM)));
    w.push(("configure-fn", p.cfgfn(LOCAL, s(CTX), IF_HASH, s("SHA256"), ex)));
    w.push(("set-prop", p.setprop(LOCAL, s(CTX), IF_HASH, s("SHA256"), s("MinwineProp2"), 4, Some(&[1, 2, 3, 4]))));
    w.push(("add-fn-prov", p.addprov(LOCAL, s(CTX), IF_HASH, s("SHA256"), s(MS), PRIORITY_BOTTOM)));
    w.push(("remove-fn-prov", p.rmprov(LOCAL, s(CTX), IF_HASH, s("SHA256"), s(PROV))));
    w.push(("remove-fn", p.rmfn(LOCAL, s(CTX), IF_HASH, s("SHA384"))));
    w.push(("register", p.register(s(PROV2), 0, Some(&reg))));
    w.push(("unregister", p.unregister(s(PROV))));
    w.push(("delete", p.delete(LOCAL, s(CTX))));
    let write = r1_family("priv").into_iter().find(|l| l.starts_with("observe priv-elevated-write ")).unwrap();
    for (k, v) in &w {
        assert_eq!(field(write, k), hx(*v), "{k}");
    }
    // priv_undo.
    let u = [
        ("ctx", p.delete(LOCAL, s(CTX))),
        ("ctx2", p.delete(LOCAL, s(CTX2))),
        ("prov", p.unregister(s(PROV))),
        ("prov2", p.unregister(s(PROV2))),
    ];
    let undo = r1_family("priv").into_iter().find(|l| l.starts_with("observe priv-undo ")).unwrap();
    for (k, v) in u {
        assert_eq!(field(undo, k), hx(v), "{k}");
    }
}

/// D639 item 3: r2's families as the probe of 2bec83d runs them, every
/// line compared as r1's are; the r2 family's own lines (property sizes,
/// failure sizes, the resolution steps and property references, a NULL
/// function configuration).
#[test]
fn r2_families_follow_r2() {
    check_run(RUN2, &[], "enum", fam_enum, &[]);
    check_run(RUN2, &[], "resolve", fam_resolve, &[]);
    check_run(RUN2, &[], "registered", fam_registered, &[]);
    check_run(RUN2, &[], "ctx", fam_ctx, &[]);
    check_run(RUN2, &[fam_ctx], "fn", fam_fn, &[]);
    check_run(RUN2, &[fam_ctx, fam_fn], "provider", fam_provider, &[]);
    check_run(RUN2, &[fam_ctx, fam_fn, fam_provider], "child", fam_child, &[]);
    check_run(RUN2, &[fam_ctx, fam_fn, fam_provider, fam_child], "precedence", fam_precedence, &[]);
    check_run(RUN2, &[fam_ctx, fam_fn, fam_provider, fam_child], "r2", fam_r2, &[]);
}

/// D639 item 5: opening and enumerating follow `Default`'s resolution, as
/// r1 `precedence-*` and `child-open` show (an absent image put first is
/// passed by an open with no name, refused by name).
#[test]
fn precedence_family_follows_r1() {
    check_run(RUN1, &[fam_ctx, fam_fn, fam_provider, fam_child], "precedence", fam_precedence, &[]);
}

/// D634 item 4: tests/guest-progs/m9_bcrypt_config.c's R2 rows are r2's
/// lines of the replayed families, exactly as the awk line above them
/// prints them.
#[test]
fn the_config_case_embeds_r2() {
    const CASE: &str = include_str!("../../../tests/guest-progs/m9_bcrypt_config.c");
    let awk = CASE.lines().find(|l| l.starts_with("//   awk -v F='")).unwrap();
    let fams: Vec<&str> = awk["//   awk -v F='".len()..].split('\'').next().unwrap().split_whitespace().collect();
    let begin = "static const char *const R2[] = {\n";
    let start = CASE.find(begin).unwrap() + begin.len();
    let end = CASE[start..].find("};\n// END r2").unwrap() + start;
    let rows: Vec<&str> = CASE[start..end].lines().collect();
    let mut want = Vec::new();
    let mut fam = "load";
    for l in R2.lines() {
        let l = l.trim_end_matches('\r');
        if let Some(b) = l.strip_prefix("observe begin-") {
            fam = b.split(' ').next().unwrap();
        }
        if let Some(body) = l.strip_prefix("observe ")
            && fams.contains(&fam)
        {
            want.push(format!("    \"{}\",", body.replace('\\', "\\\\").replace('"', "\\\"")));
        }
    }
    assert_eq!(rows.len(), want.len(), "row count");
    for (a, b) in rows.iter().zip(&want) {
        assert_eq!(*a, b.as_str());
    }
}
