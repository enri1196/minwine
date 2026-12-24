//! Our usp10.dll (M9 Task 46, D752): the seven Uniscribe functions OpenTTD
//! 15.3 calls, with Microsoft Learn's semantics and minwine's readings where
//! it is silent (D752 labels each rule "doc" or "inferred").
//!
//! - The script cache (`SCRIPT_CACHE`) is here: a process-heap block holding
//!   a tag and the LOGFONTW of the DC's font when the cache was made
//!   (D752 §7).
//! - Itemization, shaping, placement, breaking, layout and logical widths
//!   run on the host, through window-bridge operation 117
//!   (`nt_types::window::UNISCRIBE`, D752 §1, §11): `crates/uniscribe` and
//!   `text::shape` over the font realized from the cache's LOGFONTW.
//!
//! Every other usp10 export is absent (D54, D735).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr;
use imports::HeapBlock;
use nt_types::abi::{LogFontW, usp};
use nt_types::window::{self as op, uniscribe as sel};
use nt_types::{NtStatus, RawCall, Sysno};
use nt_types::{Ptr, SPtr};

guest_common::dll_entry!();

/// The first 8 bytes of a script cache minwine made (D752 §7).
const CACHE_TAG: u64 = u64::from_le_bytes(*b"mwUSPsc1");
/// The cache's LOGFONTW, after the tag.
const CACHE_FONT: u64 = 8;
const CACHE_LEN: u64 = CACHE_FONT + size_of::<LogFontW>() as u64;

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

/// The address of the LOGFONTW of the cache at `*psc` (D752 §7). With
/// `*psc` NULL: E_PENDING without a DC; else a new cache of the DC's
/// current font, stored in `*psc`. A cache whatever `hdc` is.
fn cache_font(hdc: u64, psc: u64) -> Result<u64, u32> {
    let cache = ptr::load_ptr(psc);
    if cache != 0 {
        if ptr::read_u64(cache) != CACHE_TAG {
            return Err(usp::E_INVALIDARG);
        }
        return Ok(cache + CACHE_FONT);
    }
    if hdc == 0 {
        return Err(usp::E_PENDING);
    }
    let block = HeapBlock::new_zeroed(CACHE_LEN).ok_or(usp::E_OUTOFMEMORY)?;
    let hr = bridge(&[sel::FONT, hdc, block.addr() + CACHE_FONT]);
    if hr != usp::S_OK {
        return Err(hr);
    }
    ptr::write_u64(block.addr(), CACHE_TAG);
    let cache = block.into_raw();
    ptr::store_ptr(psc, cache);
    Ok(cache + CACHE_FONT)
}

/// `HRESULT ScriptItemize(const WCHAR *pwcInChars, int cInChars, int
/// cMaxItems, const SCRIPT_CONTROL *psControl, const SCRIPT_STATE
/// *psState, SCRIPT_ITEM *pItems, int *pcItems)` (D752 §4).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptItemize(
    chars: Ptr,
    count: i32,
    max_items: i32,
    control: Ptr,
    state: Ptr,
    items: Ptr,
    items_out: Ptr,
) -> u32 {
    let chars = nt_types::wide(chars);
    let control = nt_types::wide(control);
    let state = nt_types::wide(state);
    let items = nt_types::wide(items);
    let items_out = nt_types::wide(items_out);
    if chars == 0 || items == 0 || count <= 0 || max_items < 2 {
        return usp::E_INVALIDARG;
    }
    bridge(&[sel::ITEMIZE, chars, int(count), int(max_items), control, state, items, items_out])
}

/// `HRESULT ScriptShape(HDC hdc, SCRIPT_CACHE *psc, const WCHAR
/// *pwcChars, int cChars, int cMaxGlyphs, SCRIPT_ANALYSIS *psa, WORD
/// *pwOutGlyphs, WORD *pwLogClust, SCRIPT_VISATTR *psva, int *pcGlyphs)`
/// (D752 §5).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptShape(
    hdc: SPtr,
    psc: Ptr,
    chars: Ptr,
    count: i32,
    max_glyphs: i32,
    psa: Ptr,
    glyphs: Ptr,
    clusters: Ptr,
    visattr: Ptr,
    glyphs_out: Ptr,
) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let psc = nt_types::wide(psc);
    let chars = nt_types::wide(chars);
    let psa = nt_types::wide(psa);
    let glyphs = nt_types::wide(glyphs);
    let clusters = nt_types::wide(clusters);
    let visattr = nt_types::wide(visattr);
    let glyphs_out = nt_types::wide(glyphs_out);
    if psc == 0 || chars == 0 || psa == 0 || glyphs == 0 || clusters == 0 || visattr == 0 || glyphs_out == 0 {
        return usp::E_INVALIDARG;
    }
    if count <= 0 {
        return usp::E_INVALIDARG;
    }
    let lf = match cache_font(hdc, psc) {
        Ok(lf) => lf,
        Err(hr) => return hr,
    };
    bridge(&[sel::SHAPE, lf, chars, int(count), int(max_glyphs), psa, glyphs, clusters, visattr, glyphs_out])
}

/// `HRESULT ScriptPlace(HDC hdc, SCRIPT_CACHE *psc, const WORD *pwGlyphs,
/// int cGlyphs, const SCRIPT_VISATTR *psva, SCRIPT_ANALYSIS *psa, int
/// *piAdvance, GOFFSET *pGoffset, ABC *pABC)` (D752 §6).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptPlace(
    hdc: SPtr,
    psc: Ptr,
    glyphs: Ptr,
    count: i32,
    visattr: Ptr,
    psa: Ptr,
    advances: Ptr,
    offsets: Ptr,
    abc: Ptr,
) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let psc = nt_types::wide(psc);
    let glyphs = nt_types::wide(glyphs);
    let visattr = nt_types::wide(visattr);
    let psa = nt_types::wide(psa);
    let advances = nt_types::wide(advances);
    let offsets = nt_types::wide(offsets);
    let abc = nt_types::wide(abc);
    if psc == 0 || glyphs == 0 || visattr == 0 || psa == 0 || advances == 0 || count <= 0 {
        return usp::E_INVALIDARG;
    }
    let lf = match cache_font(hdc, psc) {
        Ok(lf) => lf,
        Err(hr) => return hr,
    };
    bridge(&[sel::PLACE, lf, glyphs, int(count), visattr, psa, advances, offsets, abc])
}

/// `HRESULT ScriptBreak(const WCHAR *pwcChars, int cChars, const
/// SCRIPT_ANALYSIS *psa, SCRIPT_LOGATTR *psla)` (D752 §8).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptBreak(chars: Ptr, count: i32, psa: Ptr, logattr: Ptr) -> u32 {
    let chars = nt_types::wide(chars);
    let psa = nt_types::wide(psa);
    let logattr = nt_types::wide(logattr);
    if chars == 0 || psa == 0 || logattr == 0 || count <= 0 {
        return usp::E_INVALIDARG;
    }
    bridge(&[sel::BREAK, chars, int(count), logattr])
}

/// `HRESULT ScriptLayout(int cRuns, const BYTE *pbLevel, int
/// *piVisualToLogical, int *piLogicalToVisual)` (D752 §9).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptLayout(runs: i32, levels: Ptr, visual_to_logical: Ptr, logical_to_visual: Ptr) -> u32 {
    let levels = nt_types::wide(levels);
    let visual_to_logical = nt_types::wide(visual_to_logical);
    let logical_to_visual = nt_types::wide(logical_to_visual);
    if runs <= 0 || levels == 0 {
        return usp::E_INVALIDARG;
    }
    bridge(&[sel::LAYOUT, int(runs), levels, visual_to_logical, logical_to_visual])
}

/// `HRESULT ScriptGetLogicalWidths(const SCRIPT_ANALYSIS *psa, int cChars,
/// int cGlyphs, const int *piGlyphWidth, const WORD *pwLogClust, const
/// SCRIPT_VISATTR *psva, int *piDx)` (D752 §10): S_OK in all cases (doc).
#[unsafe(no_mangle)]
pub extern "system" fn ScriptGetLogicalWidths(
    psa: Ptr,
    chars: i32,
    glyphs: i32,
    widths: Ptr,
    clusters: Ptr,
    _psva: Ptr,
    out: Ptr,
) -> u32 {
    let psa = nt_types::wide(psa);
    let widths = nt_types::wide(widths);
    let clusters = nt_types::wide(clusters);
    let out = nt_types::wide(out);
    if psa != 0 && widths != 0 && clusters != 0 && out != 0 && chars > 0 && glyphs > 0 {
        let _ = bridge(&[sel::LOGICAL_WIDTHS, psa, int(chars), int(glyphs), widths, clusters, out]);
    }
    usp::S_OK
}

/// `HRESULT ScriptFreeCache(SCRIPT_CACHE *psc)` (D752 §7): frees the
/// cache and always sets `*psc` to NULL. A NULL `*psc` is S_OK; a NULL
/// `psc`, or a cache minwine did not make (not freed), E_INVALIDARG.
#[unsafe(no_mangle)]
pub extern "system" fn ScriptFreeCache(psc: Ptr) -> u32 {
    let psc = nt_types::wide(psc);
    if psc == 0 {
        return usp::E_INVALIDARG;
    }
    let cache = ptr::load_ptr(psc);
    ptr::store_ptr(psc, 0);
    if cache == 0 {
        return usp::S_OK;
    }
    if ptr::read_u64(cache) != CACHE_TAG {
        return usp::E_INVALIDARG;
    }
    // A freed cache is never taken for a live one.
    ptr::write_u64(cache, 0);
    drop(HeapBlock::from_raw(cache));
    usp::S_OK
}
