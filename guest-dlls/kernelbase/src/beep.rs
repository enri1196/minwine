//! `Beep` (D1122): the tone played on the default sound device, which is
//! where Windows 7 and later send it (Learn), through our winmm.dll's
//! `waveOut`. Documented: the frequency's range, that the call returns when
//! the sound ends, and its alertable wait. Inferred: the errors and that a
//! duration of 0 succeeds with no sound.
//!
//! winmm.dll is loaded on first use and stays: kernelbase imports nothing
//! above it.

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, call2, call3, call6};
use nt_types::NtStatus;
use nt_types::abi::{WaveFormatEx, WaveHdr};
use rtl::tone::{RATE, Tone};

use crate::base::{self, TRUE, err, fail};
use crate::imports::{self, HeapBlock};
use crate::module;

/// `WAVE_MAPPER`, `CALLBACK_EVENT`, `WHDR_DONE`.
const WAVE_MAPPER: u64 = 0xFFFF_FFFF;
const CALLBACK_EVENT: u64 = 0x5_0000;
const WHDR_DONE: u32 = 1;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
/// The frames of one buffer (100 ms), and how many are queued at once.
const CHUNK: u64 = RATE as u64 / 10;
const BUFFERS: u64 = 2;
/// The longest a buffer may take before the device counts as lost: 5 s.
const LOST: i64 = -50_000_000;
const HEADER: u64 = core::mem::size_of::<WaveHdr>() as u64;

/// `BOOL Beep(DWORD dwFreq, DWORD dwDuration)`: outside 37 to 32767 Hz
/// `ERROR_INVALID_PARAMETER`; without a sound device `ERROR_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn Beep(frequency: u32, duration: u32) -> u32 {
    if !(37..=32_767).contains(&frequency) {
        return fail(err::INVALID_PARAMETER);
    }
    if duration == 0 || play(frequency, duration).is_some() { TRUE } else { fail(err::NOT_SUPPORTED) }
}

/// winmm.dll's function `name` (NUL-terminated).
fn winmm(name: &[u8]) -> Option<u64> {
    const WINMM: [u16; 10] = {
        let (name, mut w, mut i) = (b"winmm.dll", [0u16; 10], 0);
        while i < name.len() {
            w[i] = name[i] as u16;
            i += 1;
        }
        w
    };
    let m = module::LoadLibraryExW(nt_types::narrow(WINMM.as_ptr() as u64), 0, LOAD_LIBRARY_SEARCH_SYSTEM32);
    (m != 0)
        .then(|| module::GetProcAddress(nt_types::narrow(m), nt_types::narrow(name.as_ptr() as u64)))
        .filter(|&f| f != 0)
}

/// An `MMRESULT` as success or not.
fn ok(r: u64) -> Option<()> {
    (r as u32 == 0).then_some(())
}

/// Play the tone and wait for its end; `None` when the device refuses.
fn play(frequency: u32, duration: u32) -> Option<()> {
    let open = winmm(b"waveOutOpen\0")?;
    let (prepare, write) = (winmm(b"waveOutPrepareHeader\0")?, winmm(b"waveOutWrite\0")?);
    let (reset, unprepare, close) =
        (winmm(b"waveOutReset\0")?, winmm(b"waveOutUnprepareHeader\0")?, winmm(b"waveOutClose\0")?);
    // The headers, then the samples.
    let block = HeapBlock::new_zeroed(BUFFERS * (HEADER + 2 * CHUNK))?;
    let mut event = 0u64;
    // A synchronization event.
    if imports::NtCreateEvent(addr_of(&mut event), 0x1F_0003, 0, 1, 0) != 0 {
        return None;
    }
    let mut format = WaveFormatEx {
        format_tag: 1,
        channels: 1,
        samples_per_sec: RATE,
        avg_bytes_per_sec: 2 * RATE,
        block_align: 2,
        bits_per_sample: 16,
        cb_size: 0,
    };
    let mut wave = 0u64;
    let opened = ok(call6(open, addr_of(&mut wave), WAVE_MAPPER, addr_of(&mut format), event, 0, CALLBACK_EVENT));
    let played = opened.and_then(|()| {
        let header = |i: u64| GuestPtr::<WaveHdr>::new(block.addr() + i * HEADER);
        let samples = |i: u64| block.addr() + BUFFERS * HEADER + 2 * CHUNK * i;
        // Wait until buffer `i` has been played.
        let done = |i: u64| {
            while field!(header(i), WaveHdr.flags).read() & WHDR_DONE == 0 {
                let mut timeout = LOST;
                if imports::NtWaitForSingleObject(event, 1, addr_of(&mut timeout)) == NtStatus::TIMEOUT.to_raw() {
                    return None;
                }
            }
            Some(())
        };
        for i in 0..BUFFERS {
            field!(header(i), WaveHdr.data).write(nt_types::narrow(samples(i)));
            field!(header(i), WaveHdr.buffer_length).write(2 * CHUNK as u32);
        }
        let mut tone = Tone::new(frequency);
        let mut run = || {
            let mut left = duration as u64 * RATE as u64 / 1000;
            let mut n = 0;
            while left > 0 {
                let i = n % BUFFERS;
                if n < BUFFERS {
                    ok(call3(prepare, wave, header(i).addr(), HEADER))?
                } else {
                    done(i)?
                }
                let frames = left.min(CHUNK);
                let out = GuestPtr::<i16>::new(samples(i));
                for (k, s) in tone.by_ref().take(frames as usize).enumerate() {
                    out.add(k).write(s);
                }
                field!(header(i), WaveHdr.buffer_length).write(2 * frames as u32);
                ok(call3(write, wave, header(i).addr(), HEADER))?;
                left -= frames;
                n += 1;
            }
            (0..n.min(BUFFERS)).try_for_each(done)
        };
        let played = run();
        if played.is_none() {
            call2(reset, wave, 0);
        }
        for i in 0..BUFFERS {
            call3(unprepare, wave, header(i).addr(), HEADER);
        }
        call2(close, wave, 0);
        played
    });
    base::close(event);
    played
}
