//! The Directory table resolved to target and source paths (D886).
//!
//! Rules, from Microsoft's documentation of the Directory table and of the
//! `DefaultDir` column:
//! - `DefaultDir` is `target[:source]`; each part is `long` or `short|long`.
//!   With no source part, the source name is the target name.
//! - A name of `.` adds no path element: the directory is its parent's.
//! - A root has no parent, or names itself as its parent.
//! - A directory's key is also a property name. When that property has a
//!   value, the value is the directory's target path, and its children
//!   build on it.
//!
//! Inferred, not stated: a root's own name starts its target path when no
//! property overrides it (TARGETDIR's `SourceDir` is then visible), and a
//! root adds nothing to the source path, which is relative to the folder
//! that holds the package.

use std::collections::BTreeMap;

use crate::MsiError;

/// One row of the Directory table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryRow {
    pub key: String,
    pub parent: Option<String>,
    pub default_dir: String,
}

/// A `short|long` name pair, or one name used as both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub short: Option<String>,
    pub long: String,
}

impl Name {
    /// Parse `short|long` or `name`. An empty long name is `None`.
    pub fn parse(text: &str) -> Option<Name> {
        let (short, long) = match text.split_once('|') {
            Some((short, long)) => (Some(short), long),
            None => (None, text),
        };
        if long.is_empty() || short.is_some_and(str::is_empty) {
            return None;
        }
        Some(Name { short: short.map(str::to_owned), long: long.to_owned() })
    }

    /// The name used when `short_names` (Word Count bit 0) is set, or not.
    pub fn pick(&self, short_names: bool) -> &str {
        match (&self.short, short_names) {
            (Some(short), true) => short,
            _ => &self.long,
        }
    }
}

/// The two names of a `DefaultDir` value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultDir {
    pub target: Name,
    pub source: Name,
}

impl DefaultDir {
    pub fn parse(text: &str) -> Option<DefaultDir> {
        let (target, source) = match text.split_once(':') {
            Some((target, source)) => (target, source),
            None => (text, text),
        };
        Some(DefaultDir { target: Name::parse(target)?, source: Name::parse(source)? })
    }
}

/// A directory's resolved paths, as path elements. A property value is
/// split at `\` and `/`, so a drive such as `C:` is the first element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirPaths {
    /// Where its files go.
    pub target: Vec<String>,
    /// Where its uncompressed files are, relative to the package's folder.
    pub source: Vec<String>,
}

/// Every directory of the table, by key.
pub type Directories = BTreeMap<String, DirPaths>;

/// A property value as path elements.
fn split_path(value: &str) -> Vec<String> {
    value.split(['\\', '/']).filter(|part| !part.is_empty()).map(str::to_owned).collect()
}

/// Resolve `rows`. `property` gives a directory property's value, if any;
/// `short_names` is the summary's Word Count bit 0.
pub fn resolve(
    rows: &[DirectoryRow],
    property: &dyn Fn(&str) -> Option<String>,
    short_names: bool,
) -> Result<Directories, MsiError> {
    let mut by_key: BTreeMap<&str, (&DirectoryRow, DefaultDir)> = BTreeMap::new();
    for row in rows {
        let dir = DefaultDir::parse(&row.default_dir).ok_or_else(|| bad(&row.key, "an empty DefaultDir name"))?;
        if by_key.insert(&row.key, (row, dir)).is_some() {
            return Err(bad(&row.key, "the key appears twice"));
        }
    }
    let mut done = Directories::new();
    for row in rows {
        // Walk up to a resolved directory or a root, then come back down.
        let mut chain: Vec<&str> = Vec::new();
        let mut key = row.key.as_str();
        while !done.contains_key(key) {
            if chain.contains(&key) {
                return Err(bad(key, "its parents form a cycle"));
            }
            chain.push(key);
            let (entry, _) = by_key.get(key).ok_or_else(|| bad(key, "its parent is not in the table"))?;
            match entry.parent.as_deref() {
                Some(parent) if parent != key => key = parent,
                _ => break,
            }
        }
        for &key in chain.iter().rev() {
            let (entry, names) = &by_key[key];
            let parent = entry.parent.as_deref().filter(|&p| p != key).map(|p| &done[p]);
            let mut paths = match parent {
                Some(parent) => parent.clone(),
                None => DirPaths::default(),
            };
            let target = names.target.pick(false);
            if parent.is_none() {
                paths.target.push(target.to_owned());
            } else {
                push_name(&mut paths.target, target);
                push_name(&mut paths.source, names.source.pick(short_names));
            }
            if let Some(value) = property(key) {
                paths.target = split_path(&value);
            }
            done.insert(key.to_owned(), paths);
        }
    }
    Ok(done)
}

fn push_name(path: &mut Vec<String>, name: &str) {
    if name != "." {
        path.push(name.to_owned());
    }
}

fn bad(key: &str, reason: &'static str) -> MsiError {
    MsiError::Directory { key: key.to_owned(), reason }
}

#[cfg(test)]
mod tests;
