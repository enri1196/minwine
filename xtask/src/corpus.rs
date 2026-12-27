//! The corpus of real programs (plan M8b, D112): the manifest of
//! `tests/corpus/bin`, safe path resolution for program files and case
//! fixtures, hash checks against the manifest, and staging of a case's
//! application directory.
//!
//! A program and each companion are copied to their own relative path under
//! the application directory, so a program in a subdirectory keeps its bundle
//! (`python/python.exe` next to `python/python313.dll`). Companions are named
//! by the case through `files`; the corpus is never copied wholesale, and its
//! files are only read.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::oracle::{self, Case};
use crate::util::{self, Result, data_lines};

/// The manifest, relative to the repository root.
pub const MANIFEST: &str = "tests/corpus/manifest.txt";

/// The corpus directory, relative to the repository root.
pub const BIN: &str = "tests/corpus/bin";

/// The guest test programs, relative to the repository root.
pub const GUEST_PROGS: &str = "target/guest-progs";

/// The `crt` column values the manifest may use.
const CRT: [&str; 5] = ["ucrt", "msvcrt", "static", "none", "-"];

/// Where a case's program and companions come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `target/guest-progs`, built by `cargo xtask guest-progs`. The default.
    GuestProgs,
    /// `tests/corpus/bin`, checked against the manifest before use.
    Corpus,
}

impl Source {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "guest-progs" => Ok(Self::GuestProgs),
            "corpus" => Ok(Self::Corpus),
            _ => Err(format!("source must be guest-progs or corpus, not {s:?}")),
        }
    }
}

/// One manifest record.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    /// The file's path under [`BIN`], `/`-separated.
    pub name: String,
    pub crt: String,
    pub sha256: String,
    /// The milestone an excluded executable waits for (`needs=M<n>`).
    pub needs: Option<u32>,
}

/// An executable program: a `.exe` with a C runtime column, as opposed to a
/// DLL or data companion.
pub fn is_executable(e: &Entry) -> bool {
    e.name.ends_with(".exe") && e.crt != "-"
}

/// A relative path made only of normal components: no root, no `..`, no
/// empty component, no backslash or drive letter.
pub fn safe_relative(p: &str) -> Result<()> {
    let unsafe_path = p.is_empty()
        || p.starts_with('/')
        || p.contains(['\\', ':', '\0'])
        || p.split('/').any(|c| c.is_empty() || c == "." || c == "..");
    if unsafe_path { Err(format!("unsafe relative path {p:?}")) } else { Ok(()) }
}

/// Parse the manifest. Each record has five columns (`name crt sha256 url
/// member`) and may end with `needs=M<n>` on an executable. Unknown metadata,
/// duplicate records, unsafe paths and malformed hashes are errors.
pub fn parse_manifest(text: &str) -> Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut seen = BTreeSet::new();
    for (n, line) in data_lines(text) {
        let at = |msg: String| format!("{MANIFEST}:{n}: {msg}");
        let f: Vec<&str> = line.split_whitespace().collect();
        if !(5..=6).contains(&f.len()) {
            return Err(at("expected name crt sha256 url member [needs=M<n>]".into()));
        }
        let (name, crt, sha256, member) = (f[0], f[1], f[2], f[4]);
        safe_relative(name).map_err(&at)?;
        if !CRT.contains(&crt) {
            return Err(at(format!("unknown crt column {crt:?}")));
        }
        let hex = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !hex {
            return Err(at(format!("sha256 must be 64 lowercase hex digits, not {sha256:?}")));
        }
        if member != "-" {
            safe_relative(member).map_err(&at)?;
        }
        let needs = match f.get(5) {
            None => None,
            Some(m) => {
                let milestone = m.strip_prefix("needs=").ok_or_else(|| at(format!("unknown metadata {m:?}")))?;
                Some(oracle::milestone(milestone).ok_or_else(|| at(format!("needs= takes M<n>, not {milestone:?}")))?)
            }
        };
        if !seen.insert(name.to_string()) {
            return Err(at(format!("duplicate record for {name}")));
        }
        let entry = Entry { name: name.into(), crt: crt.into(), sha256: sha256.into(), needs };
        if entry.needs.is_some() && !is_executable(&entry) {
            return Err(at(format!("needs= applies only to executables, not {name}")));
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// The manifest of the repository at `root`.
pub fn load_manifest(root: &Path) -> Result<Vec<Entry>> {
    parse_manifest(&util::read(&root.join(MANIFEST))?)
}

/// The file `rel` beneath `base`, following symlinks but refusing any that
/// lead outside `base`.
pub fn resolve(base: &Path, rel: &str) -> Result<PathBuf> {
    safe_relative(rel)?;
    let base = base.canonicalize().map_err(|e| format!("{}: {e}", base.display()))?;
    let path = base.join(rel).canonicalize().map_err(|e| format!("{rel}: {e}"))?;
    if !path.starts_with(&base) {
        return Err(format!("{rel}: resolves outside {}", base.display()));
    }
    if !path.is_file() {
        return Err(format!("{rel}: not a file"));
    }
    Ok(path)
}

/// The SHA-256 of a file, computed by the host's `sha256sum`.
pub fn sha256(path: &Path) -> Result<String> {
    let out = util::output(Command::new("sha256sum").arg(path))?;
    out.split_whitespace().next().map(str::to_string).ok_or(format!("{}: sha256sum printed nothing", path.display()))
}

/// Resolve `rel` under [`BIN`] and check it against its manifest record.
pub fn verify(bin: &Path, manifest: &[Entry], rel: &str) -> Result<PathBuf> {
    let entry = manifest.iter().find(|e| e.name == rel).ok_or(format!("{rel}: not in {MANIFEST}"))?;
    let path = resolve(bin, rel)?;
    let got = sha256(&path)?;
    if got != entry.sha256 {
        return Err(format!("{rel}: sha256 {got}, manifest says {}", entry.sha256));
    }
    Ok(path)
}

/// Copy a case's program and companions into `app`, each at its relative
/// path, and return the program's path there. Corpus files are checked
/// against the manifest, and the program must be an executable, before
/// anything is copied.
pub fn stage(root: &Path, case: &Case, app: &Path) -> Result<PathBuf> {
    let names = std::iter::once(case.exe.as_str()).chain(case.files.iter().map(String::as_str));
    match case.source {
        Source::GuestProgs => {
            let base = root.join(GUEST_PROGS);
            for name in names {
                let src = resolve(&base, name)
                    .map_err(|e| format!("{}: {e} (run `cargo xtask guest-progs` first)", case.name))?;
                copy_to(&src, &app.join(name))?;
            }
        }
        Source::Corpus => {
            let bin = root.join(BIN);
            let manifest = load_manifest(root)?;
            match manifest.iter().find(|e| e.name == case.exe) {
                Some(e) if is_executable(e) => {}
                _ => return Err(format!("{}: {} is not an executable in {MANIFEST}", case.name, case.exe)),
            }
            for name in names {
                let src = verify(&bin, &manifest, name).map_err(|e| format!("{}: {e}", case.name))?;
                copy_to(&src, &app.join(name))?;
            }
        }
    }
    Ok(app.join(&case.exe))
}

/// Copy a case's fixture inputs into its work directory at their declared
/// relative paths. Fixtures resolve only beneath the case directory.
pub fn copy_inputs(case: &Case, work: &Path) -> Result<()> {
    for (from, to) in &case.inputs {
        safe_relative(to)?;
        let src = resolve(&case.dir, from).map_err(|e| format!("{}: input {e}", case.name))?;
        copy_to(&src, &work.join(to))?;
    }
    Ok(())
}

fn copy_to(src: &Path, dst: &Path) -> Result<()> {
    let parent = dst.parent().ok_or(format!("{}: no parent directory", dst.display()))?;
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    std::fs::copy(src, dst).map(drop).map_err(|e| format!("{}: {e}", src.display()))
}

/// Check the corpus cases among `cases`: each names a manifest executable and
/// lists only manifest files as companions.
pub fn check_cases(manifest: &[Entry], cases: &[Case]) -> Result<()> {
    let mut problems = Vec::new();
    for case in cases.iter().filter(|c| c.source == Source::Corpus) {
        if !manifest.iter().any(|e| e.name == case.exe && is_executable(e)) {
            problems.push(format!("{}: {} is not an executable in {MANIFEST}", case.name, case.exe));
        }
        for f in &case.files {
            if !manifest.iter().any(|e| &e.name == f) {
                problems.push(format!("{}: companion {f} is not in {MANIFEST}", case.name));
            }
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// Eligibility gaps: an executable with neither an approved corpus case nor
/// an exclusion, and an exclusion whose milestone is already finished
/// (`implemented`, the last finished milestone).
pub fn gaps(manifest: &[Entry], cases: &[Case], implemented: u32) -> Vec<String> {
    let mut out = Vec::new();
    for e in manifest.iter().filter(|e| is_executable(e)) {
        match e.needs {
            Some(m) if m <= implemented => out.push(format!("{}: excluded for M{m}, already finished", e.name)),
            Some(_) => {}
            None if !cases.iter().any(|c| c.source == Source::Corpus && c.exe == e.name) => {
                out.push(format!("{}: no approved corpus case", e.name));
            }
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("minwine-corpus-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    fn row(name: &str, crt: &str) -> String {
        format!("{name} {crt} {HASH} https://example.invalid/x {name}\n")
    }

    fn case(source: Source, exe: &str, files: &[&str]) -> Case {
        Case {
            name: "t".into(),
            dir: PathBuf::from("."),
            exe: exe.into(),
            since: 8,
            args: Vec::new(),
            stdin: None,
            compare: Vec::new(),
            oracle: true,
            golden_of: None,
            golden_lines: Vec::new(),
            files: files.iter().map(|f| f.to_string()).collect(),
            source,
            inputs: Vec::new(),
            timeout: crate::conformance::CASE_TIMEOUT,
            host: crate::oracle::HostMeta::default(),
            expect_exit: None,
            host_env: Vec::new(),
            stderr_has: Vec::new(),
            xfail: Vec::new(),
            second_launch: None,
            stderr_lacks: Vec::new(),
            audio: Default::default(),
            captures: Vec::new(),
            serial: false,
        }
    }

    #[test]
    fn committed_manifest_parses_with_nineteen_executables() {
        let entries = parse_manifest(include_str!("../../tests/corpus/manifest.txt")).unwrap();
        assert_eq!(entries.iter().filter(|e| is_executable(e)).count(), 19);
        assert!(entries.iter().any(|e| e.name == "python/python.exe" && is_executable(e)));
        assert!(entries.iter().any(|e| e.name == "lua54.dll" && !is_executable(e)));
    }

    #[test]
    fn rejects_malformed_records() {
        let bad = [
            format!("a.exe ucrt {HASH}\n"),
            row("a.exe", "libc"),
            format!("a.exe ucrt {} x a.exe\n", "A".repeat(64)),
            row("../a.exe", "ucrt"),
            row("/a.exe", "ucrt"),
            format!("a.exe ucrt {HASH} x ../m\n"),
            format!("a.exe ucrt {HASH} x a.exe owner=me\n"),
            format!("a.exe ucrt {HASH} x a.exe needs=later\n"),
            format!("a.dll ucrt {HASH} x a.dll needs=M9\n"),
            format!("{}{}", row("a.exe", "ucrt"), row("a.exe", "ucrt")),
        ];
        for text in bad {
            assert!(parse_manifest(&text).is_err(), "accepted: {text}");
        }
    }

    #[test]
    fn accepts_needs_on_an_executable() {
        let entries = parse_manifest(&format!("a.exe ucrt {HASH} x a.exe needs=M9\n")).unwrap();
        assert_eq!(entries[0].needs, Some(9));
    }

    #[test]
    fn safe_relative_rejects_escapes() {
        for p in ["", "/x", "../x", "a/../b", "a\\b", "C:x", "a//b", "./a"] {
            assert!(safe_relative(p).is_err(), "accepted {p:?}");
        }
        assert!(safe_relative("python/python313.dll").is_ok());
    }

    #[test]
    fn resolve_refuses_a_symlink_out_of_its_base() {
        let root = scratch("symlink");
        let (base, outside) = (root.join("base"), root.join("outside"));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret"), b"x").unwrap();
        std::os::unix::fs::symlink(outside.join("secret"), base.join("link")).unwrap();
        assert!(resolve(&base, "link").is_err());
        std::fs::write(base.join("ok"), b"y").unwrap();
        assert!(resolve(&base, "ok").is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stages_a_corpus_bundle_at_its_relative_paths() {
        let root = scratch("bundle");
        let bin = root.join(BIN);
        std::fs::create_dir_all(bin.join("python")).unwrap();
        std::fs::write(bin.join("python/python.exe"), b"exe").unwrap();
        std::fs::write(bin.join("python/python313.dll"), b"dll").unwrap();
        let hash = |p: &str| sha256(&bin.join(p)).unwrap();
        let manifest = format!(
            "python/python.exe ucrt {} x python.exe\npython/python313.dll ucrt {} x -\n",
            hash("python/python.exe"),
            hash("python/python313.dll")
        );
        std::fs::create_dir_all(root.join("tests/corpus")).unwrap();
        std::fs::write(root.join(MANIFEST), manifest).unwrap();

        let app = root.join("app");
        let c = case(Source::Corpus, "python/python.exe", &["python/python313.dll"]);
        let exe = stage(&root, &c, &app).unwrap();
        assert_eq!(exe, app.join("python/python.exe"));
        assert_eq!(std::fs::read(app.join("python/python313.dll")).unwrap(), b"dll");
        assert_eq!(std::fs::read(bin.join("python/python.exe")).unwrap(), b"exe", "corpus input changed");

        let missing = case(Source::Corpus, "python/python.exe", &["python/nope.dll"]);
        assert!(stage(&root, &missing, &root.join("app2")).is_err());
        let not_exe = case(Source::Corpus, "python/python313.dll", &[]);
        assert!(stage(&root, &not_exe, &root.join("app3")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_wrong_hash_stops_staging() {
        let root = scratch("hash");
        let bin = root.join(BIN);
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("p.exe"), b"exe").unwrap();
        std::fs::create_dir_all(root.join("tests/corpus")).unwrap();
        std::fs::write(root.join(MANIFEST), row("p.exe", "ucrt")).unwrap();
        let c = case(Source::Corpus, "p.exe", &[]);
        let err = stage(&root, &c, &root.join("app")).unwrap_err();
        assert!(err.contains("sha256"), "{err}");
        assert!(!root.join("app/p.exe").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn guest_programs_stage_flat_as_before() {
        let root = scratch("guest");
        std::fs::create_dir_all(root.join(GUEST_PROGS)).unwrap();
        std::fs::write(root.join(GUEST_PROGS).join("a.exe"), b"a").unwrap();
        std::fs::write(root.join(GUEST_PROGS).join("b.dll"), b"b").unwrap();
        let app = root.join("app");
        let exe = stage(&root, &case(Source::GuestProgs, "a.exe", &["b.dll"]), &app).unwrap();
        assert_eq!(exe, app.join("a.exe"));
        assert!(app.join("b.dll").is_file());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn copies_inputs_and_refuses_traversal() {
        let root = scratch("inputs");
        let case_dir = root.join("case");
        let work = root.join("work");
        std::fs::create_dir_all(case_dir.join("fx")).unwrap();
        std::fs::write(case_dir.join("fx/in.txt"), b"data").unwrap();
        let mut c = case(Source::GuestProgs, "a.exe", &[]);
        c.dir = case_dir.clone();
        c.inputs = vec![("fx/in.txt".into(), "sub/in.txt".into())];
        copy_inputs(&c, &work).unwrap();
        assert_eq!(std::fs::read(work.join("sub/in.txt")).unwrap(), b"data");
        c.inputs = vec![("../case/fx/in.txt".into(), "x".into())];
        assert!(copy_inputs(&c, &work).is_err());
        c.inputs = vec![("fx/in.txt".into(), "../escape".into())];
        assert!(copy_inputs(&c, &work).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn gaps_report_missing_cases_and_finished_exclusions() {
        let manifest = parse_manifest(&format!(
            "a.exe ucrt {HASH} x a.exe\nb.exe ucrt {HASH} x b.exe needs=M9\nc.exe ucrt {HASH} x c.exe needs=M7\n"
        ))
        .unwrap();
        let cases = vec![case(Source::Corpus, "a.exe", &[])];
        assert_eq!(gaps(&manifest, &cases, 7), vec!["c.exe: excluded for M7, already finished".to_string()]);
        assert_eq!(
            gaps(&manifest, &[], 7),
            vec!["a.exe: no approved corpus case".to_string(), "c.exe: excluded for M7, already finished".to_string(),]
        );
    }

    #[test]
    fn check_cases_rejects_unknown_companions() {
        let manifest = parse_manifest(&row("a.exe", "ucrt")).unwrap();
        assert!(check_cases(&manifest, &[case(Source::Corpus, "a.exe", &[])]).is_ok());
        assert!(check_cases(&manifest, &[case(Source::Corpus, "a.exe", &["x.dll"])]).is_err());
        assert!(check_cases(&manifest, &[case(Source::Corpus, "zz.exe", &[])]).is_err());
    }
}
