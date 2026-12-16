//! The Directory table's target and source paths (Microsoft's "Directory
//! Table").
//!
//! The documented rules:
//! - A row whose `Directory_Parent` is null or equal to its own key is a
//!   root, and there is one, keyed `TARGETDIR`.
//! - The root's target is the `TARGETDIR` property, or `ROOTDRIVE` when
//!   `TARGETDIR` is undefined. Its source is the `SourceDir` property (its
//!   `DefaultDir` must be `SourceDir`).
//! - A directory's key is also a property: when it is defined, it is the
//!   directory's target. Otherwise the target is the parent's target and
//!   the `DefaultDir` name. A source path is always the parent's source
//!   and the `DefaultDir` name.
//! - `DefaultDir` is `target[:source]`, each name `short|long` or one name;
//!   `.` places the directory in its parent, without a subdirectory.
//! - Target names are short when the `SHORTFILENAMES` property is set
//!   (minwine's volumes support long names). Source names are short when
//!   the summary's Word Count says so (D920).
//!
//! Inferred, not stated (D922): a path ends with `\`, and a property value
//! that lacks it gets one. A root with neither `TARGETDIR` nor `ROOTDRIVE`,
//! or no `SourceDir`, is an error rather than an empty path.
//!
//! `msi-package`'s host reader (D920) inferred a different root rule (the
//! root's own name starts its target); the engine follows the
//! documentation, and the reader's rule applies only to that reader.

use crate::{Env, Sink};

/// One row of the Directory table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectoryRow<'a> {
    pub key: &'a str,
    pub parent: Option<&'a str>,
    pub default_dir: &'a str,
}

impl DirectoryRow<'_> {
    fn is_root(&self) -> bool {
        self.parent.is_none_or(|p| p == self.key)
    }
}

/// A `short|long` name, or one name used as both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name<'a> {
    pub short: Option<&'a str>,
    pub long: &'a str,
}

impl<'a> Name<'a> {
    pub fn parse(text: &'a str) -> Option<Name<'a>> {
        let (short, long) = match text.split_once('|') {
            Some((short, long)) => (Some(short), long),
            None => (None, text),
        };
        if long.is_empty() || short.is_some_and(str::is_empty) {
            return None;
        }
        Some(Name { short, long })
    }

    pub fn pick(&self, short: bool) -> &'a str {
        match (self.short, short) {
            (Some(s), true) => s,
            _ => self.long,
        }
    }
}

/// The two names of a `DefaultDir` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultDir<'a> {
    pub target: Name<'a>,
    pub source: Name<'a>,
}

impl<'a> DefaultDir<'a> {
    pub fn parse(text: &'a str) -> Option<DefaultDir<'a>> {
        let (target, source) = text.split_once(':').unwrap_or((text, text));
        Some(DefaultDir { target: Name::parse(target)?, source: Name::parse(source)? })
    }
}

/// What is wrong with the table, or with a path asked of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectoryError {
    /// No row has this key (a parent, or the key asked for).
    UnknownKey,
    /// The key appears twice.
    Duplicate,
    /// A `DefaultDir` with an empty name.
    BadDefaultDir,
    /// The parents form a cycle.
    Cycle,
    /// Not exactly one root, or a root that is not `TARGETDIR`.
    Root,
    /// The root's path property is not set.
    NoRootPath,
}

/// Check the whole table: one root keyed `TARGETDIR`, unique keys,
/// parents that exist, no cycles, `DefaultDir` values that parse. On error,
/// the row index too.
pub fn check(rows: &[DirectoryRow<'_>]) -> Result<(), (DirectoryError, usize)> {
    let mut roots = 0;
    for (i, row) in rows.iter().enumerate() {
        if rows[..i].iter().any(|r| r.key == row.key) {
            return Err((DirectoryError::Duplicate, i));
        }
        DefaultDir::parse(row.default_dir).ok_or((DirectoryError::BadDefaultDir, i))?;
        if row.is_root() {
            roots += 1;
            if row.key != "TARGETDIR" {
                return Err((DirectoryError::Root, i));
            }
        }
        // Walk to the root.
        let mut at = *row;
        for _ in 0..=rows.len() {
            if at.is_root() {
                break;
            }
            let parent = at.parent.expect("not a root");
            at = *rows.iter().find(|r| r.key == parent).ok_or((DirectoryError::UnknownKey, i))?;
        }
        if !at.is_root() {
            return Err((DirectoryError::Cycle, i));
        }
    }
    if roots != 1 {
        return Err((DirectoryError::Root, 0));
    }
    Ok(())
}

fn find<'r, 'a>(rows: &'r [DirectoryRow<'a>], key: &str) -> Result<&'r DirectoryRow<'a>, DirectoryError> {
    rows.iter().find(|r| r.key == key).ok_or(DirectoryError::UnknownKey)
}

fn property<'e>(env: &'e dyn Env, name: &str) -> Option<&'e str> {
    env.property(name).filter(|v| !v.is_empty())
}

/// A path value, with its `\`.
fn push_path(value: &str, out: &mut dyn Sink) {
    out.push_str(value);
    if !value.ends_with('\\') {
        out.push_str("\\");
    }
}

/// The target path of directory `key`: where its files go.
pub fn target(rows: &[DirectoryRow<'_>], key: &str, env: &dyn Env, out: &mut dyn Sink) -> Result<(), DirectoryError> {
    let short = property(env, "SHORTFILENAMES").is_some();
    target_at(rows, key, env, short, out, 0)
}

fn target_at(
    rows: &[DirectoryRow<'_>],
    key: &str,
    env: &dyn Env,
    short: bool,
    out: &mut dyn Sink,
    depth: usize,
) -> Result<(), DirectoryError> {
    if depth > rows.len() {
        return Err(DirectoryError::Cycle);
    }
    let row = find(rows, key)?;
    if let Some(value) = property(env, key) {
        push_path(value, out);
        return Ok(());
    }
    if row.is_root() {
        let value = property(env, "TARGETDIR").or_else(|| property(env, "ROOTDRIVE"));
        push_path(value.ok_or(DirectoryError::NoRootPath)?, out);
        return Ok(());
    }
    let names = DefaultDir::parse(row.default_dir).ok_or(DirectoryError::BadDefaultDir)?;
    target_at(rows, row.parent.expect("not a root"), env, short, out, depth + 1)?;
    push_name(names.target.pick(short), out);
    Ok(())
}

/// The source path of directory `key`: where its uncompressed files are.
/// `short_names` is the summary's Word Count bit 0.
pub fn source(
    rows: &[DirectoryRow<'_>],
    key: &str,
    env: &dyn Env,
    short_names: bool,
    out: &mut dyn Sink,
) -> Result<(), DirectoryError> {
    source_at(rows, key, env, short_names, out, 0)
}

fn source_at(
    rows: &[DirectoryRow<'_>],
    key: &str,
    env: &dyn Env,
    short: bool,
    out: &mut dyn Sink,
    depth: usize,
) -> Result<(), DirectoryError> {
    if depth > rows.len() {
        return Err(DirectoryError::Cycle);
    }
    let row = find(rows, key)?;
    if row.is_root() {
        push_path(property(env, "SourceDir").ok_or(DirectoryError::NoRootPath)?, out);
        return Ok(());
    }
    let names = DefaultDir::parse(row.default_dir).ok_or(DirectoryError::BadDefaultDir)?;
    source_at(rows, row.parent.expect("not a root"), env, short, out, depth + 1)?;
    push_name(names.source.pick(short), out);
    Ok(())
}

fn push_name(name: &str, out: &mut dyn Sink) {
    if name != "." {
        out.push_str(name);
        out.push_str("\\");
    }
}

#[cfg(test)]
mod tests;
