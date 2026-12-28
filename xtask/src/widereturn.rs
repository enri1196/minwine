//! D1444: an import that answers with a pointer or a handle does not read 64
//! bits. In 32-bit code a function that returns one leaves EDX as it was, and an
//! import declared `-> u64` takes its upper half from there.

use std::path::Path;

use crate::util;

/// The imported functions that return 64 bits in 32-bit code too.
const WIDE: [&str; 5] = [
    "GetTickCount64",
    "RtlGetEnabledExtendedFeatures",
    "RtlGetInterruptTimePrecise",
    "RtlGetSystemTimePrecise",
    "_ftelli64",
];

/// The declarations `fn name(…) -> u64;` (or `i64`) in `text`, a DLL's
/// `imports.rs`: the line each starts on, from 1, and the name.
fn wide_returns(text: &str) -> Vec<(usize, String)> {
    let code: String = text.lines().map(|l| l.split("//").next().unwrap_or("").to_string() + "\n").collect();
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = Vec::new();
    for (at, _) in code.match_indices("fn ") {
        if code[..at].ends_with(ident) {
            continue;
        }
        let item = &code[at + 3..];
        // A declaration ends with `;`; a function's body begins with `{`.
        let Some(end) = item.find([';', '{']).filter(|&end| item[end..].starts_with(';')) else { continue };
        let Some((_, answer)) = item[..end].rsplit_once("->") else { continue };
        if matches!(answer.trim(), "u64" | "i64") {
            let name = item.split(|c| !ident(c)).next().unwrap_or("");
            out.push((code[..at].matches('\n').count() + 1, name.to_string()));
        }
    }
    out
}

/// An error for each import of a guest DLL that reads 64 bits of a function not
/// in [`WIDE`].
pub fn check(root: &Path) -> Vec<String> {
    let mut files = util::walk(&root.join("guest-dlls"));
    files.retain(|p| p.file_name().is_some_and(|n| n == "imports.rs"));
    files.sort();
    let mut errs = Vec::new();
    for p in files {
        let Ok(text) = util::read(&p) else { continue };
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        for (line, name) in wide_returns(&text) {
            if !WIDE.contains(&name.as_str()) {
                errs.push(format!(
                    "{rel}:{line}: `{name}` reads 64 bits, and 32-bit code sets 32 of them: give the import the \
                     type of the answer, or `-> Ptr as wide` (a handle: `-> SPtr as wide_s`); one that does return \
                     64 bits goes into WIDE in xtask/src/widereturn.rs (D1444)"
                ));
            }
        }
    }
    errs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declaration_that_reads_64_bits_is_found_on_its_own_line() {
        let text = "\
//! fn Told() -> u64;
guest_common::imports! { \"minwine_kernelbase\", raw;
    fn LocalAlloc(flags: u32, bytes: Ptr) -> u64;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32,
    ) -> u64;
    fn Signed(at: Ptr) -> i64; // fn Told() -> u64;
    fn LocalFree(mem: Ptr) -> Ptr as wide;
    fn OpenProcess(access: u32) -> SPtr as wide_s;
    fn GetVersion() -> u32;
    fn Sleep(ms: u32) -> ();
    fn Exit(code: u32);
}
pub fn own(a: u64) -> u64 {
    a;
}
";
        let found = wide_returns(text);
        assert_eq!(found, [(3, "LocalAlloc".into()), (4, "CreateFileW".into()), (7, "Signed".into())]);
    }

    #[test]
    fn only_what_returns_64_bits_may_be_read_as_such() {
        let root = std::env::temp_dir().join(format!("minwine-widereturn-{}", std::process::id()));
        let put = |rel: &str, text: &str| util::write(&root.join(rel), text).unwrap();
        put("guest-dlls/x/src/imports.rs", "fn GetTickCount64() -> u64;\nfn GetProcAddress(m: Ptr, n: Ptr) -> u64;\n");
        // Not an import: a trait's method.
        put("guest-dlls/x/src/lib.rs", "trait T {\n    fn block_len(&self) -> u64;\n}\n");
        let errs = check(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].starts_with("guest-dlls/x/src/imports.rs:2: `GetProcAddress`"), "{errs:?}");
    }
}
