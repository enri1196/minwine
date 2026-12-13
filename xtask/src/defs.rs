//! Module-definition (`.def`) files: the export lists of mingw-w64's import
//! libraries (reference data) and of our own guest DLLs.
//!
//! Grammar handled (after C preprocessing for mingw's `.def.in`):
//!
//! ```text
//! LIBRARY name            ; optionally quoted
//! EXPORTS
//! Name                    ; plain export
//! Name DATA               ; data export
//! Name @12 [NONAME]       ; explicit ordinal, optionally by ordinal only
//! Name = internal         ; export under another internal symbol
//! Name = other.Func       ; forwarder (target contains a dot)
//! Name [DATA] == Other    ; link-time name `Name`; the DLL exports `Other`
//! ```

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefExport {
    pub name: String,
    pub ordinal: Option<u32>,
    pub noname: bool,
    pub data: bool,
    /// `dll.Func` or `dll.#12` when this export forwards to another DLL.
    pub forward: Option<String>,
    /// The symbol of `Name = internal` (no dot): the DLL's own code under
    /// another name.
    pub internal: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DefFile {
    pub library: Option<String>,
    pub exports: Vec<DefExport>,
}

fn unquote(s: &str) -> &str {
    s.trim_matches('"').trim_matches('\'')
}

/// Normalise a DLL name: lowercase, `.dll` appended when it has no extension.
pub fn dll_name(s: &str) -> String {
    let s = unquote(s).to_ascii_lowercase();
    if s.contains('.') { s } else { format!("{s}.dll") }
}

pub fn parse(text: &str) -> DefFile {
    let mut def = DefFile::default();
    let mut in_exports = false;
    for raw in text.lines() {
        let line = match raw.find(';') {
            Some(p) => &raw[..p],
            None => raw,
        }
        .trim();
        if line.is_empty() {
            continue;
        }
        let first = line.split_whitespace().next().unwrap_or("");
        // Directives are matched case-sensitively: `HeapSize` and `Version`
        // are real exports, `HEAPSIZE` and `VERSION` are directives.
        match first {
            "LIBRARY" | "NAME" => {
                in_exports = false;
                if let Some(n) = line.split_whitespace().nth(1) {
                    def.library = Some(dll_name(n));
                }
                continue;
            }
            "EXPORTS" => {
                in_exports = true;
                // `EXPORTS Foo` on one line is legal.
                let rest = line[first.len()..].trim();
                if !rest.is_empty()
                    && let Some(e) = parse_export(rest)
                {
                    def.exports.push(e);
                }
                continue;
            }
            "HEAPSIZE" | "STACKSIZE" | "SECTIONS" | "VERSION" | "DESCRIPTION" => {
                in_exports = false;
                continue;
            }
            _ => {}
        }
        if in_exports && let Some(e) = parse_export(line) {
            def.exports.push(e);
        }
    }
    def
}

fn parse_export(line: &str) -> Option<DefExport> {
    // Split the name from the rest at the first whitespace or '='.
    let end = line.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(line.len());
    let name = unquote(&line[..end]).to_string();
    let mut rest = line[end..].trim_start();
    if name.is_empty() {
        return None;
    }
    let (mut forward, mut internal) = (None, None);
    if let Some(pos) = rest.find("==") {
        // `Name [DATA] == Other`: `Name` only exists in the import library;
        // the DLL's export table entry is `Other`.
        let target = unquote(rest[pos + 2..].split_whitespace().next()?).to_string();
        let data = rest[..pos].split_whitespace().any(|t| t == "DATA");
        return Some(DefExport { name: target, ordinal: None, noname: false, data, forward: None, internal: None });
    }
    if let Some(r) = rest.strip_prefix('=') {
        let r = r.trim_start();
        let tend = r.find(char::is_whitespace).unwrap_or(r.len());
        let target = unquote(&r[..tend]);
        if target.contains('.') {
            forward = Some(target.to_string());
        } else {
            internal = Some(target.to_string());
        }
        rest = r[tend..].trim_start();
    }
    let mut e = DefExport { name, ordinal: None, noname: false, data: false, forward, internal };
    let mut toks = rest.split_whitespace().peekable();
    while let Some(t) = toks.next() {
        match t.to_ascii_uppercase().as_str() {
            "DATA" => e.data = true,
            "NONAME" => e.noname = true,
            "PRIVATE" | "CONSTANT" => {}
            "@" => e.ordinal = toks.next().and_then(|n| n.parse().ok()),
            s if s.starts_with('@') => e.ordinal = s[1..].parse().ok(),
            _ => {}
        }
    }
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_def_dialect() {
        let d = parse(
            "LIBRARY \"KERNEL32.dll\"\nEXPORTS\n; comment\nAcquireSRWLockExclusive\n\
             _iob DATA\nord_103 @103 NONAME\nExitProcess = kernelbase.ExitProcess\n\
             getch == _getch\n??_7type_info@@6B@ DATA\nFoo=Bar @7\n__x DATA == iswctype\n",
        );
        assert_eq!(
            def_names(&d),
            vec![
                "AcquireSRWLockExclusive",
                "_iob",
                "ord_103",
                "ExitProcess",
                "_getch",
                "??_7type_info@@6B@",
                "Foo",
                "iswctype"
            ]
        );
        assert_eq!(d.library.as_deref(), Some("kernel32.dll"));
        assert!(d.exports[1].data);
        assert_eq!(d.exports[2].ordinal, Some(103));
        assert!(d.exports[2].noname);
        assert_eq!(d.exports[3].forward.as_deref(), Some("kernelbase.ExitProcess"));
        assert_eq!(d.exports[6].forward, None, "internal rename, not a forwarder");
        assert_eq!(d.exports[6].internal.as_deref(), Some("Bar"));
        assert_eq!(d.exports[3].internal, None);
        assert_eq!(d.exports[6].ordinal, Some(7));
        assert!(d.exports[7].data);
    }

    #[test]
    fn exports_named_like_directives() {
        let d = parse("LIBRARY k.dll\nEXPORTS\nHeapSize\nVersion\nName\nAfter\n");
        assert_eq!(def_names(&d), vec!["HeapSize", "Version", "Name", "After"]);
    }

    #[test]
    fn library_without_extension() {
        assert_eq!(
            parse("LIBRARY api-ms-win-crt-stdio-l1-1-0\n").library.as_deref(),
            Some("api-ms-win-crt-stdio-l1-1-0.dll")
        );
    }

    fn def_names(d: &DefFile) -> Vec<&str> {
        d.exports.iter().map(|e| e.name.as_str()).collect()
    }
}
