//! The layouts against native run r2 of `m9_keyboard_probe` (D407): every
//! line the tables were generated from must come back out of the crate's
//! queries, and the lines that are not table data (dead-key sequences, the
//! state flags, buffer sizes) must follow from its logic.

extern crate std;
use std::string::{String, ToString};
use std::vec::Vec;

use crate::layout::{self, Chars, DeadState, Layout, NO_STATE_CHANGE, STATES};
use crate::tables::LAYOUTS;

const R2: &str =
    include_str!("../../../docs/m9-evidence/task27-keyboard-probe-r2-windows/m9_keyboard_probe-stdout.txt");

fn lines(head: &str) -> std::vec::IntoIter<&'static str> {
    R2.lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("observe ")?;
            let (h, body) = rest.split_once(' ')?;
            (h == head).then_some(body)
        })
        .collect::<Vec<_>>()
        .into_iter()
}

fn hex(s: &str) -> u32 {
    u32::from_str_radix(s.strip_prefix("0x").unwrap(), 16).unwrap()
}

/// The probe's key-state arrays (its `ks_make`).
fn ks(state: &str) -> [u8; 256] {
    let mut k = [0u8; 256];
    let (s, c, a, caps, num) = match state {
        "n" => (false, false, false, false, false),
        "s" => (true, false, false, false, false),
        "c" => (false, true, false, false, false),
        "sc" => (true, true, false, false, false),
        "a" => (false, false, true, false, false),
        "ca" => (false, true, true, false, false),
        "sca" => (true, true, true, false, false),
        "k" => (false, false, false, true, false),
        "ks" => (true, false, false, true, false),
        "kca" => (false, true, true, true, false),
        "num" => (false, false, false, false, true),
        _ => panic!("state {state}"),
    };
    if s {
        k[0x10] = 0x80;
        k[0xA0] = 0x80;
    }
    if c {
        k[0x11] = 0x80;
        k[0xA2] = 0x80;
    }
    if a {
        k[0x12] = 0x80;
        k[if c { 0xA5 } else { 0xA4 }] = 0x80;
    }
    if caps {
        k[0x14] = 1;
    }
    if num {
        k[0x90] = 1;
    }
    k
}

/// "rc:u1.u2" as the probe prints a result.
fn put(c: &Chars) -> String {
    let mut s = std::format!("{}", c.rc);
    let n = if c.rc < 0 { 1 } else { c.rc.min(4) as usize };
    for (i, u) in c.units[..n].iter().enumerate() {
        s.push(if i == 0 { ':' } else { '.' });
        s.push_str(&std::format!("{u:#x}"));
    }
    s
}

fn layout(name: &str) -> &'static Layout {
    LAYOUTS.iter().find(|l| l.name == name).unwrap()
}

fn scan_field(s: &str) -> u32 {
    match s.strip_prefix("e0") {
        Some(r) => hex(r),
        None => hex(s),
    }
}

#[test]
fn hkls_klids_and_altgr() {
    assert_eq!(layout("us").hkl, 0x0409_0409);
    assert_eq!(layout("usx").hkl, 0xFFFF_FFFF_F001_0409);
    assert_eq!(layout("it").hkl, 0x0410_0410);
    assert!(std::ptr::eq(layout::by_klid("00020409").unwrap(), layout("usx")));
    assert!(std::ptr::eq(layout::by_hkl(0x0410_0410).unwrap(), layout("it")));
    assert!(layout::by_klid("00000407").is_none());
    assert!(!layout("us").altgr() && layout("usx").altgr() && layout("it").altgr());
}

#[test]
fn every_to_unicode_line_comes_back() {
    let mut n = 0;
    for l in &LAYOUTS {
        for body in lines(&std::format!("tu-{}", l.name)) {
            let mut f = body.split_whitespace();
            let sc = scan_field(f.next().unwrap());
            let vk = hex(f.next().unwrap().strip_prefix("vk=").unwrap()) as u8;
            if vk == 0 {
                continue;
            }
            for item in f {
                let (k, v) = item.split_once('=').unwrap();
                if !STATES.contains(&k) {
                    continue;
                }
                let mut st: DeadState = None;
                let got = l.to_unicode(vk, sc, &ks(k), 8, NO_STATE_CHANGE, &mut st);
                assert_eq!(put(&got), v, "{} {sc:#x} vk {vk:#x} state {k}", l.name);
                assert_eq!(st, None);
                n += 1;
            }
        }
    }
    assert!(n > 3000, "{n}");
}

/// The probe's `dead_then`: the dead key, then the second key, both with
/// the state kept; a second dead key's state is ended with a space.
fn dead_then(l: &Layout, dvk: u8, dsc: u32, dst: &str, vk2: u8, sc2: u32, st2: &str) -> Chars {
    let mut st: DeadState = None;
    let mut b = l.to_unicode(dvk, dsc, &ks(dst), 8, 0, &mut st);
    assert_eq!(b.rc, -1);
    b = l.to_unicode(vk2, sc2, &ks(st2), 8, 0, &mut st);
    if b.rc < 0 {
        l.to_unicode(0x20, 0x39, &ks("n"), 8, 0, &mut st);
    }
    b
}

#[test]
fn every_dead_key_sequence_comes_back() {
    let mut n = 0;
    for l in &LAYOUTS {
        let vk_of = |sc: u32| l.map_virtual_key(sc, 3).unwrap() as u8;
        let heads: Vec<&str> = lines(&std::format!("dead-{}", l.name)).collect();
        let count: usize = lines(&std::format!("dead-count-{}", l.name)).next().unwrap().trim().parse().unwrap();
        assert_eq!(heads.len(), count);
        assert_eq!(l.dead.len(), count);
        for body in heads {
            let mut f = body.split_whitespace();
            let (dsc, dst) = f.next().unwrap().split_once('-').unwrap();
            let dsc = hex(dsc);
            let dvk = vk_of(dsc);
            for item in f {
                let (label, want) = item.split_once('=').unwrap();
                let (vk2, sc2, st2): (u8, u32, String) = match label {
                    "sp" => (0x20, 0x39, "n".into()),
                    "ssp" => (0x20, 0x39, "s".into()),
                    "1" => (b'1', 0x02, "n".into()),
                    "ent" => (0x0D, 0x1C, "n".into()),
                    "left" => (0x25, 0x14B, "n".into()),
                    "cA" => (b'A', 0x1E, "c".into()),
                    x if x.len() == 1 && x.as_bytes()[0].is_ascii_lowercase() => {
                        let vk = x.as_bytes()[0] - 32;
                        (vk, l.map_virtual_key(u32::from(vk), 0).unwrap(), "n".into())
                    }
                    x if x.len() == 1 => {
                        let vk = x.as_bytes()[0];
                        (vk, l.map_virtual_key(u32::from(vk), 0).unwrap(), "s".into())
                    }
                    d => {
                        let (sc, st) = d.strip_prefix('d').unwrap().split_once('-').unwrap();
                        (vk_of(hex(sc)), hex(sc), st.into())
                    }
                };
                let got = dead_then(l, dvk, dsc, dst, vk2, sc2, &st2);
                assert_eq!(put(&got), want, "{} dead {dsc:#x}-{dst} then {label}", l.name);
                n += 1;
            }
        }
    }
    assert!(n > 500, "{n}");
}

#[test]
fn dead_state_flags_and_buffers() {
    let l = layout("usx");
    let first = &l.dead[0];
    let (dvk, dst) = (first.vk, STATES[usize::from(first.state)]);
    let dsc = l.map_virtual_key(u32::from(dvk), 0).unwrap();
    let k0 = ks("n");
    let line = |h: &str| lines(h).next().unwrap().trim().to_string();
    // A key-up between keeps the state (`dead-keyup-between-usx -1 0 1:0xea`).
    let mut st: DeadState = None;
    let a = l.to_unicode(dvk, dsc, &ks(dst), 8, 0, &mut st);
    let b = l.to_unicode(dvk, dsc | 0x8000, &ks(dst), 8, 0, &mut st);
    let c = l.to_unicode(b'E', 0x12, &k0, 8, 0, &mut st);
    assert_eq!(std::format!("{} {} {}", a.rc, b.rc, put(&c)), line("dead-keyup-between-usx"));
    // The menu flag changes nothing.
    let mut st: DeadState = None;
    let a = l.to_unicode(dvk, dsc, &ks(dst), 8, 1, &mut st);
    let c = l.to_unicode(b'E', 0x12, &k0, 8, 0, &mut st);
    assert_eq!(std::format!("{} {}", a.rc, put(&c)), line("dead-menu-flag-usx"));
    // Flag 4 neither stores nor reads it.
    let mut st: DeadState = None;
    let a = l.to_unicode(dvk, dsc, &ks(dst), 8, NO_STATE_CHANGE, &mut st);
    let c = l.to_unicode(b'E', 0x12, &k0, 8, 0, &mut st);
    assert_eq!(std::format!("{} {}", a.rc, put(&c)), line("dead-nochange-flag-usx"));
    // A buffer of one unit cuts the result and the state is used up.
    let mut st: DeadState = None;
    l.to_unicode(dvk, dsc, &ks(dst), 8, 0, &mut st);
    let c = l.to_unicode(b'X', 0x2D, &k0, 1, 0, &mut st);
    assert_eq!(put(&c), line("dead-small-buffer-usx"));
    let c = l.to_unicode(b'X', 0x2D, &k0, 8, 0, &mut st);
    assert_eq!(put(&c), line("dead-after-small-buffer-usx"));
    // Zero-sized buffer, key-up, virtual key 0 and VK_PACKET give 0.
    let us = layout("us");
    let mut st: DeadState = None;
    assert_eq!(us.to_unicode(b'A', 0x1E, &k0, 0, 4, &mut st).rc, 0);
    assert_eq!(us.to_unicode(b'A', 0x801E, &k0, 8, 4, &mut st).rc, 0);
    assert_eq!(us.to_unicode(0, 0x1E, &k0, 8, 4, &mut st).rc, 0);
    assert_eq!(us.to_unicode(layout::VK_PACKET, 0xE9, &k0, 8, 4, &mut st).rc, 0);
}

#[test]
fn map_virtual_key_and_vk_key_scan_come_back() {
    for l in &LAYOUTS {
        for body in lines(&std::format!("mvk-{}", l.name)) {
            let mut f = body.split_whitespace();
            let mode = f.next().unwrap();
            for item in f {
                let (a, b) = item.split_once(':').unwrap();
                let (code, m) = match mode {
                    "vsc" => (hex(a), 0),
                    "vscex" => (hex(a), 4),
                    "char" => (hex(a), 2),
                    _ => (
                        match a {
                            "e11d" => 0xE11D,
                            "e045" => 0xE045,
                            x => 0xE000 | hex(x.strip_prefix("e0").unwrap()),
                        },
                        3,
                    ),
                };
                assert_eq!(l.map_virtual_key(code, m), Some(hex(b)), "{} {mode} {a}", l.name);
            }
        }
        let body = lines(&std::format!("vkscan-{}", l.name)).next().unwrap();
        for item in body.split_whitespace() {
            let (c, v) = item.split_once('=').unwrap();
            assert_eq!(u32::from(l.vk_key_scan(hex(c) as u16)), hex(v), "{} vkscan {c}", l.name);
        }
        assert_eq!(l.map_virtual_key(0x41, 5), None);
        assert_eq!(l.map_virtual_key(0x41, 99), None);
    }
}

#[test]
fn key_names_come_back() {
    for l in &LAYOUTS {
        let mut n = 0;
        for body in lines(&std::format!("kn-{}", l.name)) {
            let (sc, rest) = body.split_once(' ').unwrap();
            let sc = hex(sc);
            let parts: Vec<&str> = rest.split(" | ").collect();
            let printed = |s: &str| -> String {
                if s.is_empty() {
                    return "(empty)".into();
                }
                s.encode_utf16()
                    .map(|u| {
                        if u > 0x20 && u < 0x7F && u != 0x5C {
                            String::from(u as u8 as char)
                        } else {
                            std::format!("\\u{u:04x}")
                        }
                    })
                    .collect()
            };
            assert_eq!(printed(l.key_name(sc << 16)), parts[0], "{} {sc:#x}", l.name);
            assert_eq!(printed(l.key_name(sc << 16 | 1 << 24)), parts[1], "{} {sc:#x} ext", l.name);
            if let Some(dc) = parts.get(2) {
                assert_eq!(printed(l.key_name(sc << 16 | 1 << 25)), *dc, "{} {sc:#x} dc", l.name);
            }
            n += 1;
        }
        assert!(n > 90);
    }
}

#[test]
fn the_keypad_with_and_without_num_lock() {
    for l in &LAYOUTS {
        let body = lines(&std::format!("tu-numpad-vk-{}", l.name)).next().unwrap();
        for item in body.split_whitespace() {
            let (vk, want) = item.split_once('=').unwrap();
            let mut st: DeadState = None;
            let got = l.to_unicode(hex(vk) as u8, 0, &ks("n"), 8, NO_STATE_CHANGE, &mut st);
            assert_eq!(put(&got), want, "{} numpad {vk}", l.name);
        }
        let body = lines(&std::format!("tu-numlock-{}", l.name)).next().unwrap();
        for item in body.split_whitespace() {
            let (scvk, want) = item.split_once('=').unwrap();
            let (sc, vk) = scvk.split_once(':').unwrap();
            assert_eq!(l.vk_of_scan(hex(sc) as u16, false, false), hex(vk) as u8);
            let mut st: DeadState = None;
            let got = l.to_unicode(hex(vk) as u8, hex(sc), &ks("num"), 8, NO_STATE_CHANGE, &mut st);
            assert_eq!(put(&got), want, "{} numlock {sc}", l.name);
        }
        // Num Lock on: the keypad's digit keys (D406).
        assert_eq!(l.vk_of_scan(0x47, true, false), 0x67);
        assert_eq!(l.vk_of_scan(0x53, true, false), 0x6E);
        assert_eq!(l.vk_of_scan(0x47, true, true), 0x24);
        assert_eq!(l.vk_of_scan(0xE047, true, false), 0x24);
    }
}

#[test]
fn translate_message_sequences_of_run_r2() {
    // `tm-usx-*`: the dead state shared across TranslateMessage calls,
    // through key-ups and Shift, kept by a key without a character.
    let l = layout("usx");
    let mut st: DeadState = None;
    let mut key = |vk: u8, sc: u32, state: &str| put(&l.to_unicode(vk, sc, &ks(state), 8, 0, &mut st));
    assert_eq!(key(0xDE, 0x28, "n"), "-1:0x27");
    assert_eq!(key(b'E', 0x12, "n"), "1:0xe9");
    assert_eq!(key(0xDE, 0x28, "n"), "-1:0x27");
    assert_eq!(key(b'X', 0x2D, "n"), "2:0x27.0x78");
    assert_eq!(key(0xC0, 0x29, "n"), "-1:0x60");
    assert_eq!(key(0xC0, 0x8029, "n"), "0");
    assert_eq!(key(0x10, 0x2A, "s"), "0");
    assert_eq!(key(b'A', 0x1E, "n"), "1:0xe0");
    assert_eq!(key(0xC0, 0x29, "s"), "-1:0x7e");
    assert_eq!(key(0x25, 0x14B, "n"), "0");
    assert_eq!(key(b'N', 0x31, "n"), "1:0xf1");
    let it = layout("it");
    let mut st: DeadState = None;
    let mut key = |vk: u8, state: &str| put(&it.to_unicode(vk, 0x1A, &ks(state), 8, 0, &mut st));
    assert_eq!(key(0xBA, "n"), "1:0xe8");
    assert_eq!(key(0xBA, "s"), "1:0xe9");
    assert_eq!(key(0xBA, "ca"), "1:0x5b");
    assert_eq!(key(0xBA, "sca"), "1:0x7b");
    assert_eq!(key(0xBA, "c"), "1:0x1b");
}

#[test]
fn lparam_bits_of_run_r1() {
    use crate::lparam::make;
    assert_eq!(make(1, 0x1E, false, false, false, false), 0x001E_0001);
    assert_eq!(make(1, 0x1E, false, false, false, true), 0xC01E_0001);
    assert_eq!(make(1, 0x38, false, true, false, false), 0x2038_0001);
    assert_eq!(make(1, 0x38, true, false, false, true), 0xC138_0001);
    assert_eq!(make(1, 0x1D, false, true, false, true), 0xE01D_0001);
    assert_eq!(make(3, 0x30, false, false, false, false), 0x0030_0003);
    assert_eq!(make(1, 0x4D, true, false, false, false), 0x014D_0001);
}

/// SDL's keymap for a compositor layout typing what `l`'s table types: a
/// dead key shows its key's US character, a key without AltGr its plain
/// keycode, and the ISO key `<` and `>` (xkb's `pc` symbols).
fn sdl_keymap(l: &Layout) -> Vec<crate::keymap::Entry> {
    let us = layout("us");
    let mut out = Vec::new();
    for &hid in crate::scan::HID_CHARACTER_KEYS.iter() {
        let sc = crate::scan::from_hid(hid).unwrap();
        let vk = l.vk_of_scan(sc, false, false);
        let at = |col: usize| {
            let o = l.out(vk, col);
            let o = if o.rc == -1 { us.out(us.vk_of_scan(sc, false, false), col) } else { o };
            if o.rc == 1 { u32::from(o.units[0]) } else { 0x4000_0000 | u32::from(hid) }
        };
        let plain = at(0);
        let altgr = if l.out(vk, 5).rc == 1 { at(5) } else { plain };
        // xkb's `pc` ISO key; without level 3 SDL repeats its plain `<`.
        let iso_altgr = if l.out(vk, 5).rc == 1 { altgr } else { 0x3C };
        let keys = if sc == 0x56 { [0x3C, 0x3E, iso_altgr] } else { [plain, at(1), altgr] };
        out.push(crate::keymap::Entry { hid, keys });
    }
    out
}

#[test]
fn keymaps_match_their_tables() {
    use crate::keymap::matching;
    for name in ["us", "usx", "it"] {
        let m = matching(&sdl_keymap(layout(name)));
        assert_eq!(m.layout.name, name);
        assert!(!m.unknown());
    }
    // Nothing reported: no table can be checked.
    assert!(matching(&[]).unknown());
}

#[test]
fn an_unknown_layout_keeps_us_with_its_letters_moved() {
    use crate::keymap::matching;
    // German's Y and Z: plain and Shift disagree with every table.
    let mut de = sdl_keymap(layout("us"));
    for e in de.iter_mut() {
        match e.hid {
            28 => e.keys = [u32::from('z'), u32::from('Z'), u32::from('z')],
            29 => e.keys = [u32::from('y'), u32::from('Y'), u32::from('y')],
            _ => {}
        }
    }
    let m = matching(&de);
    assert!(m.unknown());
    assert_eq!(m.layout.name, "us");
    assert_eq!(m.vk_of_scan(0x15, false, false), b'Z');
    assert_eq!(m.vk_of_scan(0x2C, false, false), b'Y');
    assert_eq!(m.vk_of_scan(0x1E, false, false), b'A');
    assert_eq!(m.vk_of_scan(0xE04B, false, false), 0x25);
    // No level-3 character of its own: no AltGr (D419).
    assert!(!m.altgr());
    // German's AltGr+Q is @: the right Alt is AltGr.
    for e in de.iter_mut().filter(|e| e.hid == 20) {
        e.keys[2] = u32::from('@');
    }
    let m = matching(&de);
    assert!(m.unknown() && m.altgr());
    // A table keeps its own answer.
    assert!(matching(&sdl_keymap(layout("it"))).altgr());
    assert!(!matching(&sdl_keymap(layout("us"))).altgr());
}

#[test]
fn hid_usages_reach_their_scan_codes() {
    use crate::scan::{HID_CHARACTER_KEYS, from_hid};
    assert_eq!(from_hid(4), Some(0x1E)); // A
    assert_eq!(from_hid(29), Some(0x2C)); // Z
    assert_eq!(from_hid(30), Some(0x02)); // 1
    assert_eq!(from_hid(39), Some(0x0B)); // 0
    assert_eq!(from_hid(50), Some(0x2B));
    assert_eq!(from_hid(100), Some(0x56));
    assert_eq!(from_hid(40), None); // Enter
    // Every key the keymap asks for has its own scan code.
    let mut seen: Vec<u16> = HID_CHARACTER_KEYS.iter().map(|h| from_hid(*h).unwrap()).collect();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), HID_CHARACTER_KEYS.len());
}

/// A C expression of the probe's `tm_case` calls: `|`-joined terms, each a
/// number, a character literal, a name, or `(x << n)`.
fn c_expr(e: &str) -> u64 {
    let names: &[(&str, u64)] = &[
        ("S", 1),
        ("C", 2),
        ("A", 4),
        ("K", 8),
        ("N", 16),
        ("WM_KEYDOWN", 0x100),
        ("WM_KEYUP", 0x101),
        ("WM_CHAR", 0x102),
        ("WM_SYSKEYDOWN", 0x104),
        ("WM_SYSKEYUP", 0x105),
        ("WM_IME_KEYDOWN", 0x290),
        ("WM_USER", 0x400),
        ("VK_BACK", 0x08),
        ("VK_TAB", 0x09),
        ("VK_CLEAR", 0x0C),
        ("VK_RETURN", 0x0D),
        ("VK_SHIFT", 0x10),
        ("VK_MENU", 0x12),
        ("VK_ESCAPE", 0x1B),
        ("VK_SPACE", 0x20),
        ("VK_LEFT", 0x25),
        ("VK_DELETE", 0x2E),
        ("VK_NUMPAD5", 0x65),
        ("VK_MULTIPLY", 0x6A),
        ("VK_DECIMAL", 0x6E),
        ("VK_DIVIDE", 0x6F),
        ("VK_F1", 0x70),
        ("VK_OEM_1", 0xBA),
        ("VK_OEM_MINUS", 0xBD),
        ("VK_OEM_3", 0xC0),
        ("VK_OEM_4", 0xDB),
        ("VK_OEM_5", 0xDC),
        ("VK_OEM_7", 0xDE),
        ("VK_OEM_102", 0xE2),
        ("VK_PACKET", 0xE7),
    ];
    let e = e.replace("(LPARAM)", "").replace("ULL", "");
    e.split('|')
        .map(|t| {
            let t = t.trim().trim_start_matches('(').trim_end_matches(')').trim();
            if let Some((v, n)) = t.split_once("<<") {
                return c_expr(v) << c_expr(n);
            }
            if let Some(c) = t.strip_prefix('\'') {
                return u64::from(c.as_bytes()[0]);
            }
            if let Some(h) = t.strip_prefix("0x") {
                return u64::from_str_radix(h, 16).unwrap();
            }
            if t.as_bytes()[0].is_ascii_digit() {
                return t.parse().unwrap();
            }
            names.iter().find(|(n, _)| *n == t).unwrap_or_else(|| panic!("name {t}")).1
        })
        .fold(0, |a, b| a | b)
}

#[test]
fn every_translate_message_case_of_run_r2() {
    use crate::translate::translate;
    const PROBE: &str = include_str!("../../../tests/guest-progs/m9_keyboard_probe.c");
    let mut dead: DeadState = None;
    let mut current = "";
    let mut n = 0;
    for call in PROBE.lines().filter_map(|l| l.trim().strip_prefix("tm_case(\"")) {
        let (name, rest) = call.split_once('"').unwrap();
        let args: Vec<&str> = rest.trim_start_matches(',').trim_end_matches(");").split(", ").map(str::trim).collect();
        let st = c_expr(args[0]);
        let (message, wp, lp) = (c_expr(args[1]) as u32, c_expr(args[2]), c_expr(args[3]));
        let lay = if name.starts_with("usx-") {
            "usx"
        } else if name.starts_with("it-") {
            "it"
        } else {
            "us"
        };
        if lay != current {
            // ActivateKeyboardLayout between the groups clears the state.
            current = lay;
            dead = None;
        }
        let mut keys = [0u8; 256];
        if st & 1 != 0 {
            keys[0x10] = 0x80;
            keys[0xA0] = 0x80;
        }
        if st & 2 != 0 {
            keys[0x11] = 0x80;
            keys[0xA2] = 0x80;
        }
        if st & 4 != 0 {
            keys[0x12] = 0x80;
            keys[if st & 2 != 0 { 0xA5 } else { 0xA4 }] = 0x80;
        }
        if st & 8 != 0 {
            keys[0x14] = 1;
        }
        if st & 16 != 0 {
            keys[0x90] = 1;
        }
        let posts = translate(layout(lay), message, wp, lp, &keys, &mut dead);
        let got: Vec<String> = posts
            .as_slice()
            .iter()
            .map(|(m, c, l)| {
                let tag = match *m {
                    0x102 => "ch",
                    0x103 => "dch",
                    0x106 => "sch",
                    _ => "sdch",
                };
                std::format!("A.{tag}:{c:#x},{l:#x}")
            })
            .collect();
        let got = if got.is_empty() { "-".to_string() } else { got.join(" ") };
        let line = lines(&std::format!("tm-{name}")).next().unwrap_or_else(|| panic!("tm-{name}"));
        let want = line.split_whitespace().skip(2).collect::<Vec<_>>().join(" ");
        assert_eq!(got, want, "tm-{name}");
        n += 1;
    }
    assert!(n > 80, "{n} cases");
}
