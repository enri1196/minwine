//! Fonts a process adds and removes (D439, P10, D1310), and what a face's
//! file holds: GetFontData's tables and GetFontUnicodeRanges.

use crate::{Added, Engine, Font};
use cosmic_text::fontdb;
use cosmic_text::skrifa::{
    self, MetadataProvider,
    raw::TableProvider,
    raw::tables::kern::{Subtable, SubtableKind},
};
use std::collections::HashMap;

/// GetFontData's `ttcf`: the whole of a TrueType Collection's file.
const TTCF: u32 = u32::from_le_bytes(*b"ttcf");

/// Who added a font file; each addition is removed once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// AddFontResourceEx: the file's full path and the flags it came with,
    /// which RemoveFontResourceEx must repeat (Learn).
    File(String, u32),
    /// AddFontMemResourceEx's handle.
    Memory(u32),
    /// Never removed.
    Process,
}

/// One addition of a font file, `hide`den from enumeration or not.
#[derive(Clone, Debug)]
pub(crate) struct Addition {
    origin: Origin,
    hide: bool,
}

/// The characters a face maps, for GetFontUnicodeRanges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ranges {
    /// Runs of characters of the Basic Multilingual Plane, first and count.
    pub runs: Vec<(u16, u16)>,
    pub characters: u32,
    /// Every glyph index fits a byte.
    pub bytes: bool,
}

/// Two characters and how much closer (negative) or further apart they are
/// drawn, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KernPair {
    pub first: u16,
    pub second: u16,
    pub amount: f64,
}

impl Engine {
    /// Add a font file for the process alone, not enumerated (GDI+'s
    /// PrivateFontCollection, D1623): the names of its families.
    pub fn add_private(&mut self, data: Vec<u8>) -> Vec<String> {
        if self.add_from(data.clone(), Origin::Process, true) == 0 {
            return Vec::new();
        }
        let ids = self.added.iter().find(|a| *a.data == data).map(|a| a.ids.clone()).unwrap_or_default();
        let db = self.system().db();
        let mut names: Vec<String> = Vec::new();
        for name in ids.iter().filter_map(|&id| Some(db.face(id)?.families.first()?.0.clone())) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// Add a font file: how many faces it has, 0 when none can be read.
    pub(crate) fn add_from(&mut self, data: Vec<u8>, origin: Origin, hide: bool) -> usize {
        let new = Addition { origin, hide };
        let at = match self.added.iter().position(|a| *a.data == data) {
            Some(i) => {
                self.added[i].additions.push(new);
                i
            }
            None => {
                let data = std::sync::Arc::new(data);
                let source = fontdb::Source::Binary(data.clone());
                let ids: Vec<fontdb::ID> = self.system().db_mut().load_font_source(source).into_iter().collect();
                if ids.is_empty() {
                    return 0;
                }
                self.realized.clear();
                self.added.push(Added { data, ids, additions: vec![new] });
                self.added.len() - 1
            }
        };
        self.hide_added(at);
        self.added[at].ids.len()
    }

    /// Faces are enumerated while one addition does not hide them.
    fn hide_added(&mut self, at: usize) {
        let hide = self.added[at].additions.iter().all(|a| a.hide);
        for &id in &self.added[at].ids {
            if hide {
                self.hidden.insert(id);
            } else {
                self.hidden.remove(&id);
            }
        }
    }

    /// Undo the latest addition by `origin`; the last one of a file takes
    /// its faces away, and every LOGFONT is realized afresh.
    fn remove_from(&mut self, origin: &Origin) -> bool {
        let of = |a: &Added| a.additions.iter().rposition(|r| r.origin == *origin);
        let Some((at, k)) = self.added.iter().enumerate().rev().find_map(|(i, a)| of(a).map(|k| (i, k))) else {
            return false;
        };
        self.added[at].additions.remove(k);
        if !self.added[at].additions.is_empty() {
            self.hide_added(at);
            return true;
        }
        for id in self.added.remove(at).ids {
            self.hidden.remove(&id);
            self.system().db_mut().remove_face(id);
        }
        self.realized.clear();
        self.layouts.clear();
        self.placed = crate::shape::PlacedMemo::new();
        true
    }

    /// AddFontResourceEx: the file at the full path `name`, whose `flags`
    /// go with it; with `not_enum` (FR_NOT_ENUM) it is never enumerated.
    pub fn add_file(&mut self, name: &str, flags: u32, data: Vec<u8>, not_enum: bool) -> usize {
        self.add_from(data, Origin::File(name.to_lowercase(), flags), not_enum)
    }

    /// RemoveFontResourceEx: one addition of the file with the same flags.
    pub fn remove_file(&mut self, name: &str, flags: u32) -> bool {
        self.remove_from(&Origin::File(name.to_lowercase(), flags))
    }

    /// AddFontMemResourceEx: its handle and the number of faces; they are
    /// never enumerated (Learn).
    pub fn add_memory(&mut self, data: Vec<u8>) -> Option<(u32, usize)> {
        let handle = self.next_memory + 1;
        let n = self.add_from(data, Origin::Memory(handle), true);
        if n == 0 {
            return None;
        }
        self.next_memory = handle;
        Some((handle, n))
    }

    /// RemoveFontMemResourceEx.
    pub fn remove_memory(&mut self, handle: u32) -> bool {
        self.remove_from(&Origin::Memory(handle))
    }

    /// GetFontData: `with` the bytes of the table `tag` (its four letters in
    /// memory order), of the face's font (0), or of the whole collection
    /// (`ttcf`).
    pub fn font_data<R>(&mut self, f: &Font, tag: u32, with: impl FnOnce(&[u8]) -> R) -> Option<R> {
        self.system().db().with_face_data(f.id, |data, index| {
            let part = match tag {
                TTCF => data.starts_with(b"ttcf").then_some(data),
                0 => data.get(face_offset(data, index)?..),
                _ => {
                    let face = skrifa::FontRef::from_index(data, index).ok()?;
                    let table = face.data_for_tag(skrifa::Tag::new(&tag.to_le_bytes()))?;
                    return Some(with(table.as_bytes()));
                }
            };
            part.map(with)
        })?
    }

    /// GetFontUnicodeRanges.
    pub fn unicode_ranges(&mut self, f: &Font) -> Option<Ranges> {
        self.with_face(f, |face, _| {
            let mut chars: Vec<(u16, u32)> = face
                .charmap()
                .mappings()
                .filter_map(|(c, g)| Some((u16::try_from(c).ok()?, g.to_u32())))
                .filter(|&(_, g)| g != 0)
                .collect();
            chars.sort_unstable();
            chars.dedup_by_key(|c| c.0);
            let mut r = Ranges { bytes: chars.iter().all(|c| c.1 < 256), ..Ranges::default() };
            r.characters = chars.len() as u32;
            r.runs = runs(chars.into_iter().map(|c| c.0));
            Some(r)
        })
    }

    /// GetKerningPairs: the pairs of the face's `kern` table, each for the
    /// first character of the Basic Multilingual Plane that has the pair's
    /// glyphs (native run 51923981536, D1404), in the table's order; empty for
    /// a face without one. Kerning that a face has only in OpenType's `GPOS`
    /// is not among them (inferred: Learn speaks of the font's kerning pairs).
    pub fn kerning(&mut self, f: &Font) -> Vec<KernPair> {
        let size = f64::from(f.size);
        let pairs = self.with_face(f, |face, _| {
            let kern = face.kern().ok()?;
            let scale = size / f64::from(face.head().ok()?.units_per_em().max(1));
            let mut chars: HashMap<u32, u16> = HashMap::new();
            for (c, g) in face.charmap().mappings() {
                if let Ok(c) = u16::try_from(c) {
                    chars.entry(g.to_u32()).and_modify(|first| *first = c.min(*first)).or_insert(c);
                }
            }
            let of = |g: u16| chars.get(&u32::from(g)).copied();
            let mut out = Vec::new();
            for t in kern.subtables().filter_map(Result::ok) {
                // A subtable of minimum values limits kerning, it is none.
                let minimum = matches!(&t, Subtable::Ot(t) if t.coverage() & 2 != 0);
                if !t.is_horizontal() || minimum || t.is_cross_stream() || t.is_variable() {
                    continue;
                }
                let Ok(SubtableKind::Format0(t)) = t.kind() else { continue };
                for p in t.pairs() {
                    let amount = f64::from(p.value()) * scale;
                    let (Some(first), Some(second)) = (of(p.left().to_u16()), of(p.right().to_u16())) else {
                        continue;
                    };
                    out.push(KernPair { first, second, amount });
                }
            }
            Some(out)
        });
        pairs.unwrap_or_default()
    }

    /// The face's FONTSIGNATURE: fsUsb[4], then fsCsb[2].
    pub fn signature(&mut self, f: &Font) -> Option<[u32; 6]> {
        self.system().db().with_face_data(f.id, |data, index| crate::tables(data, index).map(|t| t.signature))?
    }
}

/// Characters in order as runs (WCRANGEs): the first and how many. A count
/// is a WORD, so the whole plane is two of them.
fn runs(chars: impl Iterator<Item = u16>) -> Vec<(u16, u16)> {
    let mut out: Vec<(u16, u16)> = Vec::new();
    for c in chars {
        match out.last_mut() {
            Some((first, n)) if *n < u16::MAX && u32::from(*first) + u32::from(*n) == u32::from(c) => *n += 1,
            _ => out.push((c, 1)),
        }
    }
    out
}

/// Where the face `index` starts in a font file: 0, or its place in a
/// collection.
fn face_offset(data: &[u8], index: u32) -> Option<usize> {
    if !data.starts_with(b"ttcf") {
        return Some(0);
    }
    let at = 12 + 4 * index as usize;
    let b = data.get(at..at + 4)?;
    Some(u32::from_be_bytes(b.try_into().ok()?) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LogFont;

    const TEST: &[u8] = include_bytes!("../../../tests/conformance/gdi_glyph/minwine-test.ttf");
    const PAIR: &[u8] = include_bytes!("../../../tests/conformance/gdi_glyph/minwine-pair.ttc");

    fn font(e: &mut Engine, face: &str, weight: i32) -> Font {
        let lf = LogFont { height: -16, weight, face: face.encode_utf16().collect(), ..LogFont::default() };
        e.realize(&lf).unwrap()
    }

    fn named(e: &mut Engine, face: &str) -> bool {
        font(e, face, 400).family == face
    }

    #[test]
    fn files_go_when_every_addition_is_removed() {
        let mut e = Engine::default();
        assert_eq!(e.add_file("C:\\a.ttf", 0x10, TEST.to_vec(), false), 1);
        assert_eq!(e.add_file("c:\\A.TTF", 0x10, TEST.to_vec(), false), 1);
        assert_eq!(e.add_file("c:\\a.ttf", 0x30, TEST.to_vec(), true), 1);
        assert!(named(&mut e, "Minwine Test"));
        assert!(!e.remove_file("c:\\a.ttf", 0) && !e.remove_file("c:\\b.ttf", 0x10));
        assert!(e.remove_file("c:\\a.ttf", 0x10));
        assert_eq!(e.enumerate(Some("Minwine Test"), None).len(), 1);
        assert!(e.remove_file("c:\\a.ttf", 0x10));
        // The FR_NOT_ENUM addition is left.
        assert!(e.enumerate(Some("Minwine Test"), None).is_empty() && named(&mut e, "Minwine Test"));
        assert!(e.remove_file("c:\\a.ttf", 0x30) && !e.remove_file("c:\\a.ttf", 0x30));
        assert!(!named(&mut e, "Minwine Test"));
        assert_eq!(e.add_file("c:\\a.ttf", 0, b"no font".to_vec(), false), 0);
        assert!(!e.remove_file("c:\\a.ttf", 0));
    }

    /// The pairs of a `kern` table, once for a glyph of several characters.
    #[test]
    fn kerning_pairs() {
        const KERN: &[u8] = include_bytes!("../../../tests/conformance/m11_b_p10_fonts/minwine-kern.ttf");
        let mut e = Engine::default();
        e.add_font(KERN.to_vec(), false);
        e.add_font(TEST.to_vec(), false);
        let f = font(&mut e, "Minwine Kern", 400);
        let p = |first: char, second: char, amount| KernPair { first: first as u16, second: second as u16, amount };
        let want = [p(' ', 'A', -1.0), p('A', 'B', -2.0), p('A', '\u{416}', 3.0), p('B', 'A', 1.0)];
        assert_eq!(e.kerning(&f), want);
        // They change no text (run 51923981536): only `GPOS` does.
        let units: Vec<u16> = "ABAB".encode_utf16().collect();
        assert!(!f.kerned && e.layout(&f, &units).extents == [11, 21, 32, 42]);
        let f = font(&mut e, "Minwine Test", 400);
        assert!(e.kerning(&f).is_empty());

        // The same subtable with the "minimum" bit is a limit, not kerning.
        let mut limits = KERN.to_vec();
        let entry = limits.windows(4).position(|w| w == b"kern").unwrap() + 8;
        let at = u32::from_be_bytes(limits[entry..entry + 4].try_into().unwrap()) as usize;
        // The table's version and count, the subtable's version and length.
        assert_eq!(limits[at + 8..at + 10], [0, 1]);
        limits[at + 9] |= 2;
        let mut e = Engine::default();
        e.add_font(limits, false);
        let f = font(&mut e, "Minwine Kern", 400);
        assert!(f.family == "Minwine Kern" && e.kerning(&f).is_empty());
    }

    #[test]
    fn runs_hold_at_most_a_word_of_characters() {
        assert_eq!(runs([3, 4, 5, 9, 10].into_iter()), [(3, 3), (9, 2)]);
        assert_eq!(runs(0..=u16::MAX), [(0, u16::MAX), (u16::MAX, 1)]);
        assert_eq!(runs(std::iter::empty()), []);
    }

    #[test]
    fn memory_fonts_have_handles_and_are_not_enumerated() {
        let mut e = Engine::default();
        let (a, n) = e.add_memory(PAIR.to_vec()).unwrap();
        let (b, _) = e.add_memory(PAIR.to_vec()).unwrap();
        assert!(n == 2 && a != b && a != 0);
        assert!(named(&mut e, "Minwine Pair") && e.enumerate(Some("Minwine Pair"), None).is_empty());
        assert!(e.remove_memory(a) && !e.remove_memory(a) && named(&mut e, "Minwine Pair"));
        assert!(e.remove_memory(b) && !named(&mut e, "Minwine Pair"));
        assert_eq!(e.add_memory(Vec::new()), None);
    }

    #[test]
    fn tables_and_ranges() {
        let mut e = Engine::default();
        e.add_font(TEST.to_vec(), false);
        e.add_font(PAIR.to_vec(), false);
        let f = font(&mut e, "Minwine Test", 400);
        assert_eq!(e.font_data(&f, 0, <[u8]>::to_vec).unwrap(), TEST);
        assert_eq!(e.font_data(&f, TTCF, <[u8]>::len), None);
        assert_eq!(e.font_data(&f, u32::from_le_bytes(*b"head"), <[u8]>::len), Some(54));
        assert_eq!(e.font_data(&f, u32::from_le_bytes(*b"none"), <[u8]>::len), None);
        let bold = font(&mut e, "Minwine Pair", 700);
        assert_eq!(e.font_data(&bold, TTCF, <[u8]>::len), Some(PAIR.len()));
        let at = PAIR.len() - e.font_data(&bold, 0, <[u8]>::len).unwrap();
        assert!(at > 12 && PAIR[at..].starts_with(&[0, 1, 0, 0]));
        let r = e.unicode_ranges(&f).unwrap();
        assert_eq!(r, Ranges { runs: vec![(0x20, 1), (0x41, 3), (0xA0, 1)], characters: 5, bytes: true });
        assert_eq!(e.signature(&f).map(|s| s[4] & 1), Some(1));
    }

    #[test]
    fn a_family_is_found_by_its_name_in_any_case() {
        let mut e = Engine::default();
        for name in ["Microsoft Sans Serif", "courier new", "Times New Roman"] {
            let (family, m) = e.family(name).expect(name);
            assert!(family.eq_ignore_ascii_case(name), "{family}");
            assert!(m.ascent > m.descent && m.descent > 0, "{name}");
        }
        assert!(e.family("No Such Family").is_none());
        assert!(e.family("").is_none());
    }
}
