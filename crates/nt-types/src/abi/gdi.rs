//! The GDI structures several guest DLL groups share (D688 rule 5):
//! `wingdi.h`, on x64. user32 reads them as gdi32's callers do; gdi32's
//! own unit (the step 7 audit's §A unit 10) types its sites onto the same
//! structs.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets minwine's code reads and writes today (named at each
//! struct). Holes and tail padding are named fields (`_pad*`), zero, as in
//! `user.rs`.

crate::abi_struct! {
    #[layout(size = 92, no_padding, plain)]
    /// `LOGFONTW` (`wingdi.h`). Today: nt-layer `imm.rs` `LOGFONT_SIZE`
    /// (92), which imm32's `LOGFONT_SIZE` repeats. Before: user32
    /// `dialog.rs` `create_font`, a `[u8; 92]` (height 0, weight 16, italic
    /// 20, charset 23, the face from 28).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogFontW {
        pub height: i32 = 0,
        pub width: i32 = 4,
        pub escapement: i32 = 8,
        pub orientation: i32 = 12,
        pub weight: i32 = 16,
        pub italic: u8 = 20,
        pub underline: u8 = 21,
        pub strike_out: u8 = 22,
        pub char_set: u8 = 23,
        pub out_precision: u8 = 24,
        pub clip_precision: u8 = 25,
        pub quality: u8 = 26,
        pub pitch_and_family: u8 = 27,
        /// `LF_FACESIZE` (32) units, NUL-terminated.
        pub face_name: [u16; 32] = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 60, no_padding, plain)]
    /// `TEXTMETRICW` (`wingdi.h`): eleven `LONG`s, four `WCHAR`s, five
    /// bytes and 3 bytes of tail padding. Before: the `[u8; 60]` buffers of
    /// user32 (`draw.rs` `metrics`: height 0, ascent 4, external leading
    /// 16, average width 20; `combo.rs`, `controls.rs`, `dialog.rs`,
    /// `edit.rs`, `listbox.rs`, `msgbox.rs`: the height) and comctl32
    /// (`ctl.rs` `extent`, `taskdialog.rs`: the height), which
    /// `nt_types::window::gdi_text::METRICS` fills. Today: the host's
    /// writer, `text::TextMetrics::to_w` (the longs from 0, the characters
    /// from 44, the bytes from 52), which part 2's §G unit 21 moves onto
    /// this struct.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TextMetricW {
        pub height: i32 = 0,
        pub ascent: i32 = 4,
        pub descent: i32 = 8,
        pub internal_leading: i32 = 12,
        pub external_leading: i32 = 16,
        pub ave_char_width: i32 = 20,
        pub max_char_width: i32 = 24,
        pub weight: i32 = 28,
        pub overhang: i32 = 32,
        pub digitized_aspect_x: i32 = 36,
        pub digitized_aspect_y: i32 = 40,
        pub first_char: u16 = 44,
        pub last_char: u16 = 46,
        pub default_char: u16 = 48,
        pub break_char: u16 = 50,
        pub italic: u8 = 52,
        pub underlined: u8 = 53,
        pub struck_out: u8 = 54,
        pub pitch_and_family: u8 = 55,
        pub char_set: u8 = 56,
        /// The tail padding; zero.
        pub _pad0: [u8; 3] = 57,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn text_metrics_decode_as_the_host_writes_them() {
        // `text::TextMetrics::to_w`'s layout: the longs from 0, the
        // characters from 44, the bytes from 52, 57..60 zero.
        let mut b = [0u8; 60];
        b[0..4].copy_from_slice(&16i32.to_le_bytes());
        b[20..24].copy_from_slice(&7i32.to_le_bytes());
        b[44..46].copy_from_slice(&0x20u16.to_le_bytes());
        b[56] = 1;
        let tm = TextMetricW::read_from(&b).expect("60 bytes");
        assert_eq!((tm.height, tm.ave_char_width, tm.first_char, tm.char_set), (16, 7, 0x20, 1));
        assert_eq!(tm._pad0, [0; 3]);
    }
}
