//! M9 Task 46 (D752): window-bridge operation 117, UNISCRIBE, through the
//! gate's decoding. The shaping cases use the t46_usp10 case's own font
//! (tools/gdi/make_test_fonts.py --shape), installed in the engine by the
//! test: at a 16-pixel em, 64 font units are one pixel. No system font
//! takes part.
use super::*;
use guest_mem::GuestPtr;
use nt_types::abi::{Abc, GOffset, LogFontW, ScriptAnalysis, ScriptItem, ScriptLogAttr, ScriptVisAttr, usp};
use nt_types::window::{self as op, WindowCall, WindowResult, uniscribe as sel};

const SHAPE_FONT: &[u8] = include_bytes!("../../../../../tests/conformance/t46_usp10/minwine-shape.ttf");

/// The bridge's value and Win32 error.
fn bridge(t: &T, args: &[u64]) -> (u64, u32) {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut call = WindowCall::default();
    call.args[..args.len()].copy_from_slice(args);
    t.mem.write_pod(GuestPtr::new(at), &call).unwrap();
    let st = t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(op::UNISCRIBE), at, out]));
    assert_eq!(st, NtStatus::SUCCESS);
    let r = t.mem.read_pod(GuestPtr::<WindowResult>::new(out)).unwrap();
    (r.value, r.error)
}

fn hr(v: u32) -> (u64, u32) {
    (u64::from(v), 0)
}

/// `s` as UTF-16 at `at`; its length.
fn put_text(t: &T, at: u64, s: &str) -> u64 {
    let u: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
    t.mem.write(at, &u).unwrap();
    (u.len() / 2) as u64
}

fn read<P: nt_types::abi::Plain>(t: &T, at: u64, n: usize) -> Vec<P> {
    (0..n).map(|i| t.mem.read_pod(GuestPtr::<P>::new(at + (i * P::SIZE) as u64)).unwrap()).collect()
}

fn analysis(script: u16, rtl: bool) -> ScriptAnalysis {
    let mut a = ScriptAnalysis::default();
    a.set_script(script);
    a.set_rtl(u16::from(rtl));
    a.s.set_bidi_level(u16::from(rtl));
    a
}

/// A first note of `row` (the limit was not logged before).
fn first_note(t: &T, row: &str) -> bool {
    lock(&t.rt.windows).input.note_restriction(row)
}

#[test]
fn task_46_uniscribe_itemizes_breaks_lays_out_and_refuses() {
    let t = T::new("window-task46-uniscribe");
    let (chars, items, n_out, ctl, state) =
        (t.page + 0x1000, t.page + 0x2000, t.page + 0x3000, t.page + 0x3100, t.page + 0x3200);
    // Full analysis (a zeroed SCRIPT_CONTROL and SCRIPT_STATE): "ab " at
    // level 0 in Latin, the Hebrew at level 1, then the terminal item.
    t.mem.write(ctl, &[0; 4]).unwrap();
    t.mem.write(state, &[0; 2]).unwrap();
    let n = put_text(&t, chars, "ab \u{5D0}\u{5D1}");
    assert_eq!(bridge(&t, &[sel::ITEMIZE, chars, n, 8, ctl, state, items, n_out]), hr(usp::S_OK));
    assert_eq!(t.mem.read_u32(n_out).unwrap(), 2);
    let it: Vec<ScriptItem> = read(&t, items, 3);
    assert_eq!(it.iter().map(|i| i.char_pos).collect::<Vec<_>>(), [0, 3, 5]);
    assert_eq!((it[0].a.script(), it[0].a.rtl(), it[0].a.s.bidi_level()), (75, 0, 0));
    assert_eq!((it[1].a.script(), it[1].a.rtl(), it[1].a.s.bidi_level()), (54, 1, 1));
    assert_eq!(it[2].a, ScriptAnalysis::default(), "the terminal item's analysis is zero");
    // Too few items: E_OUTOFMEMORY and nothing written.
    t.mem.write_u32(n_out, 77).unwrap();
    assert_eq!(bridge(&t, &[sel::ITEMIZE, chars, n, 1, ctl, state, items, n_out]), hr(usp::E_OUTOFMEMORY));
    assert_eq!(t.mem.read_u32(n_out).unwrap(), 77);
    assert_eq!(bridge(&t, &[sel::ITEMIZE, chars, 0, 8, 0, 0, items, n_out]), hr(usp::E_INVALIDARG));
    assert_eq!(bridge(&t, &[sel::ITEMIZE, chars, u64::from(u32::MAX), 8, 0, 0, items, n_out]), hr(usp::E_INVALIDARG));
    // A guest buffer that cannot be read: the bridge's own error.
    assert_eq!(bridge(&t, &[sel::ITEMIZE, 0x10, n, 8, 0, 0, items, n_out]), (0, 998));

    // ScriptBreak: a soft break before "cd", white space at the space.
    let n = put_text(&t, chars, "ab cd");
    let out = t.page + 0x4000;
    assert_eq!(bridge(&t, &[sel::BREAK, chars, n, out]), hr(usp::S_OK));
    let la: Vec<ScriptLogAttr> = read(&t, out, 5);
    let bit = |f: fn(&ScriptLogAttr) -> u8| la.iter().map(|a| char::from(b'0' + f(a))).collect::<String>();
    assert_eq!(bit(ScriptLogAttr::soft_break), "00010");
    assert_eq!(bit(ScriptLogAttr::white_space), "00100");
    assert_eq!(bit(ScriptLogAttr::char_stop), "11111");
    assert_eq!(bit(ScriptLogAttr::word_stop), "10010");
    assert!(first_note(&t, "usp10-dictionary-breaks"), "no Thai: the limit is not logged");

    // ScriptLayout (UAX #9 L2) with both maps and with neither.
    let levels = t.page + 0x5000;
    t.mem.write(levels, &[0, 1, 1, 0, 2]).unwrap();
    let (v2l, l2v) = (t.page + 0x5100, t.page + 0x5200);
    assert_eq!(bridge(&t, &[sel::LAYOUT, 5, levels, v2l, l2v]), hr(usp::S_OK));
    assert_eq!(read::<i32>(&t, v2l, 5), [0, 2, 1, 3, 4]);
    assert_eq!(read::<i32>(&t, l2v, 5), [0, 2, 1, 3, 4]);
    assert_eq!(bridge(&t, &[sel::LAYOUT, 5, levels, 0, 0]), hr(usp::S_OK));
    assert_eq!(bridge(&t, &[sel::LAYOUT, 0, levels, v2l, l2v]), hr(usp::E_INVALIDARG));
    assert_eq!(bridge(&t, &[sel::LAYOUT, 5, 0, v2l, l2v]), hr(usp::E_INVALIDARG));

    // ScriptGetLogicalWidths: a two-character cluster's 9 split 5 + 4.
    let (an, w, cl, dx) = (t.page + 0x6000, t.page + 0x6100, t.page + 0x6200, t.page + 0x6300);
    t.mem.write_pod(GuestPtr::new(an), &analysis(75, false)).unwrap();
    for (i, v) in [9i32, 8].iter().enumerate() {
        t.mem.write_pod(GuestPtr::new(w + 4 * i as u64), v).unwrap();
    }
    for (i, v) in [0u16, 0, 1].iter().enumerate() {
        t.mem.write_pod(GuestPtr::new(cl + 2 * i as u64), v).unwrap();
    }
    assert_eq!(bridge(&t, &[sel::LOGICAL_WIDTHS, an, 3, 2, w, cl, dx]), hr(usp::S_OK));
    assert_eq!(read::<i32>(&t, dx, 3), [5, 4, 8]);
    // S_OK in all cases (doc), writing nothing.
    t.mem.write(dx, &[0xAA; 12]).unwrap();
    assert_eq!(bridge(&t, &[sel::LOGICAL_WIDTHS, an, 0, 2, w, cl, dx]), hr(usp::S_OK));
    assert_eq!(bridge(&t, &[sel::LOGICAL_WIDTHS, 0, 3, 2, w, cl, dx]), hr(usp::S_OK));
    assert_eq!(t.mem.read_vec(dx, 12).unwrap(), [0xAA; 12]);

    // FONT: a handle that is not a DC.
    assert_eq!(bridge(&t, &[sel::FONT, 0x1234, t.page + 0x7000]), hr(usp::E_INVALIDARG));
    // An unknown selector.
    assert_eq!(bridge(&t, &[9]), (0, 87));
    // The operation gives the calling thread no message queue.
    assert!(!lock(&t.rt.windows).queues.has(t.rt.tid()));
}

#[test]
fn task_46_uniscribe_shapes_and_places_in_the_cases_font() {
    let t = T::new("window-task46-uniscribe-shape");
    assert_eq!(lock(&t.rt.fonts).add_font(SHAPE_FONT.to_vec(), false), 1);
    let lf = t.page + 0x1000;
    let face: Vec<u16> = "Minwine Shape".encode_utf16().collect();
    let mut f = LogFontW { height: -16, weight: 400, ..LogFontW::default() };
    f.face_name[..face.len()].copy_from_slice(&face);
    t.mem.write_pod(GuestPtr::new(lf), &f).unwrap();
    let (chars, an) = (t.page + 0x2000, t.page + 0x2100);
    let (g, c, va, gn) = (t.page + 0x3000, t.page + 0x3100, t.page + 0x3200, t.page + 0x3300);
    let (adv, off, abc) = (t.page + 0x4000, t.page + 0x4100, t.page + 0x4200);
    let shape = |s: &str, a: ScriptAnalysis, max: u64| {
        let n = put_text(&t, chars, s);
        t.mem.write_pod(GuestPtr::new(an), &a).unwrap();
        bridge(&t, &[sel::SHAPE, lf, chars, n, max, an, g, c, va, gn])
    };
    let place = |n: u64| bridge(&t, &[sel::PLACE, lf, g, n, va, an, adv, off, abc]);
    let glyphs = |n: usize| read::<u16>(&t, g, n);
    let starts = |n: usize| read::<ScriptVisAttr>(&t, va, n).iter().map(|v| v.cluster_start()).collect::<Vec<_>>();

    // A ligature: one glyph for "fi", one cluster for its two characters;
    // placed from the shaping memo.
    assert_eq!(shape("fia", analysis(75, false), 8), hr(usp::S_OK));
    assert_eq!(t.mem.read_u32(gn).unwrap(), 2);
    assert_eq!(glyphs(2), [6, 2]);
    assert_eq!(read::<u16>(&t, c, 3), [0, 0, 1]);
    assert_eq!(starts(2), [1, 1]);
    assert_eq!(place(2), hr(usp::S_OK));
    assert_eq!(read::<i32>(&t, adv, 2), [9, 8]);
    // Ink 1..8 and 10..16 of a 17-pixel run.
    assert_eq!(t.mem.read_pod(GuestPtr::<Abc>::new(abc)).unwrap(), Abc { a: 1, b: 15, c: 1 });
    // Too few glyphs: E_OUTOFMEMORY, nothing written.
    t.mem.write_u32(gn, 77).unwrap();
    assert_eq!(shape("fia", analysis(75, false), 1), hr(usp::E_OUTOFMEMORY));
    assert_eq!(t.mem.read_u32(gn).unwrap(), 77);

    // A combining mark: a diacritic in its base's cluster, placed by GPOS
    // (2 pixels back, 1 up).
    assert_eq!(shape("e\u{301}", analysis(75, false), 8), hr(usp::S_OK));
    assert_eq!(glyphs(2), [3, 10]);
    assert_eq!(read::<u16>(&t, c, 2), [0, 0]);
    let v: Vec<ScriptVisAttr> = read(&t, va, 2);
    assert_eq!((v[0].cluster_start(), v[1].cluster_start(), v[1].diacritic()), (1, 0, 1));
    assert_eq!(place(2), hr(usp::S_OK));
    assert_eq!(read::<i32>(&t, adv, 2), [8, 0]);
    assert_eq!(read::<GOffset>(&t, off, 2), [GOffset { du: 0, dv: 0 }, GOffset { du: -2, dv: 1 }]);

    // A Hebrew RTL item: glyphs in visual order, clusters counting down.
    assert_eq!(shape("\u{5D0}\u{5D1}\u{5D2}", analysis(54, true), 8), hr(usp::S_OK));
    assert_eq!(glyphs(3), [13, 12, 11]);
    assert_eq!(read::<u16>(&t, c, 3), [2, 1, 0]);
    assert_eq!(place(3), hr(usp::S_OK));
    assert_eq!(read::<i32>(&t, adv, 3), [6, 11, 8]);
    let abc_v: Abc = t.mem.read_pod(GuestPtr::new(abc)).unwrap();
    assert_eq!(abc_v.a + abc_v.b as i32 + abc_v.c, 25, "A + B + C is the total advance");

    // An Arabic item in a font without Arabic.
    assert_eq!(shape("\u{627}", analysis(4, true), 8), hr(usp::USP_E_SCRIPT_NOT_IN_FONT));
    // SCRIPT_UNDEFINED: the cmap's glyphs, .notdef for the Arabic letter.
    assert_eq!(shape("a\u{627}", analysis(usp::SCRIPT_UNDEFINED, false), 8), hr(usp::S_OK));
    assert_eq!(glyphs(2), [2, 0]);
    // A script number past minwine's table.
    assert_eq!(shape("a", analysis(900, false), 8), hr(usp::E_INVALIDARG));
    // fNoGlyphIndex: the units themselves; placed by the cmap's metrics.
    let mut a = analysis(75, false);
    a.set_no_glyph_index(1);
    assert_eq!(shape("ax", a, 8), hr(usp::S_OK));
    assert_eq!(glyphs(2), [u16::from(b'a'), u16::from(b'x')]);
    assert_eq!(place(2), hr(usp::S_OK));
    assert_eq!(read::<i32>(&t, adv, 2), [8, 10]);
    // Without the memo (glyphs never shaped): the metrics, zero offsets.
    t.mem.write_pod(GuestPtr::new(an), &analysis(75, false)).unwrap();
    for (i, v) in [7u16, 2].iter().enumerate() {
        t.mem.write_pod(GuestPtr::new(g + 2 * i as u64), v).unwrap();
    }
    t.mem.write(va, &[0; 4]).unwrap();
    assert_eq!(place(2), hr(usp::S_OK));
    assert_eq!(read::<i32>(&t, adv, 2), [10, 8]);
    assert_eq!(read::<GOffset>(&t, off, 2), [GOffset::default(); 2]);
    assert_eq!(place(0), hr(usp::E_INVALIDARG));
}
