//! A shaped run's `pwLogClust` and `SCRIPT_VISATTR`s (D752 §5), from the
//! source character of each glyph.

use alloc::vec;
use alloc::vec::Vec;

use nt_types::abi::{ScriptVisAttr, usp};
use unicode_bidi::{BidiClass, BidiDataSource, HardcodedBidiData};
use unicode_segmentation::UnicodeSegmentation;

use crate::{Utf8, decode};

/// A shaped run's glyphs, in the order ScriptShape returns them.
#[derive(Clone, Copy, Debug)]
pub struct Glyphs<'a> {
    /// The UTF-16 index of the character each glyph came from (harfrust's
    /// clusters at the "monotone characters" level).
    pub sources: &'a [usize],
    /// Whether the face's GDEF classes make each glyph a mark; `None` for
    /// a face without GDEF glyph classes.
    pub marks: Option<&'a [bool]>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// The arrays are in RTL visual order (`fRTL` without
    /// `fLogicalOrder`): a cluster's logically first glyph is its last.
    pub descending: bool,
    /// Clusters cover whole extended grapheme clusters (shaping); without,
    /// one cluster per character (`SCRIPT_UNDEFINED`, `fNoGlyphIndex`).
    pub graphemes: bool,
    /// An Arabic item: blanks justify as `SCRIPT_JUSTIFY_ARABIC_BLANK`.
    pub arabic: bool,
    /// `fDisplayZWG`: zero-width characters show their glyphs.
    pub display_zwg: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clusters {
    pub log_clust: Vec<u16>,
    pub visattr: Vec<ScriptVisAttr>,
}

/// The zero-width characters whose glyph gets `fZeroWidth` (doc names ZWJ
/// and ZWNJ; the rest of the list is inferred, D752 §5).
#[must_use]
pub const fn is_zero_width(c: char) -> bool {
    matches!(
        c,
        '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}' | '\u{FEFF}'
    )
}

/// A space separator (general category Zs).
#[must_use]
pub const fn is_space_separator(c: char) -> bool {
    matches!(c, ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}

/// The clusters and visual attributes of `glyphs` shaped from `text`. A
/// cluster starts at the grapheme start (or, without `graphemes`, the
/// character start) of each glyph's source; a character belongs to the
/// cluster with the greatest start at or before it (the first cluster if
/// none); `pwLogClust` points at the cluster's logically first glyph.
/// Glyph indices past 0xFFFF are cut to 16 bits: the caller refuses so
/// many glyphs first.
#[must_use]
pub fn clusters(text: &[u16], glyphs: &Glyphs, o: &Options) -> Clusters {
    let n = text.len();
    let units = decode(text);
    // Each unit's character, and the start of its cluster unit.
    let mut char_at = vec![char::REPLACEMENT_CHARACTER; n];
    let mut base = vec![0usize; n];
    for (k, u) in units.iter().enumerate() {
        let end = units.get(k + 1).map_or(n, |v| v.at);
        for i in u.at..end {
            char_at[i] = u.c;
            base[i] = u.at;
        }
    }
    if o.graphemes {
        let utf8 = Utf8::new(&units);
        let mut starts: Vec<usize> = utf8.s.grapheme_indices(true).filter_map(|(b, _)| utf8.unit(b)).collect();
        starts.push(n);
        for w in starts.windows(2) {
            base[w[0]..w[1]].fill(w[0]);
        }
    }
    let count = glyphs.sources.len();
    let start: Vec<usize> = glyphs.sources.iter().map(|&s| base[s.min(n.saturating_sub(1))]).collect();
    let mut starts = start.clone();
    starts.sort_unstable();
    starts.dedup();
    // The logically first glyph of each cluster, by cluster start.
    let first = |s: usize| {
        let mut g = (0..count).filter(|&g| start[g] == s);
        if o.descending { g.next_back() } else { g.next() }.unwrap_or(0)
    };
    let firsts: Vec<usize> = starts.iter().map(|&s| first(s)).collect();
    let log_clust = (0..n)
        .map(|i| {
            let k = starts.partition_point(|&s| s <= i).saturating_sub(1);
            firsts.get(k).copied().unwrap_or(0) as u16
        })
        .collect();
    let visattr = (0..count)
        .map(|g| {
            let c = char_at.get(glyphs.sources[g]).copied().unwrap_or(char::REPLACEMENT_CHARACTER);
            let mut v = ScriptVisAttr::default();
            let cluster_start = firsts.contains(&g);
            v.set_cluster_start(u16::from(cluster_start));
            let mark = match glyphs.marks {
                Some(m) => m[g],
                None => !cluster_start && HardcodedBidiData.bidi_class(c) == BidiClass::NSM,
            };
            v.set_diacritic(u16::from(mark));
            v.set_zero_width(u16::from(is_zero_width(c) && !o.display_zwg));
            v.set_justification(if !is_space_separator(c) {
                usp::JUSTIFY_NONE
            } else if o.arabic {
                usp::JUSTIFY_ARABIC_BLANK
            } else {
                usp::JUSTIFY_BLANK
            });
            v
        })
        .collect();
    Clusters { log_clust, visattr }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn shape(text: &str, sources: &[usize], marks: Option<&[bool]>, o: Options) -> Clusters {
        clusters(&u(text), &Glyphs { sources, marks }, &o)
    }

    fn starts(c: &Clusters) -> Vec<u16> {
        c.visattr.iter().map(ScriptVisAttr::cluster_start).collect()
    }

    const SHAPED: Options = Options { descending: false, graphemes: true, arabic: false, display_zwg: false };

    #[test]
    fn one_glyph_per_character() {
        let c = shape("abc", &[0, 1, 2], None, SHAPED);
        assert_eq!(c.log_clust, [0, 1, 2]);
        assert_eq!(starts(&c), [1, 1, 1]);
    }

    #[test]
    fn a_ligature_is_one_cluster_of_its_characters() {
        // "fi" as one glyph, then "a".
        let c = shape("fia", &[0, 2], None, SHAPED);
        assert_eq!(c.log_clust, [0, 0, 1]);
        assert_eq!(starts(&c), [1, 1]);
    }

    #[test]
    fn a_combining_mark_joins_its_base_and_is_a_diacritic() {
        let c = shape("e\u{301}x", &[0, 1, 2], Some(&[false, true, false]), SHAPED);
        assert_eq!(c.log_clust, [0, 0, 2]);
        assert_eq!(starts(&c), [1, 0, 1]);
        assert_eq!(c.visattr[1].diacritic(), 1);
        // Without GDEF classes the mark is found by its bidi class (NSM).
        let c = shape("e\u{301}x", &[0, 1, 2], None, SHAPED);
        assert_eq!(c.visattr.iter().map(ScriptVisAttr::diacritic).collect::<Vec<_>>(), [0, 1, 0]);
        // A precomposed glyph for both characters.
        let c = shape("e\u{301}x", &[0, 2], None, SHAPED);
        assert_eq!(c.log_clust, [0, 0, 1]);
    }

    #[test]
    fn an_rtl_run_in_visual_order_has_decreasing_clusters() {
        let rtl = Options { descending: true, ..SHAPED };
        let c = shape("\u{5D0}\u{5D1}\u{5D2}", &[2, 1, 0], None, rtl);
        assert_eq!(c.log_clust, [2, 1, 0]);
        // A ligature of characters 0 and 1 (rightmost glyph), then 2.
        let c = shape("\u{5D0}\u{5D1}\u{5D2}", &[2, 0], None, rtl);
        assert_eq!(c.log_clust, [1, 1, 0]);
        // Character 0 shaped to two glyphs: its logically first is the
        // rightmost (index 2); the other glyph is not a cluster start.
        let c = shape("\u{5D0}\u{5D1}", &[1, 0, 0], None, rtl);
        assert_eq!(c.log_clust, [2, 0]);
        assert_eq!(starts(&c), [1, 0, 1]);
        // In logical order the same run increases.
        let c = shape("\u{5D0}\u{5D1}", &[0, 0, 1], None, SHAPED);
        assert_eq!(c.log_clust, [0, 2]);
        assert_eq!(starts(&c), [1, 0, 1]);
    }

    #[test]
    fn without_graphemes_each_character_is_a_cluster() {
        let o = Options { graphemes: false, ..SHAPED };
        let c = shape("e\u{301}", &[0, 1], None, o);
        assert_eq!(c.log_clust, [0, 1]);
        assert_eq!(starts(&c), [1, 1]);
        // A surrogate pair is one character with one glyph.
        let c = shape("a\u{10330}b", &[0, 1, 3], None, o);
        assert_eq!(c.log_clust, [0, 1, 1, 2]);
    }

    #[test]
    fn zero_width_and_blank_glyphs() {
        let c = shape("a\u{200D}b c", &[0, 1, 2, 3, 4], None, Options { graphemes: false, ..SHAPED });
        let zw: Vec<u16> = c.visattr.iter().map(ScriptVisAttr::zero_width).collect();
        assert_eq!(zw, [0, 1, 0, 0, 0]);
        let j: Vec<u16> = c.visattr.iter().map(ScriptVisAttr::justification).collect();
        assert_eq!(j, [0, 0, 0, usp::JUSTIFY_BLANK, 0]);
        let o = Options { graphemes: false, display_zwg: true, arabic: true, ..SHAPED };
        let c = shape("a\u{200D} ", &[0, 1, 2], None, o);
        assert_eq!(c.visattr[1].zero_width(), 0);
        assert_eq!(c.visattr[2].justification(), usp::JUSTIFY_ARABIC_BLANK);
    }
}
