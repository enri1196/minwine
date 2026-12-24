//! PlaySound and sndPlaySound (D518): a sound found in memory, a `WAVE`
//! resource, a file or a registry alias, parsed by `crates/winmm`
//! (`sound`), and played through this DLL's own waveOut functions on
//! `WAVE_MAPPER` with `CALLBACK_EVENT` ([`crate::wave`]), one sound at a
//! time per process: a synchronous sound on its caller's thread, an
//! asynchronous one on a thread of its own.
//!
//! The slot (which sound plays, whether it was asked to stop) is one heap
//! block under one SRW lock; a sound asked to stop sees the stop event, a
//! sound that ends bumps [`ENDED`] and wakes its waiters.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use nt_types::Ptr;

use alloc::boxed::Box;
use alloc::vec::Vec;

use guest_common::field;
use mm::mme::{MAPPER, WAVEHDR_SIZE};
use mm::sound::{self as s, Admit, Bad, Plan, Slot, Source};
use mm::wave::{self as w, Format, Refusal};
use nt_types::abi::WaveHdr;

use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, Locked};
use crate::{base, f, wave};

const HKEY_CURRENT_USER: u64 = 0xFFFF_FFFF_8000_0001;
const KEY_QUERY_VALUE: u32 = 0x1;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ_WRITE: u32 = 0x1 | 0x2;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const INFINITE: u32 = u32::MAX;
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;
const CP_ACP: u32 = 0;
/// Path buffers, in UTF-16 units with the NUL.
const PATH: usize = 261;
/// `"WAVE"`, the resource type.
const WAVE_TYPE: [u16; 5] = [b'W' as u16, b'A' as u16, b'V' as u16, b'E' as u16, 0];
/// `".wav"`, added to a file name without an extension (D520: native run r5
/// `ps-file-noext 1 0`).
const WAV_EXT: [u16; 5] = [b'.' as u16, b'w' as u16, b'a' as u16, b'v' as u16, 0];

struct State {
    slot: Slot,
    /// Manual-reset: set when the playing sound is asked to stop, reset at
    /// each claim.
    stop_event: u64,
    /// Auto-reset: the `CALLBACK_EVENT` of the sound's waveOut stream.
    wave_event: u64,
}

static STATE: Locked<State> = Locked::new();
/// Bumped each time a sound ends (the waiters' address).
static ENDED: AtomicU32 = AtomicU32::new(0);
static PINNED: AtomicBool = AtomicBool::new(false);

/// Make the slot (at attach); false without memory.
pub fn init() -> bool {
    STATE.init(State { slot: Slot::new(), stop_event: 0, wave_event: 0 })
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(f)
}

/// The two events, made at the first sound; false when they cannot be.
fn events() -> bool {
    with(|st| {
        if st.stop_event == 0 {
            st.stop_event = k::CreateEventW(0, 1, 0, 0);
        }
        if st.wave_event == 0 {
            st.wave_event = k::CreateEventW(0, 0, 0, 0);
        }
        st.stop_event != 0 && st.wave_event != 0
    })
}

/// `PlaySound(NULL)` and a refused memory image (D523): ask the playing
/// sound to stop and wait until it ended (D518 item 5); a synchronous sound
/// playing on another thread is not asked, and is waited for (D520, D523).
fn stop_and_wait() {
    loop {
        let mut seen = ENDED.load(Ordering::Acquire);
        let playing = with(|st| {
            let p = st.slot.stop();
            if st.slot.asked() && st.stop_event != 0 {
                k::SetEvent(st.stop_event);
            }
            p
        });
        if !playing {
            return;
        }
        k::RtlWaitOnAddress(base::addr(&ENDED), ptr::addr_of(&mut seen), 4, 0);
    }
}

/// The sound of `generation` ended.
fn finish(generation: u32) {
    with(|st| st.slot.finish(generation));
    ENDED.fetch_add(1, Ordering::AcqRel);
    k::RtlWakeAddressAll(base::addr(&ENDED));
}

/// Claim the slot (D518 item 5) for a sound played on the caller's thread
/// (`synchronous`) or not, from memory (`memory`) or not: `None` when
/// `nostop` finds a sound playing. A playing asynchronous sound is asked to
/// stop; a synchronous one on another thread is waited for (D523).
fn claim(nostop: bool, synchronous: bool, memory: bool) -> Option<u32> {
    loop {
        let mut seen = ENDED.load(Ordering::Acquire);
        let r = with(|st| {
            let r = st.slot.admit(nostop, synchronous, memory);
            match r {
                Admit::Wait => {
                    if st.slot.asked() {
                        k::SetEvent(st.stop_event);
                    }
                }
                Admit::Claimed(_) => {
                    k::ResetEvent(st.stop_event);
                }
                Admit::Busy => {}
            }
            r
        });
        match r {
            Admit::Busy => return None,
            Admit::Claimed(g) => return Some(g),
            Admit::Wait => {
                k::RtlWaitOnAddress(base::addr(&ENDED), ptr::addr_of(&mut seen), 4, 0);
            }
        }
    }
}

// ------------------------------------------------------------ playing

/// Play `len` bytes at `data` in `fmt` on `WAVE_MAPPER` until they played,
/// or until the slot's stop event; false when no stream opened (no device:
/// r1 `ps-mem-sync 0 0`).
fn play(data: u64, len: u32, fmt: &Format, looped: bool) -> bool {
    let (wave_event, stop_event) = with(|st| (st.wave_event, st.stop_event));
    let (fb, _) = fmt.bytes();
    let mut h = 0u64;
    if wave::open(ptr::addr_of(&mut h), MAPPER, fb.as_ptr() as u64, wave_event, 0, w::CALLBACK_EVENT) != 0 {
        return false;
    }
    let Some(header) = HeapBlock::new_zeroed(u64::from(WAVEHDR_SIZE)) else {
        wave::close(h);
        return false;
    };
    let hdr = header.addr();
    let p = GuestPtr::<WaveHdr>::new(hdr);
    // The block is this call's own, zeroed, and no one reads it before the
    // prepare.
    p.write(WaveHdr {
        data: nt_types::narrow(data),
        buffer_length: len,
        // Until stopped (D514 item 3: max(dwLoops, 1) passes).
        flags: if looped { w::WHDR_BEGINLOOP | w::WHDR_ENDLOOP } else { 0 },
        loops: if looped { u32::MAX } else { 0 },
        ..WaveHdr::default()
    });
    let queued = wave::prepare(h, hdr, WAVEHDR_SIZE) == 0 && wave::write(h, hdr, WAVEHDR_SIZE) == 0;
    let handles = [wave_event, stop_event].map(nt_types::narrow);
    while queued && field!(p, WaveHdr.flags).read() & w::WHDR_DONE == 0 {
        let r = k::WaitForMultipleObjects(2, handles.as_ptr() as u64, 0, INFINITE);
        if r != 0 {
            // The stop event (or a failed wait): every header back now.
            wave::reset(h);
            break;
        }
    }
    wave::unprepare(h, hdr, WAVEHDR_SIZE);
    wave::close(h);
    drop(header);
    true
}

/// Read one byte of every page of the `len` bytes at `data` on the caller's
/// thread: a `data` chunk that names memory the process cannot read raises
/// the access violation here, in the call, as on Windows (D523: native run
/// r6 `family-exception-playsound 0xc0000005`), not in waveOut's worker.
fn touch(data: u64, len: u32) {
    let bytes = GuestSlice::new(GuestPtr::<u8>::new(data), len as usize);
    for off in (0..bytes.len()).step_by(4096) {
        let _ = bytes.get(off);
    }
    if !bytes.is_empty() {
        let _ = bytes.get(bytes.len() - 1);
    }
}

/// An asynchronous sound: its copy, its format, its generation; or, queued
/// behind a synchronous sound on another thread (D523), no generation yet
/// and the stop count it was queued at. Boxed on the process heap and
/// handed to the sound's thread (`ptr::job_from_raw`).
pub(crate) struct Job {
    block: Option<HeapBlock>,
    len: u32,
    format: Format,
    looped: bool,
    generation: Option<u32>,
    memory: bool,
    stops: u32,
}

extern "system" fn async_thread(job: Ptr) -> u32 {
    let job = nt_types::wide(job);
    // The thread owns the job from here (`play_sound` handed it over); its
    // box is freed now, the sound's copy kept.
    let Job { block, len, format, looped, generation: queued, memory, stops } = *ptr::job_from_raw(job);
    let Some(block) = block else { return 0 };
    // Queued: wait for the synchronous sound to end, unless a stop came
    // since the call returned (D523).
    let generation = match queued {
        Some(g) => Some(g),
        None => claim(false, false, memory).and_then(|g| {
            if with(|st| st.slot.stops()) == stops {
                Some(g)
            } else {
                finish(g);
                None
            }
        }),
    };
    if let Some(g) = generation {
        play(block.addr(), len, &format, looped);
        finish(g);
    }
    0
}

// ------------------------------------------------------------ finding the sound

/// A sound found: the image's address, its parse, and the buffer that
/// holds it (none for the caller's or a resource's memory), freed with the
/// `Found`.
struct Found {
    image: u64,
    wave: s::Wave,
    _owned: Option<Vec<u8, ProcessHeap>>,
}

/// Why no sound: an error code for the last error (not found), or an
/// image refused with the last error untouched.
enum Miss {
    Code(u32),
    Bad,
}

/// A name, read into UTF-16 units without the NUL; `None` when it is
/// longer than PlaySound's maximum or cannot be converted (D518 item 2).
fn read_name(name: u64, ansi: bool, buf: &mut [u16; s::MAX_NAME]) -> Option<usize> {
    if ansi {
        let n = k::MultiByteToWideChar(CP_ACP, 0, name, -1, buf.as_mut_ptr() as u64, s::MAX_NAME as i32);
        return (n > 1).then(|| n as usize - 1);
    }
    let name = GuestSlice::new(GuestPtr::<u16>::new(name), s::MAX_NAME);
    (0..s::MAX_NAME).find(|&i| {
        let c = name.get(i);
        buf[i] = c;
        c == 0
    })
}

fn note(bad: Bad) {
    match bad {
        Bad::Format(Refusal::Acm) => base::once(
            1024,
            &[b"restriction winmm-acm absent: PlaySound refused compressed WAVE data (no ACM, D501, D518)"],
        ),
        Bad::Format(Refusal::Beyond) => base::once(
            2048,
            &[b"restriction winmm-format absent: PlaySound refused a format the audio service cannot carry (D468, D518)"],
        ),
        _ => {}
    }
}

/// A RIFF image in the program's memory (`SND_MEMORY`) or a module's (a
/// resource), which the parser reads in place, header by header: a copy
/// of the whole image would double megabytes (the step 7 audit's §F unit
/// 4).
struct InPlace(GuestSlice<u8>);

impl s::Image for InPlace {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }

    fn read(&self, at: u64, out: &mut [u8]) {
        ptr::read_bytes_into(self.0.ptr().add(at as usize), out);
    }
}

/// The sound at `image`, or the refusal noted.
fn found(image: u64, parse: Result<s::Wave, Bad>, owned: Option<Vec<u8, ProcessHeap>>) -> Result<Found, Miss> {
    match parse {
        Ok(wave) => Ok(Found { image, wave, _owned: owned }),
        Err(bad) => {
            note(bad);
            Err(Miss::Bad)
        }
    }
}

/// Parse a file's `done` bytes, read into `owned` (D520).
fn parsed_file(owned: Vec<u8, ProcessHeap>, done: usize) -> Result<Found, Miss> {
    let parse = s::parse(&owned[..done]);
    found(owned.as_ptr() as u64, parse, Some(owned))
}

/// Parse the image of `n` bytes at `image` in memory, whose `data` chunk
/// may run past its end (D520, D523), in place.
fn parsed_in_place(image: u64, n: u64) -> Result<Found, Miss> {
    let parse = s::parse_memory_in(&InPlace(GuestSlice::new(GuestPtr::new(image), n as usize)));
    found(image, parse, None)
}

/// A `SND_MEMORY` image: its RIFF header (copied in) says how long it is.
fn from_memory(p: u64) -> Result<Found, Miss> {
    let mut head = [0u8; 12];
    ptr::read_bytes_into(GuestPtr::new(p), &mut head);
    match s::image_len(&head) {
        Some(n) => parsed_in_place(p, n),
        None => Err(Miss::Bad),
    }
}

/// The file `path` (NUL-terminated units), found with the standard search,
/// `.wav` added to a name without an extension (D520).
fn from_file(path: &[u16]) -> Result<Found, Miss> {
    let not_found = Err(Miss::Code(s::ERROR_FILE_NOT_FOUND));
    let mut full = [0u16; PATH];
    let n = k::SearchPathW(0, path.as_ptr() as u64, WAV_EXT.as_ptr() as u64, PATH as u32, full.as_mut_ptr() as u64, 0);
    if n == 0 || n as usize >= PATH {
        return not_found;
    }
    let h = k::CreateFileW(
        full.as_ptr() as u64,
        GENERIC_READ,
        FILE_SHARE_READ_WRITE,
        0,
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        0,
    );
    if h == INVALID_HANDLE_VALUE || h == 0 {
        return not_found;
    }
    let mut size = 0u64;
    if k::GetFileSizeEx(h, ptr::addr_of(&mut size)) == 0 || size > u64::from(u32::MAX) + 8 {
        k::CloseHandle(h);
        return Err(Miss::Bad);
    }
    // The file's bytes, zeroed past what is read.
    let len = size.max(1) as usize;
    let mut owned = Vec::new_in(ProcessHeap::new());
    if owned.try_reserve_exact(len).is_err() {
        k::CloseHandle(h);
        return Err(Miss::Code(ERROR_NOT_ENOUGH_MEMORY));
    }
    owned.resize(len, 0u8);
    let block = owned.as_mut_ptr() as u64;
    let mut done = 0u64;
    while done < size {
        let want = (size - done).min(1 << 30) as u32;
        let mut got = 0u32;
        if k::ReadFile(h, block + done, want, ptr::addr_of(&mut got), 0) == 0 || got == 0 {
            break;
        }
        done += u64::from(got);
    }
    k::CloseHandle(h);
    parsed_file(owned, done as usize)
}

/// The file the alias names (D518 item 2): the expanded default value of
/// `HKCU\AppEvents\Schemes\Apps\<app>\<alias>\.Current`, NUL-terminated.
fn alias_file(app: &[u16], alias: &[u16], out: &mut [u16; PATH]) -> bool {
    let mut key = [0u16; 640];
    if s::alias_key(app, alias, &mut key).is_none() {
        return false;
    }
    let mut hk = 0u64;
    if k::RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr() as u64, 0, KEY_QUERY_VALUE, ptr::addr_of(&mut hk)) != 0 {
        return false;
    }
    let mut raw = [0u16; PATH];
    let mut ty = 0u32;
    let mut size = (2 * (PATH - 1)) as u32;
    let r = k::RegQueryValueExW(hk, 0, 0, ptr::addr_of(&mut ty), raw.as_mut_ptr() as u64, ptr::addr_of(&mut size));
    k::RegCloseKey(hk);
    if r != 0 || (ty != REG_SZ && ty != REG_EXPAND_SZ) {
        return false;
    }
    raw[(size as usize / 2).min(PATH - 1)] = 0;
    if raw[0] == 0 {
        return false;
    }
    let n = k::ExpandEnvironmentStringsW(raw.as_ptr() as u64, out.as_mut_ptr() as u64, PATH as u32);
    n > 1 && (n as usize) <= PATH
}

/// `.Default`, or with `SND_APPLICATION` the executable's name.
fn app_of(application: bool, out: &mut [u16; PATH]) -> usize {
    if application {
        let mut path = [0u16; PATH];
        let n = k::GetModuleFileNameW(0, path.as_mut_ptr() as u64, PATH as u32) as usize;
        if n > 0 && n < PATH {
            let name = s::app_name(&path[..n]);
            out[..name.len()].copy_from_slice(name);
            return name.len();
        }
    }
    put_str(s::DEFAULT_APP, out)
}

/// `text` as UTF-16 units at the start of `out`; how many.
fn put_str(text: &str, out: &mut [u16]) -> usize {
    let mut n = 0;
    for (slot, u) in out.iter_mut().zip(text.encode_utf16()) {
        *slot = u;
        n += 1;
    }
    n
}

/// An alias's sound: `Code(2)` when the registry names no file.
fn from_alias(alias: &[u16], application: bool) -> Result<Found, Miss> {
    let mut app = [0u16; PATH];
    let n = app_of(application, &mut app);
    let mut file = [0u16; PATH];
    if !alias_file(&app[..n], alias, &mut file) {
        return Err(Miss::Code(s::ERROR_FILE_NOT_FOUND));
    }
    from_file(&file)
}

/// A `WAVE` resource of `module` (NULL: the executable).
fn from_resource(module: u64, name: u64) -> Result<Found, Miss> {
    let r = k::FindResourceW(module, name, WAVE_TYPE.as_ptr() as u64);
    if r == 0 {
        return Err(Miss::Code(ptr::last_error()));
    }
    let p = k::LockResource(k::LoadResource(module, r));
    let n = k::SizeofResource(module, r);
    if p == 0 {
        return Err(Miss::Code(ptr::last_error()));
    }
    parsed_in_place(p, u64::from(n))
}

/// Find the sound (D518 item 2). A name too long, or one the A form cannot
/// convert, is refused with the last error untouched (D520: native run r5
/// `ps-long-name-nodefault 0 0`).
fn find(src: Source, name: u64, module: u64, plan: &Plan, ansi: bool) -> Result<Found, Miss> {
    let mut units = [0u16; s::MAX_NAME];
    let not_found = Err(Miss::Code(s::ERROR_FILE_NOT_FOUND));
    match src {
        Source::Stop => not_found,
        Source::Memory => from_memory(name),
        Source::AliasId => match s::alias_of_id(name) {
            Some(alias) => {
                let n = put_str(alias, &mut units);
                from_alias(&units[..n], plan.application)
            }
            None => Err(Miss::Code(s::ERROR_RESOURCE_NAME_NOT_FOUND)),
        },
        Source::Resource => {
            if name >> 16 == 0 || !ansi {
                return from_resource(module, name);
            }
            if read_name(name, true, &mut units).is_none() {
                return Err(Miss::Bad);
            }
            from_resource(module, units.as_ptr() as u64)
        }
        Source::Alias | Source::File | Source::Search => {
            let Some(n) = read_name(name, ansi, &mut units) else { return Err(Miss::Bad) };
            if n == 0 {
                return not_found;
            }
            match src {
                Source::Alias => from_alias(&units[..n], plan.application),
                Source::File => from_file(&units[..=n]),
                _ => match from_alias(&units[..n], plan.application) {
                    Err(Miss::Code(_)) => from_file(&units[..=n]),
                    other => other,
                },
            }
        }
    }
}

/// The default sound, the alias `.Default` (D518 item 3).
fn default_sound() -> Option<Found> {
    let mut alias = [0u16; 16];
    let n = put_str(s::DEFAULT_ALIAS, &mut alias);
    from_alias(&alias[..n], false).ok()
}

// ------------------------------------------------------------ PlaySound

/// `PlaySound*(pszSound, hmod, fdwSound)`, and `sndPlaySound*` with `hmod`
/// NULL (D518 item 7); `ansi` for the A forms.
pub fn play_sound(name: u64, module: u64, flags: u32, ansi: bool) -> u32 {
    let entry_error = ptr::last_error();
    let fail = |code: Option<u32>| {
        ptr::set_last_error(code.unwrap_or(entry_error));
        0
    };
    let src = s::source(name == 0, flags);
    if src == Source::Stop {
        stop_and_wait();
        ptr::set_last_error(entry_error);
        return 1;
    }
    if !events() {
        return fail(Some(ERROR_NOT_ENOUGH_MEMORY));
    }
    let plan = s::plan(flags);
    // SND_NOSTOP yields at once (r4 `ps-mem-nostop-while-looping 0 0`).
    if plan.nostop && with(|st| st.slot.playing()) {
        return fail(None);
    }
    // The sound is found before the playing one stops: a sound not found
    // leaves it playing (D520: native run r5 `ps-missing-stops-async-missing
    // 0 3`, then `-nostop 0 0`); the claim below stops it.
    let found = match find(src, name, module, &plan, ansi) {
        Ok(f) => f,
        Err(Miss::Bad) => {
            // A refused memory image stops the playing sound, as
            // PlaySound(NULL) does (D523: native run r6
            // `ps-r6-junk-while-async 0 0`, then `-nostop 1 0`).
            if src == Source::Memory {
                stop_and_wait();
            }
            return fail(None);
        }
        Err(Miss::Code(code)) => {
            // A name not found: 2, or for a synchronous call 3 after a sound
            // from memory (D520, D523).
            let name_missing = code == s::ERROR_FILE_NOT_FOUND;
            let code = if name_missing { with(|st| st.slot.not_found(plan.asynchronous)) } else { code };
            match (!plan.nodefault).then(default_sound).flatten() {
                Some(f) => f,
                // An asynchronous call whose name is not found answers TRUE
                // with the error set (D520: r5
                // `ps-alias-missing-async-nodefault 1 2`); an unknown alias
                // ID or resource answers FALSE (D523: r6
                // `ps-r6-unknown-id-async 0 1814`).
                None if plan.asynchronous && name_missing => {
                    ptr::set_last_error(code);
                    return 1;
                }
                None => return fail(Some(code)),
            }
        }
    };
    // The default sound is an alias's, never one from memory.
    let memory = src == Source::Memory;
    if plan.system {
        base::once(
            4096,
            &[b"restriction winmm-playsound-system absent: PlaySound played an SND_SYSTEM sound in the process's own session (no system-sounds session, D489, D518)"],
        );
    }
    let data = found.image + u64::from(found.wave.data);
    let len = found.wave.len;
    let format = found.wave.format;
    if !plan.asynchronous {
        // The data are read before the slot is claimed: a fault leaves the
        // slot as it was (D523).
        touch(data, len);
        let Some(generation) = claim(plan.nostop, true, memory) else {
            return fail(None);
        };
        let played = play(data, len, &format, false);
        finish(generation);
        drop(found);
        ptr::set_last_error(entry_error);
        return u32::from(played);
    }
    // Asynchronous: a copy of the data (made on the caller's thread, before
    // the claim, D523), played on a thread of its own.
    let job = Job { block: None, len, format, looped: plan.looped, generation: None, memory, stops: 0 };
    let (Some(block), Ok(mut job)) =
        (HeapBlock::new_zeroed(u64::from(len).max(1)), guest_common::try_box!(job, ProcessHeap::new()))
    else {
        return fail(Some(ERROR_NOT_ENOUGH_MEMORY));
    };
    ptr::copy(block.addr(), data, u64::from(len));
    drop(found);
    // Beside a synchronous sound on another thread the call returns at once
    // and the sound's own thread waits for the slot (D523: native run r6
    // `ps-sync-then-async 1 0 0.1`, `-thread 1 2059.6`).
    let (queued, stops) = with(|st| (st.slot.synchronous_playing(), st.slot.stops()));
    let generation = if queued {
        None
    } else {
        let Some(g) = claim(plan.nostop, false, memory) else {
            return fail(None);
        };
        Some(g)
    };
    job.block = Some(block);
    job.generation = generation;
    job.stops = stops;
    if !PINNED.swap(true, Ordering::AcqRel) {
        let mut module = 0u64;
        k::GetModuleHandleExW(PIN_FROM_ADDRESS, f!(async_thread), ptr::addr_of(&mut module));
    }
    // The thread owns the job and its block (`async_thread` takes them).
    let job = Box::into_raw_with_allocator(job).0 as u64;
    let thread = k::CreateThread(0, 0, f!(async_thread), job, 0, 0);
    if thread == 0 {
        base::once(8192, &[b"winmm: PlaySound could not start its thread; the sound was not played (D518)"]);
        // No thread: the job and its copy are this call's again.
        drop(ptr::job_from_raw(job));
        if let Some(g) = generation {
            finish(g);
        }
        return fail(Some(ERROR_NOT_ENOUGH_MEMORY));
    }
    k::CloseHandle(thread);
    ptr::set_last_error(entry_error);
    1
}
