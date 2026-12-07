use super::*;
use alloc::string::String;
use alloc::vec::Vec;

fn u(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// (iCharPos, ISO code, uBidiLevel, fRTL, fLayoutRTL) per item.
fn run(s: &str, control: Option<ScriptControl>, state: Option<ScriptState>) -> Vec<(i32, String, u16, u16, u16)> {
    itemize(&u(s), control, state)
        .items
        .iter()
        .map(|i| {
            let tag = script::tag_of(i.a.script()).map_or_else(String::new, |t| String::from_utf8(t.to_vec()).unwrap());
            (i.char_pos, tag, i.a.s.bidi_level(), i.a.rtl(), i.a.layout_rtl())
        })
        .collect()
}

fn ltr() -> (Option<ScriptControl>, Option<ScriptState>) {
    (Some(ScriptControl::default()), Some(ScriptState::default()))
}

fn rtl() -> (Option<ScriptControl>, Option<ScriptState>) {
    let mut s = ScriptState::default();
    s.set_bidi_level(1);
    (Some(ScriptControl::default()), Some(s))
}

fn it(pos: i32, tag: &str, level: u16, rtl: u16, layout: u16) -> (i32, String, u16, u16, u16) {
    (pos, String::from(tag), level, rtl, layout)
}

#[test]
fn latin_is_one_item() {
    let (c, s) = ltr();
    assert_eq!(run("Hello, world 42.", c, s), [it(0, "Latn", 0, 0, 0)]);
    let all = itemize(&u("Hello"), c, s);
    assert_eq!(all.items[0].a.logical_order(), 0, "doc: set FALSE by ScriptItemize");
    assert_eq!(all.items[0].a.no_glyph_index(), 0);
    assert_eq!(all.limits, 0);
}

#[test]
fn latin_then_hebrew_in_an_ltr_paragraph() {
    let (c, s) = ltr();
    // The space between L and R takes the paragraph's direction (N2):
    // level 0, so it joins the Latin item.
    assert_eq!(run("abc \u{5D0}\u{5D1}\u{5D2}", c, s), [it(0, "Latn", 0, 0, 0), it(4, "Hebr", 1, 1, 1)]);
}

#[test]
fn hebrew_then_latin_in_an_rtl_paragraph() {
    let (c, s) = rtl();
    assert_eq!(run("\u{5D0}\u{5D1} abc", c, s), [it(0, "Hebr", 1, 1, 1), it(3, "Latn", 2, 0, 0)]);
}

#[test]
fn arabic_is_rtl() {
    let (c, s) = ltr();
    assert_eq!(run("\u{633}\u{644}\u{627}\u{645}", c, s), [it(0, "Arab", 1, 1, 1)]);
    let (c, s) = rtl();
    assert_eq!(run("\u{633}\u{644}\u{627}\u{645}", c, s), [it(0, "Arab", 1, 1, 1)]);
}

#[test]
fn numbers_inside_rtl_text_are_ltr_items_laid_out_rtl() {
    let (c, s) = rtl();
    // European digits after R: level 2 (I2), their own item; the spaces
    // around them are R by N1 (EN counts as R) and stay at level 1.
    assert_eq!(
        run("\u{5D0}\u{5D1} 123 \u{5D2}", c, s),
        [it(0, "Hebr", 1, 1, 1), it(3, "Hebr", 2, 0, 1), it(6, "Hebr", 1, 1, 1)]
    );
    // Arabic-Indic digits (AN) in Arabic text: the same.
    assert_eq!(run("\u{639}\u{62F}\u{62F} \u{661}\u{662}", c, s), [it(0, "Arab", 1, 1, 1), it(4, "Arab", 2, 0, 1)]);
    // In an LTR paragraph, Arabic-Indic digits (script Arabic) after
    // Latin text are at level 2 (I1) but not read inside RTL text.
    let (c, s) = ltr();
    assert_eq!(run("ab \u{661}\u{662}", c, s), [it(0, "Latn", 0, 0, 0), it(3, "Arab", 2, 0, 0)]);
    // Digits in Latin text in an LTR paragraph stay in the Latin item.
    assert_eq!(run("abc 123 def", c, s), [it(0, "Latn", 0, 0, 0)]);
}

#[test]
fn control_characters_are_items_of_their_own() {
    let (c, s) = ltr();
    assert_eq!(
        run("a\tb\r\nc", c, s),
        [
            it(0, "Latn", 0, 0, 0),
            it(1, "Zyyy", 0, 0, 0),
            it(2, "Latn", 0, 0, 0),
            it(3, "Zyyy", 0, 0, 0),
            it(5, "Latn", 0, 0, 0)
        ]
    );
    // A space after a tab takes the script before the tab.
    assert_eq!(run("a\t b", c, s), [it(0, "Latn", 0, 0, 0), it(1, "Zyyy", 0, 0, 0), it(2, "Latn", 0, 0, 0)]);
}

#[test]
fn neutral_only_text_is_common() {
    let (c, s) = ltr();
    assert_eq!(run("12 + 3", c, s), [it(0, "Zyyy", 0, 0, 0)]);
}

#[test]
fn explicit_embeddings_follow_uax9() {
    let (c, s) = ltr();
    // a RLE b PDF c: b is L inside an RTL embedding, level 2 (X2, I1).
    // The controls X9 removes take the level before them (unicode-bidi).
    let r = itemize(&u("a\u{202B}b\u{202C}c"), c, s);
    let levels: Vec<u16> = r.items.iter().map(|i| i.a.s.bidi_level()).collect();
    let pos: Vec<i32> = r.items.iter().map(|i| i.char_pos).collect();
    assert_eq!(pos, [0, 2, 4]);
    assert_eq!(levels, [0, 2, 0]);
    // A right-to-left override makes Latin letters level 1.
    let r = run("x\u{202E}ab\u{202C}y", c, s);
    assert_eq!(r[1], it(2, "Latn", 1, 1, 1));
}

#[test]
fn without_control_and_state_the_script_decides_the_direction() {
    assert_eq!(run("abc \u{5D0}\u{5D1}\u{5D2}", None, None), [it(0, "Latn", 0, 0, 0), it(4, "Hebr", 1, 1, 1)]);
    // No bidi analysis: digits join the Hebrew around them.
    assert_eq!(run("\u{5D0} 12 \u{5D1}", None, None), [it(0, "Hebr", 1, 1, 1)]);
}

#[test]
fn override_direction_puts_everything_at_the_state_level() {
    let mut s = ScriptState::default();
    s.set_bidi_level(1);
    s.set_override_direction(1);
    let r = itemize(&u("abc"), Some(ScriptControl::default()), Some(s));
    assert_eq!(r.items.len(), 1);
    assert_eq!((r.items[0].a.rtl(), r.items[0].a.s.bidi_level()), (1, 1));
    assert_eq!(r.items[0].a.s.override_direction(), 1, "doc: s is a copy of the state");
}

#[test]
fn legacy_bidi_classes_make_plus_and_minus_neutral() {
    let (c, s) = rtl();
    // 1+2 is one number (ES between EN is EN, W4).
    assert_eq!(run("\u{5D0} 1+2", c, s), [it(0, "Hebr", 1, 1, 1), it(2, "Hebr", 2, 0, 1)]);
    let mut legacy = ScriptControl::default();
    legacy.set_legacy_bidi_class(1);
    // With '+' as ON between two numbers, it resolves to R (N1).
    assert_eq!(
        run("\u{5D0} 1+2", Some(legacy), s),
        [it(0, "Hebr", 1, 1, 1), it(2, "Hebr", 2, 0, 1), it(3, "Hebr", 1, 1, 1), it(4, "Hebr", 2, 0, 1)]
    );
}

#[test]
fn neutral_and_numeric_overrides_take_the_paragraph_direction() {
    let (_, s) = rtl();
    let mut c = ScriptControl::default();
    c.set_numeric_override(1);
    // Digits become R: one item at level 1.
    assert_eq!(run("\u{5D0} 12", Some(c), s), [it(0, "Hebr", 1, 1, 1)]);
    let (_, s) = ltr();
    let mut c = ScriptControl::default();
    c.set_neutral_override(1);
    // Spaces become L: the space between the Hebrew words is level 0.
    assert_eq!(
        run("\u{5D0} \u{5D1}", Some(c), s),
        [it(0, "Hebr", 1, 1, 1), it(1, "Hebr", 0, 0, 0), it(2, "Hebr", 1, 1, 1)]
    );
}

#[test]
fn inverted_bounds_treat_the_ends_as_the_other_direction() {
    let (c, s) = ltr();
    // "!" before Hebrew in an LTR paragraph: between sos (L) and R, it
    // takes the embedding direction (N2), level 0.
    assert_eq!(run("!\u{5D0}", c, s), [it(0, "Hebr", 0, 0, 0), it(1, "Hebr", 1, 1, 1)]);
    let mut inv = ScriptControl::default();
    inv.set_invert_pre_bound_dir(1);
    assert_eq!(run("!\u{5D0}", Some(inv), s), [it(0, "Hebr", 1, 1, 1)]);
    let mut inv = ScriptControl::default();
    inv.set_invert_post_bound_dir(1);
    assert_eq!(run("\u{5D0}!", Some(inv), s), [it(0, "Hebr", 1, 1, 1)]);
}

#[test]
fn standard_bidi_skips_bracket_pairs() {
    let (c, s) = ltr();
    // LTR paragraph, ב(ג)a: the pair encloses R only and R precedes it,
    // so N0 makes both brackets R: ")" stays in the Hebrew item.
    assert_eq!(run("\u{5D1}(\u{5D2})a", c, s), [it(0, "Hebr", 1, 1, 1), it(4, "Latn", 0, 0, 0)]);
    // Without bracket pairs ")" sits between R and L and takes the
    // embedding direction (N2): level 0, with the Latin text.
    let mut std_bidi = ScriptControl::default();
    std_bidi.set_use_standard_bidi(1);
    assert_eq!(run("\u{5D1}(\u{5D2})a", Some(std_bidi), s), [it(0, "Hebr", 1, 1, 1), it(3, "Latn", 0, 0, 0)]);
}

#[test]
fn link_flags_mark_the_string_s_ends() {
    let mut c = ScriptControl::default();
    c.set_link_string_before(1);
    c.set_link_string_after(1);
    let r = itemize(&u("\u{644}a\u{644}"), Some(c), Some(ScriptState::default()));
    let flags: Vec<(u16, u16)> = r.items.iter().map(|i| (i.a.link_before(), i.a.link_after())).collect();
    assert_eq!(flags, [(1, 0), (0, 0), (0, 1)]);
}

#[test]
fn surrogate_pairs_are_one_character() {
    let (c, s) = ltr();
    assert_eq!(run("a\u{10330}b", c, s), [it(0, "Latn", 0, 0, 0), it(1, "Goth", 0, 0, 0), it(3, "Latn", 0, 0, 0)]);
    // An unpaired surrogate is U+FFFD (Common): it joins its neighbour.
    let r = itemize(&[0x61, 0xD800, 0x62], c, s);
    assert_eq!(r.items.len(), 1);
}

#[test]
fn levels_above_31_keep_their_parity() {
    let (c, _) = ltr();
    let mut s = ScriptState::default();
    s.set_bidi_level(31);
    // Latin in a level-31 paragraph is at 32: stored as 30.
    let r = itemize(&u("a"), c, Some(s));
    assert_eq!(r.items[0].a.s.bidi_level(), 30);
    assert_eq!(r.items[0].a.rtl(), 0);
}

#[test]
fn declared_limits_are_reported() {
    let mut s = ScriptState::default();
    s.set_digit_substitute(1);
    s.set_inhibit_sym_swap(1);
    s.set_gcp_clusters(1);
    let r = itemize(&u("a"), Some(ScriptControl::default()), Some(s));
    assert_eq!(r.limits, LIMIT_DIGIT_SUBSTITUTION | LIMIT_SYM_SWAP | LIMIT_GCP_CLUSTERS);
}
