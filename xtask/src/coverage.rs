//! `cargo xtask api-status`: API coverage against the reference lists.
//!
//! Inputs (all plain text, see `docs/api-coverage.md`):
//! - `api/reference/exports-x64.tsv`: every known export (generated).
//! - `api/reference/nt-syscalls-x64.tsv`: every known NT syscall (generated).
//! - `api/scope.txt`: tier per DLL and target milestone per function.
//! - `api/apiset.txt`: API set contract -> host DLL.
//! - `api/status.txt`: status of each function our DLLs export.
//! - `guest-dlls/*/exports.def`: what our DLLs export (the source of truth).
//!
//! A function's status is derived, never guessed: not exported by our DLL
//! means `missing`; exported with no status entry is a `--check` error;
//! forwarders and API set contracts take the status of their target.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::apiref::{EXPORTS_TSV, SYSCALLS_TSV};
use crate::conformance;
use crate::defs;
use crate::util::{self, Result, data_lines, glob};

pub const SCOPE: &str = "api/scope.txt";
pub const APISET: &str = "api/apiset.txt";
pub const STATUS: &str = "api/status.txt";
pub const STATUS_MD: &str = "api/STATUS.md";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Core,
    Later,
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    M(u8),
    Later,
    WontFix,
    Unplanned,
    /// Only in `api/scope.txt`: take the target of the contract's host DLL.
    Host,
}

/// The last milestone of the plan's ladder (M11, game compatibility).
pub const LAST_MILESTONE: u8 = 11;

impl Target {
    /// `M0`..`M11` (no leading zeros), `later`, `wontfix`, `unplanned`, `host`.
    fn parse(s: &str) -> Option<Self> {
        match s {
            "later" => Some(Target::Later),
            "wontfix" => Some(Target::WontFix),
            "unplanned" => Some(Target::Unplanned),
            "host" => Some(Target::Host),
            m => m
                .strip_prefix('M')
                .filter(|d| {
                    (d.len() == 1 || d.len() == 2 && !d.starts_with('0')) && d.bytes().all(|b| b.is_ascii_digit())
                })
                .and_then(|d| d.parse().ok())
                .filter(|n| *n <= LAST_MILESTONE)
                .map(Target::M),
        }
    }
    fn label(self) -> String {
        match self {
            Target::M(n) => format!("M{n}"),
            Target::Later => "later".into(),
            Target::WontFix => "wontfix".into(),
            Target::Unplanned => "unplanned".into(),
            Target::Host => "host".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    Missing,
    Stub,
    Partial,
    Implemented,
    Tested,
}

impl Status {
    const ALL: [Status; 5] = [Status::Tested, Status::Implemented, Status::Partial, Status::Stub, Status::Missing];
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "stub" => Status::Stub,
            "partial" => Status::Partial,
            "implemented" => Status::Implemented,
            "tested" => Status::Tested,
            _ => return None,
        })
    }
    fn label(self) -> &'static str {
        match self {
            Status::Missing => "missing",
            Status::Stub => "stub",
            Status::Partial => "partial",
            Status::Implemented => "implemented",
            Status::Tested => "tested",
        }
    }
    /// Usable by a program: partial or better.
    fn usable(self) -> bool {
        self >= Status::Partial
    }
}

#[derive(Debug)]
struct StatusEntry {
    status: Status,
    tests: Vec<String>,
    line: usize,
}

#[derive(Debug)]
struct GuestDll {
    def_path: PathBuf,
    /// name -> forward target (`None` for a direct export).
    exports: BTreeMap<String, Option<String>>,
}

#[derive(Debug, Default)]
pub struct Model {
    /// dll -> export names (reference).
    reference: BTreeMap<String, BTreeSet<String>>,
    /// (name, in_target, in_latest)
    syscalls: Vec<(String, bool, bool)>,
    tiers: Vec<(String, Tier)>,
    plans: Vec<(String, String, Target)>,
    noref: Vec<String>,
    /// API set lookup key ([`apiset_key`]) -> default host. Contracts with
    /// no host are left out.
    apisets: BTreeMap<String, String>,
    status: BTreeMap<(String, String), StatusEntry>,
    guest: BTreeMap<String, GuestDll>,
    /// (dll, name) of our ordinal-only exports (`Name @N NONAME`, D453):
    /// nameless on Windows too, so no reference list holds them; they
    /// still need a status line.
    ordinal_only: BTreeSet<(String, String)>,
    /// Parse errors found while loading (reported by `--check`).
    load_errors: Vec<String>,
}

/// minwine's private exports (`minwine_*`, D687): no Windows API, so no
/// reference list holds them and no coverage count includes them; they
/// still need a status line.
fn is_private(name: &str) -> bool {
    // minwine's own hooks, and the Wine entry points GoWR's SDK looks for
    // (D1016).
    name.starts_with("minwine_") || name.starts_with("wine_") || name.starts_with("__wine_")
}

/// The Zw forms whose Nt twins are exported while they are not: D246 kept
/// them post-M9 rows, and D828 keeps them so (the user's decision of
/// 2026-12-12).
const ZW_NOT_ALIASED: [&str; 2] = ["ZwAlertThread", "ZwTestAlert"];

/// Import entries (D860): `Name = <prefix>Name` in the DLL's `exports.def`
/// is a label guest-build generates, which jumps through the DLL's import
/// of `Name` from the first of these DLLs that exports it. The entry runs
/// that function, so without a status line of its own it takes the
/// function's status, as a forwarder does.
const IMPORT_ENTRIES: [(&str, &str, &[&str]); 3] = [
    ("kernel32.dll", "k32_", &["kernelbase.dll", "ntdll.dll"]),
    ("shfolder.dll", "sf_", &["shell32.dll"]),
    ("msftedit.dll", "re_", &["riched20.dll"]),
];

pub fn is_contract(dll: &str) -> bool {
    dll.starts_with("api-ms-") || dll.starts_with("ext-ms-")
}

/// The part of an API set name that Windows compares: lowercased, without
/// `.dll` and without the last `-N` component (see `api/apiset.txt`).
pub fn apiset_key(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    let n = n.strip_suffix(".dll").unwrap_or(&n);
    n.rsplit_once('-').map_or(n, |(k, _)| k).to_string()
}

impl Model {
    pub fn load(root: &Path) -> Result<Model> {
        let mut m = Model::default();
        let text = util::read(&root.join(EXPORTS_TSV))?;
        for (_, l) in data_lines(&text) {
            let mut c = l.split('\t');
            if let (Some(dll), Some(name)) = (c.next(), c.next()) {
                m.reference.entry(dll.to_string()).or_default().insert(name.to_string());
            }
        }
        let text = util::read(&root.join(SYSCALLS_TSV))?;
        for (_, l) in data_lines(&text) {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() >= 3 {
                m.syscalls.push((c[0].to_string(), c[1] == "y", c[2] == "y"));
            }
        }

        let text = util::read(&root.join(SCOPE))?;
        for (n, l) in data_lines(&text) {
            let t: Vec<&str> = l.split_whitespace().collect();
            match t.as_slice() {
                ["tier", dll, tier] => {
                    let tier = match *tier {
                        "core" => Tier::Core,
                        "later" => Tier::Later,
                        "out" => Tier::Out,
                        _ => {
                            m.load_errors.push(format!("{SCOPE}:{n}: unknown tier {tier:?}"));
                            continue;
                        }
                    };
                    m.tiers.push((dll.to_string(), tier));
                }
                ["plan", dll, name, target] => match Target::parse(target) {
                    Some(tg) => m.plans.push((dll.to_string(), name.to_string(), tg)),
                    None => m.load_errors.push(format!("{SCOPE}:{n}: unknown target {target:?}")),
                },
                ["noref", dll] => m.noref.push(dll.to_string()),
                // A real export the generated list lacks (D120): only new
                // names of a DLL that has a list.
                ["ref", dll, name] => match m.reference.get_mut(*dll).map(|names| names.insert(name.to_string())) {
                    Some(true) => {}
                    Some(false) => {
                        m.load_errors.push(format!("{SCOPE}:{n}: {dll} {name} is already in the reference list"))
                    }
                    None => m.load_errors.push(format!("{SCOPE}:{n}: {dll} has no reference list (use `noref`)")),
                },
                _ => m.load_errors.push(format!("{SCOPE}:{n}: cannot parse {l:?}")),
            }
        }

        let text = util::read(&root.join(APISET))?;
        let mut contracts = BTreeSet::new();
        for (n, l) in data_lines(&text) {
            match l.split_whitespace().collect::<Vec<_>>().as_slice() {
                [contract, host, exceptions @ ..] if exceptions.iter().all(|e| e.contains('=')) => {
                    let key = apiset_key(contract);
                    if !contracts.insert(key.clone()) {
                        m.load_errors.push(format!("{APISET}:{n}: {contract} duplicates an earlier contract"));
                    } else if *host != "-" {
                        m.apisets.insert(key, defs::dll_name(host));
                    }
                }
                _ => m.load_errors.push(format!("{APISET}:{n}: expected `<contract> <host|-> [importer=host ...]`")),
            }
        }

        let text = util::read(&root.join(STATUS))?;
        for (n, l) in data_lines(&text) {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() < 3 {
                m.load_errors.push(format!("{STATUS}:{n}: expected `<dll> <name> <status> [tests=a,b]`"));
                continue;
            }
            let Some(status) = Status::parse(t[2]) else {
                m.load_errors.push(format!("{STATUS}:{n}: unknown status {:?}", t[2]));
                continue;
            };
            let mut tests = Vec::new();
            for extra in &t[3..] {
                match extra.strip_prefix("tests=") {
                    Some(v) => tests.extend(v.split(',').filter(|s| !s.is_empty()).map(String::from)),
                    None => m.load_errors.push(format!("{STATUS}:{n}: unexpected field {extra:?}")),
                }
            }
            let key = (defs::dll_name(t[0]), t[1].to_string());
            if m.status.insert(key, StatusEntry { status, tests, line: n }).is_some() {
                m.load_errors.push(format!("{STATUS}:{n}: duplicate entry for {} {}", t[0], t[1]));
            }
        }

        let mut entries = Vec::new();
        for p in util::walk(&root.join("guest-dlls")) {
            if p.file_name().is_some_and(|n| n == "exports.def") {
                let d = defs::parse(&util::read(&p)?);
                let Some(lib) = d.library else {
                    m.load_errors.push(format!("{}: missing LIBRARY", p.display()));
                    continue;
                };
                for e in d.exports.iter().filter(|e| e.noname) {
                    m.ordinal_only.insert((lib.clone(), e.name.clone()));
                }
                for (dll, prefix, _) in IMPORT_ENTRIES.iter().filter(|(dll, _, _)| *dll == lib) {
                    entries.extend(
                        d.exports
                            .iter()
                            .filter(|e| e.internal.as_deref().and_then(|i| i.strip_prefix(prefix)) == Some(&e.name))
                            .map(|e| (dll.to_string(), e.name.clone())),
                    );
                }
                let exports = d.exports.into_iter().map(|e| (e.name, e.forward)).collect();
                m.guest.insert(lib, GuestDll { def_path: p, exports });
            }
        }
        m.resolve_import_entries(&entries);
        Ok(m)
    }

    /// Make each import entry `(dll, name)` without a status line of its own
    /// a forwarder to the DLL its label jumps to ([`IMPORT_ENTRIES`]).
    fn resolve_import_entries(&mut self, entries: &[(String, String)]) {
        for (dll, name) in entries {
            if self.status.contains_key(&(dll.clone(), name.clone())) {
                continue;
            }
            let Some((_, _, from)) = IMPORT_ENTRIES.iter().find(|(d, _, _)| d == dll) else { continue };
            let Some(target) = from.iter().find(|t| self.guest.get(**t).is_some_and(|g| g.exports.contains_key(name)))
            else {
                continue;
            };
            let fwd = format!("{}.{name}", target.trim_end_matches(".dll"));
            if let Some(e) = self.guest.get_mut(dll).and_then(|g| g.exports.get_mut(name)) {
                *e = Some(fwd);
            }
        }
    }

    fn tier(&self, dll: &str) -> Tier {
        self.tiers.iter().find(|(g, _)| glob(g, dll)).map(|(_, t)| *t).unwrap_or(Tier::Out)
    }

    fn contract_host(&self, dll: &str) -> Option<&str> {
        self.apisets.get(&apiset_key(dll)).map(String::as_str)
    }

    fn target(&self, dll: &str, name: &str) -> Target {
        let own = self.plans.iter().find(|(d, n, _)| glob(d, dll) && glob(n, name)).map(|(_, _, t)| *t);
        match (own, is_contract(dll), self.contract_host(dll)) {
            (Some(Target::Host) | None, true, Some(host)) => self.target(host, name),
            (Some(Target::Host) | None, _, _) => Target::Unplanned,
            (Some(t), _, _) => t,
        }
    }

    fn status_of(&self, dll: &str, name: &str) -> Status {
        self.status_depth(dll, name, 0)
    }

    fn status_depth(&self, dll: &str, name: &str, depth: u32) -> Status {
        if depth > 8 {
            return Status::Missing;
        }
        if is_contract(dll)
            && !self.guest.contains_key(dll)
            && let Some(host) = self.contract_host(dll)
        {
            return self.status_depth(host, name, depth + 1);
        }
        let Some(g) = self.guest.get(dll) else { return Status::Missing };
        match g.exports.get(name) {
            None => Status::Missing,
            Some(Some(fwd)) => match fwd.rsplit_once('.') {
                Some((tdll, tname)) => self.status_depth(&defs::dll_name(tdll), tname, depth + 1),
                None => Status::Missing,
            },
            Some(None) => {
                self.status.get(&(dll.to_string(), name.to_string())).map(|e| e.status).unwrap_or(Status::Stub)
            }
        }
    }
}

// ---------------------------------------------------------------- report

#[derive(Default, Clone)]
struct Row {
    total: usize,
    by_status: BTreeMap<Status, usize>,
    by_target: BTreeMap<Target, usize>,
    /// (target, status) for the per-milestone table.
    cells: BTreeMap<(Target, Status), usize>,
}

impl Row {
    fn add(&mut self, t: Target, s: Status) {
        self.total += 1;
        *self.by_status.entry(s).or_default() += 1;
        *self.by_target.entry(t).or_default() += 1;
        *self.cells.entry((t, s)).or_default() += 1;
    }
    fn n(&self, s: Status) -> usize {
        self.by_status.get(&s).copied().unwrap_or(0)
    }
    fn merge(&mut self, o: &Row) {
        self.total += o.total;
        for (k, v) in &o.by_status {
            *self.by_status.entry(*k).or_default() += v;
        }
        for (k, v) in &o.by_target {
            *self.by_target.entry(*k).or_default() += v;
        }
        for (k, v) in &o.cells {
            *self.cells.entry(*k).or_default() += v;
        }
    }
}

fn pct(a: usize, b: usize) -> String {
    if b == 0 { "-".into() } else { format!("{:.1}%", a as f64 * 100.0 / b as f64) }
}

/// Group key: API set contracts are summarised per family
/// (`api-ms-win-crt-*`); everything else per DLL.
fn group_key(dll: &str) -> String {
    if is_contract(dll) {
        let parts: Vec<&str> = dll.splitn(5, '-').collect();
        if parts.len() >= 4 {
            return format!("{}-*", parts[..4].join("-"));
        }
    }
    dll.to_string()
}

struct Report {
    rows: BTreeMap<(Tier, String), Row>,
}

fn build_report(m: &Model) -> Report {
    let mut rows: BTreeMap<(Tier, String), Row> = BTreeMap::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    for (dll, names) in &m.reference {
        let tier = m.tier(dll);
        let key = group_key(dll);
        for name in names {
            // Within a contract family count each function once.
            if is_contract(dll) && !seen.insert((key.clone(), name.clone())) {
                continue;
            }
            let row = rows.entry((tier, key.clone())).or_default();
            row.add(m.target(dll, name), m.status_of(dll, name));
        }
    }
    Report { rows }
}

fn row_line(name: &str, r: &Row) -> String {
    format!(
        "| {name} | {} | {} | {} | {} | {} | {} | {} | {} |",
        r.total,
        r.n(Status::Tested),
        r.n(Status::Implemented),
        r.n(Status::Partial),
        r.n(Status::Stub),
        r.n(Status::Missing),
        r.by_target.get(&Target::Unplanned).copied().unwrap_or(0),
        pct(r.n(Status::Tested), r.total),
    )
}

pub fn render_markdown(m: &Model) -> String {
    let rep = build_report(m);
    let mut s = String::new();
    let _ = writeln!(s, "# API status\n");
    let _ = writeln!(s, "Generated by `cargo xtask api-status --write`. Do not edit; see `docs/api-coverage.md`.\n");
    let _ = writeln!(
        s,
        "Only **tested** counts as done. *Unplanned* means no rule in `api/scope.txt` assigns a milestone yet.\n"
    );

    for (tier, title) in [(Tier::Core, "Core tier"), (Tier::Later, "Later tier")] {
        let _ = writeln!(s, "## {title}\n");
        let _ = writeln!(s, "| DLL | total | tested | implemented | partial | stub | missing | unplanned | % tested |");
        let _ = writeln!(s, "|---|---:|---:|---:|---:|---:|---:|---:|---:|");
        let mut sum = Row::default();
        for ((t, name), r) in &rep.rows {
            if *t == tier {
                let _ = writeln!(s, "{}", row_line(name, r));
                sum.merge(r);
            }
        }
        let _ = writeln!(s, "{}\n", row_line("**total**", &sum));

        {
            let _ = writeln!(s, "### {title} by target milestone\n");
            let _ = writeln!(s, "| target | planned | tested | implemented | partial | stub | missing |");
            let _ = writeln!(s, "|---|---:|---:|---:|---:|---:|---:|");
            let mut targets: BTreeSet<Target> = sum.by_target.keys().copied().collect();
            if tier == Tier::Core {
                targets.extend((0..=LAST_MILESTONE).map(Target::M));
            }
            for t in targets {
                let c = |st| sum.cells.get(&(t, st)).copied().unwrap_or(0);
                let _ = writeln!(
                    s,
                    "| {} | {} | {} | {} | {} | {} | {} |",
                    t.label(),
                    sum.by_target.get(&t).copied().unwrap_or(0),
                    c(Status::Tested),
                    c(Status::Implemented),
                    c(Status::Partial),
                    c(Status::Stub),
                    c(Status::Missing),
                );
            }
            let _ = writeln!(s);
        }
    }

    let mut out_sum = Row::default();
    let mut out_dlls = 0;
    for ((t, _), r) in &rep.rows {
        if *t == Tier::Out {
            out_sum.merge(r);
            out_dlls += 1;
        }
    }
    let _ = writeln!(s, "## Out of scope\n");
    let _ = writeln!(
        s,
        "{out_dlls} DLLs / API set families with {} exports are tracked in the reference but out of scope; \
         {} of them are implemented by us.\n",
        out_sum.total,
        out_sum.total - out_sum.n(Status::Missing)
    );

    let in_target = m.syscalls.iter().filter(|s| s.1).count();
    let ours: Vec<_> = nt_types::SYSCALLS.iter().collect();
    let _ = writeln!(s, "## NT syscalls (gateway table)\n");
    let _ = writeln!(
        s,
        "{} of {in_target} NT syscalls of the target build (10.0.26100) have a number in `nt-types` \
         ({} known across all x64 builds).\n",
        ours.iter().filter(|d| d.name.starts_with("Nt")).count(),
        m.syscalls.len()
    );
    let _ = writeln!(s, "| nr | syscall | class | argc |");
    let _ = writeln!(s, "|---:|---|---|---:|");
    for d in ours {
        let _ = writeln!(s, "| {} | {} | {:?} | {} |", d.nr as u32, d.name, d.class, d.argc);
    }
    s
}

pub fn render_text(m: &Model) -> String {
    let rep = build_report(m);
    let mut s = String::new();
    let _ = writeln!(
        s,
        "{:<34} {:>6} {:>7} {:>7} {:>7} {:>6} {:>8} {:>9} {:>8}",
        "dll", "total", "tested", "impl", "partial", "stub", "missing", "unplanned", "%tested"
    );
    let mut last_tier = None;
    for ((t, name), r) in &rep.rows {
        if *t == Tier::Out {
            continue;
        }
        if last_tier != Some(*t) {
            let _ = writeln!(s, "-- {t:?} tier");
            last_tier = Some(*t);
        }
        let _ = writeln!(
            s,
            "{:<34} {:>6} {:>7} {:>7} {:>7} {:>6} {:>8} {:>9} {:>8}",
            name,
            r.total,
            r.n(Status::Tested),
            r.n(Status::Implemented),
            r.n(Status::Partial),
            r.n(Status::Stub),
            r.n(Status::Missing),
            r.by_target.get(&Target::Unplanned).copied().unwrap_or(0),
            pct(r.n(Status::Tested), r.total)
        );
    }
    let out: usize = rep.rows.iter().filter(|((t, _), _)| *t == Tier::Out).map(|(_, r)| r.total).sum();
    let _ = writeln!(s, "-- Out tier: {out} exports (see {STATUS_MD})");
    s
}

/// `--list`: one line per function, filtered.
pub fn list(m: &Model, dll_glob: &str, target: Option<&str>, status: Option<&str>) -> Result<String> {
    let tf = target.map(|t| Target::parse(t).ok_or(format!("unknown target {t:?}"))).transpose()?;
    let sf = status
        .map(|s| {
            if s == "missing" { Some(Status::Missing) } else { Status::parse(s) }.ok_or(format!("unknown status {s:?}"))
        })
        .transpose()?;
    let mut s = String::new();
    for (dll, names) in &m.reference {
        if !glob(dll_glob, dll) {
            continue;
        }
        for name in names {
            let (t, st) = (m.target(dll, name), m.status_of(dll, name));
            if tf.is_some_and(|x| x != t) || sf.is_some_and(|x| x != st) {
                continue;
            }
            let _ = writeln!(s, "{dll}\t{name}\t{}\t{}", t.label(), st.label());
        }
    }
    Ok(s)
}

/// `--check`: consistency of the hand-maintained files. Returns errors.
pub fn check(m: &Model, strict: bool) -> Vec<String> {
    let mut errs = m.load_errors.clone();

    let ours: BTreeSet<&str> = m.guest.keys().map(String::as_str).collect();
    for (dll, g) in &m.guest {
        let has_ref = m.reference.contains_key(dll);
        let noref = m.noref.iter().any(|n| glob(n, dll));
        if !has_ref && !noref {
            errs.push(format!(
                "{}: {dll} has no reference export list; add `noref {dll}` to {SCOPE} if that is expected",
                g.def_path.display()
            ));
        }
        for (name, fwd) in &g.exports {
            match fwd {
                None => match m.status.get(&(dll.clone(), name.clone())) {
                    None => errs.push(format!("{}: export {name} has no entry in {STATUS}", g.def_path.display())),
                    Some(e) if e.status == Status::Tested && e.tests.is_empty() => {
                        errs.push(format!("{STATUS}:{}: {dll} {name} is `tested` but lists no tests=", e.line))
                    }
                    Some(_) => {}
                },
                Some(f) => {
                    let tdll = f.rsplit_once('.').map(|(d, _)| defs::dll_name(d)).unwrap_or_default();
                    if !ours.contains(tdll.as_str()) {
                        errs.push(format!(
                            "{}: {name} forwards to {f}, which is not one of our DLLs",
                            g.def_path.display()
                        ));
                    }
                }
            }
            let ordinal_only = m.ordinal_only.contains(&(dll.clone(), name.clone()));
            if has_ref && !ordinal_only && !is_private(name) && !m.reference[dll].contains(name) {
                errs.push(format!("{}: {dll} {name} is not in the reference list (typo?)", g.def_path.display()));
            }
        }
    }
    for ((dll, name), e) in &m.status {
        let direct = m.guest.get(dll).and_then(|g| g.exports.get(name)).is_some_and(Option::is_none);
        if !direct {
            errs.push(format!("{STATUS}:{}: {dll} {name} is not a direct export of our {dll}", e.line));
        }
    }

    let known: BTreeMap<&str, bool> = m.syscalls.iter().map(|(n, t, _)| (n.as_str(), *t)).collect();
    for d in nt_types::SYSCALLS {
        // The loader's Local calls are ntdll exports, not syscalls (D47).
        if d.name.starts_with("Ldr") {
            if d.class != nt_types::Class::Local || !m.reference.get("ntdll.dll").is_some_and(|r| r.contains(d.name)) {
                errs.push(format!("nt-types: {} is not a Local call named after an ntdll export", d.name));
            }
            continue;
        }
        // The runtime's private calls have no Windows name (D54): Local
        // (thunks) or Broker (diagnostics, process start; D65), but never
        // exported by our ntdll.
        if d.name.starts_with("Minwine") {
            if m.guest.get("ntdll.dll").is_some_and(|g| g.exports.contains_key(d.name)) {
                errs.push(format!("nt-types: {} is a private call but our ntdll exports it", d.name));
            }
            continue;
        }
        match known.get(d.name) {
            Some(true) => {}
            Some(false) => errs.push(format!("nt-types: {} is not a syscall in the target build", d.name)),
            None => errs.push(format!("nt-types: {} is not a known NT syscall", d.name)),
        }
    }

    for (g, _) in &m.tiers {
        if !m.reference.keys().any(|d| glob(g, d)) && !m.noref.iter().any(|n| glob(g, n)) {
            errs.push(format!("{SCOPE}: tier pattern {g:?} matches no DLL"));
        }
    }

    // A Zw export is its Nt twin's alias: the same status (D828), but for
    // the Zw forms D246 left unexported.
    if let Some(names) = m.reference.get("ntdll.dll") {
        for zw in names.iter().filter(|n| n.starts_with("Zw")) {
            let nt = format!("Nt{}", &zw[2..]);
            if !names.contains(&nt) || ZW_NOT_ALIASED.contains(&zw.as_str()) {
                continue;
            }
            let (s_nt, s_zw) = (m.status_of("ntdll.dll", &nt), m.status_of("ntdll.dll", zw));
            if s_nt != s_zw {
                errs.push(format!(
                    "ntdll.dll {zw} is {} but its Nt form {nt} is {}: a Zw export is the Nt one's alias",
                    s_zw.label(),
                    s_nt.label()
                ));
            }
        }
    }

    if strict {
        for (dll, names) in &m.reference {
            if m.tier(dll) != Tier::Core {
                continue;
            }
            let n = names.iter().filter(|n| m.target(dll, n) == Target::Unplanned).count();
            if n > 0 {
                errs.push(format!("--strict: {dll}: {n} core-tier exports have no target milestone"));
            }
        }
        // A finished milestone's functions are done or explicitly moved
        // (docs/api-coverage.md): none may still be missing.
        let mut overdue: BTreeMap<u8, Vec<String>> = BTreeMap::new();
        for (dll, names) in &m.reference {
            if m.tier(dll) != Tier::Core {
                continue;
            }
            for n in names {
                if let Target::M(t) = m.target(dll, n)
                    && u32::from(t) <= conformance::IMPLEMENTED
                    && m.status_of(dll, n) == Status::Missing
                {
                    overdue.entry(t).or_default().push(format!("{dll}!{n}"));
                }
            }
        }
        for (t, names) in overdue {
            let first: Vec<_> = names.iter().take(5).map(String::as_str).collect();
            errs.push(format!(
                "--strict: M{t} is finished but {} core-tier exports targeting it are missing ({}{}); implement them or move them in {SCOPE}",
                names.len(),
                first.join(", "),
                if names.len() > 5 { ", ..." } else { "" }
            ));
        }
    }
    errs
}

// ---------------------------------------------------------------- M9 ledger

/// The M9 ownership ledger (D224), generated (D828).
pub const LEDGER: &str = "docs/m9-api-scope.tsv";
const LEDGER_AWK: &str = "docs/m9-ledger.awk";
const LEDGER_RULES: &str = "docs/m9-scope-rules.tsv";
/// The M9 private bridges: owner, status and evidence (D828).
const BRIDGES: &str = "docs/m9-private-bridges.tsv";
const LEDGER_HEADER: &str = "dll\tname\ttier\ttarget\tstatus\towner\tdisposition\tfamily\trule\n";

/// `docs/m9-api-scope.tsv` as the recipe in `docs/m9-ledger.awk`'s header
/// makes it: the generator over `--list '*'`'s rows, its lines sorted as
/// `LC_ALL=C sort` sorts them (by bytes), under the header line. The
/// generator's own errors (an unowned row, a post-M9 rule over an M9 row,
/// an implemented row under the catch-all, an undeclared rule shadow, ...)
/// are the error.
pub fn ledger(m: &Model, root: &Path) -> Result<String> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    let rows = list(m, "*", None, None)?;
    let mut child = Command::new("awk")
        .current_dir(root)
        .args(["-v", &format!("rules={LEDGER_RULES}"), "-v", &format!("scope={SCOPE}")])
        .args(["-v", &format!("status={STATUS}"), "-v", &format!("bridges={BRIDGES}"), "-f", LEDGER_AWK])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("awk (for {LEDGER}): {e}"))?;
    let mut stdin = child.stdin.take().ok_or("awk: no stdin")?;
    // A thread feeds the rows while the output is read, so neither pipe fills.
    let feeder = std::thread::spawn(move || stdin.write_all(rows.as_bytes()));
    let out = child.wait_with_output().map_err(|e| format!("awk (for {LEDGER}): {e}"))?;
    feeder.join().map_err(|_| "awk: the row feeder panicked")?.map_err(|e| format!("awk's input: {e}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        let errors: Vec<&str> = stderr.lines().filter(|l| l.starts_with("M9 ledger error")).collect();
        return Err(format!("{LEDGER_AWK} failed ({}): {}", out.status, errors.join("; ")));
    }
    let text = String::from_utf8(out.stdout).map_err(|e| format!("{LEDGER_AWK}: {e}"))?;
    let mut lines: Vec<&str> = text.lines().collect();
    lines.sort_unstable();
    let mut s = String::from(LEDGER_HEADER);
    for l in lines {
        s.push_str(l);
        s.push('\n');
    }
    Ok(s)
}

/// `--check`: the committed ledger is the one the generator makes now.
pub fn check_ledger(m: &Model, root: &Path) -> Vec<String> {
    match ledger(m, root) {
        Ok(s) if s == util::read(&root.join(LEDGER)).unwrap_or_default() => Vec::new(),
        Ok(_) => vec![format!("{LEDGER} is out of date: run `cargo xtask api-status --write`")],
        Err(e) => vec![e],
    }
}

// ---------------------------------------------------------------- test references

/// Every `tests=` reference of `api/status.txt` and of the private bridges
/// names a test that exists (D828): `conformance:<case>` a directory under
/// `tests/conformance/`; `<crate>::<path>` a module or function of a
/// workspace crate under `crates/` (or xtask), or of one of its
/// integration tests (`crates/<crate>/tests/<file>.rs`). Paths are
/// followed through `mod` declarations (files, `mod.rs` and inline
/// modules); the last segment may be a function.
pub fn check_test_refs(m: &Model, root: &Path) -> Vec<String> {
    let crates = crate_dirs(root);
    let mut known: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut why = |t: &str| known.entry(t.to_string()).or_insert_with(|| resolve_test(root, &crates, t)).clone();
    let mut errs = Vec::new();
    for ((dll, name), e) in &m.status {
        for t in &e.tests {
            if let Some(w) = why(t) {
                errs.push(format!("{STATUS}:{}: {dll} {name}: tests= {t:?} {w}", e.line));
            }
        }
    }
    match util::read(&root.join(BRIDGES)) {
        Ok(text) => {
            for (n, l) in data_lines(&text) {
                let f: Vec<&str> = l.split('\t').collect();
                let tests = f.get(4).and_then(|t| t.strip_prefix("tests="));
                let Some(tests) = tests.filter(|_| f.len() == 6) else {
                    errs.push(format!("{BRIDGES}:{n}: expected six tab-separated fields, the fifth tests=..."));
                    continue;
                };
                for t in tests.split(',').filter(|t| !t.is_empty()) {
                    if let Some(w) = why(t) {
                        errs.push(format!("{BRIDGES}:{n}: {}: tests= {t:?} {w}", f[0]));
                    }
                }
            }
        }
        Err(e) => errs.push(e),
    }
    errs
}

/// Workspace crate name (`-` as `_`) -> its directory.
fn crate_dirs(root: &Path) -> BTreeMap<String, PathBuf> {
    let mut dirs: Vec<PathBuf> =
        std::fs::read_dir(root.join("crates")).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    dirs.push(root.join("xtask"));
    let mut out = BTreeMap::new();
    for d in dirs {
        let Ok(toml) = util::read(&d.join("Cargo.toml")) else { continue };
        let mut in_package = false;
        for l in toml.lines().map(str::trim) {
            if l.starts_with('[') {
                in_package = l == "[package]";
            } else if in_package
                && let Some(v) = l.strip_prefix("name").map(str::trim_start).and_then(|v| v.strip_prefix('='))
            {
                out.insert(v.trim().trim_matches('"').replace('-', "_"), d.clone());
                break;
            }
        }
    }
    out
}

/// Why `t` names no test, or `None` when it does.
fn resolve_test(root: &Path, crates: &BTreeMap<String, PathBuf>, t: &str) -> Option<String> {
    if let Some(case) = t.strip_prefix("conformance:") {
        let ok = !case.is_empty() && !case.contains('/') && root.join("tests/conformance").join(case).is_dir();
        return (!ok).then(|| "names no case under tests/conformance/".into());
    }
    let segs: Vec<&str> = t.split("::").collect();
    if segs.len() < 2 || segs.iter().any(|s| s.is_empty()) {
        return Some("is neither conformance:<case> nor <crate>::<path>".into());
    }
    let Some(dir) = crates.get(&segs[0].replace('-', "_")) else {
        return Some(format!("names no workspace crate {:?}", segs[0]));
    };
    let src = dir.join("src");
    let lib = if src.join("lib.rs").is_file() { src.join("lib.rs") } else { src.join("main.rs") };
    let read = |p: &Path| std::fs::read_to_string(p).ok();
    let Some(text) = read(&lib) else { return Some(format!("{} cannot be read", lib.display())) };
    // An integration test, `crates/<crate>/tests/<file>.rs`.
    let it = dir.join("tests").join(format!("{}.rs", segs[1]));
    let (mut file, mut text, mut moddir, rest) = if declared(&text, "mod", segs[1]).is_none() && it.is_file() {
        let Some(t) = read(&it) else { return Some(format!("{} cannot be read", it.display())) };
        (it.clone(), t, it.with_extension(""), &segs[2..])
    } else {
        (lib, text, src, &segs[1..])
    };
    let rel = |p: &Path| p.strip_prefix(root).unwrap_or(p).display().to_string();
    for (i, s) in rest.iter().enumerate() {
        match declared(&text, "mod", s) {
            Some(Decl::Inline) => moddir = moddir.join(s),
            Some(Decl::File(path)) => {
                let next = match path {
                    Some(p) => file.parent().unwrap_or(root).join(p),
                    None => {
                        let (a, b) = (moddir.join(format!("{s}.rs")), moddir.join(s).join("mod.rs"));
                        if a.is_file() { a } else { b }
                    }
                };
                let Some(t) = read(&next) else { return Some(format!("module {s} has no file {}", rel(&next))) };
                moddir = if next.ends_with("mod.rs") {
                    next.parent().unwrap_or(root).into()
                } else {
                    next.with_extension("")
                };
                file = next;
                text = t;
            }
            None if i + 1 == rest.len() && declared(&text, "fn", s).is_some() => {}
            None => return Some(format!("no module or test {s} in {}", rel(&file))),
        }
    }
    None
}

#[derive(Debug, PartialEq)]
enum Decl {
    /// `mod x { ... }`, or `fn x(`.
    Inline,
    /// `mod x;`, with its `#[path = "..."]` if it has one.
    File(Option<String>),
}

/// A `mod <name>` or `fn <name>` declaration in `text` (`kw` is `mod` or
/// `fn`), by tokens: the keyword, then the name, then `;` or `{` (a module)
/// or `(` or `<` (a function).
fn declared(text: &str, kw: &str, name: &str) -> Option<Decl> {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    for (at, _) in text.match_indices(name) {
        let before = text[..at].trim_end_matches([' ', '\t']);
        let Some(head) = before.strip_suffix(kw) else { continue };
        if before.len() == at || head.chars().next_back().is_some_and(ident) {
            continue;
        }
        let after = text[at + name.len()..].trim_start();
        match (kw, after.chars().next()) {
            ("fn", Some('(' | '<')) => return Some(Decl::Inline),
            ("mod", Some('{')) => return Some(Decl::Inline),
            ("mod", Some(';')) => {
                // `#[path = "..."]` right before the declaration (its
                // visibility between them).
                let head = head.trim_end();
                let head = head
                    .strip_suffix("pub")
                    .or_else(|| head.strip_suffix(')').and_then(|h| h.rfind("pub(").map(|i| &h[..i])))
                    .unwrap_or(head);
                let path = head.trim_end().strip_suffix("\"]").and_then(|h| {
                    let i = h.rfind("#[path")?;
                    Some(h[i..].split_once('"')?.1.to_string())
                });
                return Some(Decl::File(path));
            }
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------- syscall table

const ABI: &str = "docs/abi.md";

/// `docs/abi.md`'s "Syscall numbers" table is `nt_types::SYSCALLS`, row for
/// row: number, name, class and argument count (D828).
pub fn check_syscall_table(root: &Path) -> Vec<String> {
    match util::read(&root.join(ABI)) {
        Ok(text) => syscall_table_errors(&text),
        Err(e) => vec![e],
    }
}

fn syscall_table_errors(abi: &str) -> Vec<String> {
    let mut errs = Vec::new();
    let mut rows: BTreeMap<u32, (String, String, String)> = BTreeMap::new();
    let mut in_section = false;
    for (n, l) in abi.lines().enumerate() {
        if l.starts_with("## ") {
            in_section = l == "## Syscall numbers";
            continue;
        }
        if !in_section || !l.starts_with('|') {
            continue;
        }
        let c: Vec<&str> = l.trim_matches('|').split('|').map(str::trim).collect();
        let Ok(nr) = c[0].parse::<u32>() else { continue };
        if c.len() != 4 {
            errs.push(format!("{ABI}:{}: expected `| nr | syscall | class | argc |`", n + 1));
        } else if rows.insert(nr, (c[1].into(), c[2].into(), c[3].into())).is_some() {
            errs.push(format!("{ABI}:{}: syscall number {nr} listed twice", n + 1));
        }
    }
    for d in nt_types::SYSCALLS {
        let nr = d.nr as u32;
        let want = (d.name.to_string(), format!("{:?}", d.class), d.argc.to_string());
        match rows.remove(&nr) {
            Some(got) if got == want => {}
            Some(got) => errs.push(format!("{ABI}: syscall {nr} is {got:?} in the table but {want:?} in nt-types")),
            None => errs.push(format!("{ABI}: syscall {nr} ({}) is missing from the table", d.name)),
        }
    }
    // A retired number is never reused: it stays as a `reserved` row.
    for (nr, (name, ..)) in rows {
        if !name.starts_with("reserved (retired ") {
            errs.push(format!("{ABI}: syscall {nr} ({name}) is in the table but not in nt-types"));
        }
    }
    errs
}

// ---------------------------------------------------------------- corpus

/// Imports of one PE file: (dll, name or `#ordinal`), including delay-load.
fn imports_of(bytes: &[u8]) -> Result<Vec<(String, String)>> {
    let mut opts = goblin::pe::options::ParseOptions::default();
    opts.parse_attribute_certificates = false;
    opts.parse_resources = false;
    opts.parse_tls_data = false;
    let pe = goblin::pe::PE::parse_with_opts(bytes, &opts).map_err(|e| e.to_string())?;
    let mut out: Vec<(String, String)> = pe
        .imports
        .iter()
        .map(|i| {
            let name = match i.name.strip_prefix("ORDINAL ") {
                Some(o) => format!("#{o}"),
                None => i.name.to_string(),
            };
            (defs::dll_name(i.dll), name)
        })
        .collect();
    out.extend(delay_imports(bytes, &pe));
    out.sort();
    out.dedup();
    Ok(out)
}

/// goblin does not parse the delay-load directory; do it here (bounded).
fn delay_imports(bytes: &[u8], pe: &goblin::pe::PE) -> Vec<(String, String)> {
    let Some(dir) = pe.header.optional_header.and_then(|o| o.data_directories.get_delay_import_descriptor().copied())
    else {
        return Vec::new();
    };
    let rva_to_off = |rva: u64| -> Option<usize> {
        pe.sections.iter().find_map(|s| {
            let (va, size) = (s.virtual_address as u64, s.size_of_raw_data.max(s.virtual_size) as u64);
            (rva >= va && rva < va + size).then(|| (rva - va + s.pointer_to_raw_data as u64) as usize)
        })
    };
    let u32_at = |o: usize| bytes.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let u64_at = |o: usize| bytes.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
    let cstr_at = |o: usize| -> Option<String> {
        let b = bytes.get(o..)?;
        let end = b.iter().take(512).position(|&c| c == 0)?;
        Some(String::from_utf8_lossy(&b[..end]).into_owned())
    };
    let mut out = Vec::new();
    let Some(mut d) = rva_to_off(dir.virtual_address as u64) else { return out };
    for _ in 0..256 {
        let (Some(attrs), Some(name_rva), Some(int_rva)) = (u32_at(d), u32_at(d + 4), u32_at(d + 16)) else { break };
        if name_rva == 0 {
            break;
        }
        // attrs bit 0 set: RVAs (all x64 images); otherwise VAs.
        let fix = |v: u64| if attrs & 1 == 1 { v } else { v.wrapping_sub(pe.image_base) };
        let Some(dll) = rva_to_off(fix(name_rva as u64)).and_then(cstr_at) else { break };
        if let Some(mut t) = rva_to_off(fix(int_rva as u64)) {
            for _ in 0..65536 {
                let Some(thunk) = u64_at(t) else { break };
                if thunk == 0 {
                    break;
                }
                let name = if thunk & (1 << 63) != 0 {
                    Some(format!("#{}", thunk & 0xFFFF))
                } else {
                    rva_to_off(fix(thunk & 0x7FFF_FFFF)).and_then(|o| cstr_at(o + 2))
                };
                if let Some(n) = name {
                    out.push((defs::dll_name(&dll), n));
                }
                t += 8;
            }
        }
        d += 32;
    }
    out
}

pub fn corpus(m: &Model, dir: &Path, top: usize) -> Result<String> {
    let files: Vec<PathBuf> = util::walk(dir)
        .into_iter()
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("dll"))
        })
        .collect();
    // DLLs shipped next to a program are its own, not system APIs. Only
    // the importer's directory counts: a program in a subdirectory may ship
    // a DLL (Python's vcruntime140.dll) that other programs get from us.
    let own: BTreeSet<(PathBuf, String)> = files
        .iter()
        .filter_map(|p| Some((p.parent()?.to_path_buf(), defs::dll_name(p.file_name()?.to_str()?))))
        .collect();
    let mut s = String::new();
    let mut blockers: BTreeMap<(String, String), usize> = BTreeMap::new();
    let _ = writeln!(s, "{:<40} {:>8} {:>8} {:>8}", "program", "imports", "usable", "%");
    for f in &files {
        let rel = f.strip_prefix(dir).unwrap_or(f).display().to_string();
        let bytes = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let imports = match imports_of(&bytes) {
            Ok(v) => v,
            Err(e) => {
                let _ = writeln!(s, "{rel:<40} (unparseable: {e})");
                continue;
            }
        };
        let dir_of = f.parent().map(Path::to_path_buf).unwrap_or_default();
        let system: Vec<_> = imports.into_iter().filter(|(d, _)| !own.contains(&(dir_of.clone(), d.clone()))).collect();
        let usable = system.iter().filter(|(d, n)| m.status_of(d, n).usable()).count();
        for (d, n) in system.iter().filter(|(d, n)| !m.status_of(d, n).usable()) {
            *blockers.entry((d.clone(), n.clone())).or_default() += 1;
        }
        let _ = writeln!(s, "{rel:<40} {:>8} {:>8} {:>8}", system.len(), usable, pct(usable, system.len()));
    }
    let mut ranked: Vec<_> = blockers.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let _ = writeln!(s, "\nmost-needed missing functions (programs blocked):");
    for ((d, n), c) in ranked.into_iter().take(top) {
        let _ = writeln!(s, "{c:>5}  {d}!{n}  [target {}]", m.target(&d, &n).label());
    }
    Ok(s)
}

pub fn status_counts(m: &Model) -> String {
    let rep = build_report(m);
    let mut core = Row::default();
    for ((t, _), r) in &rep.rows {
        if *t == Tier::Core {
            core.merge(r);
        }
    }
    let parts: Vec<String> = Status::ALL.iter().map(|s| format!("{} {}", core.n(*s), s.label())).collect();
    format!("core tier: {} exports: {}", core.total, parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Model {
        let mut m = Model::default();
        m.reference.insert("ntdll.dll".into(), ["NtClose", "NtWriteFile"].iter().map(|s| s.to_string()).collect());
        m.reference.insert("kernel32.dll".into(), ["ExitProcess", "Beep"].iter().map(|s| s.to_string()).collect());
        m.reference.insert("api-ms-win-core-processthreads-l1-1-0.dll".into(), ["ExitProcess".to_string()].into());
        m.tiers = vec![("*".into(), Tier::Core)];
        m.plans =
            vec![("ntdll.dll".into(), "Nt*".into(), Target::M(3)), ("kernel32.dll".into(), "*".into(), Target::M(4))];
        // The schema's newer minor version serves the reference's -l1-1-0.
        m.apisets.insert(apiset_key("api-ms-win-core-processthreads-l1-1-3"), "kernelbase.dll".into());
        m.guest.insert(
            "ntdll.dll".into(),
            GuestDll { def_path: "n".into(), exports: [("NtWriteFile".to_string(), None)].into() },
        );
        m.guest.insert(
            "kernelbase.dll".into(),
            GuestDll { def_path: "kb".into(), exports: [("ExitProcess".to_string(), None)].into() },
        );
        m.guest.insert(
            "kernel32.dll".into(),
            GuestDll {
                def_path: "k32".into(),
                exports: [("ExitProcess".to_string(), Some("kernelbase.ExitProcess".to_string()))].into(),
            },
        );
        m.status.insert(
            ("ntdll.dll".into(), "NtWriteFile".into()),
            StatusEntry { status: Status::Tested, tests: vec!["t".into()], line: 1 },
        );
        m.status.insert(
            ("kernelbase.dll".into(), "ExitProcess".into()),
            StatusEntry { status: Status::Implemented, tests: vec![], line: 2 },
        );
        m.noref = vec!["kernelbase.dll".into()];
        m
    }

    #[test]
    fn apiset_lookup_ignores_last_component() {
        assert_eq!(apiset_key("API-MS-Win-Core-File-L1-2-0.dll"), "api-ms-win-core-file-l1-2");
        assert_eq!(apiset_key("api-ms-win-core-file-l1-2-4"), "api-ms-win-core-file-l1-2");
        assert_ne!(apiset_key("api-ms-win-core-file-l1-2-0.dll"), apiset_key("api-ms-win-core-file-l2-1-0.dll"));
        let m = model();
        assert_eq!(m.contract_host("api-ms-win-core-processthreads-l1-1-0.dll"), Some("kernelbase.dll"));
        assert_eq!(m.contract_host("api-ms-win-core-processthreads-l1-2-0.dll"), None);
    }

    #[test]
    fn status_resolution() {
        let m = model();
        assert_eq!(m.status_of("ntdll.dll", "NtWriteFile"), Status::Tested);
        assert_eq!(m.status_of("ntdll.dll", "NtClose"), Status::Missing);
        assert_eq!(m.status_of("kernel32.dll", "ExitProcess"), Status::Implemented, "via forwarder");
        assert_eq!(
            m.status_of("api-ms-win-core-processthreads-l1-1-0.dll", "ExitProcess"),
            Status::Implemented,
            "via API set"
        );
        assert_eq!(m.status_of("user32.dll", "MessageBoxW"), Status::Missing);
    }

    #[test]
    fn an_import_entry_takes_its_functions_status() {
        let mut m = model();
        let k32 = &mut m.guest.get_mut("kernel32.dll").unwrap().exports;
        k32.insert("ExitProcess".into(), None);
        k32.insert("Beep".into(), None);
        k32.insert("NtWriteFile".into(), None);
        m.status.insert(
            ("kernel32.dll".into(), "Beep".into()),
            StatusEntry { status: Status::Partial, tests: vec![], line: 3 },
        );
        let entries = ["ExitProcess", "Beep", "NtWriteFile", "Missing"].map(|n| ("kernel32.dll".to_string(), n.into()));
        m.resolve_import_entries(&entries);
        let k32 = &m.guest["kernel32.dll"].exports;
        assert_eq!(k32["ExitProcess"].as_deref(), Some("kernelbase.ExitProcess"));
        assert_eq!(k32["NtWriteFile"].as_deref(), Some("ntdll.NtWriteFile"), "the second DLL of the list");
        assert_eq!(k32["Beep"], None, "its own status line keeps it direct");
        assert_eq!(m.status_of("kernel32.dll", "ExitProcess"), Status::Implemented);
        assert_eq!(m.status_of("kernel32.dll", "NtWriteFile"), Status::Tested);
        assert_eq!(m.status_of("kernel32.dll", "Beep"), Status::Partial);
        assert!(!k32.contains_key("Missing"));
    }

    #[test]
    fn targets_and_contract_inheritance() {
        let m = model();
        assert_eq!(m.target("ntdll.dll", "NtClose"), Target::M(3));
        assert_eq!(m.target("ntdll.dll", "RtlFoo"), Target::Unplanned);
        // Contract without its own rule inherits the host's (kernelbase has none here).
        assert_eq!(m.target("api-ms-win-core-processthreads-l1-1-0.dll", "ExitProcess"), Target::Unplanned);
        let mut m = model();
        m.plans.insert(0, ("kernelbase.dll".into(), "Exit*".into(), Target::M(4)));
        m.plans.insert(0, ("api-ms-win-core-*".into(), "*".into(), Target::Host));
        m.plans.push(("api-ms-win-*".into(), "*".into(), Target::Later));
        assert_eq!(m.target("api-ms-win-core-processthreads-l1-1-0.dll", "ExitProcess"), Target::M(4), "host rule");
        assert_eq!(m.target("api-ms-win-shell-foo-l1-1-0.dll", "X"), Target::Later);
    }

    #[test]
    fn check_finds_inconsistencies() {
        let mut m = model();
        // Nt* names are syscalls; Ldr* names must be ntdll exports instead (D47).
        let (ldr, nt): (Vec<&nt_types::SyscallDesc>, Vec<_>) = nt_types::SYSCALLS
            .iter()
            .filter(|d| !d.name.starts_with("Minwine"))
            .partition(|d| d.name.starts_with("Ldr"));
        m.syscalls = nt.iter().map(|d| (d.name.to_string(), true, true)).collect();
        let e = check(&m, false);
        assert!(e.iter().any(|e| e.contains("LdrLoadDll is not a Local call named after an ntdll export")), "{e:?}");
        m.reference.entry("ntdll.dll".into()).or_default().extend(ldr.iter().map(|d| d.name.to_string()));
        assert!(check(&m, false).is_empty(), "{:?}", check(&m, false));

        m.guest.get_mut("ntdll.dll").unwrap().exports.insert("NtClose".into(), None);
        let e = check(&m, false);
        assert!(e.iter().any(|e| e.contains("NtClose has no entry")), "{e:?}");

        m.status.insert(
            ("ntdll.dll".into(), "NtBogus".into()),
            StatusEntry { status: Status::Stub, tests: vec![], line: 9 },
        );
        assert!(check(&m, false).iter().any(|e| e.contains("NtBogus is not a direct export")));

        assert!(check(&m, true).iter().any(|e| e.contains("--strict")));

        // An ordinal-only export (D453) needs a status line but no
        // reference name.
        m.guest.get_mut("ntdll.dll").unwrap().exports.insert("NtOrdinalOnly".into(), None);
        m.status.insert(
            ("ntdll.dll".into(), "NtOrdinalOnly".into()),
            StatusEntry { status: Status::Partial, tests: vec![], line: 10 },
        );
        assert!(check(&m, false).iter().any(|e| e.contains("NtOrdinalOnly is not in the reference list")));
        m.ordinal_only.insert(("ntdll.dll".into(), "NtOrdinalOnly".into()));
        assert!(!check(&m, false).iter().any(|e| e.contains("NtOrdinalOnly")));

        // A private export (D687) needs a status line but no reference
        // name.
        m.guest.get_mut("ntdll.dll").unwrap().exports.insert("minwine_private".into(), None);
        assert!(check(&m, false).iter().any(|e| e.contains("minwine_private has no entry")));
        m.status.insert(
            ("ntdll.dll".into(), "minwine_private".into()),
            StatusEntry { status: Status::Partial, tests: vec![], line: 11 },
        );
        assert!(!check(&m, false).iter().any(|e| e.contains("minwine_private")));
    }

    #[test]
    fn targets_cover_the_whole_ladder() {
        for (s, t) in [("M0", Target::M(0)), ("M9", Target::M(9)), ("M10", Target::M(10)), ("M11", Target::M(11))] {
            assert_eq!(Target::parse(s), Some(t), "{s}");
            assert_eq!(t.label(), s);
        }
        for bad in ["M12", "M99", "M01", "M00", "M", "M-1", "M1a", "m4", "M8a", "M100"] {
            assert_eq!(Target::parse(bad), None, "{bad}");
        }
        assert_eq!(Target::parse("later"), Some(Target::Later));
    }

    #[test]
    fn strict_refuses_missing_functions_of_finished_milestones() {
        let mut m = model();
        m.syscalls = nt_types::SYSCALLS.iter().map(|d| (d.name.to_string(), true, true)).collect();
        m.reference
            .entry("ntdll.dll".into())
            .or_default()
            .extend(nt_types::SYSCALLS.iter().filter(|d| d.name.starts_with("Ldr")).map(|d| d.name.to_string()));
        let overdue =
            |m: &Model| -> Vec<String> { check(m, true).into_iter().filter(|e| e.contains("is finished")).collect() };
        // NtClose (M3) and kernel32 Beep (M4) are missing; the Ldr names
        // target M3 too and are missing.
        let e = overdue(&m);
        assert!(
            e.iter().any(|e| e.starts_with("--strict: M3 is finished") && e.contains("ntdll.dll!NtClose")),
            "{e:?}"
        );
        assert!(e.iter().any(|e| e.contains("M4 is finished but 1 ") && e.contains("kernel32.dll!Beep")), "{e:?}");
        assert!(check(&m, false).iter().all(|e| !e.contains("is finished")), "only --strict checks it");
        // Moving them to a later milestone or `later` clears the error; a
        // stub counts as an explicit, recorded state.
        m.plans.insert(0, ("kernel32.dll".into(), "Beep".into(), Target::M(10)));
        m.plans.insert(0, ("ntdll.dll".into(), "*".into(), Target::Later));
        assert!(overdue(&m).is_empty(), "{:?}", overdue(&m));
        m.plans.remove(0);
        m.guest
            .get_mut("ntdll.dll")
            .unwrap()
            .exports
            .extend(m.reference["ntdll.dll"].iter().filter(|n| *n != "NtWriteFile").map(|n| (n.clone(), None)));
        assert!(overdue(&m).is_empty(), "exported without a status line counts as a stub");
    }

    #[test]
    fn a_zw_export_has_its_nt_forms_status() {
        let mut m = model();
        m.syscalls = nt_types::SYSCALLS.iter().map(|d| (d.name.to_string(), true, true)).collect();
        m.reference
            .entry("ntdll.dll".into())
            .or_default()
            .extend(nt_types::SYSCALLS.iter().filter(|d| d.name.starts_with("Ldr")).map(|d| d.name.to_string()));
        let names = ["ZwWriteFile", "ZwAlertThread", "NtAlertThread"].map(String::from);
        m.reference.get_mut("ntdll.dll").unwrap().extend(names);
        let zw = |m: &Model| check(m, false).into_iter().filter(|e| e.contains("Nt one's alias")).collect::<Vec<_>>();
        let e = zw(&m);
        assert!(e.len() == 1 && e[0].contains("ZwWriteFile is missing but its Nt form NtWriteFile is tested"), "{e:?}");
        // The alias forwards to the Nt export: the same status.
        m.guest.get_mut("ntdll.dll").unwrap().exports.insert("ZwWriteFile".into(), Some("ntdll.NtWriteFile".into()));
        assert!(zw(&m).is_empty(), "{:?}", zw(&m));
        // D246's unexported ZwAlertThread is the documented exception.
        m.guest.get_mut("ntdll.dll").unwrap().exports.insert("NtAlertThread".into(), None);
        m.status.insert(
            ("ntdll.dll".into(), "NtAlertThread".into()),
            StatusEntry { status: Status::Tested, tests: vec!["t".into()], line: 3 },
        );
        assert!(zw(&m).is_empty(), "{:?}", zw(&m));
    }

    #[test]
    fn the_abi_syscall_table_is_nt_types() {
        let row =
            |d: &nt_types::SyscallDesc| format!("| {} | {} | {:?} | {} |\n", d.nr as u32, d.name, d.class, d.argc);
        let mut table =
            String::from("# ABI\n\n## Syscall numbers\n\n| nr | syscall | class | argc |\n|---:|---|---|---:|\n");
        for d in nt_types::SYSCALLS {
            table.push_str(&row(d));
        }
        table.push_str("| 9999 | reserved (retired MinwineOld) | — | — |\n\n## Next\n\n| 1 | not | the | table |\n");
        assert!(syscall_table_errors(&table).is_empty(), "{:?}", syscall_table_errors(&table));
        let first = &nt_types::SYSCALLS[0];
        let wrong = table.replacen(&row(first), &format!("| {} | {} | Local | 99 |\n", first.nr as u32, first.name), 1);
        let e = syscall_table_errors(&wrong);
        assert!(e.len() == 1 && e[0].contains("in the table but"), "{e:?}");
        let gone = table.replacen(&row(first), "", 1);
        assert!(syscall_table_errors(&gone)[0].contains("is missing from the table"));
        let extra = table.replace("reserved (retired MinwineOld)", "NtSomethingNew");
        assert!(syscall_table_errors(&extra)[0].contains("NtSomethingNew) is in the table but not in nt-types"));
        let twice = table.replacen("## Next", &format!("{}\n## Next", row(first)), 1);
        assert!(syscall_table_errors(&twice).iter().any(|e| e.contains("listed twice")));
    }

    #[test]
    fn declarations_are_found_by_tokens() {
        let text = "mod a;\npub mod b { }\npub(crate) mod c;\n#[path = \"x/d.rs\"]\nmod d;\nfn e() {}\nfn f<T>() {}\n\
                    mod tests_more;\n// mod g;x\nlet mod_h = 1;\n";
        assert_eq!(declared(text, "mod", "a"), Some(Decl::File(None)));
        assert_eq!(declared(text, "mod", "b"), Some(Decl::Inline));
        assert_eq!(declared(text, "mod", "c"), Some(Decl::File(None)));
        assert_eq!(declared(text, "mod", "d"), Some(Decl::File(Some("x/d.rs".into()))));
        assert_eq!(declared(text, "fn", "e"), Some(Decl::Inline));
        assert_eq!(declared(text, "fn", "f"), Some(Decl::Inline));
        assert_eq!(declared(text, "mod", "tests"), None, "a longer name is another module");
        assert_eq!(declared(text, "mod", "e"), None);
        assert_eq!(declared(text, "mod", "h"), None);
    }

    #[test]
    fn test_references_resolve_in_this_workspace() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let crates = crate_dirs(root);
        for ok in ["xtask::coverage::tests", "xtask::coverage::tests::grouping", "nt_layer::family"] {
            assert_eq!(resolve_test(root, &crates, ok), None, "{ok}");
        }
        for bad in [
            "xtask::coverage::tests::no_such_test",
            "xtask::no_such_module",
            "no_such_crate::tests",
            "conformance:no_such_case",
            "conformance:",
            "xtask",
            "xtask::",
        ] {
            assert!(resolve_test(root, &crates, bad).is_some(), "{bad}");
        }
        let case = std::fs::read_dir(root.join("tests/conformance")).unwrap().flatten().find(|e| e.path().is_dir());
        let case = format!("conformance:{}", case.unwrap().file_name().to_string_lossy());
        assert_eq!(resolve_test(root, &crates, &case), None, "{case}");
    }

    #[test]
    fn grouping() {
        assert_eq!(group_key("api-ms-win-crt-stdio-l1-1-0.dll"), "api-ms-win-crt-*");
        assert_eq!(group_key("ntdll.dll"), "ntdll.dll");
    }
}
