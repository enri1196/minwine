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
fn window_dcs_belong_to_their_thread_and_go_with_the_window() {
    let mut g = Gdi::new();
    let d = g.window_dc(0x4d57_0000_0001_0001, None, false, TID).unwrap();
    assert_eq!(g.release_dc(d, TID + 1), Err(err::DC_NOT_FOUND));
    let mem = g.create_compatible_dc(0, TID).unwrap();
    assert_eq!(g.release_dc(mem, TID), Err(err::DC_NOT_FOUND));
    assert_eq!(g.release_dc(d, TID), Ok(()));
    assert_eq!(g.release_dc(d, TID), Err(0));
    let kept = g.window_dc(0x4d57_0000_0001_0001, None, false, TID).unwrap();
    g.window_destroyed(0x4d57_0000_0001_0001);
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
    let f = g.create_font(&lf).unwrap();
    assert_eq!(g.logfont(f), Some(lf));
    assert_eq!(g.object_bytes(f, 60, true, true).unwrap().1[28], b'A');
    assert_eq!(g.dc_logfont(dc), g.logfont(g.stock(13)).ok_or(0));
    g.select(dc, f).unwrap();
    assert_eq!(g.dc_logfont(dc), Ok(lf));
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

/// M9 Task 26 (D387): GetSysColorBrush's shared brushes (run r3
/// help-syscolorbrush-*).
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
