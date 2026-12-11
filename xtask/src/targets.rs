//! `cargo xtask targets [--check] [--tier T] [--status S]`: validate and list
//! the target set in `tests/targets/manifest.txt` (plan §5.2, D99; M9 Task
//! 05). `--check` also validates the case files under `tests/targets/<id>/`.
//! `targets fetch`, `targets run`, `targets fixtures` and `targets
//! frametimes-compare` are the runner (M9 Task 45, `target_run`).
//!
//! The manifest is plain text: one stanza per program, a `[id]` line and
//! then `key = value` lines. `#` starts a comment.
//!
//! ```text
//! [puzzles]
//! name = Simon Tatham's Portable Puzzle Collection
//! version = 20261103.abcdef0
//! tier = win32                 console | win32 | d3d11 | d3d12 | vulkan | gl
//! status = candidate           candidate | selected | rejected
//! availability = free          free | local-only (the user's own copy, never fetched: D811)
//! licence = MIT
//! source = https://...         the official download page or file
//! artifact = puzzles.exe       the file the hash covers, or - when not downloaded
//! sha256 = <64 hex>            or `unknown` while not downloaded
//! imports = kernel32 user32 gdi32 ...     or `unknown`
//! script = ...                 the interactions a scripted run performs
//! end-state = ...              what the run checks at its end
//! milestone = M9               the milestone that should make it pass
//! proton = ...                 the Proton result, or `not found`
//! decision = D241              only with status = selected: the D entry that selected it
//! notes = ...                  optional
//! ```
//!
//! A `selected` entry needs a `decision` naming an existing D entry, a known
//! hash and a downloaded artifact. The target set grows only through D
//! entries (plan §5.2), so nothing here selects a program.

use std::collections::BTreeMap;
use std::path::Path;

use crate::oracle;
use crate::target_run;
use crate::util::{self, Result};

pub const MANIFEST: &str = "tests/targets/manifest.txt";
const TIERS: [&str; 6] = ["console", "win32", "d3d11", "d3d12", "vulkan", "gl"];
const STATUSES: [&str; 3] = ["candidate", "selected", "rejected"];
const AVAILABILITY: [&str; 2] = ["free", "local-only"];
const REQUIRED: [&str; 14] = [
    "name",
    "version",
    "tier",
    "status",
    "availability",
    "licence",
    "source",
    "artifact",
    "sha256",
    "imports",
    "script",
    "end-state",
    "milestone",
    "proton",
];
const OPTIONAL: [&str; 2] = ["decision", "notes"];

/// One program of the target set.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub id: String,
    pub fields: BTreeMap<String, String>,
}

impl Target {
    pub fn get(&self, key: &str) -> &str {
        self.fields.get(key).map_or("", String::as_str)
    }
}

/// Parse and validate a manifest. `decision_exists` says whether a D entry
/// with that number is recorded.
pub fn parse(text: &str, decision_exists: &dyn Fn(u32) -> bool) -> Result<Vec<Target>> {
    let mut targets: Vec<Target> = Vec::new();
    for (n, line) in util::data_lines(text) {
        let at = |msg: String| format!("{MANIFEST}:{n}: {msg}");
        if let Some(id) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let ok = !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            if !ok {
                return Err(at(format!("target id {id:?} must be lowercase letters, digits and -")));
            }
            if targets.iter().any(|t| t.id == id) {
                return Err(at(format!("duplicate target {id}")));
            }
            targets.push(Target { id: id.into(), fields: BTreeMap::new() });
            continue;
        }
        let t = targets.last_mut().ok_or_else(|| at("key before the first [id]".into()))?;
        let (k, v) = line.split_once('=').ok_or_else(|| at("expected key = value".into()))?;
        let (k, v) = (k.trim(), v.trim());
        if !REQUIRED.contains(&k) && !OPTIONAL.contains(&k) {
            return Err(at(format!("unknown key {k:?}")));
        }
        if v.is_empty() {
            return Err(at(format!("{k} is empty")));
        }
        if t.fields.insert(k.into(), v.into()).is_some() {
            return Err(at(format!("{k} given twice")));
        }
    }
    for t in &targets {
        check(t, decision_exists).map_err(|e| format!("{MANIFEST}: [{}]: {e}", t.id))?;
    }
    Ok(targets)
}

fn check(t: &Target, decision_exists: &dyn Fn(u32) -> bool) -> Result<()> {
    if let Some(k) = REQUIRED.iter().find(|k| !t.fields.contains_key(**k)) {
        return Err(format!("missing {k}"));
    }
    let one_of = |key: &str, allowed: &[&str]| {
        if allowed.contains(&t.get(key)) { Ok(()) } else { Err(format!("{key} must be one of {allowed:?}")) }
    };
    one_of("tier", &TIERS)?;
    one_of("status", &STATUSES)?;
    one_of("availability", &AVAILABILITY)?;
    if oracle::milestone(t.get("milestone")).is_none() {
        return Err("milestone must be M<n>".into());
    }
    let sha = t.get("sha256");
    let hex = sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !hex && sha != "unknown" {
        return Err("sha256 must be 64 lowercase hex digits or `unknown`".into());
    }
    if hex == (t.get("artifact") == "-") {
        return Err("a hash needs its artifact, and an artifact needs its hash".into());
    }
    match (t.get("status"), t.fields.get("decision")) {
        ("selected", None) => Err("a selected target needs the decision that selected it".into()),
        ("selected", Some(d)) => {
            let n = d.strip_prefix('D').and_then(|n| n.parse().ok()).ok_or("decision must be D<n>")?;
            if !decision_exists(n) {
                Err(format!("decision {d} is not recorded in docs/decisions/"))
            } else if !hex {
                Err("a selected target needs its pinned hash".into())
            } else {
                Ok(())
            }
        }
        (_, Some(_)) => Err("only a selected target names a decision".into()),
        _ => Ok(()),
    }
}

/// Whether `docs/decisions/` (or its archive) holds an entry `D<n>-*.md`.
fn decision_recorded(root: &Path, n: u32) -> bool {
    let prefix = format!("D{n}-");
    ["docs/decisions", "docs/decisions/archive"].iter().any(|d| {
        std::fs::read_dir(root.join(d)).is_ok_and(|rd| {
            rd.flatten().any(|e| e.file_name().to_str().is_some_and(|f| f.starts_with(&prefix) && f.ends_with(".md")))
        })
    })
}

fn load(root: &Path) -> Result<Vec<Target>> {
    parse(&util::read(&root.join(MANIFEST))?, &|n| decision_recorded(root, n))
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("fetch") => {
            let rest = &args[1..];
            let all = rest.iter().any(|a| a == "--all");
            let ids: Vec<String> = rest.iter().filter(|a| *a != "--all").cloned().collect();
            if all == !ids.is_empty() || ids.iter().any(|a| a.starts_with('-')) {
                return Err("usage: targets fetch <id>...|--all".into());
            }
            return target_run::fetch(root, &load(root)?, &ids, all);
        }
        Some("run") => return target_run::run(root, &load(root)?, &target_run::parse_run_options(&args[1..])?),
        Some("fixtures") if args.len() == 1 => return target_run::write_fixtures(root),
        Some("frametimes-compare") => return target_run::frametimes_compare(&args[1..]),
        Some("timings-compare") => return target_run::timings_compare(&args[1..]),
        _ => {}
    }
    let (mut check_only, mut tier, mut status) = (false, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--check" => check_only = true,
            "--tier" => tier = Some(it.next().ok_or("--tier needs a value")?.clone()),
            "--status" => status = Some(it.next().ok_or("--status needs a value")?.clone()),
            other => return Err(format!("targets: unknown argument {other:?}")),
        }
    }
    let targets = load(root)?;
    let selected = targets.iter().filter(|t| t.get("status") == "selected").count();
    if check_only {
        let cases = target_run::check_cases(root, &targets)?;
        println!("targets: ok ({} entries, {selected} selected, {cases} case files)", targets.len());
        return Ok(());
    }
    for t in targets.iter().filter(|t| {
        tier.as_deref().is_none_or(|w| t.get("tier") == w) && status.as_deref().is_none_or(|w| t.get("status") == w)
    }) {
        println!(
            "{:<16} {:<9} {:<6} {:<10} {} {}",
            t.id,
            t.get("status"),
            t.get("tier"),
            t.get("availability"),
            t.get("name"),
            t.get("version")
        );
    }
    println!("{} entries, {selected} selected", targets.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn entry(extra: &str) -> String {
        format!(
            "[t]\nname = T\nversion = 1\ntier = win32\navailability = free\nlicence = MIT\n\
             source = https://example.org\nartifact = t.exe\nsha256 = {HASH}\nimports = user32\n\
             script = open, close\nend-state = exit 0\nmilestone = M9\nproton = not found\n{extra}"
        )
    }

    fn parse_with(text: &str) -> Result<Vec<Target>> {
        parse(text, &|n| n == 238)
    }

    #[test]
    fn candidates_parse_and_selection_needs_a_decision() {
        let t = parse_with(&entry("status = candidate\n")).unwrap();
        assert_eq!(t[0].get("status"), "candidate");
        assert!(parse_with(&entry("status = selected\n")).is_err(), "no decision");
        assert!(parse_with(&entry("status = selected\ndecision = D999\n")).is_err(), "unrecorded decision");
        assert!(parse_with(&entry("status = selected\ndecision = D238\n")).is_ok());
        assert!(parse_with(&entry("status = candidate\ndecision = D238\n")).is_err(), "only selected names one");
    }

    #[test]
    fn fields_are_checked() {
        assert!(parse_with(&entry("status = maybe\n")).is_err());
        assert!(parse_with(&entry("status = candidate\nowner = me\n")).is_err());
        assert!(parse_with(&entry("status = candidate\nstatus = candidate\n")).is_err());
        assert!(parse_with(&entry("status = candidate\n").replace("tier = win32", "tier = dos")).is_err());
        assert!(parse_with(&entry("status = candidate\n").replace("milestone = M9", "milestone = soon")).is_err());
        assert!(
            parse_with(&entry("status = candidate\n").replace("availability = free", "availability = paid")).is_err()
        );
        assert!(parse_with(&entry("status = candidate\n").replace(HASH, "abc")).is_err());
        let unknown = entry("status = candidate\n").replace(HASH, "unknown");
        assert!(parse_with(&unknown).is_err(), "unknown hash with an artifact");
        assert!(parse_with(&unknown.replace("artifact = t.exe", "artifact = -")).is_ok());
        assert!(parse_with(&format!("{}{}", entry("status = candidate\n"), entry("status = candidate\n"))).is_err());
        assert!(parse_with("name = orphan\n").is_err());
        assert!(parse_with("[Bad Id]\n").is_err());
    }

    #[test]
    fn the_repository_manifest_selects_exactly_the_d242_d545_and_d811_targets() {
        let root = util::root();
        let targets = parse(&util::read(&root.join(MANIFEST)).unwrap(), &|n| decision_recorded(&root, n)).unwrap();
        assert!(targets.len() >= 2);
        let mut selected: Vec<&str> =
            targets.iter().filter(|t| t.get("status") == "selected").map(|t| t.id.as_str()).collect();
        selected.sort_unstable();
        assert_eq!(
            selected,
            [
                "chocolate-doom",
                "god-of-war-2018",
                "notepad-plus-plus",
                "openttd",
                "sumatrapdf",
                "unvanquished",
                "unvanquished-server",
                "witcher3"
            ],
            "D242 selects four, D545 the two launcher titles, D811 the two 3D games"
        );
        for t in targets.iter().filter(|t| t.get("status") == "selected") {
            let by = match t.id.as_str() {
                id if id.starts_with("unvanquished") => "D545",
                "god-of-war-2018" | "witcher3" => "D811",
                _ => "D242",
            };
            assert_eq!(t.get("decision"), by, "{} is selected by {by}", t.id);
        }
        assert!(targets.iter().filter(|t| t.get("status") != "selected").all(|t| t.get("status") == "candidate"));
    }
}
