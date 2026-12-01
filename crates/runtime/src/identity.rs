//! A process's app identity (M9 Task 26, D375, D400): its app id, display
//! name and version for the compositor, and the desktop entry
//! `minwine desktop-entry` writes.
//!
//! The app id is declared (`minwine run --app-id`) or derived from the
//! executable's file stem; the display name and version come from the
//! version resource. Nothing here talks to SDL or writes a file.

/// What the compositor is told about the process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub app_id: String,
    /// `--app-id` named it (else it was derived).
    pub declared: bool,
    pub name: String,
    pub version: String,
}

/// An app id `--app-id` accepts: letters, digits, `.`, `-` and `_`, 1 to
/// 255 bytes (D375).
pub fn validate(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 255 {
        return Err("--app-id needs 1 to 255 characters".into());
    }
    if let Some(c) = id.chars().find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))) {
        return Err(format!("--app-id: {c:?} is not a letter, digit, '.', '-' or '_'"));
    }
    Ok(())
}

/// The derived app id: `minwine.` and the file stem in lower case, every
/// other character `_` (`notepad++.exe` gives `minwine.notepad__`).
pub fn derived(file_name: &str) -> String {
    let stem = match file_name.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s,
        _ => file_name,
    };
    let mut id = String::from("minwine.");
    for c in stem.chars() {
        let c = c.to_ascii_lowercase();
        id.push(if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' });
    }
    id.truncate(255);
    id
}

/// The identity of the program in `file_name` with image `exe`.
pub fn of(declared: Option<&str>, file_name: &str, exe: &[u8]) -> Identity {
    let strings = version_strings(exe);
    let get = |k: &str| strings.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.trim().to_string());
    let stem = file_name.rsplit_once('.').map_or(file_name, |(s, _)| s).to_string();
    Identity {
        app_id: declared.map_or_else(|| derived(file_name), str::to_string),
        declared: declared.is_some(),
        name: get("FileDescription").filter(|s| !s.is_empty()).unwrap_or(stem),
        version: get("ProductVersion").unwrap_or_default(),
    }
}

// ------------------------------------------------------------ version resource

fn u16at(b: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(p..p + 2)?.try_into().ok()?))
}

fn align4(p: usize) -> usize {
    (p + 3) & !3
}

/// One version block at `p`: its key, its value's range, where its
/// children start and where it ends.
struct Block {
    key: String,
    value: (usize, usize),
    children: usize,
    end: usize,
}

fn block(b: &[u8], p: usize) -> Option<Block> {
    let len = u16at(b, p)? as usize;
    let value_len = u16at(b, p + 2)? as usize;
    let text = u16at(b, p + 4)? == 1;
    let end = p.checked_add(len).filter(|&e| e <= b.len() && len >= 6)?;
    let mut k = p + 6;
    let mut key = Vec::new();
    loop {
        let c = u16at(b, k)?;
        k += 2;
        if c == 0 {
            break;
        }
        key.push(c);
        if k >= end {
            return None;
        }
    }
    let v = align4(k);
    let bytes = if text { 2 * value_len } else { value_len };
    let children = align4(v + bytes).min(end);
    Some(Block { key: String::from_utf16_lossy(&key), value: (v, (v + bytes).min(end)), children, end })
}

/// The StringFileInfo strings of the first string table, as (name, value).
pub fn version_strings(exe: &[u8]) -> Vec<(String, String)> {
    let Ok(root) = pe::resource_file::version(exe) else { return Vec::new() };
    let Some(r) = block(root, 0) else { return Vec::new() };
    let mut p = r.children;
    while p + 6 <= r.end {
        let Some(info) = block(root, p) else { break };
        if info.key == "StringFileInfo"
            && let Some(table) = block(root, info.children).filter(|t| t.end <= info.end)
        {
            let mut out = Vec::new();
            let mut q = table.children;
            while q + 6 <= table.end {
                let Some(s) = block(root, q) else { break };
                let units: Vec<u16> = root[s.value.0..s.value.1]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .take_while(|&u| u != 0)
                    .collect();
                out.push((s.key, String::from_utf16_lossy(&units)));
                q = align4(s.end);
            }
            return out;
        }
        p = align4(info.end);
    }
    Vec::new()
}

// ------------------------------------------------------------ the program's icon

/// The program's icon for a desktop entry: the largest image of its first
/// RT_GROUP_ICON, as a PNG file's bytes (an image stored as PNG as it is).
pub fn icon_png(exe: &[u8]) -> Option<Vec<u8>> {
    let group = pe::resource_file::first_resource(exe, 14).ok()??;
    let count = u16at(group, 4)? as usize;
    let mut best: Option<(u32, u16)> = None;
    for i in 0..count {
        let e = 6 + 14 * i;
        let w = u32::from(*group.get(e)?);
        let size = if w == 0 { 256 } else { w };
        let id = u16at(group, e + 12)?;
        if best.is_none_or(|(s, _)| size > s) {
            best = Some((size, id));
        }
    }
    let (_, id) = best?;
    let data = pe::resource_file::resource(exe, 3, u32::from(id)).ok()??;
    if data.starts_with(b"\x89PNG") {
        return Some(data.to_vec());
    }
    let img = nt_layer::cursors::from_resource(data, true)?;
    let argb = img.argb();
    // ARGB as little-endian words is B, G, R, A in memory; PNG wants R, G, B, A.
    let rgba: Vec<u8> = argb.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    Some(png(img.width as u32, img.height as u32, &rgba))
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// An RGBA image as a PNG (8 bits per channel, deflate's stored blocks).
pub fn png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((4 * width as usize + 1) * height as usize);
    for row in rgba.chunks_exact(4 * width as usize).take(height as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = if raw.is_empty() { vec![&[][..]] } else { raw.chunks(65535).collect() };
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

// ------------------------------------------------------------ the desktop entry

/// A desktop entry string value: `\`, newlines, tabs and carriage returns
/// escaped (the Desktop Entry Specification's `string` type).
fn escape_value(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            c => o.push(c),
        }
    }
    o
}

/// One Exec argument: quoted when it holds a reserved character, with `"`,
/// `` ` ``, `$` and `\` escaped inside the quotes, and `%` doubled (the
/// specification's Exec key).
fn exec_arg(a: &str) -> String {
    let a = a.replace('%', "%%");
    let reserved = " \t\n\"'\\><~|&;$*?#()`";
    if !a.is_empty() && !a.chars().any(|c| reserved.contains(c)) {
        return a;
    }
    let mut o = String::from("\"");
    for c in a.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    o.push('"');
    o
}

/// The desktop entry for `program` run through `minwine` in `prefix` with
/// the identity's app id; `icon` is the icon file's path, if any (D375).
pub fn desktop_entry(minwine: &str, prefix: &str, program: &str, id: &Identity, icon: Option<&str>) -> String {
    let exec = [minwine, "run", "--prefix", prefix, "--app-id", &id.app_id, program]
        .iter()
        .map(|a| exec_arg(a))
        .collect::<Vec<_>>()
        .join(" ");
    let mut s = String::from("[Desktop Entry]\nType=Application\n");
    s.push_str(&format!("Name={}\n", escape_value(&id.name)));
    if !id.version.is_empty() {
        s.push_str(&format!("Comment={} {}\n", escape_value(&id.name), escape_value(&id.version)));
    }
    s.push_str(&format!("Exec={}\n", escape_value(&exec)));
    s.push_str(&format!("StartupWMClass={}\n", id.app_id));
    if let Some(i) = icon {
        s.push_str(&format!("Icon={}\n", escape_value(i)));
    }
    s.push_str("Terminal=false\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_ids_are_checked_and_derived_as_d375_says() {
        assert!(validate("org.example.App-1_x").is_ok());
        assert!(validate("").is_err());
        assert!(validate("a b").is_err());
        assert!(validate("é").is_err());
        assert!(validate(&"a".repeat(256)).is_err());
        assert_eq!(derived("notepad++.exe"), "minwine.notepad__");
        assert_eq!(derived("Setup Wizard.EXE"), "minwine.setup_wizard");
        assert_eq!(derived("noext"), "minwine.noext");
        assert!(validate(&derived("x.y.exe")).is_ok());
    }

    /// A VS_VERSION_INFO with one string table, laid out as resource
    /// compilers do.
    fn version_info(strings: &[(&str, &str)]) -> Vec<u8> {
        fn blk(key: &str, value: &[u8], text: bool, value_units: usize, children: &[u8]) -> Vec<u8> {
            let mut b = vec![0u8; 6];
            for u in key.encode_utf16().chain([0]) {
                b.extend_from_slice(&u.to_le_bytes());
            }
            while !b.len().is_multiple_of(4) {
                b.push(0);
            }
            b.extend_from_slice(value);
            while !b.len().is_multiple_of(4) {
                b.push(0);
            }
            b.extend_from_slice(children);
            let len = b.len() as u16;
            b[0..2].copy_from_slice(&len.to_le_bytes());
            b[2..4].copy_from_slice(&(value_units as u16).to_le_bytes());
            b[4..6].copy_from_slice(&u16::from(text).to_le_bytes());
            b
        }
        let mut table = Vec::new();
        for (k, v) in strings {
            let mut val = Vec::new();
            for u in v.encode_utf16().chain([0]) {
                val.extend_from_slice(&u.to_le_bytes());
            }
            let mut s = blk(k, &val, true, v.encode_utf16().count() + 1, &[]);
            while !s.len().is_multiple_of(4) {
                s.push(0);
            }
            table.extend_from_slice(&s);
        }
        let table = blk("040904B0", &[], true, 0, &table);
        let sfi = blk("StringFileInfo", &[], true, 0, &table);
        let mut fixed = vec![0u8; 52];
        fixed[0..4].copy_from_slice(&0xfeef04bdu32.to_le_bytes());
        blk("VS_VERSION_INFO", &fixed, false, 52, &sfi)
    }

    #[test]
    fn version_blocks_give_the_strings() {
        let v = version_info(&[("CompanyName", "Acme"), ("FileDescription", "Acme Editor"), ("ProductVersion", "2.1")]);
        let r = block(&v, 0).unwrap();
        assert_eq!(r.key, "VS_VERSION_INFO");
        assert_eq!(r.value.1 - r.value.0, 52);
        let info = block(&v, r.children).unwrap();
        assert_eq!(info.key, "StringFileInfo");
        // Truncations never panic.
        for n in 0..v.len() {
            let _ = block(&v[..n], 0);
        }
        assert_eq!(of(Some("my.app"), "ed.exe", b"not a PE").name, "ed");
        assert!(of(Some("my.app"), "ed.exe", b"").declared);
        assert_eq!(of(None, "Ed++.exe", b"").app_id, "minwine.ed__");
    }

    #[test]
    fn png_files_are_well_formed() {
        let p = png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 128]);
        assert!(p.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(&p[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes(p[16..20].try_into().unwrap()), 2);
        // The IHDR CRC.
        assert_eq!(u32::from_be_bytes(p[29..33].try_into().unwrap()), crc32(&p[12..29]));
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert!(p.ends_with(&[0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82]));
    }

    #[test]
    fn desktop_entries_quote_and_escape() {
        let id =
            Identity { app_id: "minwine.app".into(), declared: false, name: "My App".into(), version: "1.0".into() };
        let e = desktop_entry("/usr/bin/minwine", "/home/u/pre fix", "/x/a$b 50%.exe", &id, Some("/x/minwine.app.png"));
        assert!(e.contains("Name=My App\n"));
        assert!(e.contains("StartupWMClass=minwine.app\n"));
        assert!(e.contains("Icon=/x/minwine.app.png\n"));
        assert!(
            e.contains(
                r#"Exec=/usr/bin/minwine run --prefix "/home/u/pre fix" --app-id minwine.app "/x/a\\$b 50%%.exe""#
            ),
            "{e}"
        );
        assert_eq!(exec_arg(r"C:\x"), r#""C:\\x""#);
        assert_eq!(escape_value("a\\b\nc"), "a\\\\b\\nc");
    }
}
