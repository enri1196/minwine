use super::*;
use guest_mem::VecMemory;

const TID: u32 = 7;

#[test]
fn stock_objects_handles_and_object_sizes() {
    let g = Gdi::new();
    for i in 0..=21 {
        assert_eq!(g.stock(i) != 0, i != 9, "{i}");
    }
    assert_eq!(g.stock(22), 0);
    assert_eq!(g.stock(-1), 0);
    // Run r1, stock-size-*.
    let size = |i| g.object_bytes(g.stock(i), 0, false, false).map(|x| x.0);
    assert_eq!(size(0), Ok(16));
    assert_eq!(size(6), Ok(16));
    assert_eq!(size(10), Ok(92));
    assert_eq!(size(15), Ok(2));
    assert_eq!(size(20), Err(err::INSUFFICIENT_BUFFER));
    assert_eq!(size(21), Ok(32));
    assert_eq!(g.object_bytes(g.stock(13), 0, false, true).map(|x| x.0), Ok(60));
    let (n, b) = g.object_bytes(g.stock(5), 16, true, false).unwrap();
    assert_eq!((n, b[0]), (16, 1));
}

#[test]
fn brushes_bitmaps_and_dcs_live_and_die_as_native_runs_show() {
    let mut g = Gdi::new();
    let base = g.live();
    let br = g.create_brush(0x00123456).unwrap();
    assert_eq!(g.object_bytes(br, 4, true, false).unwrap().0, 16);
    assert_eq!(g.delete_object(br), Ok(None));
    assert_eq!(g.delete_object(br), Err(0));
    assert_eq!(g.object_bytes(br, 16, true, false), Err(err::INVALID_PARAMETER));
    // CreateBitmap depths (run r1, bitmap-object-*).
    let bpp_of = |g: &mut Gdi, planes, bpp| {
        let h = g.create_bitmap(4, 4, planes, bpp, None).unwrap();
        let v = g.bitmap(h).unwrap().pixel.bpp();
        g.delete_object(h).unwrap();
        v
    };
    assert_eq!(bpp_of(&mut g, 1, 2), 4);
    assert_eq!(bpp_of(&mut g, 1, 0), 1);
    assert_eq!(bpp_of(&mut g, 2, 1), 4);
    assert_eq!(bpp_of(&mut g, 0, 1), 1);
    assert_eq!(g.create_bitmap(3, 4, 1, 33, None), Err(err::INVALID_PARAMETER));
    assert_eq!(g.create_bitmap(-4, 4, 1, 32, None), Err(err::INVALID_PARAMETER));
    assert_eq!(g.create_bitmap(0x7FFF_FFFF, 0x7FFF_FFFF, 1, 32, None), Err(err::INVALID_PARAMETER));
    let stock_bitmap = g.stock(STOCK_BITMAP);
    assert_eq!(g.create_bitmap(0, 0, 1, 32, None), Ok(stock_bitmap));
    let b24 = g.create_bitmap(3, 4, 1, 24, None).unwrap();
    let (n, bm) = g.object_bytes(b24, 32, true, false).unwrap();
    assert_eq!((n, u32::from_le_bytes(bm[12..16].try_into().unwrap())), (32, 10));

    // A memory DC starts with the stock bitmap; a selected bitmap is
    // deleted late; a second DC cannot take it.
    let mem = g.create_compatible_dc(0, TID).unwrap();
    let mem2 = g.create_compatible_dc(mem, TID).unwrap();
    assert_eq!(g.create_compatible_dc(0x1234, TID), Err(0));
    let cs = g.create_bitmap(5, 3, 1, 32, None).unwrap();
    let (prev, _) = g.select(mem, cs).unwrap();
    assert_eq!(prev, g.stock(STOCK_BITMAP));
    assert_eq!(g.select(mem2, cs), Err(0));
    assert_eq!(g.delete_object(cs), Ok(None));
    assert!(g.bitmap(cs).is_some());
    let (back, _) = g.select(mem, prev).unwrap();
    assert_ne!(back, cs);
    assert!(g.bitmap(cs).is_none());
    assert_eq!(g.delete_object(cs), Err(0));
    let black = g.stock(4);
    assert_eq!(g.select(0, black), Err(err::INVALID_HANDLE));
    assert_eq!(g.select(mem, 0x1234), Err(0));
    // A region selected into a 1x1 bitmap's DC is empty.
    let rg = g.create_rect_rgn(1, 2, 30, 40).unwrap();
    assert_eq!(g.select(mem, rg).unwrap().0, 1);
    assert_eq!(g.create_rect_rgn(-0x7FFF_FFFF, 0, 0, 0), Err(err::INVALID_PARAMETER));
    assert_eq!(g.delete_dc(mem2), Ok(None));
    assert_eq!(g.delete_dc(mem2), Err(0));
    assert_eq!(g.delete_dc(0), Err(err::INVALID_HANDLE));
    g.delete_dc(mem).unwrap();
    g.delete_object(rg).unwrap();
    // Nothing is left behind.
    let leftover = g.live() - base;
    assert_eq!(leftover, 1, "the 3x4 24 bpp bitmap");
}

#[test]
fn a_palette_stays_while_a_dc_has_it() {
    let mut g = Gdi::new();
    let dc = g.create_compatible_dc(0, TID).unwrap();
    let new = |g: &mut Gdi| g.create_palette(vec![[1, 2, 3, 0]; 2]).unwrap();
    let pal = new(&mut g);
    let was = g.select_palette(dc, pal).unwrap();
    assert_eq!(g.delete_object(pal), Err(0));
    assert_eq!(g.current_object(dc, 5), Ok(pal));
    assert_eq!(g.select_palette(dc, was), Ok(pal));
    assert_eq!(g.delete_object(pal), Ok(None));
    assert_eq!(g.delete_object(pal), Err(0));
    // It goes when its DC went before it.
    let pal = new(&mut g);
    g.select_palette(dc, pal).unwrap();
    g.delete_dc(dc).unwrap();
    assert_eq!(g.delete_object(pal), Ok(None));
    // A window's cached DC does not have it any more.
    let pal = new(&mut g);
    let d = g.window_dc(0x4d57_0000_0001_0001, None, false, TID).unwrap();
    g.select_palette(d, pal).unwrap();
    assert_eq!(g.delete_object(pal), Err(0));
    g.release_dc(d, TID).unwrap();
    assert_eq!(g.delete_object(pal), Ok(None));
}

#[test]
fn window_dcs_belong_to_their_thread_and_go_with_the_window() {
    let mut g = Gdi::new();
    let d = g.window_dc(0x4d57_0000_0001_0001, None, false, TID).unwrap();
    assert_eq!(g.release_dc(d, TID + 1), Err(err::DC_NOT_FOUND));
    let mem = g.create_compatible_dc(0, TID).unwrap();
    assert_eq!(g.release_dc(mem, TID), Err(err::DC_NOT_FOUND));
    assert!(g.live_dc(d).is_some() && g.live_dc(mem).is_some() && g.live_dc(0).is_none());
    assert_eq!(g.release_dc(d, TID), Ok(()));
    assert!(g.live_dc(d).is_none(), "kept for the window's next GetDC");
    assert_eq!(g.release_dc(d, TID), Err(0));
    let kept = g.window_dc(0x4d57_0000_0001_0001, None, false, TID).unwrap();
    g.windows_destroyed(&[0x4d57_0000_0001_0001]);
    assert!(g.live_dc(kept).is_none());
    let m = VecMemory::new();
    let black = g.stock(4);
    assert_eq!(g.fill_rect(kept, &m, &NoFrames, Rect::new(0, 0, 4, 4), black), Err(err::INVALID_HANDLE));
    assert_eq!(g.release_dc(kept, TID), Err(0));
    // The screen DC answers caps and cannot be drawn on.
    let s = g.window_dc(0, None, false, TID).unwrap();
    let disp = Display::plain(1024, 768, 64);
    assert_eq!(g.caps(s, 4, disp), Ok(271));
    assert_eq!(g.caps(s, 6, disp), Ok(203));
    assert_eq!(g.caps(0, 12, disp), Err(err::INVALID_HANDLE));
    assert_eq!(g.pat_blt(s, &m, &NoFrames, 0, 0, 1, 1, rop::BLACKNESS), Err(err::NOT_SUPPORTED));
}

/// D443: GetDCEx's DCX_NORESETATTRS keeps a released DC's attributes for
/// its next GetDC; the region the system owns goes at ReleaseDC.
#[test]
fn getdcex_keeps_attributes_and_deletes_its_region() {
    let mut g = Gdi::new();
    let w = 0x4d57_0000_0001_0001;
    let d = g.window_dc(w, None, false, TID).unwrap();
    g.dc_mut(d).unwrap().text_color = 0x030201;
    g.release_dc(d, TID).unwrap();
    let again = g.window_dc(w, None, false, TID).unwrap();
    assert_eq!((again, g.dc(again).unwrap().text_color), (d, 0), "reset");
    g.set_dc_extras(again, true, 0);
    g.dc_mut(again).unwrap().text_color = 0x030201;
    g.release_dc(again, TID).unwrap();
    let kept = g.window_dc(w, None, false, TID).unwrap();
    assert_eq!((kept, g.dc(kept).unwrap().text_color), (d, 0x030201), "kept");
    let r = g.create_rect_rgn(0, 0, 4, 4).unwrap();
    g.set_dc_extras(kept, false, r);
    assert!(g.region(r).is_some());
    g.release_dc(kept, TID).unwrap();
    assert!(g.region(r).is_none(), "deleted at ReleaseDC");
}

#[test]
fn a_dib_section_on_a_bad_pointer_is_an_error_not_a_crash() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    m.map(0x10000, 0x1000);
    let mut hdr = [0u8; 40];
    hdr[0..4].copy_from_slice(&40u32.to_le_bytes());
    hdr[4..8].copy_from_slice(&64i32.to_le_bytes());
    hdr[8..12].copy_from_slice(&(-64i32).to_le_bytes());
    hdr[12..14].copy_from_slice(&1u16.to_le_bytes());
    hdr[14..16].copy_from_slice(&32u16.to_le_bytes());
    m.write(0x10000, &hdr).unwrap();
    let info = Info::read(&m, 0x10000).unwrap();
    let s = dib::section(&info, 0, None).unwrap();
    assert_eq!(s.layout.size(), 64 * 64 * 4);
    // Bits nobody mapped (a freed or forged pointer).
    let h = g.add_section(s, 0x7000_0000).unwrap();
    let dc = g.create_compatible_dc(0, TID).unwrap();
    g.select(dc, h).unwrap();
    assert_eq!(g.pat_blt(dc, &m, &NoFrames, 0, 0, 8, 8, rop::WHITENESS), Err(err::INVALID_PARAMETER));
    let src = g.create_compatible_dc(0, TID).unwrap();
    let other = g.create_bitmap(8, 8, 1, 32, None).unwrap();
    g.select(src, other).unwrap();
    assert_eq!(
        g.stretch_blt(&m, &NoFrames, src, (0, 0, 8, 8), dc, (0, 0, 8, 8), rop::SRCCOPY, false),
        Err(err::INVALID_PARAMETER)
    );
    // Its deletion hands the bits back for gdi32 to free.
    let stock_bitmap = g.stock(STOCK_BITMAP);
    g.select(dc, stock_bitmap).unwrap();
    assert_eq!(g.delete_object(h), Ok(Some((0x7000_0000, 64 * 64 * 4))));
}

#[test]
fn twenty_thousand_rounds_leave_nothing() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let base = g.live();
    for i in 0..20_000 {
        let dc = g.create_compatible_dc(0, TID).unwrap();
        let bm = g.create_bitmap(8, 8, 1, 32, None).unwrap();
        let br = g.create_brush(i).unwrap();
        let rg = g.create_rect_rgn(0, 0, (i % 50) as i32, 3).unwrap();
        g.select(dc, bm).unwrap();
        g.select(dc, br).unwrap();
        g.pat_blt(dc, &m, &NoFrames, 0, 0, 8, 8, rop::PATCOPY).unwrap();
        g.delete_dc(dc).unwrap();
        g.delete_object(bm).unwrap();
        g.delete_object(br).unwrap();
        g.delete_object(rg).unwrap();
    }
    assert_eq!(g.live(), base);
}

/// M9 Task 26 (D385): the DC's text state and drawing through coverage.
#[test]
fn text_state_and_coverage() {
    use crate::blit::Coverage;
    use text::state;
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dc = g.create_compatible_dc(0, TID).unwrap();
    // Defaults: black text, a white opaque background, TA_TOP | TA_LEFT.
    assert_eq!(g.text_state(dc, state::TEXT_COLOR, None), Ok(0));
    assert_eq!(g.text_state(dc, state::BK_COLOR, None), Ok(0xFFFFFF));
    assert_eq!(g.text_state(dc, state::BK_MODE, None), Ok(2));
    assert_eq!(g.text_state(dc, state::TEXT_ALIGN, None), Ok(0));
    assert_eq!(g.text_state(dc, state::BK_MODE, Some(3)), Err(err::INVALID_PARAMETER));
    assert_eq!(g.text_state(0x1234, state::TEXT_COLOR, None), Err(err::INVALID_HANDLE));
    // Red text (COLORREF 0x0000FF) over a 4x1 black bitmap.
    assert_eq!(g.text_state(dc, state::TEXT_COLOR, Some(0x0000FF)), Ok(0));
    let bm = g.create_bitmap(4, 1, 1, 32, Some(&[0; 16])).unwrap();
    g.select(dc, bm).unwrap();
    let cov = Coverage { left: 1, top: 0, width: 2, height: 1, alpha: &[255, 128] };
    g.draw_text(dc, &m, &NoFrames, &cov, None, None).unwrap();
    let px = |g: &Gdi| match &g.bitmap(bm).unwrap().store {
        Store::Owned(v) => {
            v.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) & 0xFFFFFF).collect::<Vec<_>>()
        }
        _ => unreachable!(),
    };
    assert_eq!(px(&g), [0, 0xFF0000, 0x800000, 0]);
    // An opaque rectangle in the background colour, clipped.
    g.text_state(dc, state::BK_COLOR, Some(0x00FF00)).unwrap();
    let none = Coverage { left: 0, top: 0, width: 0, height: 0, alpha: &[] };
    g.draw_text(dc, &m, &NoFrames, &none, Some(Rect::new(0, 0, 4, 1)), Some(Rect::new(3, 0, 9, 9))).unwrap();
    assert_eq!(px(&g), [0, 0xFF0000, 0x800000, 0x00FF00]);
    // Fonts: a created one answers its LOGFONT; a DC starts with SYSTEM_FONT.
    let mut lf = [0u8; 92];
    lf[..4].copy_from_slice(&(-12i32).to_le_bytes());
    lf[28] = b'A';
    let typed = nt_types::abi::LogFontW::read_from(&lf).unwrap();
    let f = g.create_font(&typed).unwrap();
    assert_eq!(g.logfont(f), Some(typed));
    assert_eq!(g.object_bytes(f, 60, true, true).unwrap().1[28], b'A');
    assert_eq!(g.dc_logfont(dc), g.logfont(g.stock(13)).ok_or(0));
    g.select(dc, f).unwrap();
    assert_eq!(g.dc_logfont(dc), Ok(typed));
}

/// Text drawn on a DIB section (guest bits).
#[test]
fn coverage_on_a_dib_section() {
    use crate::blit::Coverage;
    let mut g = Gdi::new();
    let m = VecMemory::new();
    m.map(0x10000, 0x1000);
    m.map(0x20000, 0x1000);
    let mut hdr = [0u8; 40];
    hdr[0..4].copy_from_slice(&40u32.to_le_bytes());
    hdr[4..8].copy_from_slice(&4i32.to_le_bytes());
    hdr[8..12].copy_from_slice(&(-2i32).to_le_bytes());
    hdr[12..14].copy_from_slice(&1u16.to_le_bytes());
    hdr[14..16].copy_from_slice(&32u16.to_le_bytes());
    m.write(0x10000, &hdr).unwrap();
    let info = Info::read(&m, 0x10000).unwrap();
    let s = dib::section(&info, 0, None).unwrap();
    let h = g.add_section(s, 0x20000).unwrap();
    let dc = g.create_compatible_dc(0, TID).unwrap();
    g.select(dc, h).unwrap();
    let cov = Coverage { left: 1, top: 1, width: 1, height: 1, alpha: &[255] };
    g.text_state(dc, text::state::TEXT_COLOR, Some(0xFF)).unwrap();
    g.draw_text(dc, &m, &NoFrames, &cov, None, None).unwrap();
    let mut b = [0u8; 32];
    m.read(0x20000, &mut b).unwrap();
    assert_eq!(&b[20..24], &[0, 0, 0xFF, 0], "{b:?}");
}

/// The colours and pixels of a DIB section at its own depth, whatever colours
/// are the same (native run 52106714478, "4 bits: as file").
#[test]
fn get_dibits_keeps_the_colours_of_a_section() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    m.map(0x10000, 0x1000);
    m.map(0x20000, 0x1000);
    let mut head = [0u8; 40 + 64];
    for (at, v) in [(0, 40), (4, 5), (8, 2), (12, 1 | 4 << 16)] {
        head[at..at + 4].copy_from_slice(&u32::to_le_bytes(v));
    }
    head[40..48].copy_from_slice(&[0x10, 0x20, 0x30, 0, 0x80, 0, 0, 0]);
    let bits = [0x12, 0x34, 0x50, 0, 0x54, 0x32, 0x10, 0];
    m.write(0x10000, &head).unwrap();
    m.write(0x20000, &bits).unwrap();
    let info = Info::read(&m, 0x10000).unwrap();
    let h = g.add_section(dib::section(&info, 0, None).unwrap(), 0x20000).unwrap();
    let dc = g.create_compatible_dc(0, TID).unwrap();
    // Colours that are not the section's, to be replaced.
    m.write(0x10028, &[0xEE; 64]).unwrap();
    assert_eq!(g.get_dibits(&m, dc, h, 0, 2, 0x10100, 0x10000), Ok(2));
    let (mut colours, mut rows) = ([0u8; 64], [0u8; 8]);
    m.read(0x10028, &mut colours).unwrap();
    m.read(0x10100, &mut rows).unwrap();
    assert_eq!((&colours[..], rows), (&head[40..], bits));
    // Another depth of colours is still refused.
    m.write(0x1000E, &[8, 0]).unwrap();
    assert_eq!(g.get_dibits(&m, dc, h, 0, 2, 0x10100, 0x10000), Err(err::NOT_SUPPORTED));
}

/// M9 Task 26 (D387): GetSysColorBrush's shared brushes (run r3
/// help-syscolorbrush-*).
#[test]
fn a_changed_system_colour_changes_its_brush() {
    let mut g = Gdi::new();
    let brush = g.sys_color_brush(5);
    assert!(g.set_sys_color(5, 0x0012_3456) && g.set_sys_color(15, 7));
    assert_eq!((g.sys_color_brush(5), g.sys_color(5), g.sys_color(99)), (brush, 0x0012_3456, 0));
    assert_eq!(g.object_bytes(brush, 16, true, false).unwrap().1[4..8], 0x0012_3456u32.to_le_bytes());
    let later = g.sys_color_brush(15);
    assert_eq!(g.object_bytes(later, 16, true, false).unwrap().1[4..8], 7u32.to_le_bytes());
    assert!(!g.set_sys_color(31, 0));
}

#[test]
fn objects_are_counted_without_the_stock_ones() {
    let mut g = Gdi::new();
    assert_eq!(g.tally(), (0, 0));
    let a = g.create_bitmap(1, 1, 1, 1, None).unwrap();
    let b = g.create_bitmap(1, 1, 1, 1, None).unwrap();
    g.sys_color_brush(3);
    assert_eq!(g.tally(), (2, 2));
    g.delete_object(a).unwrap();
    g.delete_object(b).unwrap();
    g.create_bitmap(1, 1, 1, 1, None).unwrap();
    assert_eq!(g.tally(), (1, 2));
}

#[test]
fn system_colour_brushes() {
    let mut g = Gdi::new();
    let w = g.sys_color_brush(5);
    assert_ne!(w, 0);
    assert_eq!(g.sys_color_brush(5), w, "the same brush");
    assert_ne!(g.sys_color_brush(15), w);
    assert_eq!(g.sys_color_brush(99), 0);
    assert_eq!(g.sys_color_brush(-1), 0);
    // DeleteObject answers TRUE and the brush stays.
    assert!(g.delete_object(w).is_ok());
    assert_eq!(g.sys_color_brush(5), w);
    assert_eq!(g.object_bytes(w, 16, true, false).unwrap().1[4..8], SYS_COLORS[5].to_le_bytes());
}

/// One 16 x 16 top-level frame for window DCs.
struct OneFrame(std::cell::RefCell<Vec<u8>>);

impl Frames for OneFrame {
    fn frame(&self, _: u64, f: &mut dyn FnMut(&mut Surface) -> Result<Rect, Fault>) -> Option<Result<Rect, Fault>> {
        let mut bits = self.0.borrow_mut();
        let layout = Layout { width: 16, height: 16, stride: 64, top_down: true };
        let mut s = Surface { layout, pixel: &Pixel::Rgb32, bits: &mut *bits };
        Some(f(&mut s))
    }
}

/// A blit from a memory DC into a child window's DC lands at the child's
/// place in its top-level frame (D397: a dialog's icon was cut to the
/// overlap of the child's rectangle with the frame's corner).
#[test]
fn a_blit_into_a_child_dc_lands_at_the_childs_origin() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let frame = OneFrame(std::cell::RefCell::new(vec![0; 16 * 16 * 4]));
    let child = g.window_dc(0x4d57_0000_0002_0001, None, false, TID).unwrap();
    g.set_place(child, 0x4d57_0000_0001_0001, (9, 6), None);
    let mdc = g.create_compatible_dc(0, TID).unwrap();
    let red = [0x00u8, 0x00, 0xFF, 0x00].repeat(4 * 4);
    let b = g.create_bitmap(4, 4, 1, 32, Some(&red)).unwrap();
    g.select(mdc, b).unwrap();
    g.stretch_blt(&m, &frame, child, (0, 0, 4, 4), mdc, (0, 0, 4, 4), rop::SRCCOPY, false).unwrap();
    g.stretch_blt(&m, &frame, child, (0, 0, 2, 2), mdc, (0, 0, 4, 4), rop::SRCCOPY, true).unwrap();
    let bits = frame.0.borrow();
    let px = |x: usize, y: usize| u32::from_le_bytes(bits[(y * 16 + x) * 4..][..4].try_into().unwrap()) & 0xFF_FFFF;
    for y in 0..16 {
        for x in 0..16 {
            let inside = (9..13).contains(&x) && (6..10).contains(&y);
            assert_eq!(px(x, y), if inside { 0xFF0000 } else { 0 }, "({x}, {y})");
        }
    }
}

/// A blit reading a child window's DC takes the pixels at the child's place
/// in its frame (D398: ImageList_DragEnter saved nothing from a window DC
/// with an origin).
#[test]
fn a_blit_from_a_child_dc_reads_at_the_childs_origin() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let frame = OneFrame(std::cell::RefCell::new(vec![0; 16 * 16 * 4]));
    {
        let mut bits = frame.0.borrow_mut();
        for y in 6..10 {
            for x in 9..13 {
                bits[(y * 16 + x) * 4..][..4].copy_from_slice(&[0x00, 0xFF, 0x00, 0x00]);
            }
        }
    }
    let child = g.window_dc(0x4d57_0000_0002_0001, None, false, TID).unwrap();
    g.set_place(child, 0x4d57_0000_0001_0001, (9, 6), None);
    let mdc = g.create_compatible_dc(0, TID).unwrap();
    let b = g.create_bitmap(4, 4, 1, 32, None).unwrap();
    g.select(mdc, b).unwrap();
    g.stretch_blt(&m, &frame, mdc, (0, 0, 4, 4), child, (0, 0, 4, 4), rop::SRCCOPY, false).unwrap();
    let Store::Owned(v) = &g.bitmap(b).unwrap().store else { panic!("an owned bitmap") };
    for (i, p) in v.chunks(4).take(16).enumerate() {
        assert_eq!(p[..3], [0x00, 0xFF, 0x00], "pixel {i}");
    }
}

/// D438: a memory DC over an 8x8 32 bpp DDB, white.
fn white_dc(g: &mut Gdi, m: &VecMemory) -> Handle {
    let dc = g.create_compatible_dc(0, TID).unwrap();
    let bm = g.create_bitmap(8, 8, 1, 32, None).unwrap();
    g.select(dc, bm).unwrap();
    g.pat_blt(dc, m, &NoFrames, 0, 0, 8, 8, rop::WHITENESS).unwrap();
    dc
}

fn at(g: &mut Gdi, m: &VecMemory, dc: Handle, x: i32, y: i32) -> u32 {
    g.pixel(dc, m, &NoFrames, x, y, None).unwrap()
}

#[test]
fn d438_state_saves_restores_and_maps() {
    use dc::{point, state};
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let d = Display::plain(1024, 768, 60);
    let dc = white_dc(&mut g, &m);
    assert_eq!(g.dc_state(dc, state::ROP2, Some(7), d), Ok(13));
    assert_eq!(g.dc_state(dc, state::ROP2, Some(17), d), Err(err::INVALID_PARAMETER));
    assert_eq!(g.dc_state(dc, state::GRAPHICS_MODE, Some(3), d), Err(0));
    assert_eq!(g.save_dc(dc), Ok(1));
    g.dc_state(dc, state::ROP2, Some(1), d).unwrap();
    assert_eq!(g.dc_point(dc, point::VIEWPORT_ORG, 2, 3), Ok((0, 0)));
    assert_eq!(g.save_dc(dc), Ok(2));
    assert_eq!(g.restore_dc(dc, 3), Err(0));
    assert_eq!(g.restore_dc(dc, 1), Ok(None));
    assert_eq!(g.dc_state(dc, state::ROP2, None, d), Ok(7));
    assert_eq!(g.restore_dc(dc, -1), Err(0));
    // Origins: logical (1, 1) is device (3, 4).
    g.dc_point(dc, point::VIEWPORT_ORG, 2, 3).unwrap();
    let black = g.stock(4);
    g.fill_rect(dc, &m, &NoFrames, Rect::new(1, 1, 2, 2), black).unwrap();
    g.dc_point(dc, point::VIEWPORT_ORG, 0, 0).unwrap();
    assert_eq!((at(&mut g, &m, dc, 3, 4), at(&mut g, &m, dc, 1, 1)), (0, 0xFFFFFF));
    g.dc_point(dc, point::WINDOW_ORG, 5, 5).unwrap();
    assert_eq!(g.dp_to_lp(dc, &[(0, 0)]), Ok(vec![(5, 5)]));
    assert_eq!(g.dc_point(dc, point::OFFSET_WINDOW_ORG, 1, -1), Ok((5, 5)));
    assert_eq!(g.dp_to_lp(dc, &[(0, 0)]), Ok(vec![(6, 4)]));
    // The world transform needs GM_ADVANCED and an inverse.
    let m2 = xform::Matrix { m11: 2.0, ..xform::Matrix::IDENTITY };
    assert_eq!(g.set_world(dc, m2), Err(0));
    g.dc_state(dc, state::GRAPHICS_MODE, Some(2), d).unwrap();
    assert_eq!(g.set_world(dc, xform::Matrix { m11: 0.0, ..m2 }), Err(0));
    assert_eq!(g.set_world(dc, m2), Ok(()));
    assert_eq!(g.dc_state(dc, state::GRAPHICS_MODE, Some(1), d), Err(0));
}

#[test]
fn d438_regions_and_clipping() {
    use dc::{RGN_AND, RGN_COPY, RGN_DIFF, RGN_OR, RGN_XOR};
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dc = white_dc(&mut g, &m);
    let (a, b, d) = (
        g.create_rect_rgn(0, 0, 4, 4).unwrap(),
        g.create_rect_rgn(2, 2, 6, 6).unwrap(),
        g.create_rect_rgn(0, 0, 0, 0).unwrap(),
    );
    assert_eq!(g.combine_rgn(d, a, b, RGN_AND), Ok(region::SIMPLEREGION));
    assert_eq!(g.combine_rgn(d, a, b, RGN_OR), Ok(region::COMPLEXREGION));
    assert_eq!(g.combine_rgn(d, a, b, RGN_DIFF), Ok(region::COMPLEXREGION));
    assert_eq!(g.combine_rgn(d, a, 0, RGN_COPY), Ok(region::SIMPLEREGION));
    assert_eq!(g.combine_rgn(d, a, b, 9), Err(err::INVALID_PARAMETER));
    assert_eq!(g.combine_rgn(d, a, dc, RGN_OR), Err(err::INVALID_HANDLE));
    g.combine_rgn(d, a, b, RGN_XOR).unwrap();
    assert_eq!(g.select_clip(dc, d, RGN_COPY), Ok(region::COMPLEXREGION));
    let black = g.stock(4);
    g.fill_rect(dc, &m, &NoFrames, Rect::new(0, 0, 8, 8), black).unwrap();
    // GetPixel answers inside the clip only.
    assert_eq!(at(&mut g, &m, dc, 1, 1), 0);
    assert_eq!(g.pixel(dc, &m, &NoFrames, 3, 3, None), Err(0));
    assert_eq!(g.clip_box(dc, &NoFrames, Rect::default()), Ok((region::COMPLEXREGION, Rect::new(0, 0, 6, 6))));
    let got = g.create_rect_rgn(0, 0, 0, 0).unwrap();
    assert_eq!(g.get_clip(dc, got), Ok(1));
    assert_eq!(g.select_clip(dc, 0, RGN_AND), Err(0));
    assert_eq!(g.select_clip(dc, 0, RGN_COPY), Ok(region::SIMPLEREGION));
    assert_eq!(g.get_clip(dc, got), Ok(0));
    // One rectangle, and still COMPLEXREGION (run 51923981536).
    assert_eq!(g.clip_rect(dc, Rect::new(1, 1, 7, 7), false), Ok(region::COMPLEXREGION));
    assert_eq!(g.clip_rect(dc, Rect::new(3, 3, 5, 5), true), Ok(region::COMPLEXREGION));
    assert_eq!(g.rect_visible(dc, Rect::new(3, 3, 5, 5), &NoFrames, Rect::default()), Ok(false));
    assert_eq!(g.rect_visible(dc, Rect::new(0, 0, 2, 2), &NoFrames, Rect::default()), Ok(true));
    // A round region is a pixel short on the right and bottom.
    let rr = g.create_round_rgn(1, 1, 14, 10, 6, 4).unwrap();
    assert_eq!(g.region(rr).unwrap().bounds(), Rect::new(1, 1, 13, 9));
}

#[test]
fn d438_lines_shapes_brushes_and_pixels() {
    use dc::state;
    use shapes::Shape;
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let d = Display::plain(1024, 768, 60);
    let dc = white_dc(&mut g, &m);
    let red = g.create_pen(0, 1, 0x0000FF).unwrap();
    g.select(dc, red).unwrap();
    g.dc_point(dc, dc::point::MOVE_TO, 0, 0).unwrap();
    g.line_to(dc, &m, &NoFrames, 3, 0).unwrap();
    assert_eq!([0, 1, 2, 3].map(|x| at(&mut g, &m, dc, x, 0)), [0xFF, 0xFF, 0xFF, 0xFFFFFF]);
    assert_eq!(g.dc(dc).unwrap().cur, (3, 0));
    // XOR twice is nothing.
    g.dc_state(dc, state::ROP2, Some(7), d).unwrap();
    g.poly(dc, &m, &NoFrames, &[(0, 2), (4, 2)], false).unwrap();
    assert_eq!(at(&mut g, &m, dc, 1, 2), 0xFFFF00);
    g.poly(dc, &m, &NoFrames, &[(0, 2), (4, 2)], false).unwrap();
    assert_eq!(at(&mut g, &m, dc, 1, 2), 0xFFFFFF);
    g.dc_state(dc, state::ROP2, Some(13), d).unwrap();
    // A rectangle with the null pen fills a pixel less each way.
    let null = g.stock(8);
    let black = g.stock(4);
    g.select(dc, null).unwrap();
    g.select(dc, black).unwrap();
    g.shape(dc, &m, &NoFrames, Rect::new(4, 4, 7, 7), Shape::Rectangle).unwrap();
    assert_eq!((at(&mut g, &m, dc, 5, 5), at(&mut g, &m, dc, 6, 6)), (0, 0xFFFFFF));
    // Pixels: SetPixel answers the colour stored; outside is a failure.
    assert_eq!(g.pixel(dc, &m, &NoFrames, 7, 0, Some(0x00123456)), Ok(0x00123456));
    assert_eq!(g.pixel(dc, &m, &NoFrames, 9, 0, None), Err(0));
    // A hatch keeps its 8-pixel period and the brush origin moves it.
    let h = g.create_hatch_brush(0, 0).unwrap();
    g.fill_rect(dc, &m, &NoFrames, Rect::new(0, 0, 8, 8), h).unwrap();
    assert_eq!((at(&mut g, &m, dc, 0, 3), at(&mut g, &m, dc, 0, 4)), (0, 0xFFFFFF));
    g.dc_point(dc, dc::point::BRUSH_ORG, 0, 1).unwrap();
    g.fill_rect(dc, &m, &NoFrames, Rect::new(0, 0, 8, 8), h).unwrap();
    assert_eq!(at(&mut g, &m, dc, 0, 4), 0);
    assert_eq!(g.create_hatch_brush(6, 0), Err(0));
}

#[test]
fn d438_pens_palettes_tables_and_blending() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let p = g.create_pen(9, -3, 5).unwrap();
    let (n, b) = g.object_bytes(p, 16, true, false).unwrap();
    assert_eq!((n, b[0], b[4]), (16, 0, 3));
    assert_eq!(g.ext_create_pen(0, 2, (0, 0, 0), None), Err(err::INVALID_PARAMETER));
    assert_eq!(g.ext_create_pen(0x10008, 2, (0, 0, 0), None), Err(err::INVALID_PARAMETER));
    assert_eq!(g.ext_create_pen(0x10000, 5, (0, 0, 0), Some(&[3, 1])), Err(err::INVALID_PARAMETER));
    let e = g.ext_create_pen(0x10007, 5, (0, 0, 0), Some(&[3, 1])).unwrap();
    assert_eq!((e >> 16) & 0x7F, u64::from(kind::EXTPEN));
    assert_eq!(g.object_bytes(e, 0, false, false).map(|x| x.0), Ok(36));
    assert_eq!(g.object_bytes(e, 16, true, false).map(|x| x.0), Ok(0));
    // A palette selected: PALETTEINDEX and DIB_PAL_COLORS use it.
    let dc = white_dc(&mut g, &m);
    let pal = g.create_palette(vec![[1, 2, 3, 0], [4, 5, 6, 0]]).unwrap();
    assert_eq!(g.select_palette(dc, pal), Ok(g.stock(15)));
    assert_eq!(g.dc_palette(dc), Some(vec![0x010203, 0x040506]));
    let b = g.create_brush(0x0100_0001).unwrap();
    g.fill_rect(dc, &m, &NoFrames, Rect::new(0, 0, 1, 1), b).unwrap();
    assert_eq!(at(&mut g, &m, dc, 0, 0), 0x060504);
    assert_eq!(g.realize_palette(dc), Ok(0));
    assert_eq!(g.select_palette(dc, b), Err(0));
    // Colour tables need a DIB section of 8 bpp or fewer.
    assert_eq!(g.color_table(dc, 0, 1, None), Err(0));
    // Constant alpha 255 copies; 0 leaves the destination.
    let src = white_dc(&mut g, &m);
    let black = g.stock(4);
    g.fill_rect(src, &m, &NoFrames, Rect::new(0, 0, 8, 8), black).unwrap();
    g.alpha_blend(&m, &NoFrames, dc, (0, 0, 2, 2), src, (0, 0, 2, 2), 0x00_00_00_00).unwrap();
    assert_eq!(at(&mut g, &m, dc, 1, 1), 0xFFFFFF);
    g.alpha_blend(&m, &NoFrames, dc, (0, 0, 2, 2), src, (0, 0, 2, 2), 0x00_FF_00_00).unwrap();
    assert_eq!(at(&mut g, &m, dc, 1, 1), 0);
    assert_eq!(
        g.alpha_blend(&m, &NoFrames, dc, (0, 0, 2, 2), src, (7, 7, 2, 2), 0x00_FF_00_00),
        Err(err::INVALID_PARAMETER)
    );
    assert_eq!(
        g.alpha_blend(&m, &NoFrames, dc, (0, 0, 2, 2), src, (0, 0, 2, 2), 0x00_FF_00_01),
        Err(err::INVALID_PARAMETER)
    );
}

/// RECT, the font object's LOGFONTW and LOGFONTA copies, LOGBRUSH, LOGPEN
/// and EXTLOGPEN at `windef.h`'s and `wingdi.h`'s literal offsets: no case
/// checks GetObject's bytes field by field (D688 rule 13).
#[test]
fn object_answers_keep_their_sdk_bytes() {
    let r = Rect::new(-1, 2, 300, -4);
    assert_eq!(r.to_bytes(), [0xFF, 0xFF, 0xFF, 0xFF, 2, 0, 0, 0, 0x2C, 1, 0, 0, 0xFC, 0xFF, 0xFF, 0xFF]);
    assert_eq!(Rect::from_bytes(&r.to_bytes()), r);
    let mut g = Gdi::new();
    // LOGFONTW in, LOGFONTW and LOGFONTA (the face narrowed, `?` past
    // ASCII) out, each in a 128-byte answer.
    let mut lf = [0u8; 92];
    for (i, v) in (1..=28u8).enumerate() {
        lf[i] = v;
    }
    for (i, c) in [b'A' as u16, 0xE9, b'z' as u16].into_iter().enumerate() {
        lf[28 + 2 * i..30 + 2 * i].copy_from_slice(&c.to_le_bytes());
    }
    let f = g.create_font(&nt_types::abi::LogFontW::read_from(&lf).unwrap()).unwrap();
    let (n, w) = g.object_bytes(f, 200, true, false).unwrap();
    assert_eq!((n, &w[..92], &w[92..]), (128, &lf[..], &[0u8; 36][..]));
    let (n, a) = g.object_bytes(f, 200, true, true).unwrap();
    assert_eq!(n, 128);
    assert_eq!(&a[..28], &lf[..28]);
    assert_eq!(&a[28..32], &[b'A', b'?', b'z', 0]);
    assert!(a[32..].iter().all(|&b| b == 0));
    // LOGBRUSH: style 0, color 4, hatch 8.
    let br = g.create_brush(0x0012_3456).unwrap();
    let (_, b) = g.object_bytes(br, 16, true, false).unwrap();
    assert_eq!(b, [0, 0, 0, 0, 0x56, 0x34, 0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // LOGPEN: style 0, width (a POINT) 4, color 12.
    let p = g.create_pen(2, 7, 0x00AB_CDEF).unwrap();
    let (_, b) = g.object_bytes(p, 16, true, false).unwrap();
    assert_eq!(b, [2, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0xEF, 0xCD, 0xAB, 0]);
    // EXTLOGPEN: style 0, width 4, brush style 8, color 12, hatch 16,
    // entry count 24, the entries from 28.
    let e = g.ext_create_pen(0x10007, 5, (0, 0x0001_0203, 0), Some(&[3, 1])).unwrap();
    let (n, b) = g.object_bytes(e, 64, true, false).unwrap();
    let d = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    assert_eq!(n, 36);
    assert_eq!([d(0), d(4), d(8), d(12), d(24), d(28), d(32)], [0x10007, 5, 0, 0x0001_0203, 2, 3, 1]);
    assert_eq!(u64::from_le_bytes(b[16..24].try_into().unwrap()), 0);
}

/// BITMAP and DIBSECTION, GetObject's answers for a bitmap, at `wingdi.h`'s
/// literal offsets, and the BITMAPINFOHEADER and masks a section reports:
/// m9_gdi compares them with a native run, but no host test checks the
/// bytes field by field (D688 rule 13).
#[test]
fn bitmap_answers_keep_their_sdk_bytes() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    m.map(0x10000, 0x1000);
    m.map(0x20000, 0x1000);
    let le32 = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let le16 = |b: &mut Vec<u8>, at: usize, v: u16| b[at..at + 2].copy_from_slice(&v.to_le_bytes());
    // A 3 x -2, 16 bpp BI_RGB header, 11 and 13 pixels per metre.
    let mut hdr = vec![0u8; 40];
    le32(&mut hdr, 0, 40);
    le32(&mut hdr, 4, 3);
    le32(&mut hdr, 8, (-2i32) as u32);
    le16(&mut hdr, 12, 1);
    le16(&mut hdr, 14, 16);
    le32(&mut hdr, 24, 11);
    le32(&mut hdr, 28, 13);
    m.write(0x10000, &hdr).unwrap();
    let info = Info::read(&m, 0x10000).unwrap();
    let h = g.add_section(dib::section(&info, 0, None).unwrap(), 0x20000).unwrap();
    // BITMAP: type 0, width 4, height 8, width bytes 12, planes 16, bits
    // per pixel 18, the bits 24.
    let mut bm = vec![0u8; 32];
    le32(&mut bm, 4, 3);
    le32(&mut bm, 8, 2);
    le32(&mut bm, 12, 8);
    le16(&mut bm, 16, 1);
    le16(&mut bm, 18, 16);
    bm[24..32].copy_from_slice(&0x20000u64.to_le_bytes());
    // DIBSECTION: the BITMAP, the BITMAPINFOHEADER at 32 (size 0, width 4,
    // height 8 made positive, planes 12, bit count 14, compression 16 as
    // BI_BITFIELDS 5-5-5, image size 20, pixels per metre 24 and 28, the
    // colour counts 32 and 36), the masks at 72; section 88 and offset 96
    // zero.
    let mut ds = bm.clone();
    ds.resize(104, 0);
    le32(&mut ds, 32, 40);
    le32(&mut ds, 36, 3);
    le32(&mut ds, 40, 2);
    le16(&mut ds, 44, 1);
    le16(&mut ds, 46, 16);
    le32(&mut ds, 48, 3);
    le32(&mut ds, 52, 16);
    le32(&mut ds, 56, 11);
    le32(&mut ds, 60, 13);
    le32(&mut ds, 72, 0x7C00);
    le32(&mut ds, 76, 0x03E0);
    le32(&mut ds, 80, 0x001F);
    assert_eq!(g.object_bytes(h, 200, true, false), Ok((104, ds)));
    assert_eq!(g.object_bytes(h, 103, true, false), Ok((32, bm)));
    assert_eq!(g.object_bytes(h, 31, true, false), Ok((0, Vec::new())));
    assert_eq!(g.object_bytes(h, 0, false, false), Ok((32, Vec::new())));
    // A DDB: word-aligned rows and no bits pointer.
    let ddb = g.create_bitmap(3, 4, 1, 24, None).unwrap();
    let mut bm = vec![0u8; 32];
    le32(&mut bm, 4, 3);
    le32(&mut bm, 8, 4);
    le32(&mut bm, 12, 10);
    le16(&mut bm, 16, 1);
    le16(&mut bm, 18, 24);
    assert_eq!(g.object_bytes(ddb, 200, true, false), Ok((32, bm)));
}

/// D737: GdiTransparentBlt leaves the key colour's pixels alone, stretches
/// as COLORONCOLOR and refuses what GdiAlphaBlend refuses.
#[test]
fn d737_transparent_blt_skips_the_key_colour() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dst = white_dc(&mut g, &m);
    let black = g.stock(4);
    g.fill_rect(dst, &m, &NoFrames, Rect::new(0, 0, 8, 8), black).unwrap();
    // The source: red on its left half, white (the key) on its right.
    let src = white_dc(&mut g, &m);
    let red = g.create_brush(0x0000FF).unwrap();
    g.fill_rect(src, &m, &NoFrames, Rect::new(0, 0, 2, 4), red).unwrap();
    g.transparent_blt(&m, &NoFrames, dst, (0, 0, 4, 4), src, (0, 0, 4, 4), 0xFFFFFF).unwrap();
    assert_eq!(at(&mut g, &m, dst, 1, 1), 0x0000FF);
    assert_eq!(at(&mut g, &m, dst, 3, 3), 0, "the key colour is not drawn");
    // Stretched to twice the size: red over four columns.
    g.transparent_blt(&m, &NoFrames, dst, (0, 4, 8, 4), src, (0, 0, 4, 2), 0xFFFFFF).unwrap();
    assert_eq!((at(&mut g, &m, dst, 3, 5), at(&mut g, &m, dst, 4, 5)), (0x0000FF, 0));
    // Another key draws the white too.
    g.transparent_blt(&m, &NoFrames, dst, (4, 0, 4, 4), src, (0, 0, 4, 4), 0x0000FF).unwrap();
    assert_eq!((at(&mut g, &m, dst, 4, 0), at(&mut g, &m, dst, 7, 0)), (0, 0xFFFFFF));
    assert_eq!(g.transparent_blt(&m, &NoFrames, dst, (0, 0, -1, 2), src, (0, 0, 2, 2), 0), Err(err::INVALID_PARAMETER));
    assert_eq!(g.transparent_blt(&m, &NoFrames, dst, (0, 0, 2, 2), src, (7, 7, 2, 2), 0), Err(err::INVALID_PARAMETER));
    assert_eq!(g.transparent_blt(&m, &NoFrames, dst, (0, 0, 2, 2), 0x1234, (0, 0, 2, 2), 0), Err(err::INVALID_HANDLE));
}

/// D737: GdiGradientFill's rectangles and triangles on a memory DC, mapped
/// through the DC, and its argument errors.
#[test]
fn d737_gradient_fill_draws_rects_and_triangles() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dc = white_dc(&mut g, &m);
    let v = [(0, 0, [0, 0, 0]), (8, 1, [0xff00, 0, 0])];
    g.gradient_fill(&m, &NoFrames, dc, &v, &[[0, 1, 0]], 0).unwrap();
    assert_eq!(at(&mut g, &m, dc, 0, 0), 0);
    assert_eq!(at(&mut g, &m, dc, 4, 0), 0x00007F, "half way to red (COLORREF)");
    assert_eq!(at(&mut g, &m, dc, 4, 1), 0xFFFFFF, "the lower corner is excluded");
    let t = [(0, 2, [0, 0, 0xff00]), (8, 2, [0, 0, 0xff00]), (0, 8, [0, 0, 0xff00])];
    g.gradient_fill(&m, &NoFrames, dc, &t, &[[0, 1, 2]], 2).unwrap();
    assert_eq!((at(&mut g, &m, dc, 1, 3), at(&mut g, &m, dc, 7, 7)), (0xFF0000, 0xFFFFFF));
    assert_eq!(g.gradient_fill(&m, &NoFrames, dc, &t, &[[0, 1, 2]], 3), Err(err::INVALID_PARAMETER));
    assert_eq!(g.gradient_fill(&m, &NoFrames, dc, &t, &[[0, 1, 5]], 2), Err(err::INVALID_PARAMETER));
    assert_eq!(g.gradient_fill(&m, &NoFrames, dc, &t, &[], 2), Ok(()));
}

/// Guest memory that counts the direct copies it made (D1063), or declines
/// them all, so that every blit takes D741's buffer.
struct Counted {
    mem: VecMemory,
    direct: Option<std::sync::atomic::AtomicUsize>,
}

impl GuestMemory for Counted {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), guest_mem::MemError> {
        self.mem.read(addr, buf)
    }
    fn write(&self, addr: u64, data: &[u8]) -> Result<(), guest_mem::MemError> {
        self.mem.write(addr, data)
    }
    fn copy_direct(&self, source: (u64, u64), runs: &[guest_mem::CopyRun]) -> Option<Result<(), guest_mem::MemError>> {
        let n = self.direct.as_ref()?;
        let r = self.mem.copy_direct(source, runs);
        n.fetch_add(r.is_some() as usize, std::sync::atomic::Ordering::Relaxed);
        r
    }
}

/// A DIB section's shape: width, height (negative: top-down), bits per
/// pixel and the address of its bits.
type Section = (i32, i32, u16, u64);

/// One BitBlt between two DIB sections, clipped to a region of two
/// rectangles.
#[derive(Clone, Copy, Debug)]
struct Copy {
    dst: Section,
    src: Section,
    /// Selected into one DC, drawn onto itself.
    same: bool,
    /// x, y, w, h, sx, sy.
    at: [i32; 6],
    clip: [Rect; 2],
}

const DST_BITS: u64 = 0x10_0000;
const SRC_BITS: u64 = 0x20_0000;

/// What `c` answers and leaves in both bitmaps' memory, of which the first
/// `mapped` bytes exist; and the number of direct copies.
fn run_copy(c: &Copy, mapped: (usize, usize), direct: bool) -> (Result<(), Failed>, Vec<u8>, Vec<u8>, usize) {
    let mem = VecMemory::new();
    let fill = |n: usize, k: usize| (0..n).map(|i| ((i * 37 + k) >> 2) as u8).collect::<Vec<_>>();
    mem.map_bytes(DST_BITS, &fill(mapped.0, 5)).map_bytes(SRC_BITS, &fill(mapped.1, 900)).map(0x1000, 40 + 1024);
    let m = Counted { mem, direct: direct.then(Default::default) };
    let mut g = Gdi::new();
    let dc_of = |g: &mut Gdi, (w, h, bpp, bits): Section| {
        let mut hdr = [0u8; 40];
        hdr[0..4].copy_from_slice(&40u32.to_le_bytes());
        hdr[4..8].copy_from_slice(&w.to_le_bytes());
        hdr[8..12].copy_from_slice(&h.to_le_bytes());
        hdr[12..14].copy_from_slice(&1u16.to_le_bytes());
        hdr[14..16].copy_from_slice(&bpp.to_le_bytes());
        m.write(0x1000, &hdr).unwrap();
        let s = dib::section(&Info::read(&m, 0x1000).unwrap(), 0, None).unwrap();
        let bm = g.add_section(s, bits).unwrap();
        let dc = g.create_compatible_dc(0, TID).unwrap();
        g.select(dc, bm).unwrap();
        dc
    };
    let dst = dc_of(&mut g, c.dst);
    let src = if c.same { dst } else { dc_of(&mut g, c.src) };
    let [a, b] = c.clip.map(|r| g.create_rect_rgn(r.left, r.top, r.right, r.bottom).unwrap());
    g.combine_rgn(a, a, b, dc::RGN_OR).unwrap();
    g.select_clip(dst, a, dc::RGN_COPY).unwrap();
    let [x, y, w, h, sx, sy] = c.at;
    let r = g.stretch_blt(&m, &NoFrames, dst, (x, y, w, h), src, (sx, sy, w, h), rop::SRCCOPY, false);
    let n = m.direct.as_ref().map_or(0, |n| n.load(std::sync::atomic::Ordering::Relaxed));
    (r, m.mem.read_vec(DST_BITS, mapped.0).unwrap(), m.mem.read_vec(SRC_BITS, mapped.1).unwrap(), n)
}

/// D1063: a blit between DIB sections without the buffer gives what it gives
/// with it: over strides, orientations, offsets, clips, formats, bitmaps
/// that overlap, and bits that cannot be read or written.
#[test]
fn a_direct_copy_draws_what_the_buffered_one_does() {
    const ALL: usize = 0x8000;
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: i32| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as i32
    };
    let (mut directly, mut overlapping, mut unread, mut unwritten) = (0, 0, 0, 0);
    for i in 0..4000 {
        let bpp = [8, 16, 24, 32][next(4) as usize];
        let mut section = |bits| {
            let h = 2 + next(30);
            (2 + next(40), if next(2) == 0 { h } else { -h }, bpp, bits)
        };
        let (dst, mut src) = (section(DST_BITS), section(SRC_BITS));
        // Every fourth pair shares memory: another bitmap over part of it.
        let shared = i % 4 == 1;
        if shared {
            src.3 = DST_BITS + 4 * next(600) as u64;
        }
        let mut rect = || {
            let (l, t) = (next(30), next(20));
            Rect::new(l, t, l + 1 + next(40), t + 1 + next(30))
        };
        let clip = [rect(), rect()];
        let mut c = Copy { dst, src, same: i % 16 == 2, at: [0; 6], clip };
        c.at = [1 + next(8), next(8), 1 + next(30), 1 + next(24), next(4), next(4)];
        // Whole surfaces now and then: their rows make one run.
        if i % 8 == 3 {
            c.src = (dst.0, dst.1, bpp, src.3);
            c.at = [0, 0, dst.0, dst.1.abs(), 0, 0];
            c.clip = [Rect::new(0, 0, 100, 100); 2];
        }
        let mapped = match i % 8 {
            // Bits that end early: the source's, the destination's.
            4 if !c.same => (ALL, 1 + next(4000) as usize),
            6 => (1 + next(4000) as usize, ALL),
            _ => (ALL, ALL),
        };
        let old = run_copy(&c, mapped, false);
        let new = run_copy(&c, mapped, true);
        assert_eq!((&old.0, &old.1, &old.2), (&new.0, &new.1, &new.2), "{i}: {c:?} {mapped:?}");
        directly += new.3;
        overlapping += (shared && old.0.is_ok() && new.3 == 0) as usize;
        if old.0.is_err() && mapped.1 < ALL {
            assert_eq!(new.1, run_copy(&Copy { at: [0; 6], ..c }, mapped, false).1, "nothing drawn: {c:?}");
            unread += 1;
        }
        unwritten += (old.0.is_err() && new.3 == 1) as usize;
    }
    let seen = (directly, overlapping, unread, unwritten);
    assert!(directly > 500 && overlapping > 500 && unread > 50 && unwritten > 5, "{seen:?}");
}

/// The DC's 8 by 8 pixels, `#` where one is not white.
fn picture(g: &mut Gdi, m: &VecMemory, dc: Handle) -> [String; 8] {
    std::array::from_fn(|y| (0..8).map(|x| if at(g, m, dc, x, y as i32) == 0xFF_FFFF { '.' } else { '#' }).collect())
}

#[test]
fn d1139_regions_are_painted_framed_and_inverted() {
    use areas::paint;
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dc = white_dc(&mut g, &m);
    let red = g.create_brush(0xFF).unwrap();
    let r = g.create_rect_rgn(1, 1, 7, 6).unwrap();
    let paint = |g: &mut Gdi, op, brush, by| g.region_paint(dc, &m, &NoFrames, op, r, brush, by);
    paint(&mut g, paint::FRAME, red, (2, 1)).unwrap();
    let framed = ["........", ".######.", ".##..##.", ".##..##.", ".##..##.", ".######.", "........", "........"];
    assert_eq!(picture(&mut g, &m, dc), framed);
    // The inverse of the inside is black.
    paint(&mut g, paint::INVERT, 0, (0, 0)).unwrap();
    assert_eq!((at(&mut g, &m, dc, 3, 3), at(&mut g, &m, dc, 1, 1)), (0, 0xFFFF00));
    paint(&mut g, paint::FILL, red, (0, 0)).unwrap();
    assert_eq!((at(&mut g, &m, dc, 3, 3), at(&mut g, &m, dc, 0, 0)), (0xFF, 0xFFFFFF));
    // PaintRgn has the DC's own brush, white at first.
    paint(&mut g, paint::PAINT, 0, (0, 0)).unwrap();
    assert_eq!(picture(&mut g, &m, dc), ["........"; 8]);
    // A frame without a width, a brush or a region that is none.
    assert_eq!(paint(&mut g, paint::FRAME, red, (0, 1)), Err(0));
    assert_eq!(paint(&mut g, paint::FILL, dc, (0, 0)), Err(err::INVALID_HANDLE));
    assert_eq!(g.region_paint(dc, &m, &NoFrames, paint::FILL, red, red, (0, 0)), Err(err::INVALID_HANDLE));
    assert_eq!(g.region_paint(0x1234, &m, &NoFrames, paint::FILL, r, red, (0, 0)), Err(err::INVALID_HANDLE));
    // As wide as can be: the whole region.
    paint(&mut g, paint::FRAME, red, (i32::MAX, i32::MIN)).unwrap();
    assert_eq!(at(&mut g, &m, dc, 3, 3), 0xFF);
}

#[test]
fn d1139_a_flood_stops_at_the_border_or_the_surfaces_edge() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dc = white_dc(&mut g, &m);
    let red = g.create_brush(0xFF).unwrap();
    g.select(dc, red).unwrap();
    // A black diagonal wall, which 4-connected filling does not cross.
    for i in 0..8 {
        g.pixel(dc, &m, &NoFrames, i, 7 - i, Some(0)).unwrap();
    }
    let mut flood = |x, y, color, kind| g.flood_fill(dc, &m, &NoFrames, (x, y), color, kind);
    flood(0, 0, 0, 0).unwrap();
    // On the border's colour, on another surface, outside the DC, no DC.
    assert_eq!(flood(7, 0, 0, 0), Err(0));
    assert_eq!(flood(0, 0, 0xFFFFFF, 1), Err(0));
    assert_eq!(flood(8, 0, 0, 0), Err(0));
    assert_eq!(flood(i32::MIN, i32::MAX, 0, 0), Err(0));
    assert_eq!(g.flood_fill(1, &m, &NoFrames, (0, 0), 0, 0), Err(err::INVALID_HANDLE));
    for (x, y, want) in [(0, 0, 0xFF), (6, 0, 0xFF), (0, 6, 0xFF), (3, 4, 0), (7, 7, 0xFFFFFF), (7, 1, 0xFFFFFF)] {
        assert_eq!(at(&mut g, &m, dc, x, y), want, "{x} {y}");
    }
    let blue = g.create_brush(0xFF_0000).unwrap();
    g.select(dc, blue).unwrap();
    g.flood_fill(dc, &m, &NoFrames, (3, 3), 0xFF, 1).unwrap();
    assert_eq!((at(&mut g, &m, dc, 0, 0), at(&mut g, &m, dc, 7, 7)), (0xFF_0000, 0xFFFFFF));
}

#[test]
fn d1139_a_mask_chooses_between_two_operations() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dc = white_dc(&mut g, &m);
    let src = white_dc(&mut g, &m);
    g.pat_blt(src, &m, &NoFrames, 0, 0, 8, 8, rop::BLACKNESS).unwrap();
    // Two rows of a byte pair: 1010... and 0101...
    let mask = g.create_bitmap(8, 2, 1, 1, Some(&[0xAA, 0, 0x55, 0])).unwrap();
    // SRCCOPY where the mask is 1, the destination kept where it is 0.
    let rop4 = 0xAA00_0000 | rop::SRCCOPY;
    let mut blt =
        |at: (i32, i32, i32, i32), mask, from| g.mask_blt(&m, &NoFrames, dc, at, src, (0, 0), mask, from, rop4);
    blt((1, 2, 4, 2), mask, (0, 0)).unwrap();
    // A mask too small, of another depth, no size, a far place.
    assert_eq!(blt((0, 0, 8, 3), mask, (0, 0)), Err(err::INVALID_PARAMETER));
    assert_eq!(blt((0, 0, 1, 1), mask, (-1, 0)), Err(err::INVALID_PARAMETER));
    assert_eq!(blt((0, 0, 0, 1), mask, (0, 0)), Err(err::INVALID_PARAMETER));
    let _ = blt((i32::MAX - 1, i32::MAX, 4, 2), mask, (0, 0));
    let deep = g.create_bitmap(8, 8, 1, 32, None).unwrap();
    let bad = g.mask_blt(&m, &NoFrames, dc, (0, 0, 1, 1), src, (0, 0), deep, (0, 0), rop4);
    assert_eq!(bad, Err(err::INVALID_HANDLE));
    let want = ["........", "........", ".#.#....", "..#.#...", "........", "........", "........", "........"];
    assert_eq!(picture(&mut g, &m, dc), want);
}

#[test]
fn d1139_arcs_chords_and_pies_keep_their_part() {
    use shapes::{Close, Shape};
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dc = white_dc(&mut g, &m);
    let black = g.create_brush(0).unwrap();
    g.select(dc, black).unwrap();
    let mut draw = |close, from, to| {
        g.pat_blt(dc, &m, &NoFrames, 0, 0, 8, 8, rop::WHITENESS).unwrap();
        g.shape(dc, &m, &NoFrames, Rect::new(0, 0, 8, 8), Shape::Arc(close, from, to)).unwrap();
        picture(&mut g, &m, dc)
    };
    let inked = |p: &[String; 8], x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
        p[y].iter().map(|r| r[x.clone()].matches('#').count()).sum::<usize>()
    };
    // From the right counterclockwise to the top: the upper right quarter.
    let (right, top) = ((8, 4), (4, 0));
    let pie = draw(Close::Pie, right, top);
    let arc = draw(Close::Open, right, top);
    let chord = draw(Close::Chord, right, top);
    for p in [&pie, &arc, &chord] {
        assert_eq!(inked(p, 0..3, 0..8) + inked(p, 0..8, 5..8), 0, "{p:?}");
    }
    let count = |p| inked(p, 0..8, 0..8);
    // This small an arc is close to its chord.
    assert!(count(&arc) <= count(&chord) && count(&chord) < count(&pie), "{arc:?} {chord:?} {pie:?}");
    // The other way round it is the rest, and one direction twice is all.
    let rest = draw(Close::Pie, top, right);
    assert!(inked(&rest, 0..3, 0..8) > 10 && count(&rest) > count(&pie));
    let all = draw(Close::Pie, right, right);
    let ellipse = {
        g.shape(dc, &m, &NoFrames, Rect::new(0, 0, 8, 8), Shape::Ellipse).unwrap();
        picture(&mut g, &m, dc)
    };
    assert_eq!(all, ellipse);
}

#[test]
fn d1139_getters_answer_with_what_was_set() {
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dc = white_dc(&mut g, &m);
    for which in [dc::point::BRUSH_ORG, dc::point::MOVE_TO, dc::point::VIEWPORT_ORG, dc::point::WINDOW_ORG] {
        g.dc_point(dc, which, 3, -2).unwrap();
        assert_eq!(g.get_dc_point(dc, which), Ok((3, -2)));
        assert_eq!(g.get_dc_point(0x1234, which), Err(err::INVALID_HANDLE));
    }
    assert_eq!(g.get_dc_point(dc, 99), Err(err::INVALID_PARAMETER));
    g.dc_point(dc, dc::point::OFFSET_VIEWPORT_ORG, 2, 2).unwrap();
    assert_eq!(g.get_dc_point(dc, dc::point::VIEWPORT_ORG), Ok((5, 0)));
    assert_eq!(g.dc_place(dc), Ok((0, (0, 0))));

    let half = g.create_halftone_palette().unwrap();
    let (n, all) = g.palette_entries(half, 0, u32::MAX).unwrap();
    assert_eq!((n, all.len(), all[0], all[255]), (256, 256, [0; 4], [255, 255, 255, 0]));
    assert_eq!(g.palette_entries(half, 254, 9).unwrap().1.len(), 2);
    assert_eq!(g.palette_entries(half, u32::MAX, u32::MAX).unwrap().1.len(), 0);
    assert_eq!(g.palette_entries(dc, 0, 1), Err(err::INVALID_HANDLE));

    // 24 bits a pixel, three wide: rows of 10 bytes, the first on top.
    let bits: Vec<u8> = (0..20).collect();
    let b = g.create_bitmap(3, 2, 1, 24, Some(&bits)).unwrap();
    assert_eq!(g.bitmap_bits(&m, b, None), Ok((20, Vec::new())));
    let (n, got) = g.bitmap_bits(&m, b, Some(12)).unwrap();
    assert_eq!((n, &got[..9], &got[10..]), (20, &bits[..9], &bits[10..12]));
    assert_eq!(g.bitmap_bits(&m, b, Some(u32::MAX)).unwrap().1.len(), 20);
    assert_eq!(g.bitmap_bits(&m, dc, Some(1)), Err(0));
}

#[test]
fn d1200_extents_scale_a_dc_and_its_objects_have_types() {
    use dc::Extent;
    let mut g = Gdi::new();
    let m = VecMemory::new();
    let dc = white_dc(&mut g, &m);
    let mode = |g: &mut Gdi, v| g.dc_state(dc, dc::state::MAP_MODE, Some(v), Display::plain(1024, 768, 60)).unwrap();
    assert_eq!(g.dc_extent(dc, true, Extent::Set(5, 5)), Ok((1, 1)));
    assert_eq!(g.dc_extent(dc, true, Extent::Get), Ok((1, 1)));
    mode(&mut g, 8);
    g.dc_extent(dc, true, Extent::Set(2, 2)).unwrap();
    g.dc_extent(dc, false, Extent::Set(3, 5)).unwrap();
    assert_eq!(g.dc_extent(dc, false, Extent::Scale((2, 2), (1, 1))), Ok((3, 5)));
    assert_eq!(g.dc_scales(dc), Ok((3.0, 5.0, false)));
    assert_eq!(g.to_device(dc, 1, 1), Ok((3, 5)));
    assert_eq!(g.dc_extent(dc, false, Extent::Set(0, 5)), Err(err::INVALID_PARAMETER));
    assert_eq!(g.dc_extent(0x1234, false, Extent::Get), Err(err::INVALID_HANDLE));
    assert_eq!(g.dc_scales(0x1234), Err(err::INVALID_HANDLE));

    let screen = Rect::new(0, 0, 1024, 768);
    assert_eq!(g.point_visible(dc, 0, 0, &NoFrames, screen), Ok(true));
    assert_eq!(g.point_visible(dc, 1000, 0, &NoFrames, screen), Ok(false));
    assert_eq!(g.point_visible(0x1234, 0, 0, &NoFrames, screen), Err(err::INVALID_HANDLE));

    let types: Vec<u32> =
        [1, 2, 5, 6, 7].into_iter().map(|kind| g.object_type(g.current_object(dc, kind).unwrap()).unwrap()).collect();
    assert_eq!(types, [1, 2, 5, 6, 7]);
    assert_eq!(g.object_type(dc), Ok(10));
    assert_eq!(g.object_type(0x1234), Err(err::INVALID_HANDLE));
    assert_eq!(g.current_object(dc, 8), Err(err::INVALID_PARAMETER));
    assert_eq!(g.current_object(0x1234, 1), Err(err::INVALID_HANDLE));
}

/// A metafile's bytes may ask for any rectangle: what no surface has of it
/// costs neither time nor memory, and what a bitmap has is drawn right.
#[test]
fn p11_blits_of_two_billion_pixels_cost_what_the_bitmaps_have() {
    const HUGE: i32 = i32::MAX;
    let m = VecMemory::new();
    let mut hdr = [0u8; 40];
    for (at, v) in [(0, 40u32), (4, 4), (8, 4), (12, 1 | 32 << 16)] {
        hdr[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    m.map_bytes(0x1000, &hdr).map_bytes(0x2000, &[7u8; 64]);
    let mut g = Gdi::new();
    let mut dc_of = |value: u8| {
        let dc = g.create_compatible_dc(0, TID).unwrap();
        let bits: Vec<u8> = (0..8u8 * 8).flat_map(|i| [i | value, 0, 0, 0]).collect();
        let bm = g.create_bitmap(8, 8, 1, 32, Some(&bits)).unwrap();
        g.select(dc, bm).unwrap();
        dc
    };
    let (to, from) = (dc_of(0x80), dc_of(0));
    let px = |g: &Gdi, x: usize, y: usize| {
        g.bitmap_bits(&m, g.dc(to).unwrap().bitmap, Some(u32::MAX)).unwrap().1[4 * (y * 8 + x)]
    };
    for stretch in [false, true] {
        // From (1, 2) on, the destination past both bitmaps.
        g.stretch_blt(&m, &NoFrames, to, (3, 4, HUGE, HUGE), from, (1, 2, HUGE, HUGE), rop::SRCCOPY, stretch).unwrap();
        assert_eq!((px(&g, 3, 4), px(&g, 7, 7), px(&g, 2, 4)), (17, 45, 0x80 | 34));
    }
    // A pixel for each two hundred million: the first.
    g.stretch_blt(&m, &NoFrames, to, (0, 0, HUGE, HUGE), from, (5, 5, 4, 4), rop::SRCCOPY, true).unwrap();
    assert_eq!((px(&g, 0, 0), px(&g, 7, 7)), (45, 45));
    // Shrunk to almost nothing: the source pixels there are, ANDed.
    g.stretch_blt(&m, &NoFrames, to, (0, 0, 2, 2), from, (0, 0, HUGE, HUGE), rop::SRCCOPY, true).unwrap();
    assert_eq!((px(&g, 0, 0), px(&g, 1, 1), px(&g, 2, 2)), (0, 45, 45));
    for (x, w) in [(i32::MIN, HUGE), (HUGE, -HUGE), (0, i32::MIN), (HUGE, HUGE), (-1, HUGE), (i32::MIN, i32::MIN)] {
        for (sx, sw) in [(0, 8), (i32::MIN, HUGE), (HUGE, i32::MIN), (4, -HUGE), (HUGE, HUGE)] {
            for stretch in [false, true] {
                let _ = g.stretch_blt(&m, &NoFrames, to, (x, x, w, w), from, (sx, sx, sw, sw), rop::SRCCOPY, stretch);
            }
            let _ =
                g.stretch_dibits(&m, &NoFrames, to, (x, x, w, w), (sx, sx, sw, sw), 0x2000, 0x1000, 0, rop::SRCCOPY);
            let _ = g.set_dibits(&m, &NoFrames, to, (x, x, w, w), (sx, sx), 0, 4, 0x2000, 0x1000, 0);
            let _ = g.alpha_blend(&m, &NoFrames, to, (x, x, w, w), from, (0, 0, 8, 8), 0xFF_0000);
            let _ = g.transparent_blt(&m, &NoFrames, to, (x, x, w, w), from, (0, 0, 8, 8), 0);
            let _ = g.pat_blt(to, &m, &NoFrames, x, x, w, w, 0x00F0_0021);
        }
    }
}
