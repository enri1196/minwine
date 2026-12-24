//! Our msacm32.dll (M11, D1189): `acmFormatSuggest` and the `acmStream*`
//! functions by Microsoft's documentation, over the PCM converter of
//! `crates/msacm`. minwine has no Audio Compression Manager driver: a
//! compressed format is `ACMERR_NOTPOSSIBLE` or `MMSYSERR_NODRIVER`, and
//! that is logged.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use acm::pcm::{self, Converter, Pcm};
use acm::{MMSYSERR_INVALFLAG, MMSYSERR_INVALHANDLE, MMSYSERR_INVALPARAM, MMSYSERR_NOERROR, MMSYSERR_NOMEM};
use alloc::boxed::Box;
use guest_common::field;
use guest_common::handles::Table;
use guest_common::log::Once;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use imports::ProcessHeap;
use msacm as acm;
use nt_types::Ptr;
use nt_types::abi::{AcmStreamHeader, WaveFormatEx};

guest_common::explicit_allocators_only!();

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// The open streams.
static STREAMS: Table<Box<Converter, ProcessHeap>, 256> = Table::new();
static NOTED: Once = Once::new();

/// The PCM format at `p`, or `None` for another one, which no driver
/// converts. A `PCMWAVEFORMAT` has no `cbSize`, so that is not read.
fn format(p: u64) -> Option<Pcm> {
    let p = GuestPtr::<WaveFormatEx>::new(p);
    let f = WaveFormatEx {
        format_tag: field!(p, WaveFormatEx.format_tag).read(),
        channels: field!(p, WaveFormatEx.channels).read(),
        samples_per_sec: field!(p, WaveFormatEx.samples_per_sec).read(),
        avg_bytes_per_sec: 0,
        block_align: field!(p, WaveFormatEx.block_align).read(),
        bits_per_sample: field!(p, WaveFormatEx.bits_per_sample).read(),
        cb_size: 0,
    };
    let r = Pcm::of(&f);
    if r.is_none() {
        NOTED.log(
            1,
            &[b"restriction msacm-codec absent: no ACM driver; a sound that is not 8 or 16-bit PCM is not converted (D1189)"],
        );
    }
    r
}

fn code(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(MMSYSERR_NOERROR)
}

/// `MMRESULT acmFormatSuggest(HACMDRIVER had, LPWAVEFORMATEX pwfxSrc,
/// LPWAVEFORMATEX pwfxDst, DWORD cbwfxDst, DWORD fdwSuggest)`. No driver
/// can be open, so `had` is NULL.
#[unsafe(no_mangle)]
pub extern "system" fn acmFormatSuggest(driver: Ptr, src: Ptr, dst: Ptr, size: u32, flags: u32) -> u32 {
    /// `sizeof(PCMWAVEFORMAT)`.
    const PCM: u32 = core::mem::offset_of!(WaveFormatEx, cb_size) as u32;
    let (src, dst) = (nt_types::wide(src), nt_types::wide(dst));
    if driver != 0 {
        return MMSYSERR_INVALHANDLE;
    }
    if src == 0 || dst == 0 || size < PCM {
        return MMSYSERR_INVALPARAM;
    }
    let p = GuestPtr::<WaveFormatEx>::new(dst);
    let wanted = WaveFormatEx {
        format_tag: field!(p, WaveFormatEx.format_tag).read(),
        channels: field!(p, WaveFormatEx.channels).read(),
        samples_per_sec: field!(p, WaveFormatEx.samples_per_sec).read(),
        bits_per_sample: field!(p, WaveFormatEx.bits_per_sample).read(),
        ..WaveFormatEx::default()
    };
    let f = match acm::suggest(format(src), &wanted, flags) {
        Ok(f) => f.format(),
        Err(e) => return e,
    };
    field!(p, WaveFormatEx.format_tag).write(f.format_tag);
    field!(p, WaveFormatEx.channels).write(f.channels);
    field!(p, WaveFormatEx.samples_per_sec).write(f.samples_per_sec);
    field!(p, WaveFormatEx.avg_bytes_per_sec).write(f.avg_bytes_per_sec);
    field!(p, WaveFormatEx.block_align).write(f.block_align);
    field!(p, WaveFormatEx.bits_per_sample).write(f.bits_per_sample);
    if size as usize >= size_of::<WaveFormatEx>() {
        field!(p, WaveFormatEx.cb_size).write(0);
    }
    MMSYSERR_NOERROR
}

fn open(src: u64, dst: u64, filter: u64, flags: u32) -> Result<Converter, u32> {
    if src == 0 || dst == 0 {
        return Err(MMSYSERR_INVALPARAM);
    }
    acm::open_flags(flags)?;
    // The converter has no filters.
    match (format(src), format(dst)) {
        (Some(s), Some(d)) if filter == 0 => Ok(Converter::new(s, d)),
        _ => Err(acm::ACMERR_NOTPOSSIBLE),
    }
}

/// `MMRESULT acmStreamOpen(LPHACMSTREAM phas, HACMDRIVER had,
/// LPWAVEFORMATEX pwfxSrc, LPWAVEFORMATEX pwfxDst, LPWAVEFILTER pwfltr,
/// DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`. The callback
/// is an asynchronous stream's only, as documented, and none opens.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamOpen(
    out: Ptr,
    driver: Ptr,
    src: Ptr,
    dst: Ptr,
    filter: Ptr,
    _callback: Ptr,
    _instance: Ptr,
    flags: u32,
) -> u32 {
    let out = nt_types::wide(out);
    let query = flags & acm::STREAMOPEN_QUERY != 0;
    if out == 0 && !query {
        return MMSYSERR_INVALPARAM;
    }
    if out != 0 {
        ptr::write_ptr(out, 0);
    }
    if driver != 0 {
        return MMSYSERR_INVALHANDLE;
    }
    let converter = match open(nt_types::wide(src), nt_types::wide(dst), nt_types::wide(filter), flags) {
        Ok(_) if query => return MMSYSERR_NOERROR,
        Ok(c) => c,
        Err(e) => return e,
    };
    let Ok(owner) = guest_common::try_box!(converter, ProcessHeap::new()) else { return MMSYSERR_NOMEM };
    match STREAMS.insert(owner) {
        Ok(h) => {
            ptr::write_ptr(out, h);
            MMSYSERR_NOERROR
        }
        Err(_) => MMSYSERR_NOMEM,
    }
}

/// `MMRESULT acmStreamClose(HACMSTREAM has, DWORD fdwClose)`.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamClose(h: Ptr, flags: u32) -> u32 {
    if flags != 0 {
        return MMSYSERR_INVALFLAG;
    }
    match STREAMS.remove(nt_types::wide(h)) {
        Some(_) => MMSYSERR_NOERROR,
        None => MMSYSERR_INVALHANDLE,
    }
}

/// `MMRESULT acmStreamReset(HACMSTREAM has, DWORD fdwReset)`: no conversion
/// is pending; the next one begins a sound.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamReset(h: Ptr, flags: u32) -> u32 {
    if flags != 0 {
        return MMSYSERR_INVALFLAG;
    }
    STREAMS.with(nt_types::wide(h), |c| c.reset()).map_or(MMSYSERR_INVALHANDLE, |()| MMSYSERR_NOERROR)
}

/// `MMRESULT acmStreamSize(HACMSTREAM has, DWORD cbInput, LPDWORD
/// pdwOutputBytes, DWORD fdwSize)`: 0 in `*pdwOutputBytes` on a failure
/// (documented).
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamSize(h: Ptr, input: u32, output: Ptr, flags: u32) -> u32 {
    if output == 0 {
        return MMSYSERR_INVALPARAM;
    }
    let output = nt_types::wide(output);
    ptr::write_u32(output, 0);
    let Some((src, dst)) = STREAMS.with(nt_types::wide(h), |c| c.formats()) else { return MMSYSERR_INVALHANDLE };
    if flags > acm::STREAMSIZE_DESTINATION {
        return MMSYSERR_INVALFLAG;
    }
    match pcm::size(src, dst, input, flags == acm::STREAMSIZE_DESTINATION) {
        Some(n) => {
            ptr::write_u32(output, n);
            MMSYSERR_NOERROR
        }
        None => acm::ACMERR_NOTPOSSIBLE,
    }
}

/// The program's header at `p`, checked as every function of a stream's
/// headers does: the stream, the flags in `allowed`, the header and its
/// `cbStruct`.
fn header(h: Ptr, p: Ptr, flags: u32, allowed: u32) -> Result<(GuestPtr<AcmStreamHeader>, AcmStreamHeader), u32> {
    let p = GuestPtr::<AcmStreamHeader>::new(nt_types::wide(p));
    if !STREAMS.contains(nt_types::wide(h)) {
        return Err(MMSYSERR_INVALHANDLE);
    }
    if flags & !allowed != 0 {
        return Err(MMSYSERR_INVALFLAG);
    }
    if p.is_null() || (field!(p, AcmStreamHeader.size).read() as usize) < size_of::<AcmStreamHeader>() {
        return Err(MMSYSERR_INVALPARAM);
    }
    Ok((p, p.read()))
}

/// `MMRESULT acmStreamPrepareHeader(HACMSTREAM has, LPACMSTREAMHEADER pash,
/// DWORD fdwPrepare)`: a prepared header stays as it is (documented). The
/// lengths are kept in `dwReservedDriver`, since the unprepare must name
/// them again.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamPrepareHeader(h: Ptr, p: Ptr, flags: u32) -> u32 {
    code(header(h, p, flags, 0).and_then(|(p, mut hdr)| {
        if hdr.status & acm::STATUS_PREPARED != 0 {
            return Ok(());
        }
        if hdr.src == 0 || hdr.dst == 0 || hdr.src_len == 0 {
            return Err(MMSYSERR_INVALPARAM);
        }
        let (src, _) = STREAMS.with(nt_types::wide(h), |c| c.formats()).ok_or(MMSYSERR_INVALHANDLE)?;
        if hdr.src_len < src.frame() {
            return Err(acm::ACMERR_NOTPOSSIBLE);
        }
        hdr.status = hdr.status & acm::STATUS_DONE | acm::STATUS_PREPARED;
        hdr.driver = Default::default();
        hdr.driver[0] = hdr.src_len;
        hdr.driver[1] = hdr.dst_len;
        p.write(hdr);
        Ok(())
    }))
}

/// `MMRESULT acmStreamUnprepareHeader(HACMSTREAM has, LPACMSTREAMHEADER
/// pash, DWORD fdwUnprepare)`, with the lengths of the prepare
/// (documented).
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamUnprepareHeader(h: Ptr, p: Ptr, flags: u32) -> u32 {
    code(header(h, p, flags, 0).and_then(|(p, mut hdr)| {
        if hdr.status & acm::STATUS_PREPARED == 0 {
            return Err(acm::ACMERR_UNPREPARED);
        }
        let driver = hdr.driver;
        if (hdr.src_len, hdr.dst_len) != (driver[0], driver[1]) {
            return Err(MMSYSERR_INVALPARAM);
        }
        hdr.status &= !acm::STATUS_PREPARED;
        hdr.driver = Default::default();
        p.write(hdr);
        Ok(())
    }))
}

/// `MMRESULT acmStreamConvert(HACMSTREAM has, LPACMSTREAMHEADER pash, DWORD
/// fdwConvert)`: whole frames, in the call.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamConvert(h: Ptr, p: Ptr, flags: u32) -> u32 {
    let allowed = acm::CONVERT_BLOCKALIGN | acm::CONVERT_START | acm::CONVERT_END;
    code(header(h, p, flags, allowed).and_then(|(p, mut hdr)| {
        if hdr.status & acm::STATUS_PREPARED == 0 {
            return Err(acm::ACMERR_UNPREPARED);
        }
        // Less than what was prepared may be converted, not more.
        let driver = hdr.driver;
        if hdr.src_len > driver[0] || hdr.dst_len > driver[1] {
            return Err(MMSYSERR_INVALPARAM);
        }
        // A copy, so that the program's buffers are not touched under the
        // table's lock.
        let h = nt_types::wide(h);
        let mut c = STREAMS.with(h, |c| **c).ok_or(MMSYSERR_INVALHANDLE)?;
        if flags & acm::CONVERT_START != 0 {
            c.reset();
        }
        let src = GuestSlice::<u8>::new(GuestPtr::new(nt_types::wide(hdr.src)), hdr.src_len as usize);
        let dst = GuestSlice::<u8>::new(GuestPtr::new(nt_types::wide(hdr.dst)), hdr.dst_len as usize);
        let end = flags & acm::CONVERT_END != 0;
        let (used, made) =
            c.convert(hdr.src_len, hdr.dst_len, end, |i| src.get(i as usize), |i, b| dst.set(i as usize, b));
        STREAMS.with(h, |s| **s = c).ok_or(MMSYSERR_INVALHANDLE)?;
        hdr.src_used = used;
        hdr.dst_used = made;
        hdr.status |= acm::STATUS_DONE;
        p.write(hdr);
        Ok(())
    }))
}
