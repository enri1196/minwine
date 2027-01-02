//! Static repository checks run in CI.

use std::collections::BTreeSet;
use std::path::Path;

use crate::defs;
use crate::guest::wow64_name;
use crate::util::{self, Result};

/// Plan §3: every host crate except `sys` uses the workspace lints
/// (`unsafe_code = "forbid"`), and so does every guest DLL crate (the guest
/// workspace has its own lint table). `sys` must not.
///
/// A warning rule prints one summary line; `list_warnings` prints each
/// warning instead.
/// The crates that may hold `unsafe` (D92, D837): they opt out of the
/// workspace's `unsafe_code = forbid`, and deny an undocumented unsafe block
/// and two unsafe operations in one block.
const UNSAFE_CRATES: [&str; 2] = ["crates/sys", "crates/steam-sys"];

pub fn lints(root: &Path, list_warnings: bool) -> Vec<String> {
    let mut errs = Vec::new();
    let mut manifests = vec![root.join("xtask/Cargo.toml")];
    for dir in ["crates", "guest-dlls"] {
        if let Ok(rd) = std::fs::read_dir(root.join(dir)) {
            let mut v: Vec<_> = rd.flatten().map(|e| e.path().join("Cargo.toml")).filter(|p| p.is_file()).collect();
            v.sort();
            manifests.extend(v);
        }
    }
    for m in manifests {
        let Ok(text) = util::read(&m) else { continue };
        let uses_workspace =
            text.lines().map(str::trim).collect::<Vec<_>>().windows(2).any(|w| w == ["[lints]", "workspace = true"]);
        // D92: sys holds the host's `unsafe`; D837 adds steam-sys, the
        // Steam client library's FFI, under the same rules.
        let unsafe_crate = UNSAFE_CRATES.iter().find(|c| m.parent().is_some_and(|p| p.ends_with(c)));
        if let Some(name) = unsafe_crate {
            if uses_workspace {
                errs.push(format!("{}: {name} must not inherit unsafe_code = forbid", m.display()));
            }
            for lint in ["undocumented_unsafe_blocks", "multiple_unsafe_ops_per_block"] {
                if !text.contains(&format!("{lint} = \"deny\"")) {
                    errs.push(format!("{}: {name} must deny clippy::{lint}", m.display()));
                }
            }
        } else if !uses_workspace {
            errs.push(format!("{}: missing `[lints]\\nworkspace = true`", m.display()));
        }
    }
    errs.extend(source_findings(root, &SOURCE_RULES, list_warnings));
    errs.extend(crate::rawaddr::check(root));
    errs.extend(crate::widereturn::check(root));
    errs
}

/// The errors of `rules`. Each rule's warnings print as one summary line,
/// or one line each with `list_warnings`.
fn source_findings(root: &Path, rules: &[SourceRule], list_warnings: bool) -> Vec<String> {
    let mut errs = Vec::new();
    for rule in rules {
        let mut warnings = Vec::new();
        for (rel, finding) in rule.findings(root) {
            if rule.denies(&rel) {
                errs.push(finding);
            } else {
                warnings.push((rel, finding));
            }
        }
        if list_warnings {
            warnings.iter().for_each(|(_, w)| eprintln!("warning: {w}"));
        } else if !warnings.is_empty() {
            let files = warnings.iter().map(|(rel, _)| rel).collect::<BTreeSet<_>>().len();
            let guest = warnings.iter().filter(|(rel, _)| rel.starts_with("guest-dlls/")).count();
            eprintln!(
                "warning: {}: {} finding(s) in {files} file(s) (guest-dlls {guest}, crates {}); \
                 `cargo xtask check-lints --list-warnings` lists them",
                rule.name,
                warnings.len(),
                warnings.len() - guest
            );
        }
    }
    errs
}

/// A line-based rule over the Rust sources of `guest-dlls/` and `crates/`.
struct SourceRule {
    /// The rule's name in the warning summary.
    name: &'static str,
    /// Whether a finding fails `check-lints` or only warns (D682 item 7: a
    /// rule warns until the step that removes its last violation).
    deny: bool,
    /// Files where a finding is an error although the rule warns elsewhere
    /// (D688 rule 13: a rule becomes an error file by file).
    deny_in: &'static [&'static str],
    /// Whether test code is checked too. A rule that skips it skips test
    /// files and the lines of an inline `#[cfg(test)]` module
    /// ([`test_code_from`]).
    tests: bool,
    /// Whether a line may carry an allow marker, a trailing `// <name>:
    /// <reason>` comment that silences that line's finding ([`marker`]).
    marker: bool,
    /// The finding on a line of code (comments stripped), if any.
    check: fn(rel: &str, code: &str) -> Option<String>,
}

impl SourceRule {
    /// Whether a finding in `rel` is an error.
    fn denies(&self, rel: &str) -> bool {
        self.deny || self.deny_in.contains(&rel)
    }

    /// Each finding, with the file it is in.
    fn findings(&self, root: &Path) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for dir in ["guest-dlls", "crates"] {
            let mut files: Vec<_> =
                util::walk(&root.join(dir)).into_iter().filter(|p| p.extension().is_some_and(|e| e == "rs")).collect();
            files.sort();
            for p in files {
                let Ok(text) = util::read(&p) else { continue };
                let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                let checked = if self.tests { usize::MAX } else { test_code_from(&rel, &text) };
                for (i, line) in text.lines().enumerate().take(checked) {
                    let (code, comment) = line.split_once("//").unwrap_or((line, ""));
                    let finding = (self.check)(&rel, code);
                    let f = match (self.marker.then(|| marker(self.name, comment)).flatten(), finding) {
                        (None | Some(false), f) => f,
                        (Some(true), Some(_)) => None,
                        (Some(true), None) => {
                            Some(format!("a `// {}:` marker on a line with no finding; remove it (D721)", self.name))
                        }
                    };
                    if let Some(f) = f {
                        out.push((rel.clone(), format!("{rel}:{}: {f}", i + 1)));
                    }
                }
            }
        }
        out
    }
}

/// D682's source rules, in the order of the plan's steps, then D688's.
const SOURCE_RULES: [SourceRule; 5] = [
    SourceRule {
        name: "path-outside-crate",
        deny: true,
        deny_in: &[],
        tests: true,
        marker: false,
        check: path_outside_crate,
    },
    SourceRule { name: "raw-allocation", deny: true, deny_in: &[], tests: true, marker: false, check: raw_allocation },
    SourceRule {
        name: "computed-address",
        deny: true,
        deny_in: &[],
        tests: true,
        marker: false,
        check: computed_address,
    },
    SourceRule { name: "byte-offset", deny: true, deny_in: &[], tests: false, marker: true, check: byte_offset },
    SourceRule {
        name: "global-allocation",
        deny: true,
        deny_in: &[],
        tests: false,
        marker: false,
        check: global_allocation,
    },
];

/// Whether `comment`, the text after a line's first `//`, is `rule`'s allow
/// marker (D721): `Some(true)` for `<rule>: <reason>`, `Some(false)` for a
/// marker with no reason, which silences nothing, and `None` for any other
/// comment.
pub(crate) fn marker(rule: &str, comment: &str) -> Option<bool> {
    let reason = comment.trim_start().strip_prefix(rule)?.strip_prefix(':')?;
    Some(!reason.trim().is_empty())
}

/// The first line of `text` that is test code: 0 for a test file (one named
/// `tests.rs` or `*_tests.rs`, or under a `tests/` directory), the line of
/// the first inline `#[cfg(test)]` module (`mod name {`, attributes
/// between allowed), or past the end. Rust keeps that module last in a
/// file, so every line from it on is test code; `#[cfg(test)] mod x;`
/// names a file of its own and is not a start.
pub(crate) fn test_code_from(rel: &str, text: &str) -> usize {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if name == "tests.rs" || name.ends_with("_tests.rs") || rel.split('/').any(|c| c == "tests") {
        return 0;
    }
    let mut cfg_test = None;
    for (i, line) in text.lines().enumerate() {
        let mut code = line.split("//").next().unwrap_or("").trim();
        if let Some(rest) = code.strip_prefix("#[cfg(test)]") {
            cfg_test = cfg_test.or(Some(i));
            code = rest.trim();
        }
        if code.is_empty() || code.starts_with("#[") {
            continue;
        }
        if let Some(at) = cfg_test.take() {
            let item = code.trim_start_matches("pub(crate) ").trim_start_matches("pub ");
            if item.starts_with("mod ") && item.ends_with('{') {
                return at;
            }
        }
    }
    usize::MAX
}

/// D682 item 5: a `#[path]` that leaves its own crate shares source by
/// copying it; shared code is a crate. A sibling file of the same crate
/// (test modules, generated tables) is not sharing.
fn path_outside_crate(_rel: &str, code: &str) -> Option<String> {
    let at = code.find("#[path")?;
    let value = code[at..].split('"').nth(1).unwrap_or("");
    value.split(['/', '\\']).any(|c| c == "..").then(|| {
        format!("`#[path = \"{value}\"]` shares source across crates; depend on a crate instead (D682 item 5)")
    })
}

/// The allocation functions of D682 item 7, matched as a call (`Name(`)
/// that is not the function's own definition or declaration. A name
/// ending in `*` matches every name with that prefix.
const RAW_ALLOCATIONS: [&str; 22] = [
    "RtlAllocateHeap",
    "RtlReAllocateHeap",
    "RtlFreeHeap",
    "HeapAlloc",
    "HeapReAlloc",
    "HeapFree",
    "LocalAlloc",
    "LocalReAlloc",
    "LocalFree",
    "GlobalAlloc",
    "GlobalReAlloc",
    "GlobalFree",
    "CoTaskMemAlloc",
    "CoTaskMemRealloc",
    "CoTaskMemFree",
    "SysAllocString*",
    "SysReAllocString*",
    "SysFreeString",
    "VirtualAlloc",
    "VirtualFree",
    "NtAllocateVirtualMemory",
    "NtFreeVirtualMemory",
];

/// Where those calls belong (D682 item 7): the owner types, and the
/// allocator implementations, which are those functions.
const RAW_ALLOCATION_HOMES: [&str; 8] = [
    "guest-dlls/guest-common/src/heap.rs",
    "guest-dlls/ntdll/src/heap.rs",
    "guest-dlls/ntdll/src/stubs.rs",
    "guest-dlls/kernelbase/src/memory.rs",
    "guest-dlls/ucrtbase/src/heap.rs",
    "guest-dlls/msvcrt/src/heap.rs",
    "guest-dlls/combase/src/memory.rs",
    "guest-dlls/oleaut32/src/bstr.rs",
];

/// D682 items 1 and 7: a raw allocation call outside its homes.
fn raw_allocation(rel: &str, code: &str) -> Option<String> {
    if !rel.starts_with("guest-dlls/") || rel.ends_with("/imports.rs") || RAW_ALLOCATION_HOMES.contains(&rel) {
        return None;
    }
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = code;
    while let Some(i) = rest.find(|c: char| c.is_ascii_uppercase()) {
        let before = &code[..code.len() - rest.len() + i];
        let tail = &rest[i..];
        let len = tail.find(|c: char| !ident(c)).unwrap_or(tail.len());
        let (name, after) = tail.split_at(len);
        rest = after;
        let word_start = !before.ends_with(ident);
        let called = after.starts_with('(');
        let defined = before.trim_end().ends_with("fn");
        let listed =
            RAW_ALLOCATIONS.iter().any(|r| r.strip_suffix('*').map_or(*r == name, |prefix| name.starts_with(prefix)));
        if word_start && called && !defined && listed {
            return Some(format!(
                "raw allocation call `{name}` outside guest-common::heap and the allocator implementations (D682 item 7)"
            ));
        }
    }
    None
}

/// The sources of oleaut32.dll, whose global allocator is a real one for
/// zune-jpeg's sake (D1490): its own, and the crates it is made of that are
/// built for it with `alloc`.
const GLOBAL_ALLOCATION_IN: [&str; 4] =
    ["guest-dlls/oleaut32/src/", "crates/automation/src/", "crates/com/src/", "crates/ole-core/src/"];

/// The one of them that calls zune-jpeg.
const GLOBAL_ALLOCATION_HOME: &str = "crates/automation/src/jpeg.rs";

/// Types that are always in the global allocator, for they are not used with
/// another one here.
const GLOBAL_TYPES: [&str; 8] = ["String", "Rc", "Arc", "BTreeMap", "BTreeSet", "BinaryHeap", "VecDeque", "LinkedList"];
/// What makes a `Vec` or a `Box` without naming an allocator.
const GLOBAL_MAKERS: [&str; 6] = ["new", "with_capacity", "try_with_capacity", "from", "default", "from_iter"];
/// Methods that make a `Vec` or a `String` in the global allocator.
const GLOBAL_METHODS: [&str; 5] = ["to_vec", "to_owned", "to_string", "into_owned", "concat"];

/// D682 item 3 as amended by D1490: in oleaut32 an allocation names its
/// allocator, although one that does not would work. Sees the names of the
/// types, the macros and the methods; a `collect()` by the type it is
/// collected into, when the line has that.
fn global_allocation(rel: &str, code: &str) -> Option<String> {
    if rel == GLOBAL_ALLOCATION_HOME || !GLOBAL_ALLOCATION_IN.iter().any(|d| rel.starts_with(d)) {
        return None;
    }
    let code = without_strings(code);
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = code.as_str();
    while let Some(i) = rest.find(ident) {
        let before = &code[..code.len() - rest.len() + i];
        let tail = &rest[i..];
        let len = tail.find(|c: char| !ident(c)).unwrap_or(tail.len());
        let (name, after) = tail.split_at(len);
        rest = after;
        let hit = match name {
            // `std::vec!` is a test's: these crates are `no_std`.
            "vec" | "format" => after.starts_with('!') && !before.ends_with("std::"),
            "Vec" | "Box" => match after.strip_prefix("::").unwrap_or(after).strip_prefix('<') {
                // A type with its one argument alone.
                Some(inner) => type_arguments(inner) == Some(1),
                None => after
                    .strip_prefix("::")
                    .is_some_and(|m| GLOBAL_MAKERS.contains(&m.split(|c| !ident(c)).next().unwrap_or(""))),
            },
            _ if GLOBAL_TYPES.contains(&name) => !before.ends_with("::") || before.contains("alloc::"),
            _ => before.ends_with('.') && after.starts_with('(') && GLOBAL_METHODS.contains(&name),
        };
        if hit {
            return Some(format!(
                "`{name}` allocates without naming an allocator, which oleaut32 does only in \
                 {GLOBAL_ALLOCATION_HOME} (D1490)"
            ));
        }
    }
    None
}

/// How many arguments the type has whose list `inner` starts in; `None` when
/// the list goes on in the next line.
fn type_arguments(inner: &str) -> Option<usize> {
    let (mut depth, mut n) = (0, 1);
    for (i, c) in inner.char_indices() {
        match c {
            // The arrow of a function's type.
            '>' if inner[..i].ends_with('-') => {}
            '>' if depth == 0 => return Some(n),
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => n += 1,
            _ => {}
        }
    }
    None
}

/// The accessors of D688 rule 13 (guest-common's `ptr.rs`, guest-mem's
/// `GuestMemoryExt`, and the host's own memory traits): a name with one of
/// these prefixes and one of these widths as a component, such as
/// `read_u32`, `store_u64_release`, `fetch_add_u32` or `atomic_add_i32`.
/// `teb_read_u32` takes a TEB offset, `write_u64s` an array: neither matches.
const ACCESSOR_PREFIXES: [&str; 9] =
    ["read_", "write_", "load_", "store_", "cas_", "swap_", "fetch_", "compare_exchange_", "atomic_"];
const ACCESSOR_WIDTHS: [&str; 12] =
    ["u8", "u16", "u32", "u64", "u128", "i8", "i16", "i32", "i64", "i128", "usize", "isize"];

/// Where the accessors are implemented, on raw addresses: guest-common's
/// `ptr.rs` (its `strlen` loops), guest-mem (its tests probe unaligned
/// addresses) and `sys` (the host's mappings, such as the KUSD page).
const COMPUTED_ADDRESS_HOMES: [&str; 3] = ["guest-dlls/guest-common/src/ptr.rs", "crates/guest-mem/", "crates/sys/"];

/// Where a free accessor takes the memory first and the address second
/// (`read_u32(m, at + 4)`): crt's C++ EH tables and rtl's unwinder, read by
/// rtl's `except.rs` too. A method call there takes the address first.
const ADDRESS_SECOND: [&str; 2] = ["crates/crt/src/cxxeh/", "crates/rtl/src/"];

/// D688 rule 13: an accessor call whose address is computed, as in
/// `read_u32(p + 8)`, `mem.write_u64(addr + OFF, v)`, `read_u64(p - 16)`
/// or `store_u32(x.wrapping_add(4), 1)`. Only the address argument counts,
/// so `write_u32(p, n + 1)` and `read_u32(&b[o + 4..])` pass. An address
/// built with `offset_of!` passes: rule 10's ordered stores keep field
/// stores at offsets a struct supplies. Calls that span lines are not seen.
fn computed_address(rel: &str, code: &str) -> Option<String> {
    if COMPUTED_ADDRESS_HOMES.iter().any(|h| rel.starts_with(h)) {
        return None;
    }
    let address_second = ADDRESS_SECOND.iter().any(|p| rel.starts_with(p));
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = code;
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic() || c == '_') {
        let before = &code[..code.len() - rest.len() + i];
        let tail = &rest[i..];
        let len = tail.find(|c: char| !ident(c)).unwrap_or(tail.len());
        let (name, after) = tail.split_at(len);
        rest = after;
        let accessor = ACCESSOR_PREFIXES.iter().any(|p| name.starts_with(p))
            && name.split('_').any(|c| ACCESSOR_WIDTHS.contains(&c));
        let word_start = !before.ends_with(ident);
        let defined = before.trim_end().ends_with("fn");
        let Some(args) = after.strip_prefix('(') else { continue };
        if !accessor || !word_start || defined {
            continue;
        }
        let args = arguments(args);
        let free = !before.ends_with('.');
        let address = if address_second && free { args.get(1) } else { args.first() };
        if let Some(a) = address.filter(|a| computed(a)) {
            return Some(format!(
                "`{name}` on the computed address `{}`; use a typed field or element (D688 rule 13)",
                a.trim()
            ));
        }
    }
    None
}

/// The top-level arguments of a call, from just after its `(` to its `)` or
/// the end of the line.
fn arguments(s: &str) -> Vec<&str> {
    let (mut depth, mut from, mut out) = (0usize, 0, Vec::new());
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => {
                out.push(&s[from..i]);
                return out;
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

/// Whether an address argument is arithmetic at its top level: a binary
/// `+` or `-`, or a wrapping or checked add or sub.
fn computed(arg: &str) -> bool {
    if arg.contains("offset_of!") {
        return false;
    }
    let mut depth = 0usize;
    for (i, c) in arg.char_indices() {
        let next = arg[i + 1..].chars().next();
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            '+' if next != Some('=') => return true,
            '-' if !matches!(next, Some('=' | '>')) => {
                let prev = arg[..i].trim_end().chars().last();
                if prev.is_some_and(|p| p.is_ascii_alphanumeric() || matches!(p, '_' | ')' | ']')) {
                    return true;
                }
            }
            '.' if ["wrapping_add(", "wrapping_sub(", "checked_add(", "checked_sub("]
                .iter()
                .any(|m| arg[i + 1..].starts_with(m)) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Where `byte-offset` does not look (D716): the typed-access machinery,
/// which turns structs into bytes and back, and D688 rule 12's parsers of
/// byte formats no SDK header declares as a struct. Each entry is one
/// file. A file that also reads an SDK struct by offsets is not here until
/// that read is typed. A codec line in a file that holds anything else
/// takes a line marker instead (`// byte-offset: <reason>`, D721).
const BYTE_OFFSET_HOMES: [&str; 16] = [
    // `Plain`: the one place a struct's fields meet their byte offsets.
    "crates/nt-types/src/abi/plain.rs",
    // `read_pod`/`write_pod`: guest memory as `Plain` values (D688 rule 9).
    "crates/guest-mem/src/lib.rs",
    // `GuestPtr`/`GuestSlice`: the guest's typed access over raw addresses.
    "guest-dlls/guest-common/src/ptr.rs",
    // `#[cfg(test)] mod builder;` in `pe/src/lib.rs`: a PE writer that only
    // tests use, spelling the headers by hand as their cross-check.
    "crates/pe/src/builder.rs",
    // PNG (big-endian chunks, IHDR), in icon and cursor resources (D441).
    "crates/nt-layer/src/cursors/png.rs",
    // regf, Windows' hive file format (D308): base block, bins, cells.
    "crates/registry/src/regf.rs",
    // minwine's registry files (D304): checkpoint and journal records.
    "crates/registry/src/format.rs",
    // The RT_MUI resource's configuration (D667 item 6): an undocumented
    // header of offsets and sizes.
    "crates/rtl/src/mui.rs",
    // The CRT's inherited descriptors in `STARTUPINFO.lpReserved2`: a
    // count, `count` flag bytes, then `count` handles, packed.
    "crates/crt/src/fdinherit.rs",
    // The desktop entry's icon as a PNG (IHDR) and the version resource's
    // strings (D375, D400).
    "crates/runtime/src/identity.rs",
    // The root `VS_VERSIONINFO` block's header (D181): `wLength`,
    // `wValueLength`, `wType`, the key. The resource tree and
    // `VS_FIXEDFILEINFO` are read through `pe_core::image`.
    "crates/pe-core/src/resource_file.rs",
    // `BeginUpdateResource`'s table of records (D666 item 4, D672): minwine's
    // own format. The resource tree and the image headers are written through
    // `pe_core::image`.
    "crates/pe-core/src/resource_write.rs",
    // RIFF/WAVE (D520): chunk tags and sizes. The `fmt ` chunk's
    // `WAVEFORMATEX` is read as one.
    "crates/winmm/src/sound.rs",
    // AES-GMAC (SP 800-38D): GHASH's length block, nothing but the algorithm.
    "crates/cng/src/gmac.rs",
    // SP 800-185's `left_encode`/`right_encode` for KMAC; the rest is the
    // hash objects over the `shake`/`cshake` crates, no struct.
    "crates/cng/src/xof.rs",
    // The fail-closed thunks' x86-64 machine code (`mov ecx, imm32`, `jmp
    // rel32`); the stub's `RawCall` displacements come from `offset_of!`.
    "crates/loader/src/thunks.rs",
];

/// The calls that encode or decode a value in bytes. A slice at a literal
/// offset on a line with one of them is a layout. `copy_from_slice` is not
/// one: on its own it copies any array.
const BYTE_CODECS: [&str; 9] = [
    "from_le_bytes",
    "from_be_bytes",
    "from_ne_bytes",
    "to_le_bytes",
    "to_be_bytes",
    "to_ne_bytes",
    "try_into",
    "read_from",
    "write_to",
];

/// Whether `name` is one of the repository's byte-buffer helpers, which
/// take a buffer and an offset (`u32_at(b, 8)`, `put32(buf, 12, v)`,
/// `rd16(t, p)`, `le32(b, o)`), or as a method or a closure over the
/// buffer, the offset alone (`self.w64(off)`, `u64_at(8)`). Each has a
/// width of 8, 16, 32 or 64: `{u,i}W_at`, `{u,i}Wat`, `le_{u,i}W`,
/// `be_{u,i}W`, `put_{u,i}W`, or `put`, `get`, `set`, `rd`, `wr`, `le`,
/// `be`, `r`, `w`, `p` then the width. Not here: `get_u32`/`set_u32`
/// (kernelbase's console and thread classes take a class), `ld32`/`st32`
/// (a typed pointer) and `u32le` (an appender, no offset).
fn byte_helper(name: &str) -> bool {
    let width = |s: &str| ["8", "16", "32", "64"].contains(&s);
    let signed = |s: &str| s.strip_prefix(['u', 'i']).is_some_and(width);
    if let Some(w) = name.strip_suffix("_at").or_else(|| name.strip_suffix("at"))
        && signed(w)
    {
        return true;
    }
    ["le_", "be_", "put_"].iter().any(|p| name.strip_prefix(p).is_some_and(signed))
        || ["put", "get", "set", "rd", "wr", "le", "be", "r", "w", "p"]
            .iter()
            .any(|p| name.strip_prefix(p).is_some_and(width))
}

/// Whether an expression adds an integer literal to an offset: `8`,
/// `8 + 8 * i`, `o + 4`, `len - 4`, `0x10`. A literal that scales or
/// divides (`2 * i`, `r + 4 * x`, `i / 64`) is a stride, and a digit in a
/// name (`u32`, `x1`) is not a literal.
fn literal_based(expr: &str) -> bool {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let scales = |c: Option<char>| matches!(c, Some('*' | '/' | '%' | '<' | '>'));
    expr.char_indices().any(|(i, c)| {
        if !c.is_ascii_digit() || expr[..i].ends_with(ident) {
            return false;
        }
        let end = expr[i..].find(|c: char| !ident(c)).map_or(expr.len(), |n| i + n);
        !scales(expr[..i].trim_end().chars().last()) && !scales(expr[end..].trim_start().chars().next())
    })
}

/// `code` with the text of its string literals blanked, so a `[` or a
/// digit in a message does not count.
fn without_strings(code: &str) -> String {
    let (mut out, mut in_str, mut escaped) = (String::with_capacity(code.len()), false, false);
    for c in code.chars() {
        out.push(if in_str && !(c == '"' && !escaped) { ' ' } else { c });
        if c == '"' && !escaped {
            in_str = !in_str;
        }
        escaped = in_str && c == '\\' && !escaped;
    }
    out
}

/// Whether a slice `[a..b]` (`b` without its `=`) starts at a literal
/// offset: `b[8..16]`, `h[8 + 8 * i..]`, `b[o + 4..o + 8]`, or with no
/// start, ends at one, `b[..4]`. Not a cursor and a width, `b[p..p + 4]`,
/// nor one head slot then a payload, `v[1..1 + args.len()]` (the call
/// vectors' selector, a count, a flags byte).
fn literal_slice(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim().trim_start_matches('='));
    if a.is_empty() {
        return literal_based(b);
    }
    let payload = !literal_based(b.strip_prefix("1 +").unwrap_or(b));
    literal_based(a) && !(a == "1" && payload)
}

/// D716 (D688 rule 13, for byte buffers): a layout spelled as byte
/// offsets. Line by line, it flags:
/// - a [`byte_helper`] call at a literal offset: `u32_at(b, 8)`,
///   `put32(buf, o + 12, v)`, `self.w64(4)`;
/// - on a line that encodes or decodes a value ([`BYTE_CODECS`] or a
///   helper call), a [`literal_slice`]: `b[8..16]`, `h[8 + 8 * i..]`,
///   `b[..4]`;
/// - with `from_*_bytes` on the line, an array whose first element is at
///   a literal index, `[b[2], b[3]]` (`[c[0], c[1]]` decodes a chunk).
///
/// Ordinary indexing passes: a line with no codec (`v[0]`, `args[2]`,
/// `s[1..]`, and `copy_from_slice` alone, which copies arrays of
/// pointers, colours or UTF-16 as often as bytes), elements after an
/// array's first (`[b[i], b[i + 1]]`), the bytes of a value
/// (`x.to_be_bytes()[2..]`), array literals and types (`[0u8; 4]`,
/// `&[1, 2]`), and digits in strings.
fn byte_offset(rel: &str, code: &str) -> Option<String> {
    if BYTE_OFFSET_HOMES.contains(&rel) {
        return None;
    }
    let code = without_strings(code);
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut helper_called = false;
    let mut rest = code.as_str();
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic() || c == '_') {
        let before = &code[..code.len() - rest.len() + i];
        let tail = &rest[i..];
        let len = tail.find(|c: char| !ident(c)).unwrap_or(tail.len());
        let (name, after) = tail.split_at(len);
        rest = after;
        let Some(args) = after.strip_prefix('(') else { continue };
        if before.ends_with(ident) || before.trim_end().ends_with("fn") || !byte_helper(name) {
            continue;
        }
        helper_called = true;
        let args = arguments(args);
        let offset = match (before.ends_with('.'), args.len()) {
            (true, _) => args.first(),
            (false, 1) => args.first().filter(|a| !a.trim_start().starts_with('&')),
            (false, _) => args.get(1),
        };
        if let Some(a) = offset.filter(|a| literal_based(a)) {
            return Some(format!("`{name}` at the byte offset `{}`; use a typed struct (D688 rule 13)", a.trim()));
        }
    }
    if !helper_called && !BYTE_CODECS.iter().any(|c| code.contains(c)) {
        return None;
    }
    let from_bytes = ["from_le_bytes", "from_be_bytes", "from_ne_bytes"].iter().any(|c| code.contains(c));
    // Index expressions: a `[` right after a name, `)` or `]`.
    for (i, c) in code.char_indices() {
        let head = &code[..i];
        if c != '[' || !head.ends_with(|p: char| ident(p) || p == ')' || p == ']') || head.ends_with("_bytes()") {
            continue;
        }
        let inner = arguments(&code[i + 1..]);
        let [inner] = inner.as_slice() else { continue };
        let hit = match inner.split_once("..") {
            Some((a, b)) => literal_slice(a, b),
            None => {
                let operand = |p: char| ident(p) || matches!(p, '.' | ':' | '&' | '*' | ' ');
                let opens = head.trim_end_matches(operand).ends_with('[');
                from_bytes && opens && inner.trim() != "0" && literal_based(inner)
            }
        };
        if hit {
            let name = &head[head.trim_end_matches(ident).len()..];
            return Some(format!(
                "`{name}[{}]` spells a layout as byte offsets; use a typed struct (D688 rule 13)",
                inner.trim()
            ));
        }
    }
    None
}

/// Keep PE parsing/module loading out of NT object and file semantics.
/// This is a layering rule, not a security boundary (D90).
const NT_LAYER_FORBIDDEN: [&str; 3] = ["loader", "pe", "goblin"];

/// Names in the `[dependencies]` table of a manifest (dev- and
/// build-dependencies are not part of the shipped NT layer).
fn dependencies(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_deps = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_deps = line == "[dependencies]";
            continue;
        }
        if in_deps && let Some(name) = line.split(['.', '=', ' ']).next().filter(|n| !n.is_empty()) {
            out.push(name.to_string());
        }
    }
    out
}

/// `check-nt-layer-deps`: walk the NT layer's host-crate dependency closure.
pub fn nt_layer_deps(root: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![("nt-layer".to_string(), "nt-layer".to_string())];
    while let Some((krate, via)) = stack.pop() {
        if !seen.insert(krate.clone()) {
            continue;
        }
        if NT_LAYER_FORBIDDEN.contains(&krate.as_str()) {
            errs.push(format!("nt-layer depends on {krate} (via {via})"));
            continue;
        }
        // Only workspace crates have manifests here; external crates other
        // than the forbidden ones are leaves for this check.
        let manifest = root.join("crates").join(&krate).join("Cargo.toml");
        let text = match util::read(&manifest) {
            Ok(text) => text,
            Err(e) => {
                if krate == "nt-layer" || manifest.exists() {
                    errs.push(e);
                }
                continue;
            }
        };
        for d in dependencies(&text) {
            stack.push((d.clone(), format!("{via} -> {d}")));
        }
    }
    errs
}

/// Crates the platform layer may not reach (plan §4: `cli -> runtime ->
/// platform -> sys`). `sys` is a leaf for this check: its own dependency on
/// the NT data crate is governed by `sys`'s rules, not by platform's.
const PLATFORM_FORBIDDEN: [&str; 11] =
    ["runtime", "nt-layer", "nt-abi", "nt-types", "gateway", "loader", "pe", "guest-mem", "rtl", "crt", "cli"];
const PLATFORM_LEAVES: [&str; 1] = ["sys"];

/// `check-platform-deps`: walk the platform crate's dependency closure.
pub fn platform_deps(root: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![("platform".to_string(), "platform".to_string())];
    while let Some((krate, via)) = stack.pop() {
        if !seen.insert(krate.clone()) {
            continue;
        }
        if PLATFORM_FORBIDDEN.contains(&krate.as_str()) {
            errs.push(format!("platform depends on {krate} (via {via})"));
            continue;
        }
        if krate != "platform" && PLATFORM_LEAVES.contains(&krate.as_str()) {
            continue;
        }
        let manifest = root.join("crates").join(&krate).join("Cargo.toml");
        let text = match util::read(&manifest) {
            Ok(text) => text,
            Err(e) => {
                if krate == "platform" || manifest.exists() {
                    errs.push(e);
                }
                continue;
            }
        };
        for d in dependencies(&text) {
            stack.push((d.clone(), format!("{via} -> {d}")));
        }
    }
    errs
}

/// The guest sources that may name a Rust `#[global_allocator]`: the real
/// ones, each for a crate that allocates by itself, and guest-common's
/// `heap.rs`, which defines the refusing one every other DLL that uses `alloc`
/// installs (D682 item 3).
const GLOBAL_ALLOCATORS: [&str; 5] = [
    // The RustCrypto crates' (D623).
    "guest-dlls/bcrypt/src/lib.rs",
    // zune-jpeg's; `global_allocation` keeps it to that (D1490).
    "guest-dlls/oleaut32/src/spare.rs",
    // zune-inflate's and crates/cab's (D1627).
    "guest-dlls/cabinet/src/lib.rs",
    "guest-dlls/setupapi/src/cabinet.rs",
    "guest-dlls/guest-common/src/heap.rs",
];

/// Guest DLL `unsafe` confinement (plan §2, principle 4, D14 as amended
/// by D682 item 4): unsafe blocks, unsafe fns, unsafe impls and extern
/// blocks are allowed only in `ptr.rs` and `imports.rs` of each DLL, and in
/// `rt.rs`, `intrinsics.rs`, `heap.rs`, `handles.rs` and `sync.rs` of
/// guest-common. Export attributes (`#[unsafe(no_mangle)]`, also when only
/// the 64-bit DLL has the export, and `#[unsafe(export_name = ..)]`) are
/// allowed anywhere. A
/// `#[global_allocator]` is allowed only in [`GLOBAL_ALLOCATORS`].
pub fn guest_unsafe(root: &Path) -> Vec<String> {
    const ALLOWED_FILES: [&str; 2] = ["ptr.rs", "imports.rs"];
    const ALLOWED_COMMON: [&str; 5] = ["rt.rs", "intrinsics.rs", "heap.rs", "handles.rs", "sync.rs"];
    let mut errs = Vec::new();
    for p in util::walk(&root.join("guest-dlls")) {
        if p.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let Ok(text) = util::read(&p) else { continue };
        if !GLOBAL_ALLOCATORS.iter().any(|a| p == root.join(a)) {
            for (i, line) in text.lines().enumerate() {
                if line.split("//").next().unwrap_or("").contains("global_allocator") {
                    errs.push(format!(
                        "{}:{}: `#[global_allocator]` outside the files that may have one",
                        p.display(),
                        i + 1
                    ));
                }
            }
        }
        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let in_common = p.components().any(|c| c.as_os_str() == "guest-common");
        if ALLOWED_FILES.contains(&fname) || (in_common && ALLOWED_COMMON.contains(&fname)) {
            continue;
        }
        for i in unsafe_lines(&text) {
            errs.push(format!("{}:{i}: `unsafe` outside ptr.rs/imports.rs", p.display()));
        }
    }
    errs
}

/// The lines of `text` (from 1) with an `unsafe` that is not one of the
/// attributes allowed anywhere: `no_mangle` and `export_name`, on their own
/// or for one target (`#[cfg_attr(.., unsafe(export_name = ..))]`, D1175,
/// which rustfmt may break after `unsafe(`).
fn unsafe_lines(text: &str) -> Vec<usize> {
    let code = |line: &str| line.split("//").next().unwrap_or("").to_string();
    let mut lines = text.lines().map(code).peekable();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(line) = lines.next() {
        i += 1;
        if line.trim() == "unsafe(" && lines.peek().is_some_and(|next| next.trim().starts_with("export_name = ")) {
            continue;
        }
        let stripped = line
            .replace("#[unsafe(no_mangle)]", "")
            .replace("#[cfg_attr(not(target_arch = \"x86\"), unsafe(no_mangle))]", "")
            .replace("unsafe(export_name = ", "");
        if stripped.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == "unsafe") {
            out.push(i);
        }
    }
    out
}

/// Each guest DLL's preferred base (`docs/abi.md`) and the DLLs it may
/// import from (the import direction of D103; vcruntime140 per D164). A
/// new guest DLL must be added here.
const GUEST_DLLS: [(&str, u64, &[&str]); 93] = [
    ("ntdll.dll", 0x3ff8_0000_0000, &[]),
    ("kernelbase.dll", 0x3ff8_0100_0000, &["ntdll.dll"]),
    ("kernel32.dll", 0x3ff8_0200_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("ucrtbase.dll", 0x3ff8_0300_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("vcruntime140.dll", 0x3ff8_0400_0000, &["ntdll.dll", "kernelbase.dll", "ucrtbase.dll"]),
    ("msvcrt.dll", 0x3ff8_0500_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("vcruntime140_1.dll", 0x3ff8_0600_0000, &["ntdll.dll", "ucrtbase.dll", "vcruntime140.dll"]),
    ("msvcp140.dll", 0x3ff8_0700_0000, &["ntdll.dll", "kernelbase.dll", "ucrtbase.dll", "vcruntime140.dll"]),
    ("user32.dll", 0x3ff8_0800_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("advapi32.dll", 0x3ff8_0900_0000, &["ntdll.dll", "kernelbase.dll", "bcryptprimitives.dll"]),
    ("combase.dll", 0x3ff8_0a00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("ole32.dll", 0x3ff8_0b00_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll", "user32.dll"]),
    ("oleaut32.dll", 0x3ff8_0c00_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll"]),
    ("shlwapi.dll", 0x3ff8_0d00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("shell32.dll", 0x3ff8_0e00_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll", "user32.dll"]),
    ("gdi32.dll", 0x3ff8_0f00_0000, &["ntdll.dll"]),
    ("shcore.dll", 0x3ff8_1000_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("comctl32.dll", 0x3ff8_1100_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll", "gdi32.dll"]),
    ("imm32.dll", 0x3ff8_1200_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll"]),
    ("uxtheme.dll", 0x3ff8_1300_0000, &["ntdll.dll", "user32.dll", "gdi32.dll"]),
    ("dwmapi.dll", 0x3ff8_1400_0000, &["ntdll.dll", "user32.dll"]),
    ("dbghelp.dll", 0x3ff8_1500_0000, &["ntdll.dll"]),
    ("xinput1_4.dll", 0x3ff8_1600_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("dinput8.dll", 0x3ff8_1700_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll"]),
    ("dinput.dll", 0x3ff8_1800_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll"]),
    ("mmdevapi.dll", 0x3ff8_1900_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll"]),
    ("winmm.dll", 0x3ff8_1a00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("xaudio2_9.dll", 0x3ff8_1b00_0000, &["ntdll.dll", "kernelbase.dll", "ucrtbase.dll"]),
    ("bcrypt.dll", 0x3ff8_1c00_0000, &["ntdll.dll"]),
    ("version.dll", 0x3ff8_1d00_0000, &["ntdll.dll"]),
    ("msimg32.dll", 0x3ff8_1e00_0000, &[]),
    ("sensapi.dll", 0x3ff8_1f00_0000, &[]),
    ("wininet.dll", 0x3ff8_2000_0000, &["ntdll.dll"]),
    ("userenv.dll", 0x3ff8_2100_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("bcryptprimitives.dll", 0x3ff8_2200_0000, &["ntdll.dll"]),
    ("crypt32.dll", 0x3ff8_2300_0000, &["ntdll.dll", "kernelbase.dll", "bcrypt.dll"]),
    ("wintrust.dll", 0x3ff8_2400_0000, &["ntdll.dll", "kernelbase.dll", "bcrypt.dll", "crypt32.dll"]),
    ("ws2_32.dll", 0x3ff8_2500_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("gdiplus.dll", 0x3ff8_2600_0000, &["ntdll.dll", "kernelbase.dll", "gdi32.dll", "user32.dll"]),
    ("winhttp.dll", 0x3ff8_2700_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("usp10.dll", 0x3ff8_2800_0000, &["ntdll.dll"]),
    (
        "comdlg32.dll",
        0x3ff8_2900_0000,
        &["ntdll.dll", "kernelbase.dll", "user32.dll", "gdi32.dll", "combase.dll", "shell32.dll", "winspool.drv"],
    ),
    ("winspool.drv", 0x3ff8_2a00_0000, &[]),
    // D948: the shader cache folder per GPU (environment, a directory).
    ("vulkan-1.dll", 0x3ff8_2b00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("setupapi.dll", 0x3ff8_2c00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("hid.dll", 0x3ff8_2d00_0000, &["ntdll.dll"]),
    ("xinput9_1_0.dll", 0x3ff8_2e00_0000, &["xinput1_4.dll"]),
    ("powrprof.dll", 0x3ff8_2f00_0000, &[]),
    ("avrt.dll", 0x3ff8_3000_0000, &["ntdll.dll"]),
    ("cfgmgr32.dll", 0x3ff8_3100_0000, &[]),
    ("secur32.dll", 0x3ff8_3200_0000, &[]),
    ("steamclient64.dll", 0x3ff8_3300_0000, &["ntdll.dll"]),
    ("wsock32.dll", 0x3ff8_3400_0000, &["ws2_32.dll"]),
    ("d3dcompiler_47.dll", 0x3ff8_3500_0000, &["ntdll.dll"]),
    // D963: the local RPC runtime (named pipes, threads, the process heap).
    ("rpcrt4.dll", 0x3ff8_3600_0000, &["ntdll.dll", "kernelbase.dll", "bcryptprimitives.dll"]),
    ("iphlpapi.dll", 0x3ff8_3700_0000, &["ntdll.dll"]),
    ("dsound.dll", 0x3ff8_3800_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("psapi.dll", 0x3ff8_3900_0000, &["kernelbase.dll"]),
    ("atiadlxx.dll", 0x3ff8_3a00_0000, &["ntdll.dll", "user32.dll"]),
    ("xinput1_3.dll", 0x3ff8_3c00_0000, &["xinput1_4.dll"]),
    ("xinput1_2.dll", 0x3ff8_3d00_0000, &["xinput1_4.dll"]),
    ("xinput1_1.dll", 0x3ff8_3e00_0000, &["xinput1_4.dll"]),
    ("amdxc64.dll", 0x3ff8_3f00_0000, &["ntdll.dll"]),
    ("wtsapi32.dll", 0x3ff8_4000_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll"]),
    ("uiautomationcore.dll", 0x3ff8_4100_0000, &["user32.dll"]),
    ("cryptsp.dll", 0x3ff8_4200_0000, &[]),
    ("imagehlp.dll", 0x3ff8_4300_0000, &["kernelbase.dll"]),
    ("msi.dll", 0x3ff8_4400_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("msvcp140_2.dll", 0x3ff8_4500_0000, &[]),
    ("ncrypt.dll", 0x3ff8_4600_0000, &[]),
    ("tbs.dll", 0x3ff8_4700_0000, &["ntdll.dll"]),
    ("ntdsapi.dll", 0x3ff8_4800_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("mfplat.dll", 0x3ff8_4900_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll"]),
    ("mfreadwrite.dll", 0x3ff8_4a00_0000, &["ntdll.dll", "kernelbase.dll", "mfplat.dll"]),
    ("shfolder.dll", 0x3ff8_4b00_0000, &["shell32.dll"]),
    ("mpr.dll", 0x3ff8_4c00_0000, &["ntdll.dll"]),
    ("riched20.dll", 0x3ff8_4d00_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll", "gdi32.dll"]),
    ("msftedit.dll", 0x3ff8_4e00_0000, &["kernelbase.dll", "user32.dll", "riched20.dll"]),
    ("msacm32.dll", 0x3ff8_5800_0000, &["ntdll.dll"]),
    ("faultrep.dll", 0x3ff8_5a00_0000, &[]),
    ("gameux.dll", 0x3ff8_5b00_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll"]),
    ("wmadmod.dll", 0x3ff8_5c00_0000, &["ntdll.dll", "mfplat.dll"]),
    ("mscoree.dll", 0x3ff8_5d00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("oleacc.dll", 0x3ff8_5e00_0000, &[]),
    ("cabinet.dll", 0x3ff8_5f00_0000, &["ntdll.dll"]),
    ("urlmon.dll", 0x3ff8_6000_0000, &["ntdll.dll", "kernelbase.dll", "wininet.dll"]),
    ("advpack.dll", 0x3ff8_6100_0000, &["ntdll.dll", "kernelbase.dll", "setupapi.dll"]),
    ("sfc.dll", 0x3ff8_6200_0000, &[]),
    ("fusion.dll", 0x3ff8_6300_0000, &["ntdll.dll", "kernelbase.dll"]),
    // D1637: 32-bit only.
    ("msvcr80.dll", 0x3ff8_6400_0000, &["ntdll.dll", "msvcrt.dll"]),
    ("msvcp80.dll", 0x3ff8_6500_0000, &["msvcrt.dll"]),
    ("pdh.dll", 0x3ff8_6600_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("mfmediaengine.dll", 0x3ff8_6700_0000, &["ntdll.dll", "kernelbase.dll", "mfplat.dll", "mfreadwrite.dll"]),
];

/// The argument bytes of mscoree.dll's functions (`mscoree.h` and `cor.h` of
/// the .NET Framework SDK), which llvm-mingw has no import library for.
const MSCOREE_ARGUMENTS: [(&str, u32); 8] = [
    ("CorExitProcess", 4),
    ("GetCORSystemDirectory", 12),
    ("GetCORVersion", 12),
    ("GetFileVersion", 16),
    ("GetRequestedRuntimeInfo", 44),
    ("LoadLibraryShim", 16),
    ("_CorDllMain", 12),
    ("_CorExeMain", 0),
];

/// The argument bytes of advpack.dll's functions (`advpub.h`) and fusion.dll's
/// (`fusion.h` of the .NET Framework SDK), which llvm-mingw has no import
/// libraries for either (D1630, D1634).
const SETUP_ARGUMENTS: [(&str, u32); 17] = [
    ("DelNode", 8),
    ("DelNodeA", 8),
    ("DelNodeW", 8),
    ("DelNodeRunDLL32", 16),
    ("DelNodeRunDLL32A", 16),
    ("DelNodeRunDLL32W", 16),
    ("IsNTAdmin", 8),
    ("LaunchINFSection", 16),
    ("LaunchINFSectionA", 16),
    ("LaunchINFSectionW", 16),
    ("RunSetupCommand", 32),
    ("RunSetupCommandA", 32),
    ("RunSetupCommandW", 32),
    ("CreateAssemblyCache", 8),
    ("CreateAssemblyEnum", 20),
    ("CreateAssemblyNameObject", 16),
    ("GetCachePath", 12),
];

/// The first four bytes of ntdll's system call stubs, `mov r10, rcx` and
/// the opcode of `mov eax, imm32`, in Windows' encoding (D1029).
const STUB_HEAD: [u8; 4] = [0x4C, 0x8B, 0xD1, 0xB8];
/// The `jmp rel32` opcode at +0x08 of a stub.
const STUB_JMP: u8 = 0xE9;
/// A stub's bytes from +0x0D to +0x20 (guest-build's `STUB_TAIL`, D1029): a
/// 5-byte `nop`, `syscall; ret`, `int 0x2E; ret`, an 8-byte `nop`.
const STUB_TAIL: [u8; 19] =
    [0x0F, 0x1F, 0x44, 0x00, 0x00, 0x0F, 0x05, 0xC3, 0xCD, 0x2E, 0xC3, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00];

/// ntdll's system call stubs in the built DLL (D1029): see [`stub_errors`].
fn syscall_stub_errors(pe: &goblin::pe::PE, bytes: &[u8], def: &defs::DefFile) -> Vec<String> {
    let rva_of = |name: &str| pe.exports.iter().find(|x| x.name == Some(name)).map(|x| x.rva as u32);
    let read = |rva: u32| -> Option<&[u8]> {
        let s = pe.sections.iter().find(|s| {
            rva >= s.virtual_address
                && u64::from(rva) + 32 <= u64::from(s.virtual_address) + u64::from(s.size_of_raw_data)
        })?;
        let at = (s.pointer_to_raw_data + (rva - s.virtual_address)) as usize;
        bytes.get(at..at + 32)
    };
    let zw: Vec<(String, Option<u32>, Option<u32>)> = def
        .exports
        .iter()
        .filter(|e| e.name.starts_with("Zw") && e.forward.is_none())
        .map(|e| (e.name.clone(), rva_of(&e.name), e.internal.as_deref().and_then(rva_of)))
        .collect();
    stub_errors(&zw, read)
}

/// The rules of D1029 over ntdll's `Zw*` exports, each given as its name,
/// its RVA and the RVA of the `Nt*` name it aliases: both names at one
/// address; in address order, stub `n` 32-byte aligned and 32 bytes after
/// stub `n - 1`, beginning `mov r10, rcx; mov eax, n` with a `jmp rel32` at
/// +0x08 and [`STUB_TAIL`] after it.
fn stub_errors<'a>(zw: &[(String, Option<u32>, Option<u32>)], read: impl Fn(u32) -> Option<&'a [u8]>) -> Vec<String> {
    let mut errs = Vec::new();
    let mut order: Vec<(u32, &str)> = Vec::new();
    for (name, rva, nt) in zw {
        match (rva, nt) {
            (Some(r), Some(n)) if r == n => order.push((*r, name)),
            _ => errs.push(format!("ntdll.dll's {name} and its Nt* name are not one stub (D1029)")),
        }
    }
    order.sort_unstable();
    for (n, &(rva, name)) in order.iter().enumerate() {
        let Some(b) = read(rva) else {
            errs.push(format!("ntdll.dll's {name} is not in a section's data"));
            continue;
        };
        let number = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        let shape = b[..4] == STUB_HEAD && b[8] == STUB_JMP && b[13..] == STUB_TAIL;
        if rva % 32 != 0 || rva != order[0].0 + 32 * n as u32 || !shape || number != n as u32 {
            errs.push(format!(
                "ntdll.dll's {name} is not system call stub {n} (D1029): RVA {rva:#x}, number {number:#x}, bytes {b:02X?}"
            ));
        }
    }
    errs
}

/// After `guest-dlls` is built: each DLL imports only from the DLLs
/// [`GUEST_DLLS`] allows it (ntdll from none), has its preferred base,
/// and its exports equal its `exports.def` exactly, with each forwarder
/// of the `.def` a forwarder to the same target in the binary. Also the
/// split build's rule (D976): no `alloc` feature outside the cng group.
/// ntdll's system call stubs have D1029's shape ([`stub_errors`]).
pub fn guest_binaries(root: &Path) -> Result<Vec<String>> {
    let sys32 = root.join("target/guest/system32");
    let mut errs = Vec::new();
    let mut defs_by_dll = std::collections::BTreeMap::new();
    for p in util::walk(&root.join("guest-dlls")) {
        if p.file_name().is_some_and(|n| n == "exports.def") {
            let d = defs::parse(&util::read(&p)?);
            if let Some(lib) = d.library.clone() {
                defs_by_dll.insert(lib, d);
            }
        }
    }
    let ours: BTreeSet<String> = defs_by_dll.keys().cloned().collect();
    if ours.is_empty() {
        return Err("no guest-dlls/*/exports.def found".into());
    }
    // A 32-bit DLL without a 64-bit one is `wow64_binaries`' alone (D1637).
    let wow64_only = |dll: &String| crate::guest::WOW64_ONLY.iter().any(|l| defs::dll_name(l) == *dll);
    for (dll, def) in defs_by_dll.iter().filter(|(dll, _)| !wow64_only(dll)) {
        let path = sys32.join(dll);
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("{}: {e} (run `cargo xtask guest-dlls` first)", path.display()))?;
        let pe = goblin::pe::PE::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let Some(&(_, base, allowed)) = GUEST_DLLS.iter().find(|(name, _, _)| name == dll) else {
            errs.push(format!("{dll} has no preferred base or import direction in xtask's GUEST_DLLS"));
            continue;
        };
        if pe.image_base != base {
            errs.push(format!("{dll} has image base {:#x}, not {base:#x} (docs/abi.md)", pe.image_base));
        }
        for imp in &pe.imports {
            let idll = defs::dll_name(imp.dll);
            if dll == "ntdll.dll" {
                errs.push(format!("ntdll.dll imports {}!{} (ntdll must import nothing)", idll, imp.name));
            } else if !ours.contains(&idll) {
                errs.push(format!("{dll} imports {idll}!{} which is not one of our DLLs", imp.name));
            } else if !allowed.contains(&idll.as_str()) {
                errs.push(format!("{dll} imports {idll}!{}, outside its import direction {allowed:?}", imp.name));
            }
        }
        for e in def.exports.iter().filter(|e| e.forward.is_some()) {
            let want = e.forward.as_deref().unwrap_or("");
            let got = pe.exports.iter().find(|x| x.name == Some(e.name.as_str())).and_then(|x| x.reexport.as_ref());
            let got = match got {
                Some(goblin::pe::export::Reexport::DLLName { export, lib }) => format!("{lib}.{export}"),
                Some(goblin::pe::export::Reexport::DLLOrdinal { ordinal, lib }) => format!("{lib}.#{ordinal}"),
                None => String::new(),
            };
            if !got.eq_ignore_ascii_case(want) {
                errs.push(format!("{dll} exports {} forwarded to {got:?}, but its exports.def says {want}", e.name));
            }
        }
        errs.extend(ordinal_errors(dll, def, &pe));
        let built: BTreeSet<String> = pe.exports.iter().filter_map(|e| e.name.map(String::from)).collect();
        let declared: BTreeSet<String> = def.exports.iter().filter(|e| !e.noname).map(|e| e.name.clone()).collect();
        for extra in built.difference(&declared) {
            errs.push(format!("{dll} exports {extra}, which is not in its exports.def"));
        }
        for missing in declared.difference(&built) {
            errs.push(format!("{dll} does not export {missing}, but its exports.def lists it"));
        }
        if dll == "ntdll.dll" {
            errs.extend(syscall_stub_errors(&pe, &bytes, def));
        }
    }
    errs.extend(absent_dlls(&sys32, &ours));
    errs.extend(self_imports_in(root)?);
    errs.extend(crate::guest::alloc_outside_group(root)?);
    errs.extend(wow64_binaries(root, &defs_by_dll)?);
    Ok(errs)
}

/// The address `pe` exports at `ordinal`; `None` for a hole or a forwarder.
fn ordinal_rva(pe: &goblin::pe::PE, ordinal: u32) -> Option<u32> {
    let ed = pe.export_data.as_ref()?;
    let i = ordinal.checked_sub(ed.export_directory_table.ordinal_base)?;
    match ed.export_address_table.get(i as usize) {
        Some(goblin::pe::export::ExportAddressTableEntry::ExportRVA(r)) if *r != 0 => Some(*r),
        _ => None,
    }
}

/// An explicit ordinal (`Name @N`, oleaut32's, D321) must be the ordinal the
/// binary exports the name at. An ordinal-only export (`Name @N NONAME`,
/// xinput1_4's, D453) must be at its ordinal without a name, and every
/// nameless entry of the binary must be one of those. A name a 32-bit binary
/// lacks is [`wow64_binaries`]' to judge.
fn ordinal_errors(dll: &str, def: &defs::DefFile, pe: &goblin::pe::PE) -> Vec<String> {
    let mut errs = Vec::new();
    let Some(ed) = &pe.export_data else { return errs };
    let base = ed.export_directory_table.ordinal_base;
    let entry = |ordinal| ordinal_rva(pe, ordinal);
    for e in def.exports.iter().filter(|e| e.forward.is_none()) {
        let Some(want) = e.ordinal else { continue };
        let rva = pe.exports.iter().find(|x| x.name == Some(e.name.as_str())).map(|x| x.rva as u32);
        if e.noname {
            if rva.is_some() || entry(want).is_none() {
                errs.push(format!("{dll} does not export ordinal {want} without a name, as its exports.def says"));
            }
        } else if (rva.is_none() && pe.is_64) || (rva.is_some() && rva != entry(want)) {
            errs.push(format!("{dll} does not export {} at ordinal {want}, as its exports.def says", e.name));
        }
    }
    let named: BTreeSet<usize> = ed.export_ordinal_table.iter().map(|&i| usize::from(i)).collect();
    for (i, _) in ed.export_address_table.iter().enumerate() {
        let ordinal = base + i as u32;
        if named.contains(&i) || entry(ordinal).is_none() {
            continue;
        }
        if !def.exports.iter().any(|e| e.noname && e.ordinal == Some(ordinal)) {
            errs.push(format!("{dll} exports ordinal {ordinal} without a name, which its exports.def lacks"));
        }
    }
    errs
}

/// A guest DLL's 32-bit preferred base, from its x86-64 one: slot k of the
/// x86-64 bases (16 MiB apart from ntdll's) is the 4 MiB slot k from
/// 0x7000_0000 upward while it stays below 0x7FC0_0000, then downward from
/// 0x6FC0_0000 (D1129; guest-build's `x86_image_base` is the same rule).
pub(crate) fn x86_image_base(x64: u64) -> u64 {
    let k = (x64 - 0x3ff8_0000_0000) / 0x100_0000;
    if k < 63 { 0x7000_0000 + k * 0x40_0000 } else { 0x7000_0000 - (k - 62) * 0x40_0000 }
}

/// Exports whose llvm-mingw i686 import-library decoration is not their
/// prototype's, as (DLL, name, argument bytes, `None` for cdecl): the export
/// keeps its prototype.
/// - `RtlProcessFlsData(FlsData, Flags)` gained its `Flags` in Windows 8;
///   only minwine's kernelbase calls it (D1131).
/// - Windows' own ntdll (run r1, D1400) has a second argument to
///   `LdrInitShimEngineDynamic` and `RtlQueryCriticalSectionOwner`, and a
///   fifth to `LdrAddLoadAsDataTable`.
/// - `CreateFX` has four arguments and is cdecl (libxaudio2_8.a and
///   libxapofx1_5.a have `_CreateFX`); libxaudio2_9.a's `@0` is a
///   placeholder (D1185).
const SDK_STALE_DECORATIONS: &[(&str, &str, Option<u32>)] = &[
    ("ntdll", "LdrAddLoadAsDataTable", Some(20)),
    ("ntdll", "LdrInitShimEngineDynamic", Some(8)),
    ("ntdll", "RtlProcessFlsData", Some(8)),
    ("ntdll", "RtlQueryCriticalSectionOwner", Some(8)),
    ("xaudio2_9", "CreateFX", None),
];

/// After `guest-dlls` is built, each DLL of `target/guest/syswow64/`
/// (D1126, D1129):
/// - is a PE32 image at [`x86_image_base`] of its [`GUEST_DLLS`] base and
///   imports only along that DLL's import direction;
/// - exports a subset of its `exports.def` (the modules not yet ported are
///   left out, D1127), with the `.def`'s forwarders, and every name of its
///   `exports32.def`, if it has one (D1136);
/// - gives each export of its own the stdcall decoration (`_Name@N`) that
///   llvm-mingw's i686 import library has for it, so a 32-bit caller
///   built against the SDK pops the same argument bytes the export does;
/// - imports each function of another guest DLL with the argument bytes
///   that DLL's export pops (D1143): an `imports!` line with a `u64` where
///   the export takes a pointer would shift the arguments and the stack;
/// - for a DLL of C++ names, exports all of its `exports.x86.tsv`, which is
///   what its `exports.def` gives now, each function popping the bytes the
///   name states ([`cxx_pop_errors`], D1175).
///
/// It prints how many `.def` names each DLL still lacks.
///
/// [`SDK_STALE_DECORATIONS`] lists the exports whose import-library entry is
/// not their prototype's.
fn wow64_binaries(root: &Path, defs_by_dll: &std::collections::BTreeMap<String, defs::DefFile>) -> Result<Vec<String>> {
    let dir = crate::guest::syswow64(&root.join(crate::guest::SYSTEM32));
    let cc = std::env::var("MINGW_CC").unwrap_or_else(|_| "x86_64-w64-mingw32-clang".into());
    let libs = crate::guest::toolchain_bin(&cc)?.join("../i686-w64-mingw32/lib");
    let mut errs = Vec::new();
    let mut stack = StackBytes::default();
    for lib in crate::guest::WOW64_DLLS {
        let dll = wow64_name(root, lib);
        // Its `exports.def` and GUEST_DLLS have the 64-bit DLL's name (D1180).
        let own = crate::guest::installed_name(&root.join("guest-dlls"), Path::new(&format!("{lib}.dll")));
        let own = own.to_string_lossy();
        let Some(def) = defs_by_dll.get(&*own) else {
            errs.push(format!("syswow64: {dll} has no exports.def"));
            continue;
        };
        let path = dir.join(&dll);
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("{}: {e} (run `cargo xtask guest-dlls` first)", path.display()))?;
        let pe = goblin::pe::PE::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        if pe.is_64 {
            errs.push(format!("syswow64: {dll} is not a PE32 image"));
            continue;
        }
        let Some(&(_, base, allowed)) = GUEST_DLLS.iter().find(|(name, _, _)| *name == own) else {
            errs.push(format!("syswow64: {dll} is not in xtask's GUEST_DLLS"));
            continue;
        };
        let want = x86_image_base(base);
        if pe.image_base != want {
            errs.push(format!("syswow64: {dll} has image base {:#x}, not {want:#x} (D1129)", pe.image_base));
        }
        for imp in &pe.imports {
            let idll = defs::dll_name(imp.dll);
            if !allowed.contains(&idll.as_str()) {
                errs.push(format!(
                    "syswow64: {dll} imports {idll}!{}, outside its import direction {allowed:?}",
                    imp.name
                ));
            }
        }
        // C++ names have an x86 form (D1175).
        let cxx = if crate::cxxnames::DLLS.contains(&lib) { crate::cxxnames::table(root, lib)? } else { Vec::new() };
        let mut declared: BTreeSet<&str> = def
            .exports
            .iter()
            .filter(|e| !e.noname)
            .map(|e| cxx.iter().find(|c| c.x64 == e.name).map_or(e.name.as_str(), |c| c.x86.as_str()))
            .collect();
        let built: BTreeSet<&str> = pe.exports.iter().filter_map(|e| e.name).collect();
        // Names only the 32-bit DLL has (D1136); it has them all.
        let own32 =
            std::fs::read_to_string(root.join("guest-dlls").join(lib).join("exports32.def")).unwrap_or_default();
        for line in own32.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(';')) {
            // `Name = ntdll.Name`: a forwarder (D1150).
            let name = line.split('=').next().unwrap_or(line).trim();
            if !built.contains(name) {
                errs.push(format!("syswow64: {dll} does not export {name}, but its exports32.def lists it"));
            }
            if !declared.insert(name) {
                errs.push(format!("{dll}: {name} is in both exports.def and exports32.def"));
            }
        }
        for extra in built.difference(&declared) {
            errs.push(format!("syswow64: {dll} exports {extra}, which is not in its exports.def"));
        }
        for e in def.exports.iter().filter(|e| e.forward.is_some()) {
            let Some(x) = pe.exports.iter().find(|x| x.name == Some(e.name.as_str())) else { continue };
            let got = match &x.reexport {
                Some(goblin::pe::export::Reexport::DLLName { export, lib }) => format!("{lib}.{export}"),
                Some(goblin::pe::export::Reexport::DLLOrdinal { ordinal, lib }) => format!("{lib}.#{ordinal}"),
                None => String::new(),
            };
            if !got.eq_ignore_ascii_case(e.forward.as_deref().unwrap_or("")) {
                errs.push(format!("syswow64: {dll} exports {} forwarded to {got:?}, unlike its exports.def", e.name));
            }
        }
        for imp in &pe.imports {
            let idll = defs::dll_name(imp.dll);
            if !crate::guest::WOW64_DLLS.iter().any(|l| wow64_name(root, l) == idll) {
                errs.push(format!("syswow64: {dll} imports {idll}!{}, which has no 32-bit build", imp.name));
                continue;
            }
            let target = std::fs::read(dir.join(&idll)).unwrap_or_default();
            let exported = goblin::pe::PE::parse(&target)
                .map(|t| match imp.name.strip_prefix("ORDINAL ").and_then(|n| n.parse().ok()) {
                    Some(n) => ordinal_rva(&t, n).is_some(),
                    None => t.exports.iter().any(|e| e.name == Some(imp.name.as_ref())),
                })
                .unwrap_or(false);
            if !exported {
                errs.push(format!(
                    "syswow64: {dll} imports {idll}!{}, which the 32-bit {idll} does not export",
                    imp.name
                ));
            }
        }
        errs.extend(ordinal_errors(&dll, def, &pe).into_iter().map(|e| format!("syswow64: {e}")));
        println!("syswow64: {dll} exports {} of the {} names of its exports.def", built.len(), declared.len());
        // Some have no import library of their own in llvm-mingw: kernelbase's
        // exports are kernel32's names with kernel32's decorations, and
        // combase's are ole32's and the Windows Runtime's. RichEdit's one
        // function and the two of gameux and wmadmod are given here, and vulkan-1's
        // come from the pinned registry (`vk-gen`'s 32-bit thunks, D1165).
        let sdk_libs: &[&str] = match lib {
            "kernelbase" => &["kernel32"],
            "combase" => &["ole32", "runtimeobject"],
            "riched20" | "msftedit" | "vulkan-1" | "gameux" | "wmadmod" | "mscoree" | "advpack" | "fusion"
            | "mfmediaengine" => &[],
            // C++ names and __cdecl functions: nothing decorated.
            "msvcp140" | "msvcp140_2" | "msvcr80" | "msvcp80" | "steamclient64" => &[],
            _ => &[lib],
        };
        let mut sdk = std::collections::BTreeMap::new();
        if lib == "steamclient64" {
            sdk.extend(def.exports.iter().map(|e| (e.name.clone(), None)));
        } else if sdk_libs.is_empty() {
            // A window procedure's four arguments.
            sdk.insert("RichEditANSIWndProc".to_string(), Some(16));
            // A COM server's two (D1209, D1602).
            sdk.insert("DllCanUnloadNow".to_string(), Some(0));
            sdk.insert("DllGetClassObject".to_string(), Some(12));
            // The .NET Framework's (D1621).
            sdk.extend(MSCOREE_ARGUMENTS.map(|(name, bytes)| (name.to_string(), Some(bytes))));
            sdk.extend(SETUP_ARGUMENTS.map(|(name, bytes)| (name.to_string(), Some(bytes))));
        }
        for l in sdk_libs {
            let path = libs.join(format!("lib{l}.a"));
            sdk.extend(stdcall_imports(&std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?));
        }
        let ours = coff_decorations(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        if ours.by_name.is_empty() {
            errs.push(format!("syswow64: {dll} has no COFF symbol table to check its stdcall decorations"));
            continue;
        }
        errs.extend(cxx_pop_errors(&dll, &cxx, &pe, &bytes, &ours.starts));
        for imp in &pe.imports {
            // The thunk (`jmp [__imp__Name@N]`) has the import's decoration.
            if let Some(Some(n)) = ours.by_name.get(imp.name.as_ref()) {
                stack.imports.push((dll.clone(), defs::dll_name(imp.dll), imp.name.to_string(), *n));
            }
        }
        for x in &pe.exports {
            if let (Some(name), Some(goblin::pe::export::Reexport::DLLName { export, lib })) = (x.name, &x.reexport) {
                let to = (defs::dll_name(lib), export.to_string());
                stack.forwards.insert((dll.clone(), name.to_string()), to);
            }
        }
        for x in pe.exports.iter().filter(|x| x.reexport.is_none()) {
            let Some(name) = x.name else { continue };
            // An import entry (`jmp [__imp__Name]`, D860) pops nothing
            // itself: the export it reaches is checked in its own DLL.
            let code = code_at(&pe, &bytes, x.rva as u32);
            if code.starts_with(&[0xff, 0x25]) {
                // Unless the DLL has the function too: then the linker took
                // another DLL's of that name for the export.
                if ours.functions.get(name).is_some_and(|&at| !code_at(&pe, &bytes, at).starts_with(&[0xff, 0x25])) {
                    errs.push(format!(
                        "syswow64: {dll} exports {name} as an import of that name, not its own function: export it as `{name} = own_{name}`, an `own_entry!` (D1143)"
                    ));
                }
                continue;
            }
            // An `own_entry!` label is a `jmp` to the Rust function that has
            // the decoration.
            let entry = match code {
                [0xe9, a, b, c, d, ..] => {
                    let to = (x.rva as u32).wrapping_add(5).wrapping_add(u32::from_le_bytes([*a, *b, *c, *d]));
                    ours.by_rva.get(&to)
                }
                _ => None,
            };
            // An alias export (`ZwX = NtX`) has no symbol of its own: the
            // symbol at its address decides.
            let got = entry.or_else(|| ours.by_name.get(name)).or_else(|| ours.by_rva.get(&(x.rva as u32)));
            if let Some(Some(n)) = got {
                stack.exports.insert((dll.clone(), name.to_string()), *n);
            }
            let (Some(want), Some(got)) = (sdk.get(name), got) else { continue };
            let stale = SDK_STALE_DECORATIONS.iter().any(|&(l, n, bytes)| l == lib && n == name && *got == bytes);
            if want != got && !stale {
                let show = |n: &Option<u32>| n.map_or_else(|| format!("_{name}"), |n| format!("_{name}@{n}"));
                errs.push(format!(
                    "syswow64: {dll} exports {name} as {}, but the SDK's import library has {} (D1127)",
                    show(got),
                    show(want)
                ));
            }
        }
    }
    errs.extend(stack.errors());
    Ok(errs)
}

/// The argument bytes the 32-bit guest DLLs' imports of each other push and
/// their exports pop.
#[derive(Default)]
struct StackBytes {
    /// (DLL, name) to the bytes its export pops.
    exports: std::collections::BTreeMap<(String, String), u32>,
    /// (DLL, name) to where its forwarder goes.
    forwards: std::collections::BTreeMap<(String, String), (String, String)>,
    /// (importing DLL, DLL, name, bytes).
    imports: Vec<(String, String, String, u32)>,
}

impl StackBytes {
    /// The imports whose bytes are not their export's, through forwarders.
    fn errors(&self) -> Vec<String> {
        let mut errs = Vec::new();
        for (dll, from, name, pushed) in &self.imports {
            let mut at = (from.clone(), name.clone());
            // More hops than there are DLLs would be a loop.
            for _ in 0..8 {
                let Some(next) = self.forwards.get(&at) else { break };
                at = next.clone();
            }
            if let Some(popped) = self.exports.get(&at)
                && popped != pushed
            {
                errs.push(format!(
                    "syswow64: {dll} imports {from}!{name} with {pushed} argument bytes, but it pops {popped}: use Ptr or \
                     SPtr for a pointer or a handle (D1143)"
                ));
            }
        }
        errs
    }
}

/// The C++ exports of a 32-bit DLL that it lacks, or whose code does not
/// return as the name says (D1175): a member pops its arguments, and a free
/// or static function leaves them to its caller. `starts` are the addresses
/// of the DLL's symbols, which end each function's code.
fn cxx_pop_errors(
    dll: &str,
    cxx: &[crate::cxxnames::Export],
    pe: &goblin::pe::PE,
    bytes: &[u8],
    starts: &BTreeSet<u32>,
) -> Vec<String> {
    use crate::cxxnames::Kind;
    let mut errs = Vec::new();
    let body = |rva: u32| {
        let code = code_at(pe, bytes, rva);
        let end = starts.range(rva + 1..).next().map_or(code.len(), |&next| (next - rva) as usize);
        &code[..end.min(code.len())]
    };
    for c in cxx {
        let Some(x) = pe.exports.iter().find(|x| x.name == Some(c.x86.as_str())) else {
            errs.push(format!("syswow64: {dll} does not export {}, the x86 name of {} (D1175)", c.x86, c.x64));
            continue;
        };
        let ok = match c.kind {
            Kind::Data => true,
            Kind::Thiscall => {
                let code = body(x.rva as u32);
                returns_popping(code, c.bytes()) || leaves_by_a_jump(code)
            }
            Kind::Cdecl => c.bytes() == 0 || !returns_popping(body(x.rva as u32), c.bytes()),
        };
        if !ok {
            let what = if c.kind == Kind::Cdecl { "pops" } else { "does not pop" };
            errs.push(format!("syswow64: {dll}'s {} {what} its {} argument bytes (D1175)", c.x86, c.bytes()));
        }
    }
    errs
}

/// Whether an i686 function's code has the return that pops `n` bytes:
/// `ret n`, or `ret` for none.
fn returns_popping(code: &[u8], n: u32) -> bool {
    match n {
        0 => code.contains(&0xC3),
        n => code.windows(3).any(|w| w[0] == 0xC2 && u32::from(u16::from_le_bytes([w[1], w[2]])) == n),
    }
}

/// Whether an i686 function drops its frame and jumps to another one before any
/// return: `pop ebp`, then `jmp reg` or `jmp rel32`. A release build ends a
/// member that only calls another function with the same arguments this way, and
/// that function pops them.
fn leaves_by_a_jump(code: &[u8]) -> bool {
    let jump = code.windows(3).position(|w| w[0] == 0x5D && (w[1] == 0xE9 || w[1] == 0xFF && w[2] & 0xF8 == 0xE0));
    jump.is_some_and(|at| !code[..at].iter().any(|b| matches!(b, 0xC2 | 0xC3)))
}

/// The bytes of `pe` (from `bytes`) from `rva` to the end of its section.
fn code_at<'a>(pe: &goblin::pe::PE, bytes: &'a [u8], rva: u32) -> &'a [u8] {
    pe.sections
        .iter()
        .find(|s| rva >= s.virtual_address && rva - s.virtual_address < s.size_of_raw_data)
        .and_then(|s| bytes.get((s.pointer_to_raw_data + rva - s.virtual_address) as usize..))
        .unwrap_or(&[])
}

/// The imports of an i686 import library (`ar` archive of short import
/// objects): each `__imp__Name@N` gives `Name -> Some(N)`, each
/// `__imp__Name` without a decoration `Name -> None`.
fn stdcall_imports(archive: &[u8]) -> std::collections::BTreeMap<String, Option<u32>> {
    let mut out = std::collections::BTreeMap::new();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let pat = b"__imp__";
    let mut i = 0;
    while let Some(off) = archive[i..].windows(pat.len()).position(|w| w == pat) {
        let start = i + off + pat.len();
        let mut end = start;
        while end < archive.len() && ident(archive[end]) {
            end += 1;
        }
        let name = String::from_utf8_lossy(&archive[start..end]).into_owned();
        let mut n = None;
        if archive.get(end) == Some(&b'@') {
            let digits: String =
                archive[end + 1..].iter().take_while(|c| c.is_ascii_digit()).map(|&c| c as char).collect();
            n = digits.parse().ok();
        }
        if !name.is_empty() {
            out.entry(name).or_insert(n);
        }
        i = end.max(start);
    }
    out
}

/// The external defined symbols of an i686 image's COFF symbol table.
#[derive(Default)]
struct Decorations {
    /// `Name -> Some(N)` for `_Name@N`, `Name -> None` for `_Name`.
    by_name: std::collections::BTreeMap<String, Option<u32>>,
    /// The decoration of the symbols at each address, a decorated one first.
    by_rva: std::collections::BTreeMap<u32, Option<u32>>,
    /// The address of each external `_Name@N`.
    functions: std::collections::BTreeMap<String, u32>,
    /// The address of every symbol, whatever its name.
    starts: BTreeSet<u32>,
}

/// The [`Decorations`] of an i686 image; empty without a symbol table.
fn coff_decorations(bytes: &[u8]) -> std::result::Result<Decorations, String> {
    let pe = goblin::pe::PE::parse(bytes).map_err(|e| e.to_string())?;
    let coff = &pe.header.coff_header;
    let mut out = Decorations::default();
    let (Some(symbols), Some(strings)) =
        (coff.symbols(bytes).map_err(|e| e.to_string())?, coff.strings(bytes).map_err(|e| e.to_string())?)
    else {
        return Ok(out);
    };
    for (_, inline, sym) in symbols.iter() {
        // A static symbol counts by address only: the function an
        // `own_entry!` label jumps to need not be external.
        let external = sym.storage_class == goblin::pe::symbol::IMAGE_SYM_CLASS_EXTERNAL;
        if !(external || sym.storage_class == goblin::pe::symbol::IMAGE_SYM_CLASS_STATIC) || sym.section_number <= 0 {
            continue;
        }
        let name = match inline {
            Some(n) => n,
            None => match sym.name(&strings) {
                Ok(n) => n,
                Err(_) => continue,
            },
        };
        let Some(section) = pe.sections.get(sym.section_number as usize - 1) else { continue };
        let rva = section.virtual_address.wrapping_add(sym.value);
        out.starts.insert(rva);
        let Some(rest) = name.strip_prefix('_') else { continue };
        match rest.split_once('@') {
            Some((n, d)) => {
                if let Ok(d) = d.parse() {
                    if external {
                        out.by_name.insert(n.to_string(), Some(d));
                        out.functions.insert(n.to_string(), rva);
                    }
                    out.by_rva.insert(rva, Some(d));
                }
            }
            None if external => {
                out.by_name.entry(rest.to_string()).or_insert(None);
                out.by_rva.entry(rva).or_insert(None);
            }
            None => {}
        }
    }
    Ok(out)
}

/// D738: a guest DLL must not export, as an entry of its own, a name that
/// one of its `imports!` blocks also imports. The linker binds the import's
/// symbol to the DLL's own label before the import library, so the wrapper
/// would call the export, which calls the wrapper (oleaut32's error-info
/// entries until Task 46 step 2). `own_entry!`'s import form (`Name =
/// prefix_Name`) is the way to export a name the DLL also imports.
fn self_imports_in(root: &Path) -> Result<Vec<String>> {
    let mut errs = Vec::new();
    for def_path in util::walk(&root.join("guest-dlls")) {
        if def_path.file_name().is_none_or(|n| n != "exports.def") {
            continue;
        }
        let Some(dir) = def_path.parent() else { continue };
        let mut sources = Vec::new();
        for p in util::walk(&dir.join("src")) {
            if p.extension().is_some_and(|e| e == "rs") {
                sources.push(util::read(&p)?);
            }
        }
        let dll = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        for name in self_imports(&util::read(&def_path)?, &sources) {
            errs.push(format!(
                "{dll} exports {name} as its own entry and also imports {name}: the import would bind to the export \
                 and recurse (use `own_entry!`'s import form, D738)"
            ));
        }
    }
    Ok(errs)
}

/// The names `def` exports as the DLL's own entries (a line without `=`)
/// that an `imports!` block in `sources` also declares.
fn self_imports(def: &str, sources: &[String]) -> Vec<String> {
    let mut own = BTreeSet::new();
    let mut in_exports = false;
    for raw in def.lines() {
        let line = raw.split(';').next().unwrap_or("").trim();
        let first = line.split_whitespace().next().unwrap_or("");
        match first {
            "" => continue,
            "EXPORTS" => {
                in_exports = true;
                continue;
            }
            "LIBRARY" | "NAME" => {
                in_exports = false;
                continue;
            }
            _ => {}
        }
        if in_exports && !line.contains('=') {
            own.insert(first.to_string());
        }
    }
    let mut imported = BTreeSet::new();
    for src in sources {
        let mut in_block = false;
        for line in src.lines() {
            let t = line.trim();
            if t.contains("imports! {") && !t.starts_with("//") {
                in_block = true;
                continue;
            }
            if in_block && t.starts_with('}') {
                in_block = false;
                continue;
            }
            if in_block && let Some(rest) = t.strip_prefix("fn ") {
                let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                imported.insert(name);
            }
        }
    }
    own.intersection(&imported).cloned().collect()
}

/// D735: each absent DLL is in System32 exactly as `pe::absent_dll_image`
/// makes it, and none is also one of our DLLs. One whose name left the list
/// is an error (D1087).
fn absent_dlls(sys32: &Path, ours: &BTreeSet<String>) -> Vec<String> {
    let mut errs = Vec::new();
    for name in loader::thunks::absent_dlls() {
        if ours.contains(name) {
            errs.push(format!("{name} is in docs/absent-dlls.txt but is one of our guest DLLs"));
            continue;
        }
        let path = sys32.join(name);
        match std::fs::read(&path) {
            Ok(b) if b == pe::absent_dll_image(name) => {}
            Ok(_) => errs.push(format!("{} is not the absent DLL image of {name} (D735)", path.display())),
            Err(e) => errs.push(format!("{}: {e} (run `cargo xtask guest-dlls` first)", path.display())),
        }
    }
    match crate::guest::stale_absent_dlls(sys32) {
        Ok(stale) => errs.extend(stale.iter().map(|name| {
            format!("{name} is an absent DLL's file but not in docs/absent-dlls.txt (run `cargo xtask guest-dlls`)")
        })),
        Err(e) => errs.push(e),
    }
    errs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x86_bases_are_four_mib_slots_from_0x7000_0000() {
        assert_eq!(x86_image_base(0x3ff8_0000_0000), 0x7000_0000);
        assert_eq!(x86_image_base(0x3ff8_0200_0000), 0x7080_0000);
        assert_eq!(x86_image_base(0x3ff8_3e00_0000), 0x7f80_0000);
        assert_eq!(x86_image_base(0x3ff8_3f00_0000), 0x6fc0_0000);
        let bases: BTreeSet<u64> = GUEST_DLLS.iter().map(|d| x86_image_base(d.1)).collect();
        assert_eq!(bases.len(), GUEST_DLLS.len(), "two DLLs share a 32-bit base");
        assert!(bases.iter().all(|b| b % 0x40_0000 == 0 && *b + 0x40_0000 <= 0x7fc0_0000));
    }

    #[test]
    fn only_the_export_attributes_are_unsafe_anywhere() {
        let allowed = "#[unsafe(no_mangle)]\n\
            #[unsafe(export_name = \"?f@@YAXXZ\")]\n\
            #[cfg_attr(not(target_arch = \"x86\"), unsafe(export_name = \"?f@@YAXXZ\"))]\n\
            #[cfg_attr(\n    not(target_arch = \"x86\"),\n    unsafe(\n        export_name = \"?f@@YAXXZ\"\n    )\n)]\n\
            // unsafe in a comment\n";
        assert_eq!(unsafe_lines(allowed), [0; 0]);
        assert_eq!(
            unsafe_lines("a();\nunsafe { b() }\nunsafe(\n    link_section = \"x\"\n)\nunsafe fn c() {}\n"),
            [2, 3, 6]
        );
    }

    #[test]
    fn a_member_returns_popping_its_arguments() {
        // `mov eax, [esp + 4]; ret 12`, and the same with `ret`.
        let member = [0x8B, 0x44, 0x24, 0x04, 0xC2, 0x0C, 0x00];
        let free = [0x8B, 0x44, 0x24, 0x04, 0xC3];
        assert!(returns_popping(&member, 12) && !returns_popping(&member, 8) && !returns_popping(&member, 0));
        assert!(returns_popping(&free, 0) && !returns_popping(&free, 12));
        assert!(!leaves_by_a_jump(&member) && !leaves_by_a_jump(&free));
    }

    #[test]
    fn a_member_may_leave_its_arguments_to_the_function_it_jumps_to() {
        // `push ebp; mov ebp, esp; mov eax, [ecx]; pop ebp; jmp eax`, and with
        // `jmp rel32`.
        assert!(leaves_by_a_jump(&[0x55, 0x89, 0xE5, 0x8B, 0x01, 0x5D, 0xFF, 0xE0]));
        assert!(leaves_by_a_jump(&[0x55, 0x89, 0xE5, 0x5D, 0xE9, 0x10, 0, 0, 0]));
        // `pop ebp; ret 4`, then a jump that is not reached that way.
        assert!(!leaves_by_a_jump(&[0x55, 0x89, 0xE5, 0x5D, 0xC2, 0x04, 0, 0x5D, 0xFF, 0xE0]));
        // `pop ebp; call eax`.
        assert!(!leaves_by_a_jump(&[0x55, 0x89, 0xE5, 0x5D, 0xFF, 0xD0]));
    }

    #[test]
    fn stdcall_imports_read_decorated_and_plain_names() {
        let lib = b"!<arch>\n..__imp__WriteFile@20\0_WriteFile@20\0__imp__sprintf\0__imp__ExitProcess@4\0";
        let m = stdcall_imports(lib);
        assert_eq!(m.get("WriteFile"), Some(&Some(20)));
        assert_eq!(m.get("ExitProcess"), Some(&Some(4)));
        assert_eq!(m.get("sprintf"), Some(&None));
        assert_eq!(m.len(), 3);
    }

    #[test]
    fn an_import_pushes_the_bytes_its_export_pops() {
        let id = |d: &str, n: &str| (d.to_string(), n.to_string());
        let mut s = StackBytes::default();
        s.exports.insert(id("kernelbase.dll", "CloseHandle"), 4);
        s.exports.insert(id("bcryptprimitives.dll", "ProcessPrng"), 8);
        s.forwards.insert(id("kernel32.dll", "CloseHandle"), id("kernelbase.dll", "CloseHandle"));
        let import = |from: &str, name: &str, n| ("a.dll".to_string(), from.to_string(), name.to_string(), n);
        s.imports.push(import("kernel32.dll", "CloseHandle", 4));
        s.imports.push(import("bcryptprimitives.dll", "ProcessPrng", 8));
        assert_eq!(s.errors(), Vec::<String>::new());
        s.imports.push(import("kernel32.dll", "CloseHandle", 8));
        s.imports.push(import("bcryptprimitives.dll", "ProcessPrng", 16));
        let errs = s.errors();
        assert_eq!(errs.len(), 2);
        assert!(errs[1].contains("ProcessPrng with 16 argument bytes, but it pops 8"), "{}", errs[1]);
    }
    use std::path::PathBuf;

    #[test]
    fn an_own_export_named_like_an_import_is_found() {
        let def = "LIBRARY o.dll\nEXPORTS\nGetErrorInfo @200\nSetErrorInfo = o_SetErrorInfo @201\nFwd = k.Fwd\nOther ; GetX\n";
        let src = "guest_common::imports! { \"minwine_c\", raw_c;\n    fn GetErrorInfo(r: u32, o: u64) -> u32;\n    fn SetErrorInfo(r: u32, i: u64) -> u32;\n}\nfn Other() {}\n";
        assert_eq!(self_imports(def, &[src.to_string()]), vec!["GetErrorInfo".to_string()]);
        // The import form and forwarders are not own entries; a function
        // outside an imports! block is not an import.
        let src = "guest_common::imports! { \"minwine_c\", raw_c;\n    fn SetErrorInfo(r: u32, i: u64) -> u32;\n    fn Fwd() -> u32;\n}\n";
        assert!(self_imports(def, &[src.to_string()]).is_empty());
    }

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Self {
            let path = util::root().join("target/nt-layer-deps-tests").join(format!("{}-{name}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn manifest(&self, name: &str, text: &str) {
            util::write(&self.0.join("crates").join(name).join("Cargo.toml"), text).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    /// `GUEST_DLLS` and the preferred-base table of `docs/abi.md` agree.
    #[test]
    fn guest_dll_bases_match_the_abi_document() {
        let abi = util::read(&util::root().join("docs/abi.md")).unwrap();
        let section = abi.split("## Guest DLL preferred bases").nth(1).unwrap().split("\n## ").next().unwrap();
        let mut documented = Vec::new();
        for line in section.lines().filter(|l| l.starts_with("| ") && (l.contains(".dll") || l.contains(".drv"))) {
            let mut cells = line.split('|').map(str::trim).filter(|c| !c.is_empty());
            let dll = cells.next().unwrap().split_whitespace().next().unwrap().to_string();
            let base = cells.next().unwrap().trim_matches('`').trim_start_matches("0x").replace('_', "");
            documented.push((dll, u64::from_str_radix(&base, 16).unwrap()));
        }
        let ours: Vec<(String, u64)> = GUEST_DLLS.iter().map(|(d, b, _)| ((*d).to_string(), *b)).collect();
        assert_eq!(documented, ours);
    }

    /// A `#[global_allocator]` passes only in the files that may have one.
    #[test]
    fn guest_global_allocator_only_in_its_dlls() {
        let f = Fixture::new("allocator");
        let put = |rel: &str, text: &str| util::write(&f.0.join(rel), text).unwrap();
        for file in GLOBAL_ALLOCATORS {
            put(file, "#[global_allocator]\nstatic HEAP: ptr::Heap = ptr::Heap;\n");
        }
        put("guest-dlls/bcrypt/src/ptr.rs", "// not a #[global_allocator]\n");
        assert_eq!(guest_unsafe(&f.0), Vec::<String>::new());
        put("guest-dlls/ntdll/src/ptr.rs", "#[global_allocator]\n");
        let path = f.0.join("guest-dlls/ntdll/src/ptr.rs");
        assert_eq!(
            guest_unsafe(&f.0),
            vec![format!("{}:1: `#[global_allocator]` outside the files that may have one", path.display())]
        );
    }

    /// guest-common's `heap.rs` may define the refusing global allocator
    /// (D682 item 3), and its `heap.rs`, `handles.rs` and `sync.rs` may
    /// hold `unsafe` (item 4); a DLL's file of the same name may not.
    #[test]
    fn guest_common_heap_handles_and_sync_may_hold_unsafe() {
        let f = Fixture::new("common");
        let put = |rel: &str, text: &str| util::write(&f.0.join(rel), text).unwrap();
        for name in ["heap.rs", "handles.rs", "sync.rs"] {
            put(&format!("guest-dlls/guest-common/src/{name}"), "unsafe impl Send for X {}\n#[global_allocator]\n");
        }
        let errs = guest_unsafe(&f.0);
        assert_eq!(errs.len(), 2, "{errs:?}");
        assert!(errs.iter().all(|e| e.contains("global_allocator") && !e.contains("heap.rs")), "{errs:?}");
        put("guest-dlls/ntdll/src/heap.rs", "unsafe fn f() {}\n");
        assert_eq!(guest_unsafe(&f.0).len(), 3);
    }

    #[test]
    fn path_rule_rejects_only_paths_that_leave_the_crate() {
        assert!(path_outside_crate("x", "#[path = \"../../../crates/pe/src/resource_file.rs\"]").is_some());
        assert!(path_outside_crate("x", "#[path = \"..\\\\other\\\\eh.rs\"]").is_some());
        assert_eq!(path_outside_crate("x", "#[path = \"audio_tests.rs\"]"), None);
        assert_eq!(path_outside_crate("x", "#[path = \"math_reference/bessel.rs\"]"), None);
        assert_eq!(path_outside_crate("x", "mod tests;"), None);
    }

    #[test]
    fn raw_allocation_rule_finds_calls_outside_their_homes() {
        let dll = "guest-dlls/user32/src/edit.rs";
        assert!(raw_allocation(dll, "    k::RtlAllocateHeap(heap(), 0, n)").is_some());
        assert!(raw_allocation(dll, "let p = imports::HeapAlloc(h, 0, 8);").is_some());
        assert!(raw_allocation(dll, "SysAllocStringLen(p, n)").is_some());
        assert!(raw_allocation(dll, "if x { GlobalFree(m) } else { 0 }").is_some());
        // Not a call, a definition, another name, or a home.
        assert_eq!(raw_allocation(dll, "pub extern \"system\" fn HeapAlloc(h: u64) -> u64 {"), None);
        assert_eq!(raw_allocation(dll, "fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;"), None);
        assert_eq!(raw_allocation(dll, "MyHeapAlloc(1)"), None);
        assert_eq!(raw_allocation(dll, "let f = HeapAlloc;"), None);
        assert_eq!(raw_allocation(dll, "HeapAllocEx(1)"), None);
        assert_eq!(raw_allocation("guest-dlls/user32/src/imports.rs", "RtlAllocateHeap(a, b, c)"), None);
        assert_eq!(raw_allocation("guest-dlls/guest-common/src/heap.rs", "RtlAllocateHeap(a, b, c)"), None);
        assert_eq!(raw_allocation("crates/rtl/src/lib.rs", "RtlAllocateHeap(a, b, c)"), None);
    }

    #[test]
    fn computed_address_rule_finds_accessors_on_computed_addresses() {
        let dll = "guest-dlls/user32/src/edit.rs";
        let host = "crates/runtime/src/geometry.rs";
        assert!(computed_address(dll, "let v = read_u32(p + 8);").is_some());
        assert!(computed_address(dll, "    ptr::write_u64(base + OFF_X, v);").is_some());
        assert!(computed_address(dll, "store_u32(x.wrapping_add(4), 1)").is_some());
        assert!(computed_address(dll, "ptr::read_u64(p - 16) != align").is_some());
        assert!(computed_address(dll, "write_u16(dst + 2 * n as u64, 0)").is_some());
        assert!(computed_address(dll, "fetch_add_u32(this + REFS, 1)").is_some());
        assert!(computed_address(dll, "ptr::write_u32(lp, ptr::read_u32(a.at(i) + B_ID));").is_some());
        assert!(computed_address(dll, "if read_u32(at) == 0 && load_u64(at + 8) == 0 {").is_some());
        assert!(computed_address(host, "let mm = self.mem.read_u64(addr + 0x10)?;").is_some());
        assert!(computed_address(host, "mem.read_u64(p.checked_add(8).ok_or(E)?)").is_some());
        // crt and rtl pass the memory first to their free accessors.
        assert!(computed_address("crates/crt/src/cxxeh/fh3.rs", "read_u32(m, at + 12)?").is_some());
        assert!(computed_address("crates/rtl/src/except.rs", "write_u32(env, dc + d::SCOPE, i + 1)?;").is_some());
        assert!(computed_address("crates/rtl/src/heap.rs", "m.write_u64(seg + 8, size);").is_some());
    }

    #[test]
    fn computed_address_rule_passes_other_calls() {
        let dll = "guest-dlls/user32/src/edit.rs";
        // Definitions, plain addresses, value arithmetic, slices.
        assert_eq!(computed_address(dll, "pub fn read_u32(addr: u64) -> u32 {"), None);
        assert_eq!(computed_address(dll, "fn write_u64(&self, addr: u64, v: u64) {"), None);
        assert_eq!(computed_address(dll, "let v = read_u32(p);"), None);
        assert_eq!(computed_address(dll, "write_u32(addr, a + b);"), None);
        assert_eq!(computed_address(dll, "ptr::write_u64(count_at, count + 1);"), None);
        assert_eq!(computed_address(dll, "let v = read_u32(&b[o + 4..o + 8]);"), None);
        assert_eq!(computed_address(dll, "read_u32(field(c, OFF + 4))"), None);
        assert_eq!(computed_address(dll, "read_u64(-8i64 as u64)"), None);
        // Not an accessor, not a call, another name.
        assert_eq!(computed_address(dll, "teb_read_u32(off + 8)"), None);
        assert_eq!(computed_address(dll, "h.write_u64s(at + 8, &v)"), None);
        assert_eq!(computed_address(dll, "read_file(p + 8)"), None);
        assert_eq!(computed_address(dll, "let f = read_u32; f(p + 8)"), None);
        // Rule 10's ordered stores take their offsets from a struct.
        assert_eq!(computed_address(dll, "store_u32(at + offset_of!(KSystemTime, high2), h)"), None);
        // The accessors' homes, and crt's address in second place.
        assert_eq!(computed_address("guest-dlls/guest-common/src/ptr.rs", "read_u8(addr + n)"), None);
        assert_eq!(computed_address("crates/guest-mem/tests/direct.rs", "m.read_u64(addr + 1)"), None);
        assert_eq!(computed_address("crates/crt/src/cxxeh/fh3.rs", "read_u32(m, at)? + 1"), None);
    }

    #[test]
    fn global_allocation_rule_finds_what_names_no_allocator() {
        let hit = |code| global_allocation("guest-dlls/oleaut32/src/font.rs", code).is_some();
        for code in [
            "let v = vec![0; 4];",
            "let s = alloc::format!(\"{n}\");",
            "let v: Vec<u8> = s.iter().copied().collect();",
            "let v = s.iter().collect::<Vec<_>>();",
            "let v = Vec::<(u8, u16)>::new();",
            "Vec::new()",
            "Vec::with_capacity(n)",
            "fn f() -> Box<dyn Fn(u32, u32) -> u32> {",
            "Box::new(state)",
            "use alloc::string::String;",
            "let s: String = x;",
            "alloc::rc::Rc::new(1)",
            "let v = s.to_vec();",
        ] {
            assert!(hit(code), "{code}");
        }
        for code in [
            "pub type Vector<T> = Vec<T, ProcessHeap>;",
            "let mut v = Vec::new_in(HEAP);",
            "Vec::<(u32, Shared<Listener>), ProcessHeap>::new_in(HEAP)",
            "let v = Vector::new_in(HEAP);",
            "Box<dyn Fn(u32) -> u32, ProcessHeap>",
            "use alloc::vec::Vec;",
            "s.push(\"vec![] format! String\");",
            "fn to_vec(&self) -> Vector<u16> {",
            "Kind::String => 8,",
            "print_format(x)",
            "let used = std::vec![false; n];",
        ] {
            assert!(!hit(code), "{code}");
        }
        assert!(global_allocation("crates/automation/src/image.rs", "vec![0]").is_some());
        assert_eq!(global_allocation(GLOBAL_ALLOCATION_HOME, "vec![0]"), None);
        assert_eq!(global_allocation("guest-dlls/bcrypt/src/asym.rs", "vec![0]"), None);
    }

    /// A warning rule is an error in the files of its deny list only.
    #[test]
    fn warning_rule_is_an_error_in_its_deny_list() {
        let f = Fixture::new("deny-in");
        let put = |rel: &str, text: &str| util::write(&f.0.join(rel), text).unwrap();
        put("guest-dlls/user32/src/a.rs", "read_u32(p + 8);\n");
        put("guest-dlls/user32/src/b.rs", "// read_u32(p + 8)\nread_u32(p);\nwrite_u64(q + 16, 0);\n");
        put("crates/runtime/src/c.rs", "mem.read_u32(p + 8)?;\n");
        let rule = |deny_in: &'static [&'static str]| {
            [SourceRule {
                name: "computed-address",
                deny: false,
                deny_in,
                tests: true,
                marker: false,
                check: computed_address,
            }]
        };
        assert!(source_findings(&f.0, &rule(&[]), false).is_empty());
        let errs = source_findings(&f.0, &rule(&["guest-dlls/user32/src/b.rs"]), false);
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].starts_with("guest-dlls/user32/src/b.rs:3: `write_u64`"), "{errs:?}");
        // Every rule denies everywhere; byte-offset since its last layout
        // went (D716, D721), and only byte-offset takes line markers.
        assert!(SOURCE_RULES.iter().all(|r| r.deny_in.is_empty() && r.deny && r.marker == (r.name == "byte-offset")));
    }

    #[test]
    fn byte_offset_rule_finds_layouts_spelled_as_byte_offsets() {
        let f = "crates/nt-abi/src/registry.rs";
        let hit = |code: &str| assert!(byte_offset(f, code).is_some(), "{code}");
        // Slices at a literal or literal-based offset, with a codec.
        hit("let p = |i: usize| u64::from_le_bytes(h[8 + 8 * i..16 + 8 * i].try_into().expect(\"8\"));");
        hit("    wc[4..8].copy_from_slice(&(style | 0x4000).to_le_bytes());");
        hit("let v = u32::from_le_bytes(data[..4].try_into().expect(\"4\"));");
        hit("let mask = u32::from_le_bytes(acl[at + 4..at + 8].try_into().expect(\"4\"));");
        hit("out[4 + 4 * slot..8 + 4 * slot].copy_from_slice(&at.to_le_bytes());");
        hit("let lo = u64::from_le_bytes(buf[0x10..0x18].try_into()?);");
        hit("(16 * rounds).write_to(&mut out[528..]);");
        hit("let h = Header::read_from(&b[16..])?;");
        hit("let len = u32::from_le_bytes(rest[0..4].try_into().expect(\"4\")) as usize;");
        // An array whose first element is at a literal index.
        hit("let control = u16::from_le_bytes([sd[2], sd[3]]);");
        hit("let size = u16::from_le_bytes([acl[at + 2], acl[at + 3]]) as usize;");
        hit("let raw = u32::from_le_bytes([state.0[28], state.0[29], state.0[30], state.0[31]]);");
        // The byte helpers at a literal offset, free, method or closure.
        hit("let n = u16at(b, dir + 12)? as usize + u16at(b, dir + 14)? as usize;");
        hit("put32(&mut file, 0x3C, PE_AT);");
        hit("    wr16(out, cur_type + 12, n);");
        hit("let (mask, count) = (le_u32(&handle, 0), le_u32(&handle, 4));");
        hit("self.region.u32_at(fs::ALERTS + fs::ALERT_STRIDE * i as u64 + 4)");
        hit("Self { nr: u32_at(0), argc: u32_at(4), args }");
        hit("if be32(body, 0)? > MAX_SIDE {");
    }

    #[test]
    fn byte_offset_rule_passes_ordinary_indexing() {
        let f = "crates/nt-abi/src/registry.rs";
        let pass = |code: &str| assert_eq!(byte_offset(f, code), None, "{code}");
        // No codec on the line: lists, strings, paths, arguments, copies.
        pass("let first = v[0];");
        pass("let name = &s[1..];");
        pass("let p = Path::new(&arg[2..]);");
        pass("call(op::MENU, &v[..1 + args.len()])");
        pass("fns[3..3 + rest.len()].copy_from_slice(rest);");
        pass("d[..32].copy_from_slice(&st[..32]);");
        // An integer conversion of an element is not a byte decoding.
        pass("let n: u32 = args[2].try_into()?;");
        // A cursor and a width, a stride, one head slot then a payload.
        pass("let v = u32::from_le_bytes(b[p..p + 4].try_into().ok()?);");
        pass("let v = f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().expect(\"4\"));");
        pass("d[e..e + 8].copy_from_slice(&pid.to_le_bytes());");
        pass("out[1..=n.len()].copy_from_slice(&x.to_le_bytes());");
        pass("let w = self.w64(base + 8 * (i as usize / 64));");
        // Elements after an array's first, a chunk, the bytes of a value.
        pass("*u = u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);");
        pass(".map(|c| u16::from_le_bytes([c[0], c[1]]))");
        pass("b.extend_from_slice(&authority.to_be_bytes()[2..]);");
        // Array literals and types, strings.
        pass("let mut b = [0u8; 16]; b.copy_from_slice(&x.to_le_bytes());");
        pass("let a: [u8; 4] = v.try_into()?;");
        pass("f(&[1, 2, 3]).try_into()");
        pass("assert_eq!(x.try_into(), Ok(\"b[8..12]\"));");
        // Helpers: definitions, other offsets, other shapes.
        pass("fn u32_at(b: &[u8], o: usize) -> u32 {");
        pass("let v = u32_at(b, at)?;");
        pass("put32(buf, o, 12);");
        pass("let x = le_u32(&b[o..]);");
        pass("let mode = get_u32(h, 5, 0)?;");
        pass("st32(p, 5);");
        pass("u32le(&mut o, 4);");
        // The homes.
        assert_eq!(byte_offset("crates/registry/src/regf.rs", "u16at(b, dir + 12)?"), None);
        assert_eq!(byte_offset("crates/nt-types/src/abi/plain.rs", "v.write_to(&mut out[8..])"), None);
    }

    #[test]
    fn byte_helper_names_have_a_width_and_a_shape() {
        for name in
            ["u32_at", "i64_at", "u16at", "le_u32", "be_i16", "put_u64", "put32", "get64", "rd16", "wr32", "le32"]
        {
            assert!(byte_helper(name), "{name}");
        }
        for name in ["u32_atx", "get_u32", "set_u32", "ld32", "st32", "u32le", "put", "utf16", "read_u32", "w128"] {
            assert!(!byte_helper(name), "{name}");
        }
    }

    #[test]
    fn literal_offsets_add_a_literal() {
        for e in ["8", "0x3C", "8 + 8 * i", "o + 4", "len - 4", "a + 2 * i + 1"] {
            assert!(literal_based(e), "{e}");
        }
        for e in ["o", "2 * i", "r + 4 * x", "i / 64", "x << 3", "u32::MAX", "size_of::<u64>()", "OFF + n"] {
            assert!(!literal_based(e), "{e}");
        }
    }

    /// Test files and inline `#[cfg(test)]` modules are test code; a
    /// `#[cfg(test)] mod x;` names another file and is not.
    #[test]
    fn test_code_starts_at_a_test_file_or_an_inline_test_module() {
        let text = "fn a() {}\n#[cfg(test)]\nfn helper() {}\n#[cfg(test)]\n#[allow(x)]\nmod tests {\n}\n";
        assert_eq!(test_code_from("crates/x/src/a.rs", text), 3);
        assert_eq!(test_code_from("crates/x/src/a.rs", "fn a() {}\n#[cfg(test)] mod tests {\n}\n"), 1);
        assert_eq!(
            test_code_from("crates/x/src/a.rs", "#[cfg(test)]\n#[path = \"a_tests.rs\"]\nmod tests;\n"),
            usize::MAX
        );
        assert_eq!(test_code_from("crates/x/src/a.rs", "#[cfg(test)]\npub(crate) mod tests {"), 0);
        for rel in
            ["crates/x/src/tests.rs", "crates/x/src/a_tests.rs", "crates/x/tests/t.rs", "crates/x/src/tests/m.rs"]
        {
            assert_eq!(test_code_from(rel, "fn a() {}"), 0, "{rel}");
        }
        assert_eq!(test_code_from("crates/x/src/contests.rs", "fn a() {}"), usize::MAX);
    }

    /// A rule that skips test code reports only the lines before it.
    #[test]
    fn a_rule_without_tests_skips_test_files_and_modules() {
        let f = Fixture::new("tests-skipped");
        let put = |rel: &str, text: &str| util::write(&f.0.join(rel), text).unwrap();
        let line = "let v = u32_at(b, 8);\n";
        put("crates/x/src/a.rs", &format!("{line}#[cfg(test)]\nmod tests {{\n{line}}}\n"));
        put("crates/x/src/a_tests.rs", line);
        put("crates/x/tests/t.rs", line);
        let rule = |tests| SourceRule {
            name: "byte-offset",
            deny: true,
            deny_in: &[],
            tests,
            marker: true,
            check: byte_offset,
        };
        let errs = source_findings(&f.0, &[rule(false)], false);
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].starts_with("crates/x/src/a.rs:1: `u32_at`"), "{errs:?}");
        assert_eq!(source_findings(&f.0, &[rule(true)], false).len(), 4);
    }

    /// A line marker silences its own line's finding and no other; one
    /// with no reason silences nothing; one on a line with no finding is
    /// itself a finding; a rule without markers ignores them (D721).
    #[test]
    fn a_line_marker_with_a_reason_silences_exactly_its_own_line() {
        let f = Fixture::new("line-marker");
        let put = |rel: &str, text: &str| util::write(&f.0.join(rel), text).unwrap();
        let line = "let v = u32_at(b, 8);";
        put(
            "crates/x/src/a.rs",
            &format!(
                "{line} // byte-offset: a codec\n{line}\n{line} // byte-offset:\n{line} // byte-offset:  \n\
                 {line} // byte-offsets: a codec\n{line} // a codec, byte-offset: no\n\
                 let v = 8; // byte-offset: nothing here\n{line} /// byte-offset: a doc comment\n"
            ),
        );
        let rule = |marker| SourceRule {
            name: "byte-offset",
            deny: true,
            deny_in: &[],
            tests: false,
            marker,
            check: byte_offset,
        };
        let errs = source_findings(&f.0, &[rule(true)], false);
        let lines: Vec<_> = errs.iter().map(|e| e.split(':').nth(1).unwrap()).collect();
        assert_eq!(lines, ["2", "3", "4", "5", "6", "7", "8"], "{errs:?}");
        assert!(errs[5].contains("no finding"), "{errs:?}");
        assert!(errs.iter().enumerate().all(|(i, e)| (i == 5) != e.contains("`u32_at`")), "{errs:?}");
        let lines: Vec<_> = source_findings(&f.0, &[rule(false)], false)
            .iter()
            .map(|e| e.split(':').nth(1).unwrap().to_string())
            .collect();
        assert_eq!(lines, ["1", "2", "3", "4", "5", "6", "8"]);
        assert_eq!(marker("byte-offset", " byte-offset: a codec"), Some(true));
        assert_eq!(marker("byte-offset", " byte-offset:"), Some(false));
        assert_eq!(marker("byte-offset", " Data3's version nibble"), None);
    }

    #[test]
    fn nt_layer_dependency_check_requires_its_root_manifest() {
        let f = Fixture::new("missing");
        assert_eq!(nt_layer_deps(&f.0).len(), 1);
    }

    #[test]
    fn nt_layer_dependency_check_rejects_each_forbidden_crate() {
        let f = Fixture::new("direct");
        for name in NT_LAYER_FORBIDDEN {
            f.manifest("nt-layer", &format!("[dependencies]\n{name}.workspace = true\n"));
            assert_eq!(nt_layer_deps(&f.0), vec![format!("nt-layer depends on {name} (via nt-layer -> {name})")]);
        }
    }

    #[test]
    fn nt_layer_dependency_check_walks_transitive_dependencies() {
        let f = Fixture::new("transitive");
        f.manifest("nt-layer", "[dependencies]\nnt-abi.workspace = true\n");
        f.manifest("nt-abi", "[dependencies]\npe.workspace = true\n");
        assert_eq!(nt_layer_deps(&f.0), vec!["nt-layer depends on pe (via nt-layer -> nt-abi -> pe)"]);
    }

    #[test]
    fn nt_layer_dependency_check_handles_cycles_and_external_leaves() {
        let f = Fixture::new("cycle");
        f.manifest("nt-layer", "[dependencies]\nnt-abi.workspace = true\nexternal = \"1\"\n");
        f.manifest("nt-abi", "[dependencies]\nnt-layer.workspace = true\n");
        assert!(nt_layer_deps(&f.0).is_empty());
    }

    #[test]
    fn nt_layer_dependency_check_ignores_nonproduction_dependencies() {
        let f = Fixture::new("dev");
        f.manifest(
            "nt-layer",
            "[dev-dependencies]\nloader.workspace = true\n[build-dependencies]\npe.workspace = true\n",
        );
        assert!(nt_layer_deps(&f.0).is_empty());
    }

    /// A stub of D1029's shape with number `n`.
    fn stub(n: u32) -> Vec<u8> {
        let mut b = STUB_HEAD.to_vec();
        b.extend(n.to_le_bytes());
        b.extend([STUB_JMP, 0x12, 0x34, 0x56, 0x78]);
        b.extend(STUB_TAIL);
        b
    }

    #[test]
    fn syscall_stubs_are_numbered_by_address_and_shaped_as_windows() {
        let image: Vec<Vec<u8>> = vec![stub(0), stub(1), stub(2)];
        let read = |rva: u32| image.get(((rva - 0x1000) / 32) as usize).map(Vec::as_slice);
        let zw = |name: &str, rva: u32| (name.to_string(), Some(rva), Some(rva));
        // As exports.def lists them: by name, not by address.
        let good = [zw("ZwA", 0x1040), zw("ZwB", 0x1000), zw("ZwC", 0x1020)];
        assert!(stub_errors(&good, read).is_empty(), "{:?}", stub_errors(&good, read));

        let split = [zw("ZwA", 0x1000), ("ZwB".to_string(), Some(0x1020), Some(0x5000)), zw("ZwC", 0x1040)];
        let errs = stub_errors(&split, read);
        assert_eq!(errs.len(), 2, "{errs:?}");
        assert!(errs[0].contains("ZwB and its Nt* name"), "{errs:?}");
        assert!(errs[1].contains("ZwC is not system call stub 1"), "{errs:?}");

        let mut bad: Vec<Vec<u8>> = vec![stub(0), stub(7), stub(2)];
        bad[2][8] = 0xEB;
        let read_bad = |rva: u32| bad.get(((rva - 0x1000) / 32) as usize).map(Vec::as_slice);
        let errs = stub_errors(&good, read_bad);
        assert_eq!(errs.len(), 2, "{errs:?}");
        assert!(errs[0].contains("ZwC is not system call stub 1") && errs[0].contains("number 0x7"), "{errs:?}");
        assert!(errs[1].contains("ZwA is not system call stub 2"), "{errs:?}");
    }
}
