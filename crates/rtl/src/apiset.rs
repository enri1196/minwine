//! API set names (`api-ms-win-*`, `ext-ms-win-*`) -> host DLL.
//!
//! The schema is `api/apiset.txt` (10.0.26100.8037, D18, D603), compiled
//! into the static table `apiset_table` by `cargo xtask apiset-table`.
//! Nothing is read at runtime: the loader and ntdll (D1167) share it. The lookup rule is the one in `docs/abi.md`: drop `.dll`
//! and the last `-N` component, then compare the rest case-insensitively.

use crate::apiset_table::APISETS;

/// One schema contract.
#[derive(Debug)]
pub struct ApiSet {
    /// The contract name lowercased, without its last `-N` ([`key`]).
    pub key: &'static str,
    /// The default host, or `None` when the schema names none (loading the
    /// contract fails).
    pub host: Option<&'static str>,
    /// `(importer, host)`: a different host when that DLL is the importer.
    pub exceptions: &'static [(&'static str, &'static str)],
}

impl ApiSet {
    /// The host for a given importing module (a normalised module name,
    /// see `loader::module_key`).
    pub fn host_for(&self, importer: &str) -> Option<&'static str> {
        match self.exceptions.iter().find(|(i, _)| *i == importer) {
            Some((_, host)) => Some(host),
            None => self.host,
        }
    }
}

/// Names Windows sends through the schema: those starting with `api-` or
/// `ext-` (case-insensitive).
pub fn is_api_set_name(name: &str) -> bool {
    let p = name.as_bytes().get(..4).unwrap_or_default();
    p.eq_ignore_ascii_case(b"api-") || p.eq_ignore_ascii_case(b"ext-")
}

/// The part of an API set name that Windows compares, in any case: without
/// `.dll` and without the last `-N` component. Must stay the rule of
/// `xtask::coverage::apiset_key`, which builds the table.
pub fn key(name: &str) -> &str {
    let stem = match name.as_bytes().split_last_chunk::<4>() {
        Some((stem, tail)) if tail.eq_ignore_ascii_case(b".dll") => &name[..stem.len()],
        _ => name,
    };
    stem.rsplit_once('-').map_or(stem, |(key, _)| key)
}

/// The schema entry for an API set name, if there is one.
pub fn lookup(name: &str) -> Option<&'static ApiSet> {
    if !is_api_set_name(name) {
        return None;
    }
    let key = key(name);
    let order = |s: &ApiSet| s.key.bytes().cmp(key.bytes().map(|b| b.to_ascii_lowercase()));
    APISETS.binary_search_by(order).ok().map(|i| &APISETS[i])
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::format;

    use super::*;

    #[test]
    fn table_is_sorted_unique_and_keyed_by_the_rule() {
        assert!(APISETS.len() > 900, "the 10.0.26100.8037 client schema has 981 contracts");
        assert!(APISETS.windows(2).all(|w| w[0].key < w[1].key));
        for s in APISETS {
            assert_eq!(key(&format!("{}-0.dll", s.key)), s.key);
            assert!(is_api_set_name(s.key), "{}", s.key);
            assert!(std::ptr::eq(lookup(&format!("{}-9", s.key.to_ascii_uppercase())).unwrap(), s));
        }
    }

    #[test]
    fn resolves_by_dropping_the_last_component() {
        // The schema lists api-ms-win-core-file-l1-2-5 (or similar); any
        // -l1-2-N request reaches it.
        let s = lookup("api-ms-win-core-file-l1-2-0.dll").unwrap();
        assert_eq!(s.key, "api-ms-win-core-file-l1-2");
        assert_eq!(s.host, Some("kernelbase.dll"));
        assert!(std::ptr::eq(lookup("API-MS-Win-Core-File-L1-2-99").unwrap(), s));
        // A different minor version is a different contract, not a prefix match.
        assert!(!std::ptr::eq(lookup("api-ms-win-core-file-l1-1-0.dll").unwrap(), s));
        assert!(lookup("api-ms-win-core-file-l9-9-0.dll").is_none());
        assert!(lookup("kernel32.dll").is_none());
        assert!(lookup("api-").is_none());
        assert!(lookup("").is_none());
    }

    #[test]
    fn importer_exceptions_and_hostless_contracts() {
        let s = lookup("api-ms-win-core-processthreads-l1-1-0.dll").unwrap();
        assert_eq!(s.host_for("fixexe.exe"), Some("kernel32.dll"));
        assert_eq!(s.host_for("kernel32.dll"), Some("kernelbase.dll"));
        let s = lookup("ext-ms-win-kernel32-errorhandling-l1-1-0.dll").unwrap();
        assert_eq!(s.host_for("kernel32.dll"), Some("faultrep.dll"));
        let s = lookup("api-ms-win-coremessaging-host-l1-1-0.dll").unwrap();
        assert_eq!(s.host, None);
        assert_eq!(s.host_for("anything.dll"), None);
    }

    #[test]
    fn prefix_check() {
        assert!(is_api_set_name("API-ms-win-x"));
        assert!(is_api_set_name("Ext-ms-win-x"));
        assert!(!is_api_set_name("apix-ms"));
        assert!(!is_api_set_name("ap"));
    }
}
