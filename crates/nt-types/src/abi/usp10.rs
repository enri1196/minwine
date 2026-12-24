//! Uniscribe's structures (`usp10.h`) that usp10.dll's seven functions
//! read and write (D752). A structure of bit fields is its storage word
//! with an accessor per field, bit 0 first, in the order MSVC and clang
//! lay them out (`docs/m9-evidence/task46-usp10/layout-records.txt`).

/// Accessors for bit fields of `$s`'s storage word `$w` (type `$t`):
/// `name()` reads the field, `set_name(v)` stores `v`'s low bits.
macro_rules! bit_fields {
    ($s:ident . $w:ident : $t:ty { $( $(#[$m:meta])* $get:ident, $set:ident: $lo:literal, $n:literal; )+ }) => {
        impl $s {
            $(
                $(#[$m])*
                #[must_use]
                pub const fn $get(&self) -> $t {
                    (self.$w >> $lo) & (<$t>::MAX >> (<$t>::BITS - $n))
                }

                pub const fn $set(&mut self, v: $t) {
                    let mask = (<$t>::MAX >> (<$t>::BITS - $n)) << $lo;
                    self.$w = (self.$w & !mask) | ((v << $lo) & mask);
                }
            )+
        }
    };
}

crate::abi_struct! {
    #[layout(size = 2, x86 = 0x2, no_padding, plain)]
    /// `SCRIPT_STATE`: a WORD of bit fields. Read by ScriptItemize,
    /// copied into each item's analysis.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScriptState {
        pub bits: u16 = 0 | 0x0,
    }
}

bit_fields!(ScriptState.bits: u16 {
    /// `uBidiLevel`, bits 0–4.
    bidi_level, set_bidi_level: 0, 5;
    override_direction, set_override_direction: 5, 1;
    inhibit_sym_swap, set_inhibit_sym_swap: 6, 1;
    char_shape, set_char_shape: 7, 1;
    digit_substitute, set_digit_substitute: 8, 1;
    inhibit_ligate, set_inhibit_ligate: 9, 1;
    display_zwg, set_display_zwg: 10, 1;
    arabic_num_context, set_arabic_num_context: 11, 1;
    gcp_clusters, set_gcp_clusters: 12, 1;
    reserved, set_reserved: 13, 1;
    engine_reserved, set_engine_reserved: 14, 2;
});

crate::abi_struct! {
    #[layout(size = 4, x86 = 0x4, no_padding, plain)]
    /// `SCRIPT_ANALYSIS`: a WORD of bit fields, then the item's
    /// `SCRIPT_STATE` at 2.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScriptAnalysis {
        pub bits: u16 = 0 | 0x0,
        pub s: ScriptState = 2 | 0x2,
    }
}

bit_fields!(ScriptAnalysis.bits: u16 {
    /// `eScript`, bits 0–9: the shaping engine's number (D752 §3).
    script, set_script: 0, 10;
    rtl, set_rtl: 10, 1;
    layout_rtl, set_layout_rtl: 11, 1;
    link_before, set_link_before: 12, 1;
    link_after, set_link_after: 13, 1;
    logical_order, set_logical_order: 14, 1;
    no_glyph_index, set_no_glyph_index: 15, 1;
});

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `SCRIPT_ITEM`: an item's first character and its analysis.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScriptItem {
        pub char_pos: i32 = 0 | 0x0,
        pub a: ScriptAnalysis = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 4, x86 = 0x4, no_padding, plain)]
    /// `SCRIPT_CONTROL`: a DWORD of bit fields, read by ScriptItemize.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScriptControl {
        pub bits: u32 = 0 | 0x0,
    }
}

bit_fields!(ScriptControl.bits: u32 {
    /// `uDefaultLanguage`, bits 0–15.
    default_language, set_default_language: 0, 16;
    context_digits, set_context_digits: 16, 1;
    invert_pre_bound_dir, set_invert_pre_bound_dir: 17, 1;
    invert_post_bound_dir, set_invert_post_bound_dir: 18, 1;
    link_string_before, set_link_string_before: 19, 1;
    link_string_after, set_link_string_after: 20, 1;
    neutral_override, set_neutral_override: 21, 1;
    numeric_override, set_numeric_override: 22, 1;
    legacy_bidi_class, set_legacy_bidi_class: 23, 1;
    merge_neutral_items, set_merge_neutral_items: 24, 1;
    use_standard_bidi, set_use_standard_bidi: 25, 1;
    reserved, set_reserved: 26, 6;
});

crate::abi_struct! {
    #[layout(size = 2, x86 = 0x2, no_padding, plain)]
    /// `SCRIPT_VISATTR`: a WORD of bit fields per glyph, written by
    /// ScriptShape.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScriptVisAttr {
        pub bits: u16 = 0 | 0x0,
    }
}

bit_fields!(ScriptVisAttr.bits: u16 {
    /// `uJustification`, bits 0–3 (`SCRIPT_JUSTIFY_*`).
    justification, set_justification: 0, 4;
    cluster_start, set_cluster_start: 4, 1;
    diacritic, set_diacritic: 5, 1;
    zero_width, set_zero_width: 6, 1;
    reserved, set_reserved: 7, 1;
    shape_reserved, set_shape_reserved: 8, 8;
});

crate::abi_struct! {
    #[layout(size = 1, x86 = 0x1, no_padding, plain)]
    /// `SCRIPT_LOGATTR`: a BYTE of bit fields per character, written by
    /// ScriptBreak.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScriptLogAttr {
        pub bits: u8 = 0 | 0x0,
    }
}

bit_fields!(ScriptLogAttr.bits: u8 {
    soft_break, set_soft_break: 0, 1;
    white_space, set_white_space: 1, 1;
    char_stop, set_char_stop: 2, 1;
    word_stop, set_word_stop: 3, 1;
    invalid, set_invalid: 4, 1;
    reserved, set_reserved: 5, 3;
});

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `GOFFSET`: a glyph's offset, written by ScriptPlace.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GOffset {
        pub du: i32 = 0 | 0x0,
        pub dv: i32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 0xc, no_padding, plain)]
    /// `ABC` (`wingdi.h`): a run's (or a character's) overhangs and ink
    /// width, written by ScriptPlace.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Abc {
        pub a: i32 = 0 | 0x0,
        pub b: u32 = 4 | 0x4,
        pub c: i32 = 8 | 0x8,
    }
}

/// `usp10.h`'s constants D752 uses.
pub mod usp {
    /// `SCRIPT_UNDEFINED`: an `eScript` that turns shaping off.
    pub const SCRIPT_UNDEFINED: u16 = 0;
    /// `USP_E_SCRIPT_NOT_IN_FONT`: `MAKE_HRESULT(SEVERITY_ERROR,
    /// FACILITY_ITF, 0x200)`.
    pub const USP_E_SCRIPT_NOT_IN_FONT: u32 = 0x8004_0200;
    /// `SCRIPT_JUSTIFY_NONE`.
    pub const JUSTIFY_NONE: u16 = 0;
    /// `SCRIPT_JUSTIFY_ARABIC_BLANK`.
    pub const JUSTIFY_ARABIC_BLANK: u16 = 1;
    /// `SCRIPT_JUSTIFY_BLANK`.
    pub const JUSTIFY_BLANK: u16 = 4;
    pub const S_OK: u32 = 0;
    pub const E_INVALIDARG: u32 = 0x8007_0057;
    pub const E_OUTOFMEMORY: u32 = 0x8007_000E;
    pub const E_PENDING: u32 = 0x8000_000A;
    pub const E_FAIL: u32 = 0x8000_4005;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn script_state_bits_are_in_clang_s_order() {
        let mut s = ScriptState::default();
        s.set_bidi_level(0x1F);
        assert_eq!(s.bits, 0x001F);
        s.set_bidi_level(0x21); // only five bits are kept
        assert_eq!(s.bidi_level(), 1);
        let one = |set: fn(&mut ScriptState, u16)| {
            let mut s = ScriptState::default();
            set(&mut s, 1);
            s.bits
        };
        let order: [fn(&mut ScriptState, u16); 10] = [
            ScriptState::set_override_direction,
            ScriptState::set_inhibit_sym_swap,
            ScriptState::set_char_shape,
            ScriptState::set_digit_substitute,
            ScriptState::set_inhibit_ligate,
            ScriptState::set_display_zwg,
            ScriptState::set_arabic_num_context,
            ScriptState::set_gcp_clusters,
            ScriptState::set_reserved,
            ScriptState::set_engine_reserved,
        ];
        for (i, set) in order.into_iter().enumerate() {
            assert_eq!(one(set), 1 << (5 + i), "field {i}");
        }
        let mut s = ScriptState::default();
        s.set_engine_reserved(3);
        assert_eq!(s.bits, 0xC000);
    }

    #[test]
    fn script_analysis_is_ten_bits_of_script_then_six_flags_then_the_state() {
        let mut a = ScriptAnalysis::default();
        a.set_script(0x3FF);
        assert_eq!(a.bits, 0x03FF);
        type Setter = fn(&mut ScriptAnalysis, u16);
        let flags: [(Setter, u16); 6] = [
            (ScriptAnalysis::set_rtl, 1 << 10),
            (ScriptAnalysis::set_layout_rtl, 1 << 11),
            (ScriptAnalysis::set_link_before, 1 << 12),
            (ScriptAnalysis::set_link_after, 1 << 13),
            (ScriptAnalysis::set_logical_order, 1 << 14),
            (ScriptAnalysis::set_no_glyph_index, 1 << 15),
        ];
        for (set, bit) in flags {
            let mut a = ScriptAnalysis::default();
            set(&mut a, 1);
            assert_eq!(a.bits, bit);
        }
        let mut item = ScriptItem { char_pos: 7, a: ScriptAnalysis::default() };
        item.a.set_script(75);
        item.a.set_rtl(1);
        item.a.s.set_bidi_level(1);
        let mut b = [0u8; 8];
        item.write_to(&mut b);
        assert_eq!(b, [7, 0, 0, 0, 75, 0x04, 1, 0]);
        assert_eq!(ScriptItem::read_from(&b), Some(item));
    }

    #[test]
    fn control_visattr_and_logattr_bits() {
        let mut c = ScriptControl::default();
        c.set_default_language(0x0409);
        c.set_use_standard_bidi(1);
        assert_eq!(c.bits, 0x0200_0409);
        let mut c = ScriptControl::default();
        c.set_context_digits(1);
        c.set_merge_neutral_items(1);
        assert_eq!(c.bits, (1 << 16) | (1 << 24));
        let mut v = ScriptVisAttr::default();
        v.set_justification(4);
        v.set_cluster_start(1);
        v.set_diacritic(1);
        v.set_zero_width(1);
        assert_eq!(v.bits, 0x0074);
        let mut l = ScriptLogAttr::default();
        l.set_char_stop(1);
        l.set_word_stop(1);
        assert_eq!(l.bits, 0x0C);
        l.set_soft_break(1);
        l.set_white_space(1);
        l.set_invalid(1);
        assert_eq!(l.bits, 0x1F);
    }

    #[test]
    fn goffset_and_abc_encode_little_endian() {
        let mut b = [0u8; 12];
        Abc { a: -1, b: 2, c: 3 }.write_to(&mut b);
        assert_eq!(b, [0xFF, 0xFF, 0xFF, 0xFF, 2, 0, 0, 0, 3, 0, 0, 0]);
        let mut g = [0u8; 8];
        GOffset { du: 1, dv: -2 }.write_to(&mut g);
        assert_eq!(g, [1, 0, 0, 0, 0xFE, 0xFF, 0xFF, 0xFF]);
    }
}
