//! ScriptItemize (D752 §4): a string cut into items of one level and one
//! script, each with its `SCRIPT_ANALYSIS`.

use alloc::vec;
use alloc::vec::Vec;

use nt_types::abi::{ScriptAnalysis, ScriptControl, ScriptItem, ScriptState};
use unicode_bidi::data_source::BidiMatchedOpeningBracket;
use unicode_bidi::{BidiClass, BidiDataSource, HardcodedBidiData, Level};
use unicode_script::{Script, UnicodeScript};

use crate::{Unit, decode, is_control, script};

/// Digit substitution was asked for (`fDigitSubstitute`): digits stay as
/// written (`limit usp10-digit-substitution`).
pub const LIMIT_DIGIT_SUBSTITUTION: u32 = 1;
/// `fInhibitSymSwap` was set: RTL runs are still mirrored
/// (`limit usp10-sym-swap`).
pub const LIMIT_SYM_SWAP: u32 = 2;
/// `fGcpClusters` was set (`limit usp10-gcp-clusters`).
pub const LIMIT_GCP_CLUSTERS: u32 = 4;

/// ScriptItemize's answer: the items without the terminal one, and the
/// declared limits the call met.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Itemized {
    pub items: Vec<ScriptItem>,
    pub limits: u32,
}

/// The bidi classes `SCRIPT_CONTROL` asks for (doc for each flag's
/// meaning; D752 §4 for how each is done).
struct Classes {
    /// `fLegacyBidiClass`: `+` and `-` are ON, `/` is CS.
    legacy: bool,
    /// `fUseStandardBidi`: no bracket pairs (UAX #9 N0).
    standard: bool,
    /// `fNeutralOverride`: WS, ON and S take this strong class.
    neutral: Option<BidiClass>,
    /// `fNumericOverride`: EN, AN, ES, ET and CS take this strong class.
    numeric: Option<BidiClass>,
}

impl BidiDataSource for Classes {
    fn bidi_class(&self, c: char) -> BidiClass {
        use BidiClass::{AN, CS, EN, ES, ET, ON, S, WS};
        let mut k = HardcodedBidiData.bidi_class(c);
        if self.legacy {
            match c {
                '+' | '-' => k = ON,
                '/' => k = CS,
                _ => {}
            }
        }
        if let Some(strong) = self.neutral
            && matches!(k, WS | ON | S)
        {
            k = strong;
        }
        if let Some(strong) = self.numeric
            && matches!(k, EN | AN | ES | ET | CS)
        {
            k = strong;
        }
        k
    }

    fn bidi_matched_opening_bracket(&self, c: char) -> Option<BidiMatchedOpeningBracket> {
        if self.standard { None } else { HardcodedBidiData.bidi_matched_opening_bracket(c) }
    }
}

/// What decides a character's script: a script of its own, a script it
/// takes from a neighbour (Common, Inherited, Unknown), or none (a control
/// character, which keeps Common and lends nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Real(Script),
    Weak,
    Control,
}

fn kind(c: char) -> Kind {
    if is_control(c) {
        return Kind::Control;
    }
    match c.script() {
        Script::Common | Script::Inherited | Script::Unknown => Kind::Weak,
        s => Kind::Real(s),
    }
}

/// ScriptItemize over `text` (not empty) with the caller's control and
/// state (`None` for NULL).
#[must_use]
pub fn itemize(text: &[u16], control: Option<ScriptControl>, state: Option<ScriptState>) -> Itemized {
    let units = decode(text);
    let analysis = control.is_some() || state.is_some();
    let control = control.unwrap_or_default();
    let state = state.unwrap_or_default();
    let para = state.bidi_level() as u8;
    let strong = if para & 1 == 1 { BidiClass::R } else { BidiClass::L };
    let classes = Classes {
        legacy: control.legacy_bidi_class() != 0,
        standard: control.use_standard_bidi() != 0,
        neutral: (control.neutral_override() != 0).then_some(strong),
        numeric: (control.numeric_override() != 0).then_some(strong),
    };
    let levels: Option<Vec<u8>> = analysis.then(|| {
        if state.override_direction() != 0 {
            vec![para; units.len()]
        } else {
            bidi_levels(text, &units, &classes, &control, para)
        }
    });
    let scripts = scripts(&units, levels.as_deref());

    // The items: maximal runs of one level (when analysed), one script
    // and one kind (control or not).
    let key = |i: usize| (levels.as_ref().map_or(0, |l| l[i]), scripts[i], is_control(units[i].c));
    let mut runs: Vec<(usize, usize)> = Vec::new(); // code point ranges
    let mut start = 0;
    for i in 1..=units.len() {
        if i == units.len() || key(i) != key(start) {
            runs.push((start, i));
            start = i;
        }
    }
    let class_of = |c: char| if analysis { classes.bidi_class(c) } else { HardcodedBidiData.bidi_class(c) };
    let level_of = |&(a, b): &(usize, usize)| match &levels {
        Some(l) => l[a],
        // No analysis (doc: "purely by character code"): a run whose first
        // strong character is R or AL is at level 1 (inferred).
        None => {
            let first = units[a..b]
                .iter()
                .map(|u| class_of(u.c))
                .find(|k| matches!(k, BidiClass::L | BidiClass::R | BidiClass::AL));
            u8::from(matches!(first, Some(BidiClass::R | BidiClass::AL)))
        }
    };
    let numeric = |&(a, b): &(usize, usize)| {
        let ks = || units[a..b].iter().map(|u| class_of(u.c));
        ks().any(|k| matches!(k, BidiClass::EN | BidiClass::AN))
            && !ks().any(|k| matches!(k, BidiClass::L | BidiClass::R | BidiClass::AL))
    };
    let run_levels: Vec<u8> = runs.iter().map(level_of).collect();
    let run_numeric: Vec<bool> = runs.iter().map(numeric).collect();
    let last = runs.len() - 1;
    let items = runs
        .iter()
        .enumerate()
        .map(|(k, &(a, _))| {
            let level = run_levels[k];
            let mut s = state;
            s.set_bidi_level(u16::from(if level > 31 { 30 | (level & 1) } else { level }));
            let mut an = ScriptAnalysis { bits: 0, s };
            an.set_script(script::id_of(scripts[a]));
            an.set_rtl(u16::from(level & 1));
            // A number at an even level read inside RTL text: its nearest
            // item that is not a number (the previous, else the next) is
            // at an odd level; without one, the paragraph is RTL (doc for
            // the meaning, the test inferred).
            let inside_rtl = || {
                let neighbour = (0..k).rev().chain(k + 1..runs.len()).find(|&j| !run_numeric[j]);
                neighbour.map_or(para & 1 == 1, |j| run_levels[j] & 1 == 1)
            };
            let layout_rtl = if run_numeric[k] && level & 1 == 0 && inside_rtl() { 1 } else { level & 1 };
            an.set_layout_rtl(u16::from(layout_rtl));
            an.set_link_before(u16::from(k == 0 && control.link_string_before() != 0));
            an.set_link_after(u16::from(k == last && control.link_string_after() != 0));
            ScriptItem { char_pos: units[a].at as i32, a: an }
        })
        .collect();
    let mut limits = 0;
    if state.digit_substitute() != 0 {
        limits |= LIMIT_DIGIT_SUBSTITUTION;
    }
    if state.inhibit_sym_swap() != 0 {
        limits |= LIMIT_SYM_SWAP;
    }
    if state.gcp_clusters() != 0 {
        limits |= LIMIT_GCP_CLUSTERS;
    }
    Itemized { items, limits }
}

/// UAX #9's resolved levels through I2 for each code point, with the
/// paragraph level `para`; `fInvertPreBoundDir` and `fInvertPostBoundDir`
/// put a strong mark of the other direction before and after the text.
fn bidi_levels(text: &[u16], units: &[Unit], classes: &Classes, control: &ScriptControl, para: u8) -> Vec<u8> {
    let opposite: u16 = if para & 1 == 1 { 0x200E } else { 0x200F }; // LRM, RLM
    let pre = control.invert_pre_bound_dir() != 0;
    let post = control.invert_post_bound_dir() != 0;
    let mut buf = Vec::with_capacity(text.len() + 2);
    if pre {
        buf.push(opposite);
    }
    buf.extend_from_slice(text);
    if post {
        buf.push(opposite);
    }
    let level = Level::new(para).unwrap_or(Level::ltr());
    let info = unicode_bidi::utf16::BidiInfo::new_with_data_source(classes, &buf, Some(level));
    let off = usize::from(pre);
    units.iter().map(|u| info.levels[off + u.at].number()).collect()
}

/// Each code point's script: its own, or for Common, Inherited and
/// Unknown the nearest preceding real script in its level run, else the
/// nearest following one there, else the nearest preceding one in the
/// string, else the nearest following, else Common (D752 §4, inferred).
/// Control characters keep Common and are skipped by the search.
fn scripts(units: &[Unit], levels: Option<&[u8]>) -> Vec<Script> {
    let n = units.len();
    let kinds: Vec<Kind> = units.iter().map(|u| kind(u.c)).collect();
    let run_start = |i: usize| levels.is_some_and(|l| i > 0 && l[i] != l[i - 1]);
    let mut prev_run = vec![None; n];
    let mut prev_all = vec![None; n];
    let (mut in_run, mut any) = (None, None);
    for i in 0..n {
        if run_start(i) {
            in_run = None;
        }
        prev_run[i] = in_run;
        prev_all[i] = any;
        if let Kind::Real(s) = kinds[i] {
            in_run = Some(s);
            any = Some(s);
        }
    }
    let mut next_run = vec![None; n];
    let mut next_all = vec![None; n];
    let (mut in_run, mut any) = (None, None);
    for i in (0..n).rev() {
        next_run[i] = in_run;
        next_all[i] = any;
        if let Kind::Real(s) = kinds[i] {
            in_run = Some(s);
            any = Some(s);
        }
        if run_start(i) {
            in_run = None;
        }
    }
    (0..n)
        .map(|i| match kinds[i] {
            Kind::Real(s) => s,
            Kind::Control => Script::Common,
            Kind::Weak => prev_run[i].or(next_run[i]).or(prev_all[i]).or(next_all[i]).unwrap_or(Script::Common),
        })
        .collect()
}

#[cfg(test)]
mod tests;
