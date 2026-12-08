//! Window-bridge operation 117 (D752): usp10's Uniscribe functions on the
//! host. Itemization, breaking, layout and logical widths are
//! `crates/uniscribe`'s; shaping and glyph metrics `text::shape`'s over the
//! font realized from the script cache's LOGFONTW (D385). The value is the
//! HRESULT; the bridge error is ERROR_NOACCESS (998) only for a guest
//! buffer that cannot be read or written, which usp10 answers with
//! E_INVALIDARG.

use crate::{Runtime, dispatch::lock, vm::Host};
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_types::abi::{
    Abc, GOffset, LogFontW, Plain, ScriptAnalysis, ScriptControl, ScriptItem, ScriptLogAttr, ScriptState,
    ScriptVisAttr, usp,
};
use nt_types::window::uniscribe as sel;
use text::shape::{Placed, Request};
use uniscribe::{clusters, itemize, layout, script};

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
/// The longest array a call takes (D752 §11).
const MAX: i64 = 1 << 24;

fn hr(v: u32) -> R {
    Ok(u64::from(v))
}

/// A count argument (an `int`): `Ok(n)` when 1 ..= MAX, else the HRESULT
/// to answer: E_INVALIDARG for 0 or less, E_OUTOFMEMORY above MAX.
fn count(v: u64) -> Result<usize, u32> {
    let n = i64::from(v as i32);
    if n <= 0 {
        Err(usp::E_INVALIDARG)
    } else if n > MAX {
        Err(usp::E_OUTOFMEMORY)
    } else {
        Ok(n as usize)
    }
}

/// The `fRTL`/`fLogicalOrder` pair as a memo order key.
fn order(a: &ScriptAnalysis) -> u8 {
    (a.rtl() as u8) | ((a.logical_order() as u8) << 1)
}

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(hresult) => return hr(hresult),
        }
    };
}

impl<H: Host> Runtime<H> {
    /// usp10's operation; `None` for another operation. Not a user32 call:
    /// it gives the thread no queue.
    pub(crate) fn uniscribe_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        (operation == nt_types::window::UNISCRIBE).then(|| match a[0] {
            sel::FONT => self.usp_font(a[1], a[2]),
            sel::ITEMIZE => self.usp_itemize(a[1], a[2], a[3], a[4], a[5], a[6], a[7]),
            sel::SHAPE => self.usp_shape([a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9]]),
            sel::PLACE => self.usp_place([a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8]]),
            sel::BREAK => self.usp_break(a[1], a[2], a[3]),
            sel::LAYOUT => self.usp_layout(a[1], a[2], a[3], a[4]),
            sel::LOGICAL_WIDTHS => self.usp_logical_widths(a[1], a[2], a[3], a[4], a[5], a[6]),
            _ => Err(INVALID_PARAMETER),
        })
    }

    /// A declared limit (D66), logged once per process.
    fn usp_limit(&self, row: &str, detail: &str) {
        if lock(&self.windows).input.note_restriction(row) {
            self.log(&format!("limit {row}: {detail}"));
        }
    }

    fn read_array<T: Plain + Default>(&self, at: u64, n: usize) -> Result<Vec<T>, u32> {
        let b = self.mem.read_vec(at, n * T::SIZE).map_err(|_| BAD_POINTER)?;
        Ok(b.chunks_exact(T::SIZE).map(|c| T::read_from(c).unwrap_or_default()).collect())
    }

    fn write_array<T: Plain>(&self, at: u64, v: &[T]) -> Result<(), u32> {
        let mut b = vec![0u8; v.len() * T::SIZE];
        for (x, c) in v.iter().zip(b.chunks_exact_mut(T::SIZE)) {
            x.write_to(c);
        }
        self.mem.write(at, &b).map_err(|_| BAD_POINTER)
    }

    fn read_opt<T: Plain>(&self, at: u64) -> Result<Option<T>, u32> {
        if at == 0 {
            return Ok(None);
        }
        self.mem.read_pod(GuestPtr::<T>::new(at)).map(Some).map_err(|_| BAD_POINTER)
    }

    fn write_count(&self, at: u64, n: usize) -> Result<(), u32> {
        if at == 0 {
            return Ok(());
        }
        self.mem.write_pod(GuestPtr::<i32>::new(at), &(n as i32)).map_err(|_| BAD_POINTER)
    }

    /// The font of a script cache's LOGFONTW; E_FAIL with no font
    /// installed (D385's `no-fonts` restriction is logged).
    fn usp_realize(&self, lf_at: u64) -> Result<Result<text::Font, u32>, u32> {
        let lf: LogFontW = self.mem.read_pod(GuestPtr::new(lf_at)).map_err(|_| BAD_POINTER)?;
        Ok(self.realize(&lf).map_err(|_| usp::E_FAIL))
    }

    /// FONT: the DC's current LOGFONTW, for a new script cache.
    fn usp_font(&self, hdc: u64, out: u64) -> R {
        let (lf, scaled) = {
            let gdi = lock(&self.gdi);
            let Ok(lf) = gdi.dc_logfont(hdc) else { return hr(usp::E_INVALIDARG) };
            let one = |x, y| gdi.to_device(hdc, x, y).ok();
            let scaled = match (one(0, 0), one(100, 100)) {
                (Some((x0, y0)), Some((x1, y1))) => (x1 - x0, y1 - y0) != (100, 100),
                _ => false,
            };
            (lf, scaled)
        };
        if scaled {
            self.usp_limit(
                "usp10-mapping-mode",
                "a script cache made on a DC whose mapping is not one to one measures in pixels (D752 §6)",
            );
        }
        self.mem.write_pod(GuestPtr::<LogFontW>::new(out), &lf).map_err(|_| BAD_POINTER)?;
        hr(usp::S_OK)
    }

    /// ITEMIZE (D752 §4).
    #[allow(clippy::too_many_arguments)]
    fn usp_itemize(&self, chars: u64, n: u64, max_items: u64, control: u64, state: u64, out: u64, count_out: u64) -> R {
        let n = tri!(count(n));
        let max = (max_items as i32).max(0) as usize;
        let text: Vec<u16> = self.read_array(chars, n)?;
        let control = self.read_opt::<ScriptControl>(control)?;
        let state = self.read_opt::<ScriptState>(state)?;
        let r = itemize::itemize(&text, control, state);
        if r.limits & itemize::LIMIT_DIGIT_SUBSTITUTION != 0 {
            self.usp_limit("usp10-digit-substitution", "digit substitution is not done: digits stay as written");
        }
        if r.limits & itemize::LIMIT_SYM_SWAP != 0 {
            self.usp_limit("usp10-sym-swap", "fInhibitSymSwap is not honoured: RTL runs are mirrored");
        }
        if r.limits & itemize::LIMIT_GCP_CLUSTERS != 0 {
            self.usp_limit("usp10-gcp-clusters", "fGcpClusters has no effect");
        }
        if r.items.len() > max {
            return hr(usp::E_OUTOFMEMORY);
        }
        let mut items = r.items;
        let count = items.len();
        items.push(ScriptItem { char_pos: n as i32, a: ScriptAnalysis::default() });
        self.write_array(out, &items)?;
        self.write_count(count_out, count)?;
        hr(usp::S_OK)
    }

    /// SHAPE (D752 §5): `[logfont, chars, count, max glyphs, analysis,
    /// glyphs out, clusters out, visattr out, count out]`.
    fn usp_shape(&self, a: [u64; 9]) -> R {
        let [lf, chars, n, max_glyphs, analysis, glyphs_out, clusters_out, visattr_out, count_out] = a;
        let n = tri!(count(n));
        let f = tri!(self.usp_realize(lf)?);
        let an: ScriptAnalysis = self.mem.read_pod(GuestPtr::new(analysis)).map_err(|_| BAD_POINTER)?;
        let id = an.script();
        if id != script::UNDEFINED && script::tag_of(id).is_none() {
            return hr(usp::E_INVALIDARG);
        }
        let text: Vec<u16> = self.read_array(chars, n)?;
        let rtl = an.rtl() != 0;
        let logical = an.logical_order() != 0;
        let descending = rtl && !logical;
        let units = uniscribe::decode(&text);
        let (mut glyphs, mut sources, mut placed, mut marks, graphemes) = if an.no_glyph_index() != 0 {
            // Glyphs disabled (doc): the units themselves.
            (text.clone(), (0..n).collect::<Vec<_>>(), None, None, false)
        } else if id == script::UNDEFINED {
            // Shaping disabled (doc): the cmap's glyph, .notdef if none.
            let cs: Vec<char> = units.iter().map(|u| u.c).collect();
            let Some(map) = lock(&self.fonts).cmap(&f, &cs) else { return hr(usp::E_FAIL) };
            let g = map.iter().map(|g| g.unwrap_or(0)).collect();
            (g, units.iter().map(|u| u.at).collect(), None, None, false)
        } else {
            let tag = script::tag_of(id).unwrap_or(*b"Zyyy");
            let mut fonts = lock(&self.fonts);
            if script::is_real(id) && fonts.supports(&f, &text, |c| script::is_of(c, id)) == Some(false) {
                return hr(usp::USP_E_SCRIPT_NOT_IN_FONT);
            }
            let s = an.s;
            let req = Request {
                text: &text,
                script: tag,
                rtl,
                link_before: an.link_before() != 0,
                link_after: an.link_after() != 0,
                inhibit_ligate: s.inhibit_ligate() != 0 && matches!(&tag, b"Arab" | b"Hebr"),
                display_zwg: s.display_zwg() != 0,
            };
            let Some(run) = fonts.shape_run(&f, &req) else { return hr(usp::E_FAIL) };
            (run.glyphs, run.sources, Some(run.placed), run.marks, true)
        };
        // harfrust gives an RTL item in visual order; the other two modes
        // give logical order.
        let visual_now = graphemes && rtl;
        if visual_now != descending {
            glyphs.reverse();
            sources.reverse();
            if let Some(p) = &mut placed {
                p.reverse();
            }
            if let Some(m) = &mut marks {
                m.reverse();
            }
        }
        let max = (max_glyphs as i32).max(0) as usize;
        if glyphs.len() > max || glyphs.len() > usize::from(u16::MAX) {
            return hr(usp::E_OUTOFMEMORY);
        }
        let o = clusters::Options {
            descending,
            graphemes,
            arabic: script::tag_of(id) == Some(*b"Arab"),
            display_zwg: an.s.display_zwg() != 0,
        };
        let c = clusters::clusters(&text, &clusters::Glyphs { sources: &sources, marks: marks.as_deref() }, &o);
        self.write_array(glyphs_out, &glyphs)?;
        self.write_array(clusters_out, &c.log_clust)?;
        self.write_array(visattr_out, &c.visattr)?;
        self.write_count(count_out, glyphs.len())?;
        if let Some(p) = placed {
            lock(&self.fonts).remember_placed(&f, order(&an), &glyphs, p);
        }
        hr(usp::S_OK)
    }

    /// PLACE (D752 §6): `[logfont, glyphs, count, visattr, analysis,
    /// advances out, offsets out, abc out]`.
    fn usp_place(&self, a: [u64; 8]) -> R {
        let [lf, glyphs_at, n, visattr, analysis, advances_out, offsets_out, abc_out] = a;
        let n = tri!(count(n));
        let f = tri!(self.usp_realize(lf)?);
        let an: ScriptAnalysis = self.mem.read_pod(GuestPtr::new(analysis)).map_err(|_| BAD_POINTER)?;
        if an.script() != script::UNDEFINED && script::tag_of(an.script()).is_none() {
            return hr(usp::E_INVALIDARG);
        }
        let glyphs: Vec<u16> = self.read_array(glyphs_at, n)?;
        let va: Vec<ScriptVisAttr> = self.read_array(visattr, n)?;
        let rtl = an.rtl() != 0;
        let mut fonts = lock(&self.fonts);
        // With fNoGlyphIndex the "glyphs" are characters (doc).
        let faces: Vec<u16> = if an.no_glyph_index() != 0 {
            let cs: Vec<char> = glyphs.iter().map(|&u| char::from_u32(u32::from(u)).unwrap_or('\u{FFFD}')).collect();
            let Some(map) = fonts.cmap(&f, &cs) else { return hr(usp::E_FAIL) };
            map.iter().map(|g| g.unwrap_or(0)).collect()
        } else {
            glyphs.clone()
        };
        let Some(metrics) = fonts.metrics(&f, &faces) else { return hr(usp::E_FAIL) };
        let placed: Vec<Placed> = match fonts.recall_placed(&f, order(&an), &glyphs) {
            Some(p) if p.len() == n => p,
            _ => metrics
                .iter()
                .zip(&va)
                .map(|(m, v)| {
                    let zero = v.zero_width() != 0 || v.diacritic() != 0;
                    Placed { advance: if zero { 0 } else { m.advance }, x_offset: 0, y_offset: 0 }
                })
                .collect(),
        };
        drop(fonts);
        let advances: Vec<i32> = placed.iter().map(|p| p.advance).collect();
        self.write_array(advances_out, &advances)?;
        if offsets_out != 0 {
            // du in the reading direction, dv up (D752 §6, inferred).
            let offsets: Vec<GOffset> = placed
                .iter()
                .map(|p| GOffset { du: if rtl { -p.x_offset } else { p.x_offset }, dv: p.y_offset })
                .collect();
            self.write_array(offsets_out, &offsets)?;
        }
        if abc_out != 0 {
            let abc = abc_of(&placed, &metrics, rtl && an.logical_order() != 0);
            self.mem.write_pod(GuestPtr::<Abc>::new(abc_out), &abc).map_err(|_| BAD_POINTER)?;
        }
        hr(usp::S_OK)
    }

    /// BREAK (D752 §8).
    fn usp_break(&self, chars: u64, n: u64, out: u64) -> R {
        let n = tri!(count(n));
        let text: Vec<u16> = self.read_array(chars, n)?;
        let b = uniscribe::breaks::breaks(&text);
        if b.dictionary {
            self.usp_limit(
                "usp10-dictionary-breaks",
                "Thai, Lao, Khmer and Myanmar words are not split: no line-break dictionary",
            );
        }
        self.write_array::<ScriptLogAttr>(out, &b.attrs)?;
        hr(usp::S_OK)
    }

    /// LAYOUT (D752 §9).
    fn usp_layout(&self, n: u64, levels: u64, v2l_out: u64, l2v_out: u64) -> R {
        let n = tri!(count(n));
        if levels == 0 {
            return hr(usp::E_INVALIDARG);
        }
        let levels = self.mem.read_vec(levels, n).map_err(|_| BAD_POINTER)?;
        let v2l = layout::visual_to_logical(&levels);
        if v2l_out != 0 {
            let v: Vec<i32> = v2l.iter().map(|&x| x as i32).collect();
            self.write_array(v2l_out, &v)?;
        }
        if l2v_out != 0 {
            let v: Vec<i32> = layout::logical_to_visual(&v2l).iter().map(|&x| x as i32).collect();
            self.write_array(l2v_out, &v)?;
        }
        hr(usp::S_OK)
    }

    /// LOGICAL_WIDTHS (D752 §10): S_OK in all cases; nothing is written
    /// for a count of 0 or less or a NULL pointer.
    fn usp_logical_widths(&self, analysis: u64, chars: u64, glyphs: u64, widths: u64, clusters: u64, out: u64) -> R {
        let (Ok(chars), Ok(glyphs)) = (count(chars), count(glyphs)) else { return hr(usp::S_OK) };
        if analysis == 0 || widths == 0 || clusters == 0 || out == 0 {
            return hr(usp::S_OK);
        }
        let an: ScriptAnalysis = self.mem.read_pod(GuestPtr::new(analysis)).map_err(|_| BAD_POINTER)?;
        let w: Vec<i32> = self.read_array(widths, glyphs)?;
        let c: Vec<u16> = self.read_array(clusters, chars)?;
        let dx = layout::logical_widths(an.rtl() != 0 && an.logical_order() == 0, &w, &c);
        self.write_array(out, &dx)?;
        hr(usp::S_OK)
    }
}

/// The run's ABC (D752 §6): the ink box of its glyphs at their pens and
/// offsets, in visual order (`reversed` when the arrays are an RTL run in
/// logical order).
fn abc_of(placed: &[Placed], metrics: &[text::shape::Metric], reversed: bool) -> Abc {
    let total: i32 = placed.iter().map(|p| p.advance).sum();
    let mut order: Vec<usize> = (0..placed.len()).collect();
    if reversed {
        order.reverse();
    }
    let mut pen = 0f32;
    let mut ink: Option<(f32, f32)> = None;
    for i in order {
        if let Some((l, r)) = metrics[i].ink {
            let x = pen + placed[i].x_offset as f32;
            ink = Some(ink.map_or((x + l, x + r), |(a, b)| (a.min(x + l), b.max(x + r))));
        }
        pen += placed[i].advance as f32;
    }
    match ink {
        None => Abc { a: 0, b: total.max(0) as u32, c: 0 },
        Some((l, r)) => {
            let a = l.floor() as i32;
            let b = (r.ceil() as i32 - a).max(0);
            Abc { a, b: b as u32, c: total - a - b }
        }
    }
}
