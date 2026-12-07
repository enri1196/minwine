//! `cargo xtask api-ref`: regenerate the reference API lists in
//! `api/reference/` from pinned upstream sources (see `api/reference/SOURCES.md`).
//!
//! - `import-mingw <mingw-w64 checkout>`: every x86-64 export known to
//!   mingw-w64's import libraries (`mingw-w64-crt/lib64` and `lib-common`,
//!   run through the C preprocessor as the mingw build does).
//! - `import-syscalls <windows-syscalls checkout>`: NT syscall names for
//!   x64 Windows builds (j00ru's tables). Only names and presence flags are
//!   kept.
//! - `import-apiset <apisetschema.dll>`: the API set schema of the target
//!   build into `api/apiset.txt`. Only contract names and host DLL names are
//!   kept.
//! - `import-apiset-observed <stdout>`: the same file from the in-memory
//!   schema an `m9_version_probe` run printed (M9 Task 51), for builds whose
//!   `apisetschema.dll` the symbol server does not serve.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

use crate::coverage::APISET;
use crate::defs;
use crate::util::{self, Result};

pub const EXPORTS_TSV: &str = "api/reference/exports-x64.tsv";
pub const SYSCALLS_TSV: &str = "api/reference/nt-syscalls-x64.tsv";

/// The Windows build the project emulates (plan §4.4, D587): 10.0.26100 =
/// Windows 11 24H2 (D594 rule 2).
const TARGET_BUILD_COLUMN: &str = "Windows 11 and Server (11 24H2)";

/// File stems that are subsets or include fragments, not DLLs.
fn is_variant(stem: &str) -> bool {
    stem.ends_with("_windowsapp") || stem.ends_with("_onecore") || stem.ends_with("-common")
}

fn git_head(dir: &Path) -> String {
    util::output(Command::new("git").arg("-C").arg(dir).args(["rev-parse", "HEAD"]))
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unknown".into())
}

#[derive(Clone, Debug)]
struct Row {
    kind: &'static str,
    ordinal: Option<u32>,
    forward: Option<String>,
}

/// `name@N` without its stdcall suffix: mingw-w64 builds every import
/// library with `dlltool -k` (`AM_DLLTOOLFLAGS` in mingw-w64-crt's
/// Makefile.am), so an x64 DLL exports the bare name. Only
/// `lib-common/ws2_32.def.in` still spells the suffixes after
/// preprocessing for x86_64. A C++ name (`??_7type_info@@6B@`) has no
/// such suffix and is kept.
fn kill_at(name: &str) -> &str {
    match name.rsplit_once('@') {
        Some((stem, n))
            if !stem.is_empty()
                && !stem.contains('@')
                && !stem.starts_with('?')
                && !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit()) =>
        {
            stem
        }
        _ => name,
    }
}

pub fn import_mingw(src: &Path) -> Result<()> {
    let crt = src.join("mingw-w64-crt");
    if !crt.join("lib64").is_dir() {
        return Err(format!("{}: not a mingw-w64 checkout (missing mingw-w64-crt/lib64)", src.display()));
    }
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let mut seen_stems = BTreeSet::new();
    let mut dlls: BTreeMap<String, BTreeMap<String, Row>> = BTreeMap::new();
    let mut files = 0usize;

    // lib64 takes precedence over lib-common, as in mingw-w64-crt/Makefile.am.
    for sub in ["lib64", "lib-common"] {
        let mut entries: Vec<_> = std::fs::read_dir(crt.join(sub))
            .map_err(|e| format!("{sub}: {e}"))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                n.ends_with(".def") || n.ends_with(".def.in")
            })
            .collect();
        entries.sort();
        for p in entries {
            let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            let stem = fname.trim_end_matches(".in").trim_end_matches(".def").to_string();
            if is_variant(&stem) || !seen_stems.insert(stem.clone()) {
                continue;
            }
            let text = if fname.ends_with(".in") {
                util::output(
                    Command::new(&cc)
                        .args(["-E", "-x", "c", "-m64", "-P", "-Wp,-w", "-D__x86_64__", "-I"])
                        .arg(crt.join("def-include"))
                        .arg(&p),
                )?
            } else {
                util::read(&p)?
            };
            let def = defs::parse(&text);
            let Some(lib) = def.library else { continue };
            files += 1;
            let entry = dlls.entry(lib).or_default();
            for e in def.exports {
                let name = if e.noname { format!("#{}", e.ordinal.unwrap_or(0)) } else { kill_at(&e.name).to_string() };
                entry.entry(name).or_insert(Row {
                    kind: if e.data { "data" } else { "code" },
                    ordinal: e.ordinal,
                    forward: e.forward,
                });
            }
        }
    }

    let total: usize = dlls.values().map(BTreeMap::len).sum();
    let mut out = String::new();
    out.push_str("# Reference export list for x86-64 Windows DLLs.\n");
    out.push_str(&format!("# source: https://github.com/mingw-w64/mingw-w64 @ {}\n", git_head(src)));
    out.push_str("#   mingw-w64-crt/lib64 + lib-common .def files, preprocessed for x86_64 (public domain / ZPL).\n");
    out.push_str("# generated by: cargo xtask api-ref import-mingw <checkout>   (do not edit by hand)\n");
    out.push_str(&format!("# {} DLLs from {files} files, {total} exports\n", dlls.len()));
    out.push_str("# columns: dll\tname\tkind\tordinal\tforward   ('#N' names are ordinal-only exports)\n");
    for (dll, rows) in &dlls {
        for (name, r) in rows {
            let ord = r.ordinal.map(|o| o.to_string()).unwrap_or_else(|| "-".into());
            let fwd = r.forward.as_deref().unwrap_or("-");
            out.push_str(&format!("{dll}\t{name}\t{}\t{ord}\t{fwd}\n", r.kind));
        }
    }
    util::write(&util::root().join(EXPORTS_TSV), &out)?;
    println!("wrote {EXPORTS_TSV}: {} DLLs, {total} exports", dlls.len());
    Ok(())
}

pub fn import_syscalls(src: &Path) -> Result<()> {
    let csv = util::read(&src.join("x64/csv/nt.csv"))?;
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().ok_or("empty nt.csv")?.split(',').collect();
    let target = header
        .iter()
        .position(|h| h.trim() == TARGET_BUILD_COLUMN)
        .ok_or_else(|| format!("nt.csv has no column {TARGET_BUILD_COLUMN:?}"))?;
    let latest = header.len() - 1;
    let mut out = String::new();
    out.push_str("# NT system call names, x64.\n");
    out.push_str(&format!(
        "# source: https://github.com/j00ru/windows-syscalls @ {} (x64/csv/nt.csv)\n",
        git_head(src)
    ));
    out.push_str("#   Only names and presence flags are kept; syscall numbers are not used (ours are in nt-types).\n");
    out.push_str("# generated by: cargo xtask api-ref import-syscalls <checkout>   (do not edit by hand)\n");
    out.push_str(&format!("# target = {TARGET_BUILD_COLUMN} (10.0.26100); latest = {}\n", header[latest].trim()));
    out.push_str("# columns: name\tin_target\tin_latest\tfirst_seen\n");
    let (mut n, mut in_target) = (0, 0);
    for l in lines {
        let cols: Vec<&str> = l.split(',').collect();
        let Some(name) = cols.first().map(|s| s.trim()).filter(|s| !s.is_empty()) else { continue };
        let present = |i: usize| cols.get(i).is_some_and(|v| !v.trim().is_empty());
        let first = (1..cols.len()).find(|&i| present(i)).map(|i| header.get(i).copied().unwrap_or("?").trim());
        let t = present(target);
        n += 1;
        in_target += t as usize;
        out.push_str(&format!(
            "{name}\t{}\t{}\t{}\n",
            if t { "y" } else { "-" },
            if present(latest) { "y" } else { "-" },
            first.unwrap_or("-")
        ));
    }
    util::write(&util::root().join(SYSCALLS_TSV), &out)?;
    println!("wrote {SYSCALLS_TSV}: {n} syscalls, {in_target} in the target build");
    Ok(())
}

/// One contract of an API set schema.
#[derive(Debug, PartialEq, Eq)]
pub struct Contract {
    pub name: String,
    /// `None` when the schema names no host: loading the contract fails.
    pub host: Option<String>,
    /// Importer-specific hosts: (importing DLL, host).
    pub exceptions: Vec<(String, String)>,
}

/// Parse an API set namespace, schema version 6 (Windows 10), as found in
/// the `.apiset` section of `apisetschema.dll`. All fields are
/// little-endian u32; offsets are from the start of the namespace and
/// lengths are in bytes of UTF-16LE.
///
/// ```text
/// namespace: Version Size Flags Count EntryOffset HashOffset HashFactor
/// entry:     Flags NameOffset NameLength HashedLength ValueOffset ValueCount   (24 bytes)
/// value:     Flags NameOffset NameLength ValueOffset ValueLength               (20 bytes)
/// ```
///
/// A value with an empty name is the default host; the others redirect
/// one importing DLL. `HashedLength` covers the name minus its last `-N`
/// component, which is what lookups compare; this is checked for every
/// entry because `api/apiset.txt` users rely on it.
pub fn parse_apiset(ns: &[u8]) -> Result<Vec<Contract>> {
    let u32_at = |off: usize| -> Result<usize> {
        off.checked_add(4)
            .and_then(|end| ns.get(off..end))
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or_else(|| format!("apiset: u32 at {off:#x} is out of bounds"))
    };
    let string = |off: usize, len: usize| -> Result<String> {
        let b = off
            .checked_add(len)
            .and_then(|end| ns.get(off..end))
            .filter(|b| b.len() % 2 == 0)
            .ok_or_else(|| format!("apiset: string at {off:#x}+{len:#x} is out of bounds or odd"))?;
        let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
        String::from_utf16(&units).map_err(|e| format!("apiset: string at {off:#x}: {e}"))
    };
    let record = |base: usize, i: usize, size: usize| -> Result<usize> {
        i.checked_mul(size)
            .and_then(|o| o.checked_add(base))
            .ok_or_else(|| "apiset: record offset overflows".to_string())
    };

    let version = u32_at(0)?;
    if version != 6 {
        return Err(format!("apiset: schema version {version}, only 6 (Windows 10) is supported"));
    }
    let (count, entries) = (u32_at(12)?, u32_at(16)?);
    if count > ns.len() / 24 {
        return Err(format!("apiset: {count} entries cannot fit in {} bytes", ns.len()));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let e = record(entries, i, 24)?;
        let (name_len, hashed_len) = (u32_at(e + 8)?, u32_at(e + 12)?);
        let name = string(u32_at(e + 4)?, name_len)?;
        let (values, value_count) = (u32_at(e + 16)?, u32_at(e + 20)?);
        let hashed = name.get(..hashed_len / 2).filter(|_| hashed_len <= name_len);
        let rest = hashed.map(|h| &name[h.len()..]);
        if !rest.is_some_and(|r| r.len() > 1 && r.starts_with('-') && r[1..].bytes().all(|c| c.is_ascii_digit())) {
            return Err(format!("apiset: {name}: hashed part is not the name minus its last `-N`"));
        }
        if value_count > ns.len() / 20 {
            return Err(format!("apiset: {name}: {value_count} values cannot fit"));
        }
        let mut c = Contract { name, host: None, exceptions: Vec::new() };
        for j in 0..value_count {
            let v = record(values, j, 20)?;
            let importer = string(u32_at(v + 4)?, u32_at(v + 8)?)?;
            let host = string(u32_at(v + 12)?, u32_at(v + 16)?)?;
            match (importer.is_empty(), host.is_empty()) {
                (true, false) if c.host.is_none() => c.host = Some(host),
                (true, _) => {}
                (false, false) => c.exceptions.push((importer, host)),
                (false, true) => return Err(format!("apiset: {}: empty host for importer {importer}", c.name)),
            }
        }
        out.push(c);
    }
    Ok(out)
}

pub fn import_apiset(dll: &Path) -> Result<()> {
    let bytes = std::fs::read(dll).map_err(|e| format!("{}: {e}", dll.display()))?;
    let pe = goblin::pe::PE::parse(&bytes).map_err(|e| format!("{}: {e}", dll.display()))?;
    let sec = pe
        .sections
        .iter()
        .find(|s| s.name().is_ok_and(|n| n == ".apiset"))
        .ok_or_else(|| format!("{}: no .apiset section", dll.display()))?;
    let start = sec.pointer_to_raw_data as usize;
    let ns = start
        .checked_add(sec.size_of_raw_data as usize)
        .and_then(|end| bytes.get(start..end))
        .ok_or_else(|| format!("{}: .apiset section is out of bounds", dll.display()))?;
    let mut contracts = parse_apiset(ns)?;
    contracts.sort_by(|a, b| a.name.cmp(&b.name));

    // The Microsoft symbol server key: TimeDateStamp (8 hex digits) and SizeOfImage.
    let size_of_image = pe.header.optional_header.map_or(0, |o| o.windows_fields.size_of_image);
    let key = format!("{:08X}{size_of_image:x}", pe.header.coff_header.time_date_stamp);
    let sha256 = util::output(Command::new("sha256sum").arg(dll))?;
    let sha256 = sha256.split_whitespace().next().unwrap_or("unknown");
    write_apiset(
        &contracts,
        "Windows 10 22H2 (10.0.19045)",
        &format!("apisetschema.dll, sha256 {sha256}, symbol server key {key}"),
        "import-apiset <apisetschema.dll>",
    )
}

/// The `observe apiset ...` lines of an `m9_version_probe` run (M9 Task 51):
/// the in-memory schema (`PEB->ApiSetMap`) of the machine it ran on, one
/// contract per line in `api/apiset.txt`'s columns, sorted by name. Refuses
/// a run whose schema was not version 6, whose summary disagrees with its
/// lines, or with a contract whose hashed length is not its name minus the
/// last `-N`. Returns the contracts, the header's title and its source.
///
/// The title names the edition (`rtl-device-family-strings`: client for
/// `Windows.Desktop`, server for `Windows.Server`) and the update the schema
/// belongs to, `LCUVer` from `registry-cv` (D603): a 25H2 machine reports
/// build 26200 in the PEB but runs 24H2's 26100 code base, whose cumulative
/// update `LCUVer` names. Without those lines it is the PEB's build.
pub fn parse_observed_apiset(text: &str) -> Result<(Vec<Contract>, String, String)> {
    let mut contracts: Vec<Contract> = Vec::new();
    let (mut memory, mut build, mut summary) = (None, None, None);
    let (mut lcu, mut family) = (None, None);
    for (n, line) in text.lines().enumerate().map(|(i, l)| (i + 1, l.trim_end())) {
        let at = |msg: &str| format!("line {n}: {msg}");
        if line.starts_with("observe apiset-unsupported") {
            return Err(at("the run's schema is not version 6"));
        } else if let Some(rest) = line.strip_prefix("observe apiset-memory ") {
            let field = |k: &str| rest.split_whitespace().find_map(|f| f.strip_prefix(k).map(str::to_string));
            memory =
                Some((field("size=").ok_or_else(|| at("no size"))?, field("sha256=").ok_or_else(|| at("no sha256"))?));
        } else if let Some(rest) = line.strip_prefix("observe peb-version ") {
            build = rest.split_whitespace().find_map(|f| f.strip_prefix("build=").map(str::to_string));
        } else if let Some(rest) = line.strip_prefix("observe registry-cv LCUVer ") {
            lcu = rest
                .split_whitespace()
                .find_map(|f| f.strip_prefix("data="))
                .map(|d| d.trim_end_matches("\\u0000").to_string());
        } else if let Some(rest) = line.strip_prefix("observe rtl-device-family-strings ") {
            family = rest.split_whitespace().find_map(|f| f.strip_prefix("family=").map(str::to_string));
        } else if let Some(rest) = line.strip_prefix("observe apiset-summary ") {
            summary = Some(rest.to_string());
        } else if let Some(rest) = line.strip_prefix("observe apiset ") {
            let mut t = rest.split_whitespace();
            let (Some(name), Some(host)) = (t.next(), t.next()) else {
                return Err(at("expected `observe apiset <contract> <host|-> [importer=host ...]`"));
            };
            let mut exceptions = Vec::new();
            for e in t {
                match e.split_once('=') {
                    Some((importer, host)) if !importer.is_empty() && !host.is_empty() && host != "(empty)" => {
                        exceptions.push((importer.to_string(), host.to_string()))
                    }
                    _ => return Err(at(&format!("{name}: unexpected field {e:?}"))),
                }
            }
            if contracts.last().is_some_and(|c| c.name.as_str() >= name) {
                return Err(at(&format!("{name}: not sorted after the previous contract")));
            }
            let host = (host != "-").then(|| host.to_string());
            contracts.push(Contract { name: name.to_string(), host, exceptions });
        }
    }
    let (size, sha256) = memory.ok_or("no `observe apiset-memory` line")?;
    let summary = summary.ok_or("no `observe apiset-summary` line")?;
    let expect = format!("contracts={} ", contracts.len());
    if !summary.starts_with(&expect) || !summary.ends_with(" malformed=0") {
        return Err(format!("summary `{summary}` disagrees with the {} contract lines", contracts.len()));
    }
    let build = build.ok_or("no `observe peb-version` line")?;
    let edition = match family.as_deref() {
        Some("Windows.Desktop") => "client (Windows.Desktop) ".to_string(),
        Some("Windows.Server") => "server (Windows.Server) ".to_string(),
        Some(f) => format!("{f} "),
        None => String::new(),
    };
    let title = match lcu {
        Some(lcu) if lcu.split('.').nth(2) == Some(build.as_str()) => format!("{edition}{lcu} (LCUVer)"),
        Some(lcu) => format!("{edition}{lcu} (LCUVer; the PEB reports build {build})"),
        None => format!("{edition}build 10.0.{build}"),
    };
    let title = format!("{title}, observed by m9_version_probe");
    Ok((contracts, title, format!("PEB->ApiSetMap, schema size {size}, sha256 {sha256}")))
}

/// `api-ref import-apiset-observed <stdout>`: `api/apiset.txt` from the
/// in-memory schema an `m9_version_probe` run printed.
pub fn import_apiset_observed(stdout: &Path) -> Result<()> {
    let text = util::read(stdout)?;
    let (contracts, title, source) = parse_observed_apiset(&text).map_err(|e| format!("{}: {e}", stdout.display()))?;
    let name = stdout.strip_prefix(util::root()).unwrap_or(stdout).display().to_string();
    write_apiset(&contracts, &title, &format!("{name}: {source}"), "import-apiset-observed <m9_version_probe stdout>")
}

fn write_apiset(contracts: &[Contract], title: &str, source: &str, command: &str) -> Result<()> {
    let mut out = String::new();
    let _ = writeln!(out, "# API set contracts -> host DLL, {title}.");
    let _ = writeln!(out, "# source: {source}");
    out.push_str("#   (see api/reference/SOURCES.md). Only contract and host DLL names are kept.\n");
    let _ = writeln!(out, "# generated by: cargo xtask api-ref {command}   (do not edit by hand)");
    out.push_str("#\n");
    out.push_str("# columns: contract  host  [importer=host ...]\n");
    out.push_str("#   host          `-` when the schema names none: loading the contract fails\n");
    out.push_str("#   importer=host a different host when that DLL is the importer\n");
    out.push_str("#\n");
    out.push_str("# Lookup, as Windows does it: drop `.dll` and the last `-N` component of the\n");
    out.push_str("# requested name, and compare the rest case-insensitively with the contract\n");
    out.push_str("# name minus its last `-N`. So api-ms-win-core-file-l1-2-0.dll resolves\n");
    out.push_str("# through whichever api-ms-win-core-file-l1-2-N the schema lists. Used by\n");
    out.push_str("# the coverage report and, from M1, by the loader.\n");
    let (mut hosted, mut exceptions) = (0, 0);
    for c in contracts {
        let _ = write!(out, "{:<56} {}", c.name, c.host.as_deref().unwrap_or("-"));
        for (importer, host) in &c.exceptions {
            let _ = write!(out, " {importer}={host}");
        }
        out.push('\n');
        hosted += c.host.is_some() as usize;
        exceptions += c.exceptions.len();
    }
    util::write(&util::root().join(APISET), &out)?;
    println!("wrote {APISET}: {} contracts, {hosted} with a host, {exceptions} importer exceptions", contracts.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kill_at_strips_stdcall_suffixes_only() {
        assert_eq!(kill_at("accept@12"), "accept");
        assert_eq!(kill_at("WSACleanup@0"), "WSACleanup");
        assert_eq!(kill_at("__WSAFDIsSet@8"), "__WSAFDIsSet");
        assert_eq!(kill_at("WSCEnumProtocols32"), "WSCEnumProtocols32");
        assert_eq!(kill_at("??_7type_info@@6B@"), "??_7type_info@@6B@");
        assert_eq!(kill_at("name@"), "name@");
        assert_eq!(kill_at("@12"), "@12");
    }

    /// (name, hashed chars, values as (importer, host)).
    type Entry<'a> = (&'a str, usize, &'a [(&'a str, &'a str)]);

    /// Build a schema v6 namespace.
    fn namespace(entries: &[Entry]) -> Vec<u8> {
        let mut strings: Vec<u8> = Vec::new();
        let add = |s: &str, strings: &mut Vec<u8>| -> (u32, u32) {
            let off = strings.len();
            strings.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
            (off as u32, (strings.len() - off) as u32)
        };
        let n_values: usize = entries.iter().map(|e| e.2.len()).sum();
        let entry_off = 28;
        let value_off = entry_off + 24 * entries.len();
        let string_off = (value_off + 20 * n_values) as u32;
        let (mut e_bytes, mut v_bytes) = (Vec::new(), Vec::new());
        let mut vi = 0;
        for (name, hashed, values) in entries {
            let (no, nl) = add(name, &mut strings);
            let fields =
                [0, no + string_off, nl, 2 * *hashed as u32, (value_off + 20 * vi) as u32, values.len() as u32];
            e_bytes.extend(fields.iter().flat_map(|f| f.to_le_bytes()));
            for (importer, host) in *values {
                let (io, il) = add(importer, &mut strings);
                let (ho, hl) = add(host, &mut strings);
                let fields = [0, io + string_off, il, ho + string_off, hl];
                v_bytes.extend(fields.iter().flat_map(|f| f.to_le_bytes()));
                vi += 1;
            }
        }
        let header = [6u32, 0, 0, entries.len() as u32, entry_off as u32, 0, 0];
        let mut ns: Vec<u8> = header.iter().flat_map(|f| f.to_le_bytes()).collect();
        ns.extend(e_bytes);
        ns.extend(v_bytes);
        ns.extend(strings);
        ns
    }

    #[test]
    fn parses_hosts_and_exceptions() {
        let ns = namespace(&[
            ("api-ms-win-core-io-l1-1-1", 23, &[("", "kernel32.dll"), ("kernel32.dll", "kernelbase.dll")]),
            ("ext-ms-win-none-l1-1-0", 20, &[]),
            ("ext-ms-win-empty-l1-1-0", 21, &[("", "")]),
        ]);
        let c = parse_apiset(&ns).unwrap();
        assert_eq!(
            c[0],
            Contract {
                name: "api-ms-win-core-io-l1-1-1".into(),
                host: Some("kernel32.dll".into()),
                exceptions: vec![("kernel32.dll".into(), "kernelbase.dll".into())],
            }
        );
        assert_eq!((c[1].host.as_deref(), c[2].host.as_deref()), (None, None));
    }

    #[test]
    fn reads_an_observed_schema() {
        let run = "m9 version probe: start\n\
observe peb-version major=10 minor=0 build=26100 csd=0x0 platform=2\n\
observe apiset-memory size=1000 sha256=ab12\n\
observe apiset-header version=6 size=1000 flags=0x1 count=2\n\
observe apiset api-ms-win-core-io-l1-1-1 kernelbase.dll kernel32.dll=kernelbase.dll\n\
observe apiset ext-ms-win-none-l1-1-0 -\n\
observe apiset-summary contracts=2 hosted=1 exceptions=1 sealed=2 malformed=0\n";
        let (c, title, source) = parse_observed_apiset(run).unwrap();
        assert_eq!(title, "build 10.0.26100, observed by m9_version_probe");
        assert_eq!(source, "PEB->ApiSetMap, schema size 1000, sha256 ab12");
        // A client run on an enablement-package build: the edition and
        // LCUVer name the schema (D603).
        let client = run.replace("build=26100", "build=26200")
            + "observe rtl-device-family-strings result=0x0 family-size=32 form-size=16 family=Windows.Desktop form=Unknown\n\
observe registry-cv LCUVer r=0 type=1 size=32 data=10.0.26100.8037\\u0000\n";
        assert_eq!(
            parse_observed_apiset(&client).unwrap().1,
            "client (Windows.Desktop) 10.0.26100.8037 (LCUVer; the PEB reports build 26200), observed by m9_version_probe"
        );
        let server = client.replace("build=26200", "build=26100").replace("Windows.Desktop", "Windows.Server");
        assert_eq!(
            parse_observed_apiset(&server).unwrap().1,
            "server (Windows.Server) 10.0.26100.8037 (LCUVer), observed by m9_version_probe"
        );
        assert_eq!(
            c[0],
            Contract {
                name: "api-ms-win-core-io-l1-1-1".into(),
                host: Some("kernelbase.dll".into()),
                exceptions: vec![("kernel32.dll".into(), "kernelbase.dll".into())],
            }
        );
        assert_eq!(c[1].host, None);
        // A count the summary does not confirm, an unsorted list, a hashed
        // length the probe flagged, an empty exception host, another schema
        // version.
        assert!(parse_observed_apiset(&run.replace("contracts=2", "contracts=3")).is_err());
        assert!(parse_observed_apiset(&run.replace("ext-ms-win-none", "api-ms-win-a")).is_err());
        assert!(parse_observed_apiset(&run.replace(" -\n", " - hashed-length-mismatch\n")).is_err());
        assert!(parse_observed_apiset(&run.replace("=kernelbase.dll", "=(empty)")).is_err());
        assert!(parse_observed_apiset(&format!("{run}observe apiset-unsupported version=4\n")).is_err());
        assert!(parse_observed_apiset(&run.replace("observe apiset-memory", "observe x")).is_err());
    }

    #[test]
    fn rejects_malformed_namespaces() {
        let good = namespace(&[("api-ms-win-core-io-l1-1-1", 23, &[("", "kernel32.dll")])]);
        assert!(parse_apiset(&good).is_ok());
        // Wrong version, truncated, absurd count, hashed part not `name - "-N"`.
        let mut v = good.clone();
        v[0] = 4;
        assert!(parse_apiset(&v).is_err());
        assert!(parse_apiset(&good[..40]).is_err());
        let mut n = good.clone();
        n[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_apiset(&n).is_err());
        let bad_hash = namespace(&[("api-ms-win-core-io-l1-1-1", 20, &[("", "kernel32.dll")])]);
        assert!(parse_apiset(&bad_hash).is_err());
        // A value record pointing past the end.
        let mut far = good;
        let value = 28 + 24;
        far[value + 12..value + 16].copy_from_slice(&0xffff_fff0u32.to_le_bytes());
        assert!(parse_apiset(&far).is_err());
    }
}
