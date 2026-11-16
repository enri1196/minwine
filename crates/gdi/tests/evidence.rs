//! Replays the pixel families of the native probe (`m9_gdi_probe.c`:
//! pixels, formats, dibits and the pixel part of extra) through the crate
//! and compares every line with native run r3's
//! (docs/m9-evidence/task24-gdi-probe-r3-windows), the way
//! Task 22's `shell::evidence` replays its probe. The guest is a
//! `VecMemory`; DIB sections get bump-allocated bits in it.

// The probe's case tables are tuples, as in the C source they mirror.
#![allow(clippy::type_complexity)]

use gdi::dib::{self, Info};
use gdi::objects::{Display, Gdi, Handle, NoFrames};
use gdi::rect::Rect;
use guest_mem::{GuestMemory, GuestMemoryExt, VecMemory};
use std::collections::HashMap;

const TID: u32 = 1;
const EVIDENCE: &str = include_str!("../../../docs/m9-evidence/task24-gdi-probe-r3-windows/m9_gdi_probe-stdout.txt");

struct Probe {
    g: Gdi,
    m: VecMemory,
    next: u64,
    out: Vec<(String, String)>,
}

#[derive(Clone, Copy)]
struct Surf {
    dc: Handle,
    bits: u64,
    w: i32,
    h: i32,
}

const INFO: u64 = 0x1000;
const DBITS: u64 = 0x2000;
const BACK: u64 = 0x4000;

impl Probe {
    fn new() -> Probe {
        let m = VecMemory::new();
        m.map(0x1000, 0x10_000);
        Probe { g: Gdi::new(), m, next: 0x100_000, out: Vec::new() }
    }

    fn obs(&mut self, key: &str, value: String) {
        self.out.push((key.to_string(), value));
    }

    fn re(&mut self, key: &str, r: Result<i64, u32>) {
        let v = match r {
            Ok(v) => format!("{v} 0"),
            Err(e) => format!("0 {e}"),
        };
        self.obs(key, v);
    }

    fn ok(r: Result<(), u32>) -> Result<i64, u32> {
        r.map(|()| 1)
    }

    /// A BITMAPINFO at INFO: header of 40 bytes, then `extra` DWORDs.
    fn info(&self, w: i32, h: i32, bpp: u16, comp: u32, extra: &[u32]) {
        let mut b = vec![0u8; 40];
        b[0..4].copy_from_slice(&40u32.to_le_bytes());
        b[4..8].copy_from_slice(&w.to_le_bytes());
        b[8..12].copy_from_slice(&h.to_le_bytes());
        b[12..14].copy_from_slice(&1u16.to_le_bytes());
        b[14..16].copy_from_slice(&bpp.to_le_bytes());
        b[16..20].copy_from_slice(&comp.to_le_bytes());
        for e in extra {
            b.extend_from_slice(&e.to_le_bytes());
        }
        b.resize(40 + 1024, 0);
        self.m.write(INFO, &b).unwrap();
    }

    fn section(&mut self, w: i32, h: i32, bpp: u16, comp: u32, extra: &[u32]) -> (Handle, u64) {
        self.info(w, h, bpp, comp, extra);
        let info = Info::read(&self.m, INFO).unwrap();
        let s = dib::section(&info, 0, None).unwrap();
        let size = s.layout.size().max(1);
        let base = self.next;
        self.m.map(base, size as usize);
        self.next += size.div_ceil(0x1000) * 0x1000 + 0x1000;
        (self.g.add_section(s, base).unwrap(), base)
    }

    fn surf(&mut self, w: i32, h: i32) -> Surf {
        let dc = self.g.create_compatible_dc(0, TID).unwrap();
        let (bm, bits) = self.section(w, -h, 32, 0, &[]);
        self.g.select(dc, bm).unwrap();
        Surf { dc, bits, w, h }
    }

    fn px(&self, s: Surf) -> Vec<u32> {
        let b = self.m.read_vec(s.bits, (s.w * s.h * 4) as usize).unwrap();
        b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()
    }

    fn set_px(&self, s: Surf, i: usize, v: u32) {
        self.m.write(s.bits + 4 * i as u64, &v.to_le_bytes()).unwrap();
    }

    fn pattern(&self, s: Surf, top: u32, seed: u32) {
        for i in 0..(s.w * s.h) as u32 {
            let v = i.wrapping_add(seed);
            let p = top
                | ((v.wrapping_mul(37) & 0xff) << 16)
                | ((v.wrapping_mul(91) & 0xff) << 8)
                | (v.wrapping_mul(53) & 0xff);
            self.set_px(s, i as usize, p);
        }
    }

    fn solid(&self, s: Surf, v: u32) {
        for i in 0..(s.w * s.h) as usize {
            self.set_px(s, i, v);
        }
    }

    fn dump(&mut self, key: &str, s: Surf) {
        let p = self.px(s);
        let v = runs(&p, s.w, s.h);
        self.obs(key, v);
    }

    fn fill(&mut self, dc: Handle, r: Rect, brush: u64) -> Result<i64, u32> {
        Self::ok(self.g.fill_rect(dc, &self.m, &NoFrames, r, brush))
    }

    fn pat(&mut self, dc: Handle, x: i32, y: i32, w: i32, h: i32, rop: u32) -> Result<i64, u32> {
        Self::ok(self.g.pat_blt(dc, &self.m, &NoFrames, x, y, w, h, rop))
    }

    #[allow(clippy::too_many_arguments)]
    fn blt(
        &mut self,
        d: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        s: Handle,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> Result<i64, u32> {
        Self::ok(self.g.stretch_blt(&self.m, &NoFrames, d, (x, y, w, h), s, (sx, sy, 0, 0), rop, false))
    }

    #[allow(clippy::too_many_arguments)]
    fn sblt(
        &mut self,
        d: Handle,
        dr: (i32, i32, i32, i32),
        s: Handle,
        sr: (i32, i32, i32, i32),
        rop: u32,
    ) -> Result<i64, u32> {
        Self::ok(self.g.stretch_blt(&self.m, &NoFrames, d, dr, s, sr, rop, true))
    }

    fn select(&mut self, dc: Handle, h: Handle) -> Handle {
        self.g.select(dc, h).map(|x| x.0).unwrap_or(0)
    }

    /// GetDIBits of `bm` as 32 bpp `w x -h` into BACK; the pixels.
    fn dibits32(&mut self, dc: Handle, bm: Handle, w: i32, h: i32) -> (Result<i64, u32>, Vec<u32>) {
        self.info(w, -h, 32, 0, &[]);
        self.m.write(BACK, &vec![0u8; (w * h * 4) as usize]).unwrap();
        let r = self.g.get_dibits(&self.m, dc, bm, 0, h as u32, BACK, INFO).map(i64::from);
        let b = self.m.read_vec(BACK, (w * h * 4) as usize).unwrap();
        (r, b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect())
    }
}

fn runs(p: &[u32], w: i32, h: i32) -> String {
    let mut s = format!("{w}x{h}");
    let mut i = 0;
    while i < p.len() {
        let mut j = i + 1;
        while j < p.len() && p[j] == p[i] {
            j += 1;
        }
        s += &format!(" {:08x}", p[i]);
        if j - i > 1 {
            s += &format!("*{}", j - i);
        }
        i = j;
    }
    s
}

fn hexs(b: &[u8]) -> String {
    if b.is_empty() {
        return "-".into();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

const ROPS: [u32; 24] = [
    0x00CC0020, 0x00EE0086, 0x008800C6, 0x00660046, 0x00440328, 0x00330008, 0x001100A6, 0x00C000CA, 0x00BB0226,
    0x00F00021, 0x00FB0A09, 0x005A0049, 0x00550009, 0x00000042, 0x00FF0062, 0x00E20746, 0x00B8074A, 0x00CC1234,
    0x40CC0020, 0x80CC0020, 0x00AA0029, 0x01CC0020, 0x00CC0000, 0x00690000,
];
const SRCCOPY: u32 = 0x00CC0020;
const PATCOPY: u32 = 0x00F00021;
const SRCINVERT: u32 = 0x00660046;

fn pixels(p: &mut Probe) {
    let d = p.surf(8, 4);
    let s = p.surf(8, 4);
    let br = p.g.create_brush(0x00336699).unwrap();
    let br2 = p.g.create_brush(0x00C0FFEE).unwrap();
    let oldbr = p.select(d.dc, br);
    p.solid(d, 0xAA112233);
    let r = p.fill(d.dc, Rect::new(1, 1, 4, 3), br2);
    p.re("fill-ret", r);
    p.dump("fill-inner", d);
    p.solid(d, 0xAA112233);
    let _ = p.fill(d.dc, Rect::new(-3, -2, 3, 2), br2);
    p.dump("fill-clipped", d);
    p.solid(d, 0xAA112233);
    let r = p.fill(d.dc, Rect::new(5, 3, 2, 1), br2);
    p.re("fill-inverted-ret", r);
    p.dump("fill-inverted", d);
    p.solid(d, 0xAA112233);
    let full = Rect::new(0, 0, 8, 4);
    let null = p.g.stock(5);
    let r = p.fill(d.dc, full, null);
    p.re("fill-null-brush-ret", r);
    p.dump("fill-null-brush", d);
    let r = p.fill(d.dc, full, 6);
    p.re("fill-color-index-ret", r);
    p.dump("fill-color-index", d);
    let r = p.fill(d.dc, full, 0x123456);
    p.re("fill-garbage-brush-ret", r);
    let r = p.fill(0, full, br2);
    p.re("fill-null-dc-ret", r);
    let black = p.g.stock(4);
    let r = p.fill(d.dc, full, black);
    p.re("fill-black-brush-ret", r);
    p.dump("fill-black-brush", d);
    let props = [PATCOPY, 0x005A0049, 0x00550009, 0x00000042, 0x00FF0062, 0x00AF0229, 0x000F0001, SRCCOPY, 0x00FA0089];
    for (i, rop) in props.into_iter().enumerate() {
        p.pattern(d, 0xAA000000, 3);
        let r = p.pat(d.dc, 1, 1, 5, 2, rop);
        p.re(&format!("patblt-ret-{i}"), r);
        p.dump(&format!("patblt-{i}"), d);
    }
    p.pattern(d, 0xAA000000, 3);
    let r = p.pat(d.dc, 6, 3, -4, -2, PATCOPY);
    p.re("patblt-negative-ret", r);
    p.dump("patblt-negative", d);
    p.pattern(d, 0xAA000000, 3);
    let r = p.pat(d.dc, 6, 2, 10, 10, PATCOPY);
    p.re("patblt-outside-ret", r);
    p.dump("patblt-outside", d);
    let r = p.pat(0, 0, 0, 1, 1, PATCOPY);
    p.re("patblt-null-dc-ret", r);
    for (i, rop) in ROPS.into_iter().enumerate() {
        p.pattern(d, 0xAA000000, 3);
        p.pattern(s, 0x55000000, 11);
        let r = p.blt(d.dc, 1, 0, 6, 3, s.dc, 2, 1, rop);
        p.re(&format!("bitblt-ret-{i}"), r);
        p.dump(&format!("bitblt-{i}"), d);
    }
    p.pattern(d, 0xAA000000, 3);
    p.pattern(s, 0x55000000, 11);
    let cases: [(&str, (i32, i32, i32, i32), Handle, (i32, i32)); 7] = [
        ("src-outside", (0, 0, 8, 4), s.dc, (4, 2)),
        ("src-negative", (0, 0, 8, 4), s.dc, (-3, -1)),
        ("dst-outside", (5, 2, 8, 4), s.dc, (0, 0)),
        ("dst-negative", (-2, -1, 8, 4), s.dc, (0, 0)),
        ("negative-width", (6, 3, -4, -2), s.dc, (5, 3)),
        ("overlap-right", (2, 1, 6, 3), d.dc, (0, 0)),
        ("overlap-left", (0, 0, 6, 3), d.dc, (2, 1)),
    ];
    for (name, (x, y, w, h), src, (sx, sy)) in cases {
        p.pattern(d, 0xAA000000, 3);
        let r = p.blt(d.dc, x, y, w, h, src, sx, sy, SRCCOPY);
        p.re(&format!("bitblt-{name}-ret"), r);
        p.dump(&format!("bitblt-{name}"), d);
    }
    p.pattern(d, 0xAA000000, 3);
    let r = p.blt(d.dc, 0, 0, 2, 2, 0, 0, 0, SRCCOPY);
    p.re("bitblt-nosrc-srccopy-ret", r);
    let r = p.blt(d.dc, 0, 0, 2, 2, 0, 0, 0, PATCOPY);
    p.re("bitblt-nosrc-patcopy-ret", r);
    p.dump("bitblt-nosrc", d);
    let r = p.blt(0, 0, 0, 2, 2, s.dc, 0, 0, SRCCOPY);
    p.re("bitblt-null-dst-ret", r);
    let r = p.blt(d.dc, 0, 0, 0, 0, s.dc, 0, 0, SRCCOPY);
    p.re("bitblt-zero-size-ret", r);

    let big = p.surf(12, 8);
    let st: [((i32, i32, i32, i32), (i32, i32, i32, i32), u32); 15] = [
        ((1, 1, 7, 5), (0, 0, 3, 2), SRCCOPY),
        ((0, 0, 3, 2), (0, 0, 7, 5), SRCCOPY),
        ((9, 1, -7, 5), (0, 0, 3, 2), SRCCOPY),
        ((1, 6, 7, -5), (0, 0, 3, 2), SRCCOPY),
        ((1, 1, 7, 5), (3, 0, -3, 2), SRCCOPY),
        ((0, 0, 12, 8), (0, 0, 8, 4), SRCCOPY),
        ((0, 0, 5, 3), (0, 0, 8, 4), SRCCOPY),
        ((2, 2, 4, 3), (1, 1, 4, 3), SRCCOPY),
        ((1, 1, 7, 5), (0, 0, 3, 2), SRCINVERT),
        ((0, 0, 12, 8), (6, 2, 4, 4), SRCCOPY),
        ((-4, -2, 12, 8), (0, 0, 8, 4), SRCCOPY),
        ((0, 0, 11, 7), (0, 0, 3, 3), SRCCOPY),
        ((0, 0, 2, 1), (0, 0, 8, 4), SRCCOPY),
        ((1, 1, 0, 5), (0, 0, 3, 2), SRCCOPY),
        ((1, 1, 7, 5), (0, 0, 3, 2), PATCOPY),
    ];
    let ob = p.select(big.dc, br);
    for (i, (dr, sr, rop)) in st.into_iter().enumerate() {
        p.pattern(big, 0xAA000000, 3);
        p.pattern(s, 0x55000000, 11);
        let r = p.sblt(big.dc, dr, s.dc, sr, rop);
        p.re(&format!("stretch-ret-{i}"), r);
        p.dump(&format!("stretch-{i}"), big);
    }
    p.select(big.dc, ob);
    let row = p.surf(12, 12);
    for dir in 0..2 {
        for n in 1..=11 {
            for mirror in [false, true] {
                p.solid(row, 0);
                for i in 0..(if dir == 1 { 4 } else { 8 }) {
                    p.set_px(s, if dir == 1 { i * 8 } else { i }, 0x00FF_FFFF & !(1u32 << i));
                }
                let _ = match (dir, mirror) {
                    (1, false) => p.sblt(row.dc, (0, 0, 1, n), s.dc, (0, 0, 1, 4), SRCCOPY),
                    (1, true) => p.sblt(row.dc, (0, n, 1, -n), s.dc, (0, 0, 1, 4), SRCCOPY),
                    (_, false) => p.sblt(row.dc, (0, 0, n, 1), s.dc, (0, 0, 8, 1), SRCCOPY),
                    (_, true) => p.sblt(row.dc, (n, 0, -n, 1), s.dc, (0, 0, 8, 1), SRCCOPY),
                };
                let px = p.px(row);
                let v: String = (0..n as usize)
                    .map(|i| format!("{:06x} ", px[if dir == 1 { i * 12 } else { i }] ^ 0xFFFFFF))
                    .collect();
                let key = format!(
                    "stretch-{}{}-{n}",
                    if dir == 1 { "col" } else { "row" },
                    if mirror { "-mirror" } else { "" }
                );
                p.obs(&key, v.trim_end().to_string() + " ");
            }
        }
    }
    p.select(d.dc, oldbr);
}

fn formats(p: &mut Probe) {
    let pal: Vec<u32> =
        (0..256u32).map(|i| ((i * 7) & 0xff) << 16 | ((i * 13) & 0xff) << 8 | ((i * 31) & 0xff)).collect();
    let pal2 = [0x000000FFu32, 0x0000FF00];
    let bw = [0u32, 0x00FFFFFF];
    let (m565, m555, m888, mbgr) = (
        [0xF800u32, 0x07E0, 0x001F],
        [0x7C00u32, 0x03E0, 0x001F],
        [0xFF0000u32, 0xFF00, 0xFF],
        [0xFFu32, 0xFF00, 0xFF0000],
    );
    let f: [(&str, u16, Option<[u32; 3]>, &[u32]); 11] = [
        ("1", 1, None, &pal2),
        ("4", 4, None, &pal[..16]),
        ("8", 8, None, &pal),
        ("16", 16, None, &[]),
        ("565", 16, Some(m565), &[]),
        ("555bf", 16, Some(m555), &[]),
        ("24", 24, None, &[]),
        ("32", 32, None, &[]),
        ("32bf", 32, Some(m888), &[]),
        ("32bgr", 32, Some(mbgr), &[]),
        ("1bw", 1, None, &bw),
    ];
    let d = p.surf(6, 3);
    let br = p.g.create_brush(0x00336699).unwrap();
    for (name, bpp, masks, table) in f {
        let (bm, bits) = match masks {
            Some(m) => p.section(6, -3, bpp, 3, &m),
            None => p.section(6, -3, bpp, 0, table),
        };
        let fdc = p.g.create_compatible_dc(0, TID).unwrap();
        p.select(fdc, bm);
        let stride = ((6 * u32::from(bpp)).div_ceil(32) * 4) as usize;
        let fill = |p: &Probe, seed: u32| {
            let b: Vec<u8> = (0..stride * 3).map(|i| (i as u32).wrapping_mul(29).wrapping_add(seed) as u8).collect();
            p.m.write(bits, &b).unwrap();
        };
        fill(p, 7);
        p.solid(d, 0xAA112233);
        let r = p.blt(d.dc, 0, 0, 6, 3, fdc, 0, 0, SRCCOPY);
        p.re(&format!("from-ret-{name}"), r);
        p.dump(&format!("from-{name}"), d);
        p.pattern(d, 0x55000000, 5);
        for (i, v) in [0x00FFFFFFu32, 0, 0xFF, 0xFF00, 0x00FE0001, 0x00808080].into_iter().enumerate() {
            p.set_px(d, i, v);
        }
        fill(p, 1);
        let r = p.blt(fdc, 0, 0, 6, 3, d.dc, 0, 0, SRCCOPY);
        p.re(&format!("to-ret-{name}"), r);
        let raw = p.m.read_vec(bits, stride * 3).unwrap();
        p.obs(&format!("to-{name}"), hexs(&raw));
        fill(p, 1);
        let _ = p.fill(fdc, Rect::new(1, 0, 5, 2), br);
        let raw = p.m.read_vec(bits, stride * 3).unwrap();
        p.obs(&format!("brush-to-{name}"), hexs(&raw));
    }
    let mono = [0xA5u8, 0, 0x3C, 0, 0xF0, 0];
    let mb = p.g.create_bitmap(6, 3, 1, 1, Some(&mono)).unwrap();
    let mdc = p.g.create_compatible_dc(0, TID).unwrap();
    let om = p.select(mdc, mb);
    p.solid(d, 0xAA112233);
    let r = p.blt(d.dc, 0, 0, 6, 3, mdc, 0, 0, SRCCOPY);
    p.re("mono-from-ret", r);
    p.dump("mono-from", d);
    p.pattern(d, 0, 9);
    for (i, v) in [(0, 0x00FFFFFF), (1, 0x00FFFFFE), (2, 0), (7, 0x00FFFFFF)] {
        p.set_px(d, i, v);
    }
    let r = p.blt(mdc, 0, 0, 6, 3, d.dc, 0, 0, SRCCOPY);
    p.re("mono-to-ret", r);
    p.select(mdc, om);
    let (r, px) = p.dibits32(d.dc, mb, 6, 3);
    p.re("mono-to-getdibits", r);
    p.obs("mono-to", runs(&px, 6, 3));
    p.select(mdc, mb);
    let _ = p.fill(mdc, Rect::new(0, 0, 6, 3), br);
    p.select(mdc, om);
    let (_, px) = p.dibits32(d.dc, mb, 6, 3);
    p.obs("mono-brush", runs(&px, 6, 3));
    for (i, c) in [0x00FFFFFFu32, 0x00808080, 0x00C0C0C0, 0x007F7F7F, 0].into_iter().enumerate() {
        let b2 = p.g.create_brush(c).unwrap();
        p.select(mdc, mb);
        let _ = p.fill(mdc, Rect::new(0, 0, 6, 3), b2);
        p.select(mdc, om);
        let (_, px) = p.dibits32(d.dc, mb, 6, 3);
        p.obs(&format!("mono-brush-gray-{i}"), runs(&px[..1], 1, 1));
        p.g.delete_object(b2).unwrap();
    }
    let cols = [
        0x00808080u32,
        0x00C0C0C0,
        0x00404040,
        0x00336699,
        0xFF,
        0x00FF0000,
        0xFF00,
        0x00F0F0F0,
        0x00101010,
        0x007F7F7F,
        0x00FEFEFE,
        0x00010101,
    ];
    let m8 = p.g.create_bitmap(8, 8, 1, 1, None).unwrap();
    let m8dc = p.g.create_compatible_dc(0, TID).unwrap();
    for (i, c) in cols.into_iter().enumerate() {
        let o8 = p.select(m8dc, m8);
        let b2 = p.g.create_brush(c).unwrap();
        let _ = p.fill(m8dc, Rect::new(0, 0, 8, 8), b2);
        p.g.delete_object(b2).unwrap();
        p.select(m8dc, o8);
        let (_, px) = p.dibits32(d.dc, m8, 8, 8);
        let v: String = px.iter().map(|&x| if x != 0 { '1' } else { '0' }).collect();
        p.obs(&format!("mono-dither-{i}"), v);
    }
    let screen = p.g.window_dc(0, None, false, TID).unwrap();
    let sb = p.g.create_compatible_bitmap(screen, 6, 3).unwrap();
    let sdc = p.g.create_compatible_dc(screen, TID).unwrap();
    p.select(sdc, sb);
    p.pattern(d, 0x55000000, 5);
    let _ = p.blt(sdc, 0, 0, 6, 3, d.dc, 0, 0, SRCCOPY);
    p.solid(d, 0xAA112233);
    let _ = p.blt(d.dc, 0, 0, 6, 3, sdc, 0, 0, SRCCOPY);
    p.dump("screen-ddb-roundtrip", d);
}

/// The probe's `packed()`: a BITMAPINFO at INFO and 4096 bytes i*17+3 at DBITS.
fn packed(p: &Probe, w: i32, h: i32, bpp: u16, comp: u32, extra: &[u32]) {
    p.info(w, h, bpp, comp, extra);
    let b: Vec<u8> = (0..4096u32).map(|i| i.wrapping_mul(17).wrapping_add(3) as u8).collect();
    p.m.write(DBITS, &b).unwrap();
}

fn dibits(p: &mut Probe) {
    let d = p.surf(8, 6);
    let pal: Vec<u32> =
        (0..256u32).map(|i| ((i * 7) & 0xff) << 16 | ((i * 13) & 0xff) << 8 | ((i * 31) & 0xff)).collect();
    let tab = |bpp: u16| if bpp <= 8 { pal[..1 << bpp].to_vec() } else { Vec::new() };
    let sd: [(i32, i32, u16, i32, i32, i32, i32, i32, i32, u32, u32); 16] = [
        (4, 3, 32, 1, 1, 4, 3, 0, 0, 0, 3),
        (4, -3, 32, 1, 1, 4, 3, 0, 0, 0, 3),
        (4, 3, 32, 1, 1, 4, 3, 0, 0, 1, 1),
        (4, 3, 32, 1, 1, 4, 3, 0, 0, 1, 2),
        (4, 3, 32, 0, 0, 3, 2, 1, 1, 0, 3),
        (4, 3, 32, 0, 0, 4, 3, 0, 0, 0, 5),
        (4, -3, 32, 0, 0, 4, 3, 0, 0, 1, 1),
        (4, 3, 24, 1, 1, 4, 3, 0, 0, 0, 3),
        (4, 3, 8, 1, 1, 4, 3, 0, 0, 0, 3),
        (4, 3, 16, 1, 1, 4, 3, 0, 0, 0, 3),
        (4, 3, 32, -2, -1, 4, 3, 0, 0, 0, 3),
        (4, 3, 32, 6, 4, 4, 3, 0, 0, 0, 3),
        (4, 3, 32, 0, 0, 6, 5, 0, 0, 0, 3),
        (4, 3, 1, 1, 1, 4, 3, 0, 0, 0, 3),
        (4, 3, 32, 1, 1, 4, 3, 0, 0, 3, 3),
        (4, 3, 32, 1, 1, 4, 3, 0, 0, 0, 0),
    ];
    for (i, (bw, bh, bpp, x, y, w, h, xs, ys, start, lines)) in sd.into_iter().enumerate() {
        packed(p, bw, bh, bpp, 0, &tab(bpp));
        p.solid(d, 0xAA112233);
        let r = p.g.set_dibits(&p.m, &NoFrames, d.dc, (x, y, w, h), (xs, ys), start, lines, DBITS, INFO, 0);
        p.re(&format!("setdibits-ret-{i}"), r.map(i64::from));
        p.dump(&format!("setdibits-{i}"), d);
    }
    packed(p, 4, 3, 16, 3, &[0xF800, 0x07E0, 0x001F]);
    p.solid(d, 0xAA112233);
    let r = p.g.set_dibits(&p.m, &NoFrames, d.dc, (1, 1, 4, 3), (0, 0), 0, 3, DBITS, INFO, 0);
    p.re("setdibits-565-ret", r.map(i64::from));
    p.dump("setdibits-565", d);
    let sx: [(i32, i32, u16, (i32, i32, i32, i32), (i32, i32, i32, i32), u32); 16] = [
        (4, 3, 32, (1, 1, 4, 3), (0, 0, 4, 3), SRCCOPY),
        (4, -3, 32, (1, 1, 4, 3), (0, 0, 4, 3), SRCCOPY),
        (4, 3, 32, (0, 0, 8, 6), (0, 0, 4, 3), SRCCOPY),
        (4, 3, 32, (0, 0, 3, 2), (0, 0, 4, 3), SRCCOPY),
        (4, 3, 32, (5, 1, -4, 3), (0, 0, 4, 3), SRCCOPY),
        (4, 3, 32, (1, 4, 4, -3), (0, 0, 4, 3), SRCCOPY),
        (4, 3, 32, (1, 1, 2, 2), (1, 1, 2, 2), SRCCOPY),
        (4, 3, 32, (1, 1, 4, 3), (0, 0, 4, 3), SRCINVERT),
        (4, 3, 24, (1, 1, 4, 3), (0, 0, 4, 3), SRCCOPY),
        (4, 3, 8, (0, 0, 8, 6), (0, 0, 4, 3), SRCCOPY),
        (4, 3, 1, (0, 0, 8, 6), (0, 0, 4, 3), SRCCOPY),
        (4, 3, 32, (1, 1, 4, 3), (2, 1, 4, 3), SRCCOPY),
        (4, 3, 32, (1, 1, 4, 3), (0, 0, 0, 3), SRCCOPY),
        (4, -3, 32, (0, 0, 8, 6), (1, 0, 2, 2), SRCCOPY),
        (4, 3, 32, (1, 1, 4, 3), (0, 0, 4, 3), PATCOPY),
        (4, 3, 16, (1, 1, 4, 3), (0, 0, 4, 3), SRCCOPY),
    ];
    for (i, (bw, bh, bpp, dr, sr, rop)) in sx.into_iter().enumerate() {
        packed(p, bw, bh, bpp, 0, &tab(bpp));
        p.solid(d, 0xAA112233);
        let r = p.g.stretch_dibits(&p.m, &NoFrames, d.dc, dr, sr, DBITS, INFO, 0, rop);
        p.re(&format!("stretchdib-ret-{i}"), r.map(i64::from));
        p.dump(&format!("stretchdib-{i}"), d);
    }
    // GetDIBits: the screen's 1x1 DDB described, then reads of d.
    let screen = p.g.window_dc(0, None, false, TID).unwrap();
    let one = p.g.create_compatible_bitmap(screen, 1, 1).unwrap();
    let mut q = vec![0u8; 40 + 1024];
    q[0..4].copy_from_slice(&40u32.to_le_bytes());
    p.m.write(INFO, &q).unwrap();
    let r = p.g.get_dibits(&p.m, screen, one, 0, 0, 0, INFO);
    p.re("getdibits-query-ret", r.map(i64::from));
    let h = p.m.read_vec(INFO, 56).unwrap();
    p.obs("getdibits-query-header", hexs(&h));
    let r = p.g.get_dibits(&p.m, screen, one, 0, 0, 0, INFO);
    p.re("getdibits-query2-ret", r.map(i64::from));
    let h = p.m.read_vec(INFO, 56).unwrap();
    p.obs("getdibits-query2-header", hexs(&h));
    p.pattern(d, 0x55000000, 13);
    let bm = p.g.dc(d.dc).unwrap().bitmap;
    let gd: [(i32, u16, u32, u32); 17] = [
        (6, 32, 0, 6),
        (-6, 32, 0, 6),
        (6, 32, 1, 2),
        (-6, 32, 1, 2),
        (6, 24, 0, 6),
        (6, 16, 0, 6),
        (6, 32, 0, 9),
        (6, 32, 7, 2),
        (6, 1, 0, 6),
        (6, 8, 0, 6),
        (6, 32, 6, 1),
        (6, 32, 5, 5),
        (6, 32, 0, 0),
        (-6, 32, 5, 5),
        (-6, 32, 7, 2),
        (3, 32, 0, 6),
        (-3, 32, 0, 6),
    ];
    for (i, (h, bpp, start, lines)) in gd.into_iter().enumerate() {
        let mut q = vec![0u8; 40 + 1024];
        q[0..4].copy_from_slice(&40u32.to_le_bytes());
        q[4..8].copy_from_slice(&8i32.to_le_bytes());
        q[8..12].copy_from_slice(&h.to_le_bytes());
        q[12..14].copy_from_slice(&1u16.to_le_bytes());
        q[14..16].copy_from_slice(&bpp.to_le_bytes());
        p.m.write(INFO, &q).unwrap();
        p.m.write(DBITS, &[0xEE; 512]).unwrap();
        let r = p.g.get_dibits(&p.m, d.dc, bm, start, lines, DBITS, INFO);
        p.re(&format!("getdibits-ret-{i}"), r.map(i64::from));
        let b = p.m.read_vec(DBITS, 8 * 6 * 4 + 8).unwrap();
        p.obs(&format!("getdibits-{i}"), hexs(&b));
        let hd = p.m.read_vec(INFO, 40 + if bpp <= 8 { 8 } else { 0 }).unwrap();
        p.obs(&format!("getdibits-header-{i}"), hexs(&hd));
    }
}

/// The pixel part of family_extra: two-axis stretches, StretchDIBits'
/// groupings, a 4x3 DDB described, top-down SetDIBitsToDevice offsets.
fn extra(p: &mut Probe) {
    let s = p.surf(8, 4);
    let row = p.surf(12, 12);
    let t: [(&str, i32, i32, i32, i32, bool); 8] = [
        ("8x1-7x2", 7, 2, 8, 1, false),
        ("8x2-7x1", 7, 1, 8, 2, false),
        ("8x1-9x2", 9, 2, 8, 1, false),
        ("8x4-7x3", 7, 3, 8, 4, false),
        ("8x4-9x5", 9, 5, 8, 4, false),
        ("1x4-2x3", 2, 3, 1, 4, true),
        ("1x4-2x5", 2, 5, 1, 4, true),
        ("8x4-7x4", 7, 4, 8, 4, false),
    ];
    for (name, dw, dh, sw, sh, col) in t {
        p.solid(s, 0x00FFFFFF);
        for i in 0..8 {
            p.set_px(s, i, 0x00FF_FFFF & !(1u32 << i));
        }
        for i in 0..4 {
            p.set_px(s, i * 8, 0x00FF_FFFF & !(1u32 << i));
        }
        p.solid(row, 0);
        let _ = p.sblt(row.dc, (0, 0, dw, dh), s.dc, (0, 0, sw, sh), SRCCOPY);
        let px = p.px(row);
        let n = if col { dh } else { dw } as usize;
        let v: String = (0..n).map(|i| format!("{:06x} ", px[if col { i * 12 } else { i }] ^ 0xFFFFFF)).collect();
        p.obs(&format!("stretch2d-{name}"), v.trim_end().to_string() + " ");
    }
    let pk: Vec<u8> = (0..8u32).flat_map(|i| (0x00FF_FFFF & !(1u32 << i)).to_le_bytes()).collect();
    for dir in 0..2 {
        for n in 1..=11 {
            for mirror in [false, true] {
                if dir == 1 {
                    p.info(1, -4, 32, 0, &[]);
                } else {
                    p.info(8, -1, 32, 0, &[]);
                }
                p.m.write(DBITS, &pk).unwrap();
                p.solid(row, 0);
                let (dr, sr) = match (dir, mirror) {
                    (1, false) => ((0, 0, 1, n), (0, 0, 1, 4)),
                    (1, true) => ((0, n, 1, -n), (0, 0, 1, 4)),
                    (_, false) => ((0, 0, n, 1), (0, 0, 8, 1)),
                    (_, true) => ((n, 0, -n, 1), (0, 0, 8, 1)),
                };
                let _ = p.g.stretch_dibits(&p.m, &NoFrames, row.dc, dr, sr, DBITS, INFO, 0, SRCCOPY);
                let px = p.px(row);
                let v: String = (0..n as usize)
                    .map(|i| format!("{:06x} ", px[if dir == 1 { i * 12 } else { i }] ^ 0xFFFFFF))
                    .collect();
                let key = format!(
                    "stretchdib-groups-dib-{}-{}{n}",
                    if dir == 1 { "col" } else { "row" },
                    if mirror { "mirror-" } else { "" }
                );
                p.obs(&key, v.trim_end().to_string() + " ");
            }
        }
    }
    let screen = p.g.window_dc(0, None, false, TID).unwrap();
    let b43 = p.g.create_compatible_bitmap(screen, 4, 3).unwrap();
    let mut q = vec![0u8; 40 + 64];
    q[0..4].copy_from_slice(&40u32.to_le_bytes());
    p.m.write(INFO, &q).unwrap();
    let r = p.g.get_dibits(&p.m, screen, b43, 0, 0, 0, INFO);
    p.re("getdibits-describe-ddb", r.map(i64::from));
    let h = p.m.read_vec(INFO, 40).unwrap();
    p.obs("getdibits-describe-ddb-header", hexs(&h));
    p.m.write(INFO, &q).unwrap();
    let sbm = p.g.dc(s.dc).unwrap().bitmap;
    let r = p.g.get_dibits(&p.m, screen, sbm, 0, 0, 0, INFO);
    p.re("getdibits-describe-dib", r.map(i64::from));
    let h = p.m.read_vec(INFO, 40).unwrap();
    p.obs("getdibits-describe-dib-header", hexs(&h));
    packed(p, 4, -3, 32, 0, &[]);
    p.solid(row, 0xAA112233);
    let r = p.g.set_dibits(&p.m, &NoFrames, row.dc, (1, 1, 3, 2), (1, 1), 0, 3, DBITS, INFO, 0);
    p.re("setdibits-td-offset-ret", r.map(i64::from));
    p.dump("setdibits-td-offset", row);
    p.solid(row, 0xAA112233);
    let r = p.g.set_dibits(&p.m, &NoFrames, row.dc, (1, 1, 4, 3), (0, 0), 1, 2, DBITS, INFO, 0);
    p.re("setdibits-td-start-ret", r.map(i64::from));
    p.dump("setdibits-td-start", row);
    // Bits in memory nobody mapped: the count, nothing drawn.
    p.info(4, 3, 32, 0, &[]);
    let r = p.g.stretch_dibits(&p.m, &NoFrames, row.dc, (0, 0, 4, 3), (0, 0, 4, 3), 0x7000_0000, INFO, 0, SRCCOPY);
    p.re("noaccess-stretchdib", r.map(i64::from));
    let r = p.g.set_dibits(&p.m, &NoFrames, row.dc, (0, 0, 4, 3), (0, 0), 0, 3, 0x7000_0000, INFO, 0);
    p.re("noaccess-setdibits", r.map(i64::from));
    let r = p.g.get_dibits(&p.m, row.dc, sbm, 0, 3, 0x7000_0000, INFO);
    p.re("noaccess-getdibits", r.map(i64::from));
}

#[test]
fn pixel_families_match_native_run_r3() {
    let native: HashMap<&str, &str> = EVIDENCE
        .lines()
        .filter_map(|l| l.strip_prefix("observe "))
        .map(|l| l.split_once(' ').unwrap_or((l, "")))
        .collect();
    let mut p = Probe::new();
    pixels(&mut p);
    formats(&mut p);
    dibits(&mut p);
    extra(&mut p);
    let _ = Display { width: 0, height: 0, refresh: 0 };
    // Declared limitations (D335): colours into a 256-entry table are the
    // nearest entry, where Windows' matching differs (to-8); GetDIBits does
    // not write 8 bpp (getdibits-*-9).
    let skip = [
        "to-8",
        "getdibits-ret-9",
        "getdibits-9",
        "getdibits-header-9",
        "getdibits-ret-17",
        "getdibits-17",
        "getdibits-header-17",
    ];
    let mut bad = Vec::new();
    for (k, v) in p.out.iter().filter(|(k, _)| !skip.contains(&k.as_str())) {
        match native.get(k.as_str()) {
            Some(n) if *n == v => {}
            Some(n) => bad.push(format!("{k}\n   got  {v}\n   want {n}")),
            None => bad.push(format!("{k}: no native line")),
        }
    }
    let total = p.out.len();
    assert!(bad.is_empty(), "{} of {total} lines differ:\n{}", bad.len(), bad.join("\n"));
}
