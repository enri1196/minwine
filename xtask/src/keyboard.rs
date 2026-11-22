//! `cargo xtask keyboard-tables [--check]` (M9 Task 27, D407): the Windows
//! layouts of `crates/keyboard` from native run r2 of `m9_keyboard_probe`.
//!
//! The input is the run's unedited stdout. The output,
//! `crates/keyboard/src/tables.rs`, is generated and never edited by hand.
//! Each dead-key line is checked against the composition rule the crate
//! applies (no composition: the spacing character and the key's own; a
//! Ctrl character alone; a key without a character keeps the state), so a
//! run that contradicts it fails here instead of becoming a silent table.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use crate::util::{self, Result};

pub const INPUT: &str = "docs/m9-evidence/task27-keyboard-probe-r2-windows/m9_keyboard_probe-stdout.txt";
const OUTPUT: &str = "crates/keyboard/src/tables.rs";

/// The layouts: the probe's name and the KLID it loaded.
const LAYOUTS: [(&str, &str); 3] = [("us", "00000409"), ("usx", "00020409"), ("it", "00000410")];
const STATES: [&str; 10] = ["n", "s", "c", "sc", "a", "ca", "sca", "k", "ks", "kca"];

type Out = (i8, [u16; 2]);
const NONE: Out = (0, [0, 0]);

/// A dead key: its virtual key, its state column, its compositions.
type DeadRow = (u8, u8, Vec<(u16, u16)>);

#[derive(Default)]
struct Layout {
    hkl: u64,
    sc_vk: BTreeMap<u16, u8>,
    sc_vk1: BTreeMap<u16, u8>,
    vk_sc: BTreeMap<u8, u16>,
    vk_scex: BTreeMap<u8, u16>,
    vk_char: BTreeMap<u8, u32>,
    keys: BTreeMap<u8, [Out; 10]>,
    dead: Vec<DeadRow>,
    scan: BTreeMap<u16, u16>,
    names: BTreeMap<u8, [String; 3]>,
}

fn hex(s: &str) -> Result<u64> {
    let t = s.strip_prefix("0x").ok_or_else(|| format!("not a hex value: {s:?}"))?;
    u64::from_str_radix(t, 16).map_err(|e| format!("{s:?}: {e}"))
}

/// "rc:u1.u2", "0" or "-1:u".
fn out(s: &str) -> Result<Out> {
    let (rc, units) = s.split_once(':').unwrap_or((s, ""));
    let rc: i8 = rc.parse().map_err(|_| format!("bad count in {s:?}"))?;
    let mut u = [0u16; 2];
    if !units.is_empty() {
        for (i, x) in units.split('.').enumerate() {
            if i >= 2 {
                return Err(format!("more than two units in {s:?}"));
            }
            u[i] = hex(x)? as u16;
        }
    }
    Ok((rc, u))
}

/// A scan-code field: "0x1e", or "e00x1d" for an e0 key.
fn scan_field(s: &str) -> Result<u16> {
    Ok(match s.strip_prefix("e0") {
        Some(rest) => 0xE000 | hex(rest)? as u16,
        None => hex(s)? as u16,
    })
}

/// put_name's text: `(empty)`, ASCII, `\uXXXX`.
fn name(s: &str) -> Result<String> {
    if s == "(empty)" {
        return Ok(String::new());
    }
    let mut r = String::new();
    let mut it = s.chars();
    let mut units = Vec::new();
    while let Some(c) = it.next() {
        if c == '\\' {
            if it.next() != Some('u') {
                return Err(format!("bad escape in {s:?}"));
            }
            let h: String = it.by_ref().take(4).collect();
            units.push(u16::from_str_radix(&h, 16).map_err(|e| format!("{s:?}: {e}"))?);
        } else {
            r.push_str(&String::from_utf16_lossy(&std::mem::take(&mut units)));
            r.push(c);
        }
    }
    r.push_str(&String::from_utf16_lossy(&units));
    Ok(r)
}

fn base(o: &Out) -> Option<u16> {
    (o.0 == 1 || o.0 == -1).then_some(o.1[0])
}

fn parse(text: &str) -> Result<Vec<Layout>> {
    let mut layouts: Vec<Layout> = LAYOUTS.iter().map(|_| Layout::default()).collect();
    let index = |n: &str| LAYOUTS.iter().position(|(l, _)| *l == n);
    let mut dead_lines: Vec<(usize, String)> = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("observe ") else { continue };
        let (head, body) = rest.split_once(' ').unwrap_or((rest, ""));
        let split = |prefix: &str| head.strip_prefix(prefix).and_then(index);
        if let Some(li) = split("table-hkl-") {
            layouts[li].hkl = hex(body.trim())?;
        } else if let Some(li) = split("tu-numpad-vk-") {
            let l = &mut layouts[li];
            for item in body.split_whitespace() {
                let (vk, o) = item.split_once('=').ok_or("bad numpad item")?;
                let (vk, o) = (hex(vk)? as u8, out(o)?);
                l.keys.entry(vk).or_insert([o, o, NONE, NONE, o, NONE, NONE, o, o, NONE]);
            }
        } else if let Some(li) = split("tu-") {
            let l = &mut layouts[li];
            let mut f = body.split_whitespace();
            let sc = scan_field(f.next().ok_or("empty tu line")?)?;
            let mut vals = BTreeMap::new();
            for item in f {
                let (k, v) = item.split_once('=').ok_or_else(|| format!("bad tu item {item:?}"))?;
                vals.insert(k, v);
            }
            let vk = hex(vals.get("vk").ok_or("tu line without vk")?)? as u8;
            let v1 = hex(vals.get("v1").ok_or("tu line without v1")?)? as u8;
            if vk != 0 {
                l.sc_vk.insert(sc, vk);
            }
            // v1 is MapVirtualKey(VSC_TO_VK) of the plain code, also
            // printed on the e0 lines: 0x63 and 0x65 to 0x6D have no
            // plain line of their own.
            if v1 != 0 {
                l.sc_vk1.entry(sc & 0xFF).or_insert(v1);
            }
            if vk != 0 && !l.keys.contains_key(&vk) {
                let mut row = [NONE; 10];
                for (i, s) in STATES.iter().enumerate() {
                    row[i] = out(vals.get(s).ok_or_else(|| format!("tu line without {s}"))?)?;
                }
                l.keys.insert(vk, row);
            }
        } else if let Some(li) = split("mvk-") {
            let l = &mut layouts[li];
            let mut f = body.split_whitespace();
            let mode = f.next().unwrap_or("");
            for item in f {
                let (a, b) = item.split_once(':').ok_or_else(|| format!("bad mvk item {item:?}"))?;
                let v = hex(b)?;
                match mode {
                    "vsc" => {
                        l.vk_sc.insert(hex(a)? as u8, v as u16);
                    }
                    "vscex" => {
                        l.vk_scex.insert(hex(a)? as u8, v as u16);
                    }
                    "char" => {
                        l.vk_char.insert(hex(a)? as u8, v as u32);
                    }
                    "vsc2vkex-prefixed" if v != 0 => {
                        let sc = match a {
                            "e11d" => 0xE11D,
                            "e045" => 0xE045,
                            _ => scan_field(a)?,
                        };
                        l.sc_vk.insert(sc, v as u8);
                    }
                    "vsc2vkex-prefixed" => {}
                    _ => return Err(format!("unknown mvk mode {mode:?}")),
                }
            }
        } else if let Some(li) = split("vkscan-") {
            for item in body.split_whitespace() {
                let (c, v) = item.split_once('=').ok_or("bad vkscan item")?;
                let v = hex(v)? as u16;
                if v != 0xFFFF {
                    layouts[li].scan.insert(hex(c)? as u16, v);
                }
            }
        } else if let Some(li) = split("kn-") {
            let (sc, rest) = body.split_once(' ').ok_or("bad kn line")?;
            let parts: Vec<&str> = rest.split(" | ").collect();
            let n: Vec<String> = parts.iter().map(|p| name(p)).collect::<Result<_>>()?;
            let (plain, ext) = (n.first().cloned().unwrap_or_default(), n.get(1).cloned().unwrap_or_default());
            let dc = n.get(2).cloned().unwrap_or_else(|| plain.clone());
            layouts[li].names.insert(hex(sc)? as u8, [plain, ext, dc]);
        } else if let Some(li) = split("dead-")
            && body.starts_with("0x")
        {
            dead_lines.push((li, body.to_string()));
        }
    }
    for (li, body) in dead_lines {
        let l = &mut layouts[li];
        let mut f = body.split_whitespace();
        let (sc, st) = f.next().and_then(|h| h.split_once('-')).ok_or("bad dead header")?;
        let dvk = *l.sc_vk.get(&(hex(sc)? as u16)).ok_or("dead key without a virtual key")?;
        let dcol = STATES.iter().position(|s| *s == st).ok_or("bad dead state")?;
        let spacing = l.keys.get(&dvk).map(|r| r[dcol]).filter(|o| o.0 == -1).ok_or("dead key not dead")?.1[0];
        let mut compose = Vec::new();
        for item in f {
            let (label, result) = item.split_once('=').ok_or_else(|| format!("bad dead item {item:?}"))?;
            let result = out(result)?;
            let (vk2, col2) = match label {
                "sp" => (0x20, 0),
                "ssp" => (0x20, 1),
                "1" => (b'1', 0),
                "ent" => (0x0D, 0),
                "left" => (0x25, 0),
                "cA" => (b'A', 2),
                l1 if l1.len() == 1 && l1.as_bytes()[0].is_ascii_lowercase() => (l1.as_bytes()[0] - 32, 0),
                l1 if l1.len() == 1 && l1.as_bytes()[0].is_ascii_uppercase() => (l1.as_bytes()[0], 1),
                d => {
                    let (sc2, st2) = d.strip_prefix('d').and_then(|x| x.split_once('-')).ok_or("bad dead label")?;
                    let vk = *l.sc_vk.get(&(hex(sc2)? as u16)).ok_or("second dead key without a vk")?;
                    (vk, STATES.iter().position(|s| *s == st2).ok_or("bad state")?)
                }
            };
            let second = l.keys.get(&vk2).map_or(NONE, |r| r[col2]);
            let expected = match base(&second) {
                None => NONE,
                Some(b) if (col2 == 2 || col2 == 3) && second.0 == 1 => (1, [b, 0]),
                Some(b) => (2, [spacing, b]),
            };
            if result == expected {
                continue;
            }
            match (result.0, base(&second)) {
                (1, Some(b)) => compose.push((b, result.1[0])),
                _ => {
                    return Err(format!(
                        "dead-{} {sc}-{st} {label}: {result:?} contradicts the composition rule ({expected:?})",
                        LAYOUTS[li].0
                    ));
                }
            }
        }
        compose.sort_unstable();
        compose.dedup();
        l.dead.push((dvk, dcol as u8, compose));
    }
    for (l, (n, _)) in layouts.iter().zip(LAYOUTS) {
        if l.hkl == 0 || l.keys.is_empty() || l.names.is_empty() || l.scan.is_empty() {
            return Err(format!("layout {n}: incomplete in the input"));
        }
    }
    Ok(layouts)
}

fn render(layouts: &[Layout], input: &str) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "// Generated by `cargo xtask keyboard-tables` from {input}");
    let _ = writeln!(s, "// (native run r2 of m9_keyboard_probe, D407). Do not edit.");
    s.push('\n');
    s.push_str("use crate::layout::{Dead, Keys, Layout, Name, Out};\n\n");
    s.push_str("const N: Out = Out::NONE;\n\n");
    let o = |o: &Out| {
        if *o == NONE {
            "N".to_string()
        } else {
            format!("Out {{ rc: {}, units: [{:#x}, {:#x}] }}", o.0, o.1[0], o.1[1])
        }
    };
    let _ = writeln!(s, "pub static LAYOUTS: [Layout; {}] = [", layouts.len());
    for (l, (n, klid)) in layouts.iter().zip(LAYOUTS) {
        let _ = writeln!(s, "    Layout {{");
        let _ = writeln!(s, "        name: {n:?},");
        let _ = writeln!(s, "        hkl: {:#x},", l.hkl);
        let _ = writeln!(s, "        klid: {klid:?},");
        let pairs = |m: &mut String, field: &str, it: Vec<(u64, u64)>| {
            let _ = write!(m, "        {field}: &[");
            for (a, b) in it {
                let _ = write!(m, "({a:#x}, {b:#x}), ");
            }
            m.push_str("],\n");
        };
        pairs(&mut s, "sc_vk", l.sc_vk.iter().map(|(a, b)| (u64::from(*a), u64::from(*b))).collect());
        pairs(&mut s, "sc_vk1", l.sc_vk1.iter().map(|(a, b)| (u64::from(*a), u64::from(*b))).collect());
        pairs(&mut s, "vk_sc", l.vk_sc.iter().map(|(a, b)| (u64::from(*a), u64::from(*b))).collect());
        pairs(&mut s, "vk_scex", l.vk_scex.iter().map(|(a, b)| (u64::from(*a), u64::from(*b))).collect());
        pairs(&mut s, "vk_char", l.vk_char.iter().map(|(a, b)| (u64::from(*a), u64::from(*b))).collect());
        s.push_str("        keys: &[\n");
        for (vk, row) in &l.keys {
            let cells: Vec<String> = row.iter().map(o).collect();
            let _ = writeln!(s, "            Keys {{ vk: {vk:#x}, out: [{}] }},", cells.join(", "));
        }
        s.push_str("        ],\n        dead: &[\n");
        for (vk, col, compose) in &l.dead {
            let c: Vec<String> = compose.iter().map(|(a, b)| format!("({a:#x}, {b:#x})")).collect();
            let _ = writeln!(s, "            Dead {{ vk: {vk:#x}, state: {col}, compose: &[{}] }},", c.join(", "));
        }
        s.push_str("        ],\n");
        pairs(&mut s, "scan", l.scan.iter().map(|(a, b)| (u64::from(*a), u64::from(*b))).collect());
        s.push_str("        names: &[\n");
        for (sc, [p, e, d]) in &l.names {
            let _ = writeln!(s, "            Name {{ sc: {sc:#x}, plain: {p:?}, ext: {e:?}, dc: {d:?} }},");
        }
        s.push_str("        ],\n    },\n");
    }
    s.push_str("];\n");
    s
}

pub fn run(root: &Path, input: &str, check: bool) -> Result<()> {
    let text = util::read(&root.join(input))?;
    let rendered = render(&parse(&text)?, input);
    let out = root.join(OUTPUT);
    if check {
        if util::read(&out).unwrap_or_default() != rendered {
            return Err(format!("{OUTPUT} is stale: run `cargo xtask keyboard-tables`"));
        }
        println!("keyboard-tables: ok");
        return Ok(());
    }
    util::write(&out, &rendered)?;
    println!("wrote {OUTPUT}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_and_names_parse() {
        assert_eq!(out("1:0x61").unwrap(), (1, [0x61, 0]));
        assert_eq!(out("2:0x27.0x62").unwrap(), (2, [0x27, 0x62]));
        assert_eq!(out("-1:0x27").unwrap(), (-1, [0x27, 0]));
        assert_eq!(out("0").unwrap(), NONE);
        assert!(out("3:0x1.0x2.0x3").is_err());
        assert_eq!(scan_field("e00x1d").unwrap(), 0xE01D);
        assert_eq!(scan_field("0x1e").unwrap(), 0x1E);
        assert_eq!(name("Num\\u0020Enter").unwrap(), "Num Enter");
        assert_eq!(name("\\u00e8").unwrap(), "è");
        assert_eq!(name("(empty)").unwrap(), "");
    }

    #[test]
    fn the_committed_evidence_generates() {
        let root = util::root();
        let text = util::read(&root.join(INPUT)).unwrap();
        let l = parse(&text).unwrap();
        assert_eq!(l[0].hkl, 0x0409_0409);
        assert_eq!(l[1].hkl, 0xFFFF_FFFF_F001_0409);
        assert_eq!(l[2].keys[&0xBA][0], (1, [0xE8, 0]));
        assert!(l[0].dead.is_empty() && !l[1].dead.is_empty() && l[2].dead.is_empty());
    }
}
