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
    let disp = Display { width: 1024, height: 768, refresh: 64 };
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
