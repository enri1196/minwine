//! Our msacm32.dll (M11, D1189): `acmFormatSuggest` and the `acmStream*`
//! functions by Microsoft's documentation, over the PCM converter of
//! `crates/msacm`. minwine has no Audio Compression Manager driver: a
//! compressed format is `ACMERR_NOTPOSSIBLE` or `MMSYSERR_NODRIVER`, and
//! that is logged.
//!
//! A stream is found by its handle each time, under the table's lock, and the
//! lock is not held while the program's memory is touched. Of a header a call
//! writes the fields that are its own: `dwUser` and the addresses are the
//! program's, which may change them at that moment (D1506).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;
mod ptr;

use acm::pcm::{self, Converter, Pcm};
use acm::{MMSYSERR_INVALFLAG, MMSYSERR_INVALHANDLE, MMSYSERR_INVALPARAM, MMSYSERR_NOERROR, MMSYSERR_NOMEM};
use alloc::boxed::Box;
use guest_common::handles::HandleTable;
use guest_common::log::Once;
use guest_common::{field, handle_types};
use imports::ProcessHeap;
use msacm as acm;
use nt_types::abi::{AcmStreamHeader, WaveFormatEx};
use ptr::{GuestPtr, GuestSlice};

guest_common::explicit_allocators_only!();

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

handle_types! {
    /// An `HACMSTREAM`.
    HacmStream;
    /// An `HACMDRIVER`. There is none.
    HacmDriver;
}

/// The open streams.
static STREAMS: HandleTable<Box<Converter, ProcessHeap>, 256, HacmStream> = HandleTable::new();
static NOTED: Once = Once::new();

/// The PCM format at `p`, or `None` for another one, which no driver
/// converts. A `PCMWAVEFORMAT` has no `cbSize`, so that is not read.
fn format(p: GuestPtr<WaveFormatEx>) -> Option<Pcm> {
    let f = WaveFormatEx {
        format_tag: field!(p, WaveFormatEx.format_tag).read(),
        channels: field!(p, WaveFormatEx.channels).read(),
        samples_per_sec: field!(p, WaveFormatEx.samples_per_sec).read(),
        block_align: field!(p, WaveFormatEx.block_align).read(),
        bits_per_sample: field!(p, WaveFormatEx.bits_per_sample).read(),
        ..WaveFormatEx::default()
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
pub extern "system" fn acmFormatSuggest(
    driver: HacmDriver,
    src: GuestPtr<WaveFormatEx>,
    dst: GuestPtr<WaveFormatEx>,
    size: u32,
    flags: u32,
) -> u32 {
    /// `sizeof(PCMWAVEFORMAT)`.
    const PCM: u32 = core::mem::offset_of!(WaveFormatEx, cb_size) as u32;
    if !driver.is_null() {
        return MMSYSERR_INVALHANDLE;
    }
    if src.is_null() || dst.is_null() || size < PCM {
        return MMSYSERR_INVALPARAM;
    }
    let wanted = WaveFormatEx {
        format_tag: field!(dst, WaveFormatEx.format_tag).read(),
        channels: field!(dst, WaveFormatEx.channels).read(),
        samples_per_sec: field!(dst, WaveFormatEx.samples_per_sec).read(),
        bits_per_sample: field!(dst, WaveFormatEx.bits_per_sample).read(),
        ..WaveFormatEx::default()
    };
    let f = match acm::suggest(format(src), &wanted, flags) {
        Ok(f) => f.format(),
        Err(e) => return e,
    };
    field!(dst, WaveFormatEx.format_tag).write(f.format_tag);
    field!(dst, WaveFormatEx.channels).write(f.channels);
    field!(dst, WaveFormatEx.samples_per_sec).write(f.samples_per_sec);
    field!(dst, WaveFormatEx.avg_bytes_per_sec).write(f.avg_bytes_per_sec);
    field!(dst, WaveFormatEx.block_align).write(f.block_align);
    field!(dst, WaveFormatEx.bits_per_sample).write(f.bits_per_sample);
    if size as usize >= size_of::<WaveFormatEx>() {
        field!(dst, WaveFormatEx.cb_size).write(0);
    }
    MMSYSERR_NOERROR
}

fn open(
    src: GuestPtr<WaveFormatEx>,
    dst: GuestPtr<WaveFormatEx>,
    filter: GuestPtr<u8>,
    flags: u32,
) -> Result<Converter, u32> {
    if src.is_null() || dst.is_null() {
        return Err(MMSYSERR_INVALPARAM);
    }
    acm::open_flags(flags)?;
    // The converter has no filters.
    match (format(src), format(dst)) {
        (Some(s), Some(d)) if filter.is_null() => Ok(Converter::new(s, d)),
        _ => Err(acm::ACMERR_NOTPOSSIBLE),
    }
}

/// `MMRESULT acmStreamOpen(LPHACMSTREAM phas, HACMDRIVER had,
/// LPWAVEFORMATEX pwfxSrc, LPWAVEFORMATEX pwfxDst, LPWAVEFILTER pwfltr,
/// DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`. The callback
/// is an asynchronous stream's only, as documented, and none opens.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamOpen(
    out: GuestPtr<HacmStream>,
    driver: HacmDriver,
    src: GuestPtr<WaveFormatEx>,
    dst: GuestPtr<WaveFormatEx>,
    filter: GuestPtr<u8>,
    _callback: usize,
    _instance: usize,
    flags: u32,
) -> u32 {
    let query = flags & acm::STREAMOPEN_QUERY != 0;
    if out.is_null() && !query {
        return MMSYSERR_INVALPARAM;
    }
    // A bad place crashes here, before there is a stream.
    if !out.is_null() {
        out.write(HacmStream::NULL);
    }
    if !driver.is_null() {
        return MMSYSERR_INVALHANDLE;
    }
    let converter = match open(src, dst, filter, flags) {
        Ok(_) if query => return MMSYSERR_NOERROR,
        Ok(c) => c,
        Err(e) => return e,
    };
    let Ok(owner) = guest_common::try_box!(converter, ProcessHeap::new()) else { return MMSYSERR_NOMEM };
    match STREAMS.insert(owner) {
        Ok(stream) => {
            out.write(stream);
            MMSYSERR_NOERROR
        }
        Err(_) => MMSYSERR_NOMEM,
    }
}

/// `MMRESULT acmStreamClose(HACMSTREAM has, DWORD fdwClose)`.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamClose(stream: HacmStream, flags: u32) -> u32 {
    if flags != 0 {
        return MMSYSERR_INVALFLAG;
    }
    match STREAMS.remove(stream) {
        Some(_) => MMSYSERR_NOERROR,
        None => MMSYSERR_INVALHANDLE,
    }
}

/// A copy of the stream's converter: nothing of the program's is touched under
/// the table's lock.
fn converter(stream: HacmStream) -> Result<Converter, u32> {
    let mut streams = STREAMS.lock();
    streams.get(stream).map(|c| **c).ok_or(MMSYSERR_INVALHANDLE)
}

/// The stream goes on from `converter`.
fn go_on(stream: HacmStream, converter: Converter) -> Result<(), u32> {
    let mut streams = STREAMS.lock();
    **streams.get(stream).ok_or(MMSYSERR_INVALHANDLE)? = converter;
    Ok(())
}

/// `MMRESULT acmStreamReset(HACMSTREAM has, DWORD fdwReset)`: no conversion
/// is pending; the next one begins a sound.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamReset(stream: HacmStream, flags: u32) -> u32 {
    if flags != 0 {
        return MMSYSERR_INVALFLAG;
    }
    let mut streams = STREAMS.lock();
    match streams.get(stream) {
        Some(c) => {
            c.reset();
            MMSYSERR_NOERROR
        }
        None => MMSYSERR_INVALHANDLE,
    }
}

/// `MMRESULT acmStreamSize(HACMSTREAM has, DWORD cbInput, LPDWORD
/// pdwOutputBytes, DWORD fdwSize)`: 0 in `*pdwOutputBytes` on a failure
/// (documented).
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamSize(stream: HacmStream, input: u32, output: GuestPtr<u32>, flags: u32) -> u32 {
    if output.is_null() {
        return MMSYSERR_INVALPARAM;
    }
    output.write(0);
    let (src, dst) = match converter(stream) {
        Ok(c) => c.formats(),
        Err(e) => return e,
    };
    if flags > acm::STREAMSIZE_DESTINATION {
        return MMSYSERR_INVALFLAG;
    }
    match pcm::size(src, dst, input, flags == acm::STREAMSIZE_DESTINATION) {
        Some(n) => {
            output.write(n);
            MMSYSERR_NOERROR
        }
        None => acm::ACMERR_NOTPOSSIBLE,
    }
}

/// The program's header, checked as every function of a stream's headers
/// does: the stream, the flags in `allowed`, the header and its `cbStruct`.
/// What a call goes by is this one look at it.
fn header(
    stream: HacmStream,
    header: GuestPtr<AcmStreamHeader>,
    flags: u32,
    allowed: u32,
) -> Result<AcmStreamHeader, u32> {
    if !STREAMS.contains(stream) {
        return Err(MMSYSERR_INVALHANDLE);
    }
    if flags & !allowed != 0 {
        return Err(MMSYSERR_INVALFLAG);
    }
    if header.is_null() || (field!(header, AcmStreamHeader.size).read() as usize) < size_of::<AcmStreamHeader>() {
        return Err(MMSYSERR_INVALPARAM);
    }
    Ok(header.read())
}

/// `MMRESULT acmStreamPrepareHeader(HACMSTREAM has, LPACMSTREAMHEADER pash,
/// DWORD fdwPrepare)`: a prepared header stays as it is (documented). The
/// lengths are kept in `dwReservedDriver`, since the unprepare must name
/// them again.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamPrepareHeader(stream: HacmStream, p: GuestPtr<AcmStreamHeader>, flags: u32) -> u32 {
    code(header(stream, p, flags, 0).and_then(|h| {
        if h.status & acm::STATUS_PREPARED != 0 {
            return Ok(());
        }
        if h.src == 0 || h.dst == 0 || h.src_len == 0 {
            return Err(MMSYSERR_INVALPARAM);
        }
        let (src, _) = converter(stream)?.formats();
        if h.src_len < src.frame() {
            return Err(acm::ACMERR_NOTPOSSIBLE);
        }
        let mut driver = AcmStreamHeader::default().driver;
        [driver[0], driver[1]] = [h.src_len, h.dst_len];
        field!(p, AcmStreamHeader.driver).write(driver);
        field!(p, AcmStreamHeader.status).write(h.status & acm::STATUS_DONE | acm::STATUS_PREPARED);
        Ok(())
    }))
}

/// `MMRESULT acmStreamUnprepareHeader(HACMSTREAM has, LPACMSTREAMHEADER
/// pash, DWORD fdwUnprepare)`, with the lengths of the prepare
/// (documented).
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamUnprepareHeader(stream: HacmStream, p: GuestPtr<AcmStreamHeader>, flags: u32) -> u32 {
    code(header(stream, p, flags, 0).and_then(|h| {
        if h.status & acm::STATUS_PREPARED == 0 {
            return Err(acm::ACMERR_UNPREPARED);
        }
        let driver = h.driver;
        if (h.src_len, h.dst_len) != (driver[0], driver[1]) {
            return Err(MMSYSERR_INVALPARAM);
        }
        field!(p, AcmStreamHeader.status).write(h.status & !acm::STATUS_PREPARED);
        field!(p, AcmStreamHeader.driver).write(AcmStreamHeader::default().driver);
        Ok(())
    }))
}

/// `MMRESULT acmStreamConvert(HACMSTREAM has, LPACMSTREAMHEADER pash, DWORD
/// fdwConvert)`: whole frames, in the call.
#[unsafe(no_mangle)]
pub extern "system" fn acmStreamConvert(stream: HacmStream, p: GuestPtr<AcmStreamHeader>, flags: u32) -> u32 {
    let allowed = acm::CONVERT_BLOCKALIGN | acm::CONVERT_START | acm::CONVERT_END;
    code(header(stream, p, flags, allowed).and_then(|h| {
        if h.status & acm::STATUS_PREPARED == 0 {
            return Err(acm::ACMERR_UNPREPARED);
        }
        // Less than what was prepared may be converted, not more.
        let driver = h.driver;
        if h.src_len > driver[0] || h.dst_len > driver[1] {
            return Err(MMSYSERR_INVALPARAM);
        }
        let mut c = converter(stream)?;
        if flags & acm::CONVERT_START != 0 {
            c.reset();
        }
        let src = GuestSlice::<u8>::new(GuestPtr::new(nt_types::wide(h.src)), h.src_len as usize);
        let dst = GuestSlice::<u8>::new(GuestPtr::new(nt_types::wide(h.dst)), h.dst_len as usize);
        let end = flags & acm::CONVERT_END != 0;
        let (used, made) = c.convert(h.src_len, h.dst_len, end, |i| src.get(i as usize), |i, b| dst.set(i as usize, b));
        go_on(stream, c)?;
        field!(p, AcmStreamHeader.src_used).write(used);
        field!(p, AcmStreamHeader.dst_used).write(made);
        field!(p, AcmStreamHeader.status).write(h.status | acm::STATUS_DONE);
        Ok(())
    }))
}
