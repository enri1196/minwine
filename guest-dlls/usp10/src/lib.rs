//! Our usp10.dll (M9 Task 46, D752): the seven Uniscribe functions OpenTTD
//! 15.3 calls, with Microsoft Learn's semantics and minwine's readings where
//! it is silent (D752 labels each rule "doc" or "inferred").
//!
//! - The script cache (`SCRIPT_CACHE`) is here: a process-heap block holding
//!   a tag and the LOGFONTW of the DC's font when the cache was made
//!   (D752 §7). Two threads may ask for it at one moment: one cache stays
//!   (D1506).
//! - Itemization, shaping, placement, breaking, layout and logical widths
//!   run on the host, through window-bridge operation 117
//!   (`nt_types::window::UNISCRIBE`, D752 §1, §11): `crates/uniscribe` and
//!   `text::shape` over the font realized from the cache's LOGFONTW.
//!
//! Every other usp10 export is absent (D54, D735).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr::{self, GuestPtr};
use guest_common::{field, handle_types};
use imports::HeapBlock;
use nt_types::abi::{
    Abc, GOffset, LogFontW, ScriptAnalysis, ScriptControl, ScriptItem, ScriptLogAttr, ScriptState, ScriptVisAttr, usp,
};
use nt_types::window::{self as op, uniscribe as sel};
use nt_types::{NtStatus, RawCall, Sysno, wide_s};

guest_common::dll_entry!();

handle_types! {
    /// An `HDC`.
    HDc;
}

/// The first 8 bytes of a script cache minwine made (D752 §7).
const CACHE_TAG: [u8; 8] = *b"mwUSPsc1";

/// What a `SCRIPT_CACHE` points to: a block of the process heap, which
/// `ScriptFreeCache` frees.
#[repr(C)]
pub struct Cache {
    tag: [u8; 8],
    font: LogFontW,
}

/// The program's `SCRIPT_CACHE`: NULL until a call makes the cache.
type ScriptCache = GuestPtr<GuestPtr<Cache>>;

/// An `int` argument for the bridge (the host reads its low 32 bits).
fn int(v: i32) -> u64 {
    u64::from(v as u32)
}

/// One UNISCRIBE selector: its HRESULT; E_INVALIDARG when a guest buffer
/// could not be read or written (D752 §11).
fn bridge(args: &[u64]) -> u32 {
    let mut request = op::WindowCall::default();
    request.args[..args.len()].copy_from_slice(args);
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::UNISCRIBE), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != NtStatus::SUCCESS || result.error != 0 {
        return usp::E_INVALIDARG;
    }
    result.value as u32
}

/// The font of the cache at `*psc` (D752 §7). With `*psc` NULL: E_PENDING
/// without a DC; else a new cache of the DC's current font, stored in `*psc`,
/// unless another thread has stored one meanwhile. A cache whatever `hdc` is.
fn cache_font(hdc: HDc, psc: ScriptCache) -> Result<GuestPtr<LogFontW>, u32> {
    let cache = psc.load();
    if !cache.is_null() {
        return font_of(cache);
    }
    if hdc.is_null() {
        return Err(usp::E_PENDING);
    }
    // A place that cannot be written crashes here, before there is a cache.
    psc.probe_write();
    let block = HeapBlock::new_zeroed(size_of::<Cache>() as u64).ok_or(usp::E_OUTOFMEMORY)?;
    let new = block.ptr::<Cache>();
    let hr = bridge(&[sel::FONT, wide_s(hdc.raw()), field!(new, Cache.font).addr()]);
    if hr != usp::S_OK {
        return Err(hr);
    }
    field!(new, Cache.tag).write(CACHE_TAG);
    match psc.compare_exchange_seen(GuestPtr::null(), new) {
        Ok(()) => font_of(block.into_ptr()),
        Err(theirs) => font_of(theirs),
    }
}

/// The font of a cache that the program has; E_INVALIDARG for one that is not
/// minwine's.
fn font_of(cache: GuestPtr<Cache>) -> Result<GuestPtr<LogFontW>, u32> {
    if field!(cache, Cache.tag).read() != CACHE_TAG {
        return Err(usp::E_INVALIDARG);
    }
    Ok(field!(cache, Cache.font))
}

/// `HRESULT ScriptItemize(const WCHAR *pwcInChars, int cInChars, int
/// cMaxItems, const SCRIPT_CONTROL *psControl, const SCRIPT_STATE
/// *psState, SCRIPT_ITEM *pItems, int *pcItems)` (D752 §4).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptItemize(
    chars: GuestPtr<u16>,
    count: i32,
    max_items: i32,
    control: GuestPtr<ScriptControl>,
    state: GuestPtr<ScriptState>,
    items: GuestPtr<ScriptItem>,
    items_out: GuestPtr<i32>,
) -> u32 {
    if chars.is_null() || items.is_null() || count <= 0 || max_items < 2 {
        return usp::E_INVALIDARG;
    }
    bridge(&[
        sel::ITEMIZE,
        chars.addr(),
        int(count),
        int(max_items),
        control.addr(),
        state.addr(),
        items.addr(),
        items_out.addr(),
    ])
}

/// `HRESULT ScriptShape(HDC hdc, SCRIPT_CACHE *psc, const WCHAR
/// *pwcChars, int cChars, int cMaxGlyphs, SCRIPT_ANALYSIS *psa, WORD
/// *pwOutGlyphs, WORD *pwLogClust, SCRIPT_VISATTR *psva, int *pcGlyphs)`
/// (D752 §5).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptShape(
    hdc: HDc,
    psc: ScriptCache,
    chars: GuestPtr<u16>,
    count: i32,
    max_glyphs: i32,
    psa: GuestPtr<ScriptAnalysis>,
    glyphs: GuestPtr<u16>,
    clusters: GuestPtr<u16>,
    visattr: GuestPtr<ScriptVisAttr>,
    glyphs_out: GuestPtr<i32>,
) -> u32 {
    let missing = psc.is_null()
        || chars.is_null()
        || psa.is_null()
        || glyphs.is_null()
        || clusters.is_null()
        || visattr.is_null()
        || glyphs_out.is_null();
    if missing || count <= 0 {
        return usp::E_INVALIDARG;
    }
    let font = match cache_font(hdc, psc) {
        Ok(font) => font,
        Err(hr) => return hr,
    };
    bridge(&[
        sel::SHAPE,
        font.addr(),
        chars.addr(),
        int(count),
        int(max_glyphs),
        psa.addr(),
        glyphs.addr(),
        clusters.addr(),
        visattr.addr(),
        glyphs_out.addr(),
    ])
}

/// `HRESULT ScriptPlace(HDC hdc, SCRIPT_CACHE *psc, const WORD *pwGlyphs,
/// int cGlyphs, const SCRIPT_VISATTR *psva, SCRIPT_ANALYSIS *psa, int
/// *piAdvance, GOFFSET *pGoffset, ABC *pABC)` (D752 §6).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptPlace(
    hdc: HDc,
    psc: ScriptCache,
    glyphs: GuestPtr<u16>,
    count: i32,
    visattr: GuestPtr<ScriptVisAttr>,
    psa: GuestPtr<ScriptAnalysis>,
    advances: GuestPtr<i32>,
    offsets: GuestPtr<GOffset>,
    abc: GuestPtr<Abc>,
) -> u32 {
    let missing = psc.is_null() || glyphs.is_null() || visattr.is_null() || psa.is_null() || advances.is_null();
    if missing || count <= 0 {
        return usp::E_INVALIDARG;
    }
    let font = match cache_font(hdc, psc) {
        Ok(font) => font,
        Err(hr) => return hr,
    };
    bridge(&[
        sel::PLACE,
        font.addr(),
        glyphs.addr(),
        int(count),
        visattr.addr(),
        psa.addr(),
        advances.addr(),
        offsets.addr(),
        abc.addr(),
    ])
}

/// `HRESULT ScriptBreak(const WCHAR *pwcChars, int cChars, const
/// SCRIPT_ANALYSIS *psa, SCRIPT_LOGATTR *psla)` (D752 §8).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptBreak(
    chars: GuestPtr<u16>,
    count: i32,
    psa: GuestPtr<ScriptAnalysis>,
    logattr: GuestPtr<ScriptLogAttr>,
) -> u32 {
    if chars.is_null() || psa.is_null() || logattr.is_null() || count <= 0 {
        return usp::E_INVALIDARG;
    }
    bridge(&[sel::BREAK, chars.addr(), int(count), logattr.addr()])
}

/// `HRESULT ScriptLayout(int cRuns, const BYTE *pbLevel, int
/// *piVisualToLogical, int *piLogicalToVisual)` (D752 §9).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptLayout(
    runs: i32,
    levels: GuestPtr<u8>,
    visual_to_logical: GuestPtr<i32>,
    logical_to_visual: GuestPtr<i32>,
) -> u32 {
    if runs <= 0 || levels.is_null() {
        return usp::E_INVALIDARG;
    }
    bridge(&[sel::LAYOUT, int(runs), levels.addr(), visual_to_logical.addr(), logical_to_visual.addr()])
}

/// `HRESULT ScriptGetLogicalWidths(const SCRIPT_ANALYSIS *psa, int cChars,
/// int cGlyphs, const int *piGlyphWidth, const WORD *pwLogClust, const
/// SCRIPT_VISATTR *psva, int *piDx)` (D752 §10): S_OK in all cases (doc).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptGetLogicalWidths(
    psa: GuestPtr<ScriptAnalysis>,
    chars: i32,
    glyphs: i32,
    widths: GuestPtr<i32>,
    clusters: GuestPtr<u16>,
    _psva: GuestPtr<ScriptVisAttr>,
    out: GuestPtr<i32>,
) -> u32 {
    let there = !psa.is_null() && !widths.is_null() && !clusters.is_null() && !out.is_null();
    if there && chars > 0 && glyphs > 0 {
        // The function has no failure (doc).
        let _always_ok = bridge(&[
            sel::LOGICAL_WIDTHS,
            psa.addr(),
            int(chars),
            int(glyphs),
            widths.addr(),
            clusters.addr(),
            out.addr(),
        ]);
    }
    usp::S_OK
}

/// `HRESULT ScriptFreeCache(SCRIPT_CACHE *psc)` (D752 §7): frees the
/// cache and always sets `*psc` to NULL. A NULL `psc` or `*psc` is
/// S_OK (native run D39 for `psc`); a cache minwine did not make E_INVALIDARG, and it is
/// not freed.
#[unsafe(no_mangle)]
pub extern "system" fn ScriptFreeCache(psc: ScriptCache) -> u32 {
    if psc.is_null() {
        return usp::S_OK;
    }
    // Of two threads that free it, one has it.
    let cache = psc.swap(GuestPtr::null());
    if cache.is_null() {
        return usp::S_OK;
    }
    if field!(cache, Cache.tag).read() != CACHE_TAG {
        return usp::E_INVALIDARG;
    }
    // A freed cache is never taken for a live one.
    field!(cache, Cache.tag).write([0; 8]);
    drop(HeapBlock::from_ptr(cache));
    usp::S_OK
}
