//! `cargo xtask decisions [--check | --index]`: the decision records in
//! `docs/decisions/`, one file per entry, and their index in
//! `docs/decisions/README.md`. The rules are in `claude.md` ("Decisions").
//!
//! `--check` (the default) validates every header and the index, and fails
//! with a list of problems. `--index` rewrites the index between its markers.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::util::{self, Result};

const DIR: &str = "docs/decisions";
const README: &str = "docs/decisions/README.md";
const INDEX_START: &str = "<!-- index:start -->";
const INDEX_END: &str = "<!-- index:end -->";
const NONE: &str = "—";
const FIELDS: [&str; 5] = ["Status", "Recorded", "Milestone", "Amended by", "Superseded by"];

#[derive(Debug, Clone)]
struct Record {
    num: u32,
    title: String,
    /// Path relative to `docs/decisions/`, for the index links.
    rel: String,
    file_name: String,
    archived: bool,
    status: String,
    recorded: String,
    milestone: String,
    amended_by: Vec<u32>,
    superseded_by: Option<u32>,
}

/// `D12` -> 12; `—` -> None.
fn parse_id(s: &str) -> std::result::Result<Option<u32>, String> {
    if s == NONE {
        return Ok(None);
    }
    s.strip_prefix('D')
        .and_then(|n| n.parse::<u32>().ok())
        .map(Some)
        .ok_or_else(|| format!("'{s}' is not a decision ID (D<number> or —)"))
}

fn parse_list(s: &str) -> std::result::Result<Vec<u32>, String> {
    if s == NONE {
        return Ok(Vec::new());
    }
    s.split(',').map(|part| parse_id(part.trim()).and_then(|id| id.ok_or_else(|| "empty ID".to_string()))).collect()
}

/// Read one entry file. `rel` is its path under `docs/decisions/`.
fn parse(path: &Path, rel: &str, archived: bool) -> std::result::Result<Record, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    let first = text.lines().next().unwrap_or_default();
    let heading =
        first.strip_prefix("# D").ok_or_else(|| format!("{file_name}: first line must be '# D<n>. <title>'"))?;
    let (num_text, title) =
        heading.split_once(". ").ok_or_else(|| format!("{file_name}: first line must be '# D<n>. <title>'"))?;
    let num: u32 = num_text.parse().map_err(|_| format!("{file_name}: bad decision number '{num_text}'"))?;
    if !file_name.starts_with(&format!("D{num}-")) {
        return Err(format!("{file_name}: file name must start with 'D{num}-'"));
    }
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    for line in text.lines().skip(1) {
        if let Some((name, value)) = line.strip_prefix("- **").and_then(|rest| rest.split_once(":** ")) {
            values.insert(name, value.trim().to_string());
        }
    }
    for field in FIELDS {
        if !values.contains_key(field) {
            return Err(format!("{file_name}: header field '{field}' is missing"));
        }
    }
    Ok(Record {
        num,
        title: title.trim().to_string(),
        rel: rel.to_string(),
        file_name,
        archived,
        status: values["Status"].clone(),
        recorded: values["Recorded"].clone(),
        milestone: values["Milestone"].clone(),
        amended_by: parse_list(&values["Amended by"]).map_err(|e| format!("{rel}: Amended by: {e}"))?,
        superseded_by: parse_id(&values["Superseded by"]).map_err(|e| format!("{rel}: Superseded by: {e}"))?,
    })
}

fn load(root: &Path) -> std::result::Result<(Vec<Record>, Vec<String>), String> {
    let dir = root.join(DIR);
    let mut records = Vec::new();
    let mut errors = Vec::new();
    for (sub, archived) in [("", false), ("archive", true)] {
        let folder = if sub.is_empty() { dir.clone() } else { dir.join(sub) };
        let entries = match fs::read_dir(&folder) {
            Ok(e) => e,
            Err(e) => {
                errors.push(format!("{}: {e}", folder.display()));
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !path.is_file() || !name.ends_with(".md") || name == "README.md" {
                continue;
            }
            let rel = if archived { format!("archive/{name}") } else { name.clone() };
            match parse(&path, &rel, archived) {
                Ok(r) => records.push(r),
                Err(e) => errors.push(e),
            }
        }
    }
    records.sort_by_key(|r| r.num);
    Ok((records, errors))
}

fn validate(records: &[Record]) -> Vec<String> {
    let mut errors = Vec::new();
    let known: BTreeMap<u32, &Record> = records.iter().map(|r| (r.num, r)).collect();
    if known.len() != records.len() {
        errors.push("two entries share a decision number".to_string());
    }
    for r in records {
        let id = format!("D{}", r.num);
        match r.status.as_str() {
            "active" => {
                if r.archived {
                    errors.push(format!("{id}: status is active but the file is in archive/"));
                }
                if r.superseded_by.is_some() {
                    errors.push(format!("{id}: an active entry cannot have 'Superseded by'"));
                }
            }
            "superseded" => {
                if !r.archived {
                    errors.push(format!("{id}: status is superseded; move the file to archive/"));
                }
                if r.superseded_by.is_none() {
                    errors.push(format!("{id}: a superseded entry must name 'Superseded by'"));
                }
            }
            other => errors.push(format!("{id}: status '{other}' is not 'active' or 'superseded'")),
        }
        if let Some(by) = r.superseded_by.filter(|by| !known.contains_key(by)) {
            errors.push(format!("{id}: 'Superseded by' names D{by}, which does not exist"));
        }
        for by in &r.amended_by {
            if *by == r.num {
                errors.push(format!("{id}: an entry cannot amend itself"));
            } else if !known.contains_key(by) {
                errors.push(format!("{id}: 'Amended by' names D{by}, which does not exist"));
            }
        }
        if r.recorded.is_empty() || r.milestone.is_empty() {
            errors.push(format!("{id}: 'Recorded' and 'Milestone' must not be empty"));
        }
    }
    errors
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|")
}

/// The index table, one row per entry, in decision order.
fn index_table(records: &[Record]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{} entries: {} active, {} superseded.\n\n",
        records.len(),
        records.iter().filter(|r| r.status == "active").count(),
        records.iter().filter(|r| r.status == "superseded").count()
    ));
    out.push_str("| ID | Title | Status | Milestone | Amended by | Superseded by | File |\n");
    out.push_str("|---|---|---|---|---|---|---|\n");
    for r in records {
        let amended = if r.amended_by.is_empty() {
            NONE.to_string()
        } else {
            r.amended_by.iter().map(|n| format!("D{n}")).collect::<Vec<_>>().join(", ")
        };
        let superseded = r.superseded_by.map_or(NONE.to_string(), |n| format!("D{n}"));
        out.push_str(&format!(
            "| D{} | {} | {} | {} | {} | {} | [{}]({}) |\n",
            r.num,
            cell(&r.title),
            r.status,
            cell(&r.milestone),
            amended,
            superseded,
            r.file_name,
            r.rel
        ));
    }
    out
}

/// Splits the README at its markers: (before, after). Errors if they are missing.
fn split_readme(readme: &str) -> std::result::Result<(String, String), String> {
    let start = readme.find(INDEX_START).ok_or_else(|| format!("{README} has no '{INDEX_START}' marker"))?;
    let end = readme.find(INDEX_END).ok_or_else(|| format!("{README} has no '{INDEX_END}' marker"))?;
    if end < start {
        return Err(format!("{README}: the end marker comes before the start marker"));
    }
    Ok((readme[..start + INDEX_START.len()].to_string(), readme[end..].to_string()))
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let write = match args {
        [] => false,
        [a] if a == "--check" => false,
        [a] if a == "--index" => true,
        _ => return Err("usage: cargo xtask decisions [--check | --index]".into()),
    };
    let (records, mut errors) = load(root)?;
    errors.extend(validate(&records));
    let table = index_table(&records);
    let readme_path = root.join(README);
    let readme = util::read(&readme_path)?;
    let (before, after) = split_readme(&readme)?;
    let wanted = format!("{before}\n\n{table}\n{after}");
    if write {
        if !errors.is_empty() {
            return Err(format!("not writing the index until these are fixed:\n  {}", errors.join("\n  ")));
        }
        if wanted != readme {
            util::write(&readme_path, &wanted)?;
        }
        println!("index written: {} entries", records.len());
        return Ok(());
    }
    if wanted != readme {
        errors.push(format!("{README} is out of date: run `cargo xtask decisions --index`"));
    }
    if !errors.is_empty() {
        return Err(format!("decisions check failed:\n  {}", errors.join("\n  ")));
    }
    println!("decisions: {} entries checked, index up to date", records.len());
    Ok(())
}
