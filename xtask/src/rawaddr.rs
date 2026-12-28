//! D1407: a guest DLL whose types are done gains no raw address without a
//! written reason. `check-lints` counts, in each DLL that [`LIST`] names, the
//! places where a number becomes a pointer and those where a pointer is a
//! number, and compares them with the counts recorded there.

use std::collections::BTreeMap;
use std::path::Path;

use crate::checks::{marker, test_code_from};
use crate::util::{self, Result};

/// The recorded counts: one `<dll> <pointers made> <raw addresses>` line each.
pub const LIST: &str = "xtask/raw-addresses.txt";

/// The allow marker: `// raw-address: <reason>` at the end of a line takes the
/// line out of the count.
const MARKER: &str = "raw-address";

/// What one DLL, or one line, holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Count {
    /// A pointer made from a number: `GuestPtr::new(…)`, `GuestFn::new(…)` or
    /// an alias's (`CachePtr::new(…)`).
    made: usize,
    /// A pointer as a number: the types `Ptr` and `SPtr`, `.addr()`, and
    /// `wide(…)`, which turns a `Ptr` into a `u64`.
    raw: usize,
}

impl std::ops::AddAssign for Count {
    fn add_assign(&mut self, o: Count) {
        self.made += o.made;
        self.raw += o.raw;
    }
}

/// The counts of a line of code, its comment removed. An import names a type
/// and uses none.
fn count(code: &str) -> Count {
    let mut n = Count::default();
    let code = code.trim_start();
    let item = code.strip_prefix("pub(crate) ").or_else(|| code.strip_prefix("pub ")).unwrap_or(code);
    if item.starts_with("use ") {
        return n;
    }
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = code;
    while let Some(i) = rest.find(ident) {
        let before = &code[..code.len() - rest.len() + i];
        let tail = &rest[i..];
        let len = tail.find(|c| !ident(c)).unwrap_or(tail.len());
        let (name, after) = tail.split_at(len);
        rest = after;
        match name {
            // An import's `-> Ptr as wide` is the width of its answer, which is
            // a `u64` to the DLL as before (D1444).
            "Ptr" | "SPtr" if after.starts_with(" as wide") => {}
            "Ptr" | "SPtr" => n.raw += 1,
            "wide" | "wide_s" if after.starts_with('(') && !before.ends_with("fn ") => n.raw += 1,
            "addr" if before.ends_with('.') && after.starts_with("()") => n.raw += 1,
            _ if (name.ends_with("Ptr") || name == "GuestFn") && makes(after) => n.made += 1,
            _ => {}
        }
    }
    n
}

/// Whether what follows a type's name is `::new(`, with or without the type's
/// arguments (`::<T>::new(`).
fn makes(after: &str) -> bool {
    let after = match after.strip_prefix("::<") {
        None => after,
        Some(args) => {
            let mut depth = 1;
            let end = args.find(|c| {
                depth += match c {
                    '<' => 1,
                    '>' => -1,
                    _ => 0,
                };
                depth == 0
            });
            end.map_or("", |e| &args[e + 1..])
        }
    };
    after.starts_with("::new(")
}

/// What the DLL `dll` holds, and the lines whose marker marks nothing.
fn count_dll(root: &Path, dll: &str) -> (Count, Vec<String>) {
    let (mut total, mut errs) = (Count::default(), Vec::new());
    let mut files = util::walk(&root.join("guest-dlls").join(dll).join("src"));
    files.retain(|p| p.extension().is_some_and(|e| e == "rs"));
    files.sort();
    for p in files {
        let Ok(text) = util::read(&p) else { continue };
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        for (i, line) in text.lines().enumerate().take(test_code_from(&rel, &text)) {
            let (code, comment) = line.split_once("//").unwrap_or((line, ""));
            let n = count(code);
            match marker(MARKER, comment) {
                Some(true) if n == Count::default() => errs.push(format!(
                    "{rel}:{}: a `// {MARKER}:` marker on a line without a raw address; remove it (D1407)",
                    i + 1
                )),
                Some(true) => {}
                _ => total += n,
            }
        }
    }
    (total, errs)
}

/// [`LIST`]'s lines: each DLL with its counts.
fn parse(text: &str) -> Result<BTreeMap<String, Count>> {
    let mut out = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let number = |s: &str| s.parse::<usize>().map_err(|_| format!("{LIST}: not a number: {s:?} in {line:?}"));
        let [dll, made, raw] = words[..] else {
            return Err(format!("{LIST}: not `<dll> <pointers made> <raw addresses>`: {line:?}"));
        };
        if out.insert(dll.to_string(), Count { made: number(made)?, raw: number(raw)? }).is_some() {
            return Err(format!("{LIST}: {dll} twice"));
        }
    }
    Ok(out)
}

/// `check-lints`' part: each DLL of the list has exactly the counts recorded.
/// Fewer is an error too, so that what a change removed cannot come back.
pub fn check(root: &Path) -> Vec<String> {
    let listed = match util::read(&root.join(LIST)).and_then(|t| parse(&t)) {
        Ok(l) => l,
        Err(e) => return vec![e],
    };
    let mut errs = Vec::new();
    for (dll, was) in listed {
        if !root.join("guest-dlls").join(&dll).is_dir() {
            errs.push(format!("{LIST}: no guest-dlls/{dll}"));
            continue;
        }
        let (now, stale) = count_dll(root, &dll);
        errs.extend(stale);
        if now.made > was.made || now.raw > was.raw {
            errs.push(format!(
                "guest-dlls/{dll}: {} pointers made from numbers (recorded: {}) and {} raw addresses (recorded: {}); \
                 use a typed pointer, or end the line with `// {MARKER}: <why it has to be a number>` (D1407)",
                now.made, was.made, now.raw, was.raw
            ));
        } else if now != was {
            errs.push(format!(
                "guest-dlls/{dll}: fewer raw addresses than {LIST} records ({} and {}, recorded: {} and {}); run \
                 `cargo xtask check-lints --record-raw-addresses` (D1407)",
                now.made, now.raw, was.made, was.raw
            ));
        }
    }
    errs
}

/// `cargo xtask check-lints --record-raw-addresses [dll...]`: lower the counts
/// of the DLLs listed to what they hold now, and add those named. It raises
/// none: that takes a marker with its reason.
pub fn record(root: &Path, add: &[String]) -> Result<()> {
    let path = root.join(LIST);
    let text = util::read(&path)?;
    let mut listed = parse(&text)?;
    for (dll, was) in &mut listed {
        let now = count_dll(root, dll).0;
        *was = Count { made: was.made.min(now.made), raw: was.raw.min(now.raw) };
    }
    for dll in add {
        if !root.join("guest-dlls").join(dll).join("src").is_dir() {
            return Err(format!("no guest-dlls/{dll}/src"));
        }
        listed.entry(dll.clone()).or_insert_with(|| count_dll(root, dll).0);
    }
    let head: String = text.lines().take_while(|l| l.starts_with('#')).map(|l| format!("{l}\n")).collect();
    let lines: String = listed.iter().map(|(dll, c)| format!("{dll} {} {}\n", c.made, c.raw)).collect();
    util::write(&path, &format!("{head}{lines}"))?;
    println!("wrote {LIST}: {} DLLs", listed.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(made: usize, raw: usize) -> Count {
        Count { made, raw }
    }

    #[test]
    fn a_line_counts_what_turns_a_number_into_a_pointer_and_back() {
        for (code, want) in [
            ("let p = GuestPtr::new(a);", of(1, 0)),
            ("let p = GuestPtr::<GuestPtr<u8>>::new(nt_types::wide(a));", of(1, 1)),
            ("CachePtr::new(c), GuestFn::new(f), FnPtr::<fn()>::new(f)", of(3, 0)),
            ("pub extern \"system\" fn F(a: Ptr, b: nt_types::SPtr) -> u64 {", of(0, 2)),
            ("q.write(p.addr() + wide_s(h))", of(0, 2)),
            // Typed pointers, imports, slices of a pointer, other names.
            ("fn f(p: GuestPtr<u8>) -> GuestPtr<u16> { p.cast() }", of(0, 0)),
            ("use nt_types::{Ptr, SPtr};", of(0, 0)),
            ("pub(crate) use nt_types::Ptr;", of(0, 0)),
            ("GuestSlice::new(p, n), GuestPtr::null(), GuestPtr::of(&mut v)", of(0, 0)),
            ("fn LocalAlloc(flags: u32, bytes: Ptr) -> Ptr as wide;", of(0, 1)),
            (") -> SPtr as wide_s;", of(0, 0)),
            ("s.addr(), x.address(), widen(v)", of(0, 1)),
            ("const fn wide(p: u64) -> u64 {", of(0, 0)),
        ] {
            assert_eq!(count(code), want, "{code}");
        }
    }

    struct Fixture(std::path::PathBuf);

    impl Fixture {
        fn new(name: &str, source: &str, list: &str) -> Fixture {
            let root = std::env::temp_dir().join(format!("minwine-rawaddr-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            util::write(&root.join("guest-dlls/x/src/lib.rs"), source).unwrap();
            util::write(&root.join(LIST), list).unwrap();
            Fixture(root)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const SOURCE: &str =
        "fn f(a: Ptr) {\n    let p = GuestPtr::new(a);\n}\n#[cfg(test)]\nmod tests {\n    x.addr();\n}\n";

    #[test]
    fn more_and_fewer_than_recorded_are_errors_and_the_same_is_not() {
        for (list, want) in [("x 1 1", None), ("x 0 1", Some("raw-address:")), ("x 1 2", Some("fewer"))] {
            let f = Fixture::new("counts", SOURCE, list);
            let errs = check(&f.0);
            assert_eq!(errs.len(), usize::from(want.is_some()), "{list}: {errs:?}");
            assert!(want.is_none_or(|w| errs[0].contains(w)), "{list}: {errs:?}");
        }
        let f = Fixture::new("gone", SOURCE, "y 1 1");
        assert!(check(&f.0)[0].contains("no guest-dlls/y"));
        assert!(parse("x 1").is_err() && parse("x 1 b").is_err() && parse("x 1 1\nx 1 1").is_err());
    }

    #[test]
    fn a_marker_needs_a_reason_and_an_address() {
        let reason = SOURCE.replace("(a);", "(a); // raw-address: the program's own word");
        assert_eq!(check(&Fixture::new("reason", &reason, "x 0 1").0), Vec::<String>::new());
        let bare = SOURCE.replace("(a);", "(a); // raw-address:");
        assert_eq!(check(&Fixture::new("bare", &bare, "x 0 1").0).len(), 1);
        let stale = SOURCE.replace("}\n#", "} // raw-address: nothing here\n#");
        assert!(check(&Fixture::new("stale", &stale, "x 1 1").0)[0].starts_with("guest-dlls/x/src/lib.rs:3:"));
    }

    #[test]
    fn recording_lowers_and_adds_but_never_raises() {
        let f = Fixture::new("record", SOURCE, "# head\nx 0 5\n");
        util::write(&f.0.join("guest-dlls/z/src/lib.rs"), "fn g(a: Ptr) {}\n").unwrap();
        record(&f.0, &["z".into()]).unwrap();
        assert_eq!(util::read(&f.0.join(LIST)).unwrap(), "# head\nx 0 1\nz 0 1\n");
        assert!(record(&f.0, &["nothing".into()]).is_err());
    }
}
