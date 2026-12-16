//! Whether `InstallFiles` copies a file over what is already there:
//! Microsoft's "File Versioning Rules" and "Default File Versioning", for
//! `REINSTALLMODE`'s file letters (the default `omus` has `o`).
//!
//! The documented rules, by the `REINSTALLMODE` letter:
//! - `o` (the default): a missing file, or one with a lower version, is
//!   replaced;
//! - `e`: also one with an equal version;
//! - `d`: any file whose version differs;
//! - `a`: every file;
//! - `p`: only a missing file.
//!
//! The default rules between the two files:
//! - both versioned: the higher version wins; at equal versions, the new
//!   file wins when the product's language is one of its languages and not
//!   the existing file's (a language-neutral existing file loses to a
//!   language-specific one);
//! - a versioned new file replaces an unversioned one;
//! - an unversioned new file does not replace a versioned one;
//! - both unversioned: the existing file is kept when it was modified
//!   after it was created (the user changed it), else replaced.
//!
//! Inferred, not stated (D925): a File table Version that does not parse
//! as up to four dot-separated 16-bit numbers is no version.

use crate::FileInfo;

/// A version string, `a.b.c.d` (missing parts are 0), as one number.
pub fn parse(text: &str) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    let mut v = 0u64;
    let mut parts = 0;
    for part in text.split('.') {
        if parts == 4 || part.is_empty() || part.len() > 5 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: u32 = part.parse().ok()?;
        v = v << 16 | u64::from(u16::try_from(n).ok()?);
        parts += 1;
    }
    Some(v << (16 * (4 - parts)))
}

/// The new file, as its File row and the product describe it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct New<'a> {
    pub version: Option<u64>,
    /// The File row's Language column: decimal ids, comma separated.
    pub languages: &'a str,
}

/// The file letters of `REINSTALLMODE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mode {
    pub missing_only: bool,
    pub older: bool,
    pub equal: bool,
    pub different: bool,
    pub all: bool,
}

impl Mode {
    /// The letters of `text` (`omus` when it is empty).
    pub fn parse(text: &str) -> Mode {
        let text = if text.is_empty() { "omus" } else { text };
        let has = |c: char| text.chars().any(|t| t.eq_ignore_ascii_case(&c));
        Mode { missing_only: has('p'), older: has('o'), equal: has('e'), different: has('d'), all: has('a') }
    }
}

fn has_language(list: &str, language: u16) -> bool {
    list.split(',').any(|l| l.trim().parse::<u32>().ok() == Some(u32::from(language)))
}

/// Whether to copy `new` over `existing` (`None`: no file there).
/// `product_language` is `ProductLanguage`.
pub fn copies(new: New<'_>, existing: Option<FileInfo>, mode: Mode, product_language: u16) -> bool {
    let Some(old) = existing else { return true };
    if mode.all {
        return true;
    }
    if mode.missing_only {
        return false;
    }
    match (new.version, old.version) {
        (Some(n), Some(o)) => {
            if mode.different && n != o {
                return true;
            }
            if n > o {
                return mode.older || mode.equal;
            }
            if n < o {
                return false;
            }
            if mode.equal {
                return true;
            }
            let new_has = has_language(new.languages, product_language);
            let old_has = old.language == Some(product_language);
            let old_neutral = old.language.is_none_or(|l| l == 0);
            new_has && !old_has || (old_neutral && !new.languages.is_empty() && new.languages.trim() != "0")
        }
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => old.modified <= old.created,
    }
}

#[cfg(test)]
mod tests;
