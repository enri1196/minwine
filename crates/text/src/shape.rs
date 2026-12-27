//! Single-font shaping for usp10 (D752 §5, §6): one item shaped by harfrust
//! in a realized font's face, with no fallback to another face (Uniscribe
//! has none: the caller picks another font on USP_E_SCRIPT_NOT_IN_FONT);
//! the face's `cmap`, horizontal metrics, ink extents and GDEF classes; and
//! a memo of recent shaping results for ScriptPlace, which gets the glyphs
//! but not the text.

use std::collections::VecDeque;

use cosmic_text::fontdb;
use cosmic_text::skrifa::raw::TableProvider;
use cosmic_text::skrifa::{GlyphId, MetadataProvider, instance::Size};
use harfrust::{BufferClusterLevel, BufferFlags, Direction, Feature, Script, Tag, UnicodeBuffer};

use crate::glyph::{existing, location, num_glyphs};
use crate::{Engine, Font, Layout, round};

/// One item to shape.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    pub text: &'a [u16],
    /// The item's script, an ISO 15924 code (`Zyyy` for Common).
    pub script: [u8; 4],
    pub rtl: bool,
    /// `fLinkBefore`/`fLinkAfter`: a ZWJ as the context before or after.
    pub link_before: bool,
    pub link_after: bool,
    /// `fInhibitLigate`: `liga`, `clig` and `rlig` off.
    pub inhibit_ligate: bool,
    /// `fDisplayZWG`: default-ignorable characters keep their own glyphs.
    pub display_zwg: bool,
}

/// A glyph as harfrust placed it, in pixels: the advance, and the offset
/// from the pen (x right, y up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    pub advance: i32,
    pub x_offset: i32,
    pub y_offset: i32,
}

/// A shaped item, in harfrust's order (visual: an RTL item reversed).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub glyphs: Vec<u16>,
    /// The UTF-16 index of each glyph's source character.
    pub sources: Vec<usize>,
    pub placed: Vec<Placed>,
    /// Whether the face's GDEF classes make each glyph a mark; `None` for a
    /// face without GDEF glyph classes.
    pub marks: Option<Vec<bool>>,
}

/// A glyph's horizontal metric and its ink's horizontal extent, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metric {
    pub advance: i32,
    /// The ink's left and right edges from the origin; `None` without ink.
    pub ink: Option<(f32, f32)>,
}

/// What a memo entry depends on: the face, its size and style, the glyphs
/// in the order ScriptShape gave them, and that order (`fRTL`,
/// `fLogicalOrder`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlacedKey {
    id: fontdb::ID,
    size: u32,
    weight: u16,
    italic: bool,
    order: u8,
    glyphs: Vec<u16>,
}

/// How many shaping results the memo keeps.
const PLACED_KEPT: usize = 64;

pub(crate) type PlacedMemo = VecDeque<(PlacedKey, Vec<Placed>)>;

fn key(f: &Font, order: u8, glyphs: &[u16]) -> PlacedKey {
    PlacedKey { id: f.id, size: f.size.to_bits(), weight: f.weight, italic: f.italic, order, glyphs: glyphs.to_vec() }
}

impl Engine {
    /// `r` shaped by harfrust in `f`'s face alone, with the cluster level
    /// "monotone characters" (D752 §5). `None` without the face.
    pub fn shape_run(&mut self, f: &Font, r: &Request) -> Option<Run> {
        let font = self.system().get_font(f.id, fontdb::Weight(f.weight))?;
        let mut buf = UnicodeBuffer::new();
        let mut at = 0u32;
        for c in char::decode_utf16(r.text.iter().copied()) {
            let (c, len) = match c {
                Ok(c) => (c, c.len_utf16() as u32),
                Err(_) => (char::REPLACEMENT_CHARACTER, 1),
            };
            buf.add(c, at);
            at += len;
        }
        buf.set_direction(if r.rtl { Direction::RightToLeft } else { Direction::LeftToRight });
        buf.set_script(Script::from_iso15924_tag(Tag::new(&r.script)).unwrap_or(harfrust::script::COMMON));
        buf.set_cluster_level(BufferClusterLevel::MonotoneCharacters);
        let mut flags = BufferFlags::empty();
        if r.link_before {
            buf.set_pre_context("\u{200D}");
        } else {
            flags |= BufferFlags::BEGINNING_OF_TEXT;
        }
        if r.link_after {
            buf.set_post_context("\u{200D}");
        } else {
            flags |= BufferFlags::END_OF_TEXT;
        }
        if r.display_zwg {
            flags |= BufferFlags::PRESERVE_DEFAULT_IGNORABLES;
        }
        buf.set_flags(flags);
        let features: Vec<Feature> = if r.inhibit_ligate {
            [b"liga", b"clig", b"rlig"].iter().map(|t| Feature::new(Tag::new(t), 0, ..)).collect()
        } else {
            Vec::new()
        };
        let out = font.shaper().shape(buf, &features);
        let scale = f.size / font.shaper().units_per_em() as f32;
        let px = |v: i32| round(v as f32 * scale);
        let glyphs: Vec<u16> = out.glyph_infos().iter().map(|i| i.glyph_id as u16).collect();
        let sources = out.glyph_infos().iter().map(|i| i.cluster as usize).collect();
        let placed = out
            .glyph_positions()
            .iter()
            .map(|p| Placed { advance: px(p.x_advance), x_offset: px(p.x_offset), y_offset: px(p.y_offset) })
            .collect();
        let marks = self.with_face(f, |face, _| {
            let classes = face.gdef().ok()?.glyph_class_def()?.ok()?;
            Some(glyphs.iter().map(|&g| classes.get(GlyphId::new(u32::from(g))) == 3).collect())
        });
        Some(Run { glyphs, sources, placed, marks })
    }

    /// Each character's glyph in `f`'s face's `cmap`; `None` for one the
    /// face lacks. `None` without the face.
    pub fn cmap(&mut self, f: &Font, chars: &[char]) -> Option<Vec<Option<u16>>> {
        self.with_face(f, |face, _| {
            let map = face.charmap();
            Some(chars.iter().map(|&c| map.map(c).map(|g| g.to_u32() as u16)).collect())
        })
    }

    /// Each glyph's advance (the face's horizontal metric at `f`'s size,
    /// rounded to a pixel) and ink extent, a variable face's at `f`'s
    /// weight; a glyph past the last is glyph 0 (GetCharWidthI in native run
    /// 51923981536, D1404). `None` without the face.
    pub fn metrics(&mut self, f: &Font, glyphs: &[u16]) -> Option<Vec<Metric>> {
        let (size, weight) = (f.size, f.weight);
        self.with_face(f, |face, _| {
            let at = location(face, weight);
            let m = face.glyph_metrics(Size::new(size), &at);
            let n = num_glyphs(face);
            Some(
                glyphs
                    .iter()
                    .map(|&g| {
                        let gid = existing(g, n);
                        let ink = m.bounds(gid).filter(|b| b.x_max > b.x_min).map(|b| (b.x_min, b.x_max));
                        Metric { advance: round(m.advance_width(gid).unwrap_or(0.0)), ink }
                    })
                    .collect(),
            )
        })
    }

    /// GetCharWidthInfo's three values, pixels: the least room a glyph has to
    /// its left and to its right, and the narrowest glyph's width. `None`
    /// without the face.
    pub fn width_info(&mut self, f: &Font) -> Option<[i32; 3]> {
        let size = f.size;
        self.with_face(f, |face, _| {
            let hhea = face.hhea().ok()?;
            let scale = size / f32::from(face.head().ok()?.units_per_em().max(1));
            let px = |v: i16| round(f32::from(v) * scale);
            let hmtx = face.hmtx().ok()?;
            let narrowest = hmtx.h_metrics().iter().map(|m| m.advance()).min()?;
            Some([
                px(hhea.min_left_side_bearing().to_i16()),
                px(hhea.min_right_side_bearing().to_i16()),
                round(f32::from(narrowest) * scale),
            ])
        })
    }

    /// GetTextExtentExPointI's layout of glyphs one after another, with the
    /// spacing [`Engine::layout`] gives characters; that the glyph of the
    /// break character is a break is inferred. `None` without the face.
    pub fn glyph_layout(&mut self, f: &Font, glyphs: &[u16]) -> Option<Layout> {
        let break_glyph = *self.glyph_indices(f, &[f.metrics.break_char], false)?.first()?;
        let mut pen = 0;
        let ends = self.metrics(f, glyphs)?.into_iter().zip(glyphs).map(|(m, &g)| {
            pen = f.spacing.after(pen, m.advance, 1, usize::from(g == break_glyph));
            pen
        });
        Some(Layout::of(&ends.collect::<Vec<_>>()))
    }

    /// Whether `script`'s characters in `text` have glyphs in `f`'s face:
    /// false when some character of that script is in the text and the
    /// face maps none of them (D752 §5). `None` without the face.
    pub fn supports(&mut self, f: &Font, text: &[u16], is_of_script: impl Fn(char) -> bool) -> Option<bool> {
        let of_script: Vec<char> =
            char::decode_utf16(text.iter().copied()).filter_map(Result::ok).filter(|&c| is_of_script(c)).collect();
        if of_script.is_empty() {
            return Some(true);
        }
        Some(self.cmap(f, &of_script)?.iter().any(Option::is_some))
    }

    /// Keep a shaping result for ScriptPlace: `placed` for `glyphs` in
    /// `order`, in `f`.
    pub fn remember_placed(&mut self, f: &Font, order: u8, glyphs: &[u16], placed: Vec<Placed>) {
        let k = key(f, order, glyphs);
        self.placed.retain(|(old, _)| *old != k);
        if self.placed.len() >= PLACED_KEPT {
            self.placed.pop_front();
        }
        self.placed.push_back((k, placed));
    }

    /// The kept shaping result for `glyphs` in `order` in `f`, if any.
    #[must_use]
    pub fn recall_placed(&self, f: &Font, order: u8, glyphs: &[u16]) -> Option<Vec<Placed>> {
        let k = key(f, order, glyphs);
        self.placed.iter().rev().find(|(old, _)| *old == k).map(|(_, p)| p.clone())
    }
}

#[cfg(test)]
mod tests;
