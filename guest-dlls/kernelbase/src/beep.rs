//! `Beep` (D1122): the tone played on the default sound device, which is
//! where Windows 7 and later send it (Learn), through our winmm.dll's
//! `waveOut`. Documented: the frequency's range, that the call returns when
//! the sound ends, and its alertable wait. Inferred: the errors and that a
//! duration of 0 succeeds with no sound.
//!
//! winmm.dll is loaded on first use and stays: kernelbase imports nothing
//! above it.

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{WaveFormatEx, WaveHdr};
use nt_types::narrow;
use rtl::tone::{RATE, Tone};

use crate::answer::{Win32, boolean};
use crate::handle::{HModule, Handle};
use crate::imports::HeapBlock;
use crate::module;
use crate::nt::{self, EventType, imports as ntdll};
use crate::ptr::{self, FnPtr, GuestPtr};

guest_common::handle_types! {
    /// `HWAVEOUT`.
    HWaveOut;
}

/// `MMRESULT`.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
struct MmResult(u32);

#[cfg(target_pointer_width = "32")]
impl crate::ptr::Arg32 for MmResult {}

impl MmResult {
    /// `Some` for `MMSYSERR_NOERROR`.
    fn ok(self) -> Option<()> {
        (self.0 == 0).then_some(())
    }
}

type Open = extern "system" fn(GuestPtr<HWaveOut>, u32, GuestPtr<WaveFormatEx>, Handle, usize, u32) -> MmResult;
type OnHeader = extern "system" fn(HWaveOut, GuestPtr<WaveHdr>, u32) -> MmResult;
type OnDevice = extern "system" fn(HWaveOut) -> MmResult;

/// `WAVE_MAPPER`, `CALLBACK_EVENT`, `WHDR_DONE`.
const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
const CALLBACK_EVENT: u32 = 0x5_0000;
const WHDR_DONE: u32 = 1;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
/// The frames of one buffer (100 ms), and how many are queued at once.
const CHUNK: usize = RATE as usize / 10;
const BUFFERS: usize = 2;
/// The longest a buffer may take before the device counts as lost: 5 s.
const LOST: i64 = -50_000_000;

/// One buffer and its samples.
#[repr(C)]
struct Buffer {
    header: WaveHdr,
    samples: [i16; CHUNK],
}

/// `BOOL Beep(DWORD dwFreq, DWORD dwDuration)`: outside 37 to 32767 Hz
/// `ERROR_INVALID_PARAMETER`; without a sound device `ERROR_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn Beep(frequency: u32, duration: u32) -> u32 {
    boolean(if !(37..=32_767).contains(&frequency) {
        Err(Win32::INVALID_PARAMETER)
    } else if duration == 0 || play(frequency, duration).is_some() {
        Ok(())
    } else {
        Err(Win32::NOT_SUPPORTED)
    })
}

/// winmm.dll's functions.
struct Winmm {
    open: FnPtr<Open>,
    prepare: FnPtr<OnHeader>,
    write: FnPtr<OnHeader>,
    unprepare: FnPtr<OnHeader>,
    reset: FnPtr<OnDevice>,
    close: FnPtr<OnDevice>,
}

impl Winmm {
    fn load() -> Option<Winmm> {
        let name = nt::units::<10>("winmm.dll\0");
        let winmm = module::LoadLibraryExW(ptr::start_of(&name), Handle::NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
        if winmm.is_null() {
            return None;
        }
        Some(Winmm {
            open: export(winmm, b"waveOutOpen\0")?,
            prepare: export(winmm, b"waveOutPrepareHeader\0")?,
            write: export(winmm, b"waveOutWrite\0")?,
            unprepare: export(winmm, b"waveOutUnprepareHeader\0")?,
            reset: export(winmm, b"waveOutReset\0")?,
            close: export(winmm, b"waveOutClose\0")?,
        })
    }
}

/// The function `name` (NUL-terminated) of `module`.
fn export<F>(module: HModule, name: &[u8]) -> Option<FnPtr<F>> {
    let address = module::GetProcAddress(module, ptr::start_of(name));
    (!address.is_null()).then(|| FnPtr::new(address.addr()))
}

/// An open device, closed when dropped.
struct Device<'a> {
    winmm: &'a Winmm,
    wave: HWaveOut,
}

impl Drop for Device<'_> {
    fn drop(&mut self) {
        if let Some(close) = self.winmm.close.get() {
            close.call((self.wave,));
        }
    }
}

impl Device<'_> {
    fn on(&self, function: &FnPtr<OnHeader>, buffer: GuestPtr<Buffer>) -> Option<()> {
        function.get()?.call((self.wave, header(buffer), size_of::<WaveHdr>() as u32)).ok()
    }
}

fn header(buffer: GuestPtr<Buffer>) -> GuestPtr<WaveHdr> {
    field!(buffer, Buffer.header)
}

/// Wait until `buffer` has been played.
fn done(buffer: GuestPtr<Buffer>, event: Handle) -> Option<()> {
    while field!(header(buffer), WaveHdr.flags).load() & WHDR_DONE == 0 {
        let mut timeout = LOST;
        match ntdll::NtWaitForSingleObject(event, 1, GuestPtr::of(&mut timeout)) {
            NtStatus::SUCCESS | NtStatus::USER_APC => {}
            // Too long, or the program closed the event.
            _ => return None,
        }
    }
    Some(())
}

/// Play the tone and wait for its end; `None` when the device refuses.
fn play(frequency: u32, duration: u32) -> Option<()> {
    let winmm = Winmm::load()?;
    let block = HeapBlock::new_zeroed((BUFFERS * size_of::<Buffer>()) as u64)?;
    let buffer = |i: usize| GuestPtr::<Buffer>::new(block.addr()).add(i);
    let event = nt::event(EventType::Synchronization).ok()?;
    let mut format = WaveFormatEx {
        format_tag: 1,
        channels: 1,
        samples_per_sec: RATE,
        avg_bytes_per_sec: 2 * RATE,
        block_align: 2,
        bits_per_sample: 16,
        cb_size: 0,
    };
    let mut wave = HWaveOut::NULL;
    let (at, format) = (GuestPtr::of(&mut wave), GuestPtr::of(&mut format));
    winmm.open.get()?.call((at, WAVE_MAPPER, format, event.handle(), 0, CALLBACK_EVENT)).ok()?;
    let device = Device { winmm: &winmm, wave };
    for i in 0..BUFFERS {
        let samples = field!(buffer(i), Buffer.samples);
        field!(header(buffer(i)), WaveHdr.data).write(narrow(samples.addr()));
        field!(header(buffer(i)), WaveHdr.buffer_length).write((2 * CHUNK) as u32);
    }
    let mut tone = Tone::new(frequency);
    let mut run = || {
        let mut left = duration as u64 * RATE as u64 / 1000;
        let mut n = 0;
        while left > 0 {
            let buffer = buffer(n % BUFFERS);
            if n < BUFFERS {
                device.on(&winmm.prepare, buffer)?
            } else {
                done(buffer, event.handle())?
            }
            let frames = left.min(CHUNK as u64);
            let to = field!(buffer, Buffer.samples).cast::<i16>();
            for (k, sample) in tone.by_ref().take(frames as usize).enumerate() {
                to.add(k).write(sample);
            }
            field!(header(buffer), WaveHdr.buffer_length).write(2 * frames as u32);
            device.on(&winmm.write, buffer)?;
            left -= frames;
            n += 1;
        }
        (0..n.min(BUFFERS)).try_for_each(|i| done(buffer(i), event.handle()))
    };
    let played = run();
    if played.is_none()
        && let Some(reset) = winmm.reset.get()
    {
        reset.call((wave,));
    }
    for i in 0..BUFFERS {
        let _ = device.on(&winmm.unprepare, buffer(i));
    }
    played
}
