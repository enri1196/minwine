//! The 23 waveOut functions with devices (D513, D514): the active render
//! endpoints of our mmdevapi.dll, streams as its IAudioClients, the
//! program's `WAVEHDR`s queued and fed on the worker thread
//! ([`crate::worker`]), and the callbacks. With no device every answer is
//! still D510's (an ID past the count, a handle that is not a stream, a
//! header the checks refuse). The decisions are `crates/winmm`'s (`mme`,
//! `wave`).
//!
//! The state (the device list and the open streams) is one heap block under
//! one SRW lock; each stream is a box of its own, owned by the state, whose
//! address is its handle. COM calls are made on the worker, under the lock; program
//! callbacks never run under it.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use alloc::boxed::Box;
use guest_common::field;
use mm::code::{
    MMSYSERR_BADDEVICEID, MMSYSERR_INVALHANDLE, MMSYSERR_INVALPARAM, MMSYSERR_NODRIVER, MMSYSERR_NOERROR,
    MMSYSERR_NOMEM, MMSYSERR_NOTSUPPORTED, WAVERR_BADFORMAT, WAVERR_STILLPLAYING, WAVERR_UNPREPARED,
};
use mm::mme::{self as m, Device, MAPPER, WAVEHDR_SIZE};
use mm::text::Family;
use mm::wave::{self as w, Callback, Delivery, Format, Headers, Message, Queue, Refusal, Sink, Target, Text};
use nt_types::abi::{
    IAudioClientVtbl, IAudioRenderClientVtbl, IChannelAudioVolumeVtbl, ISimpleAudioVolumeVtbl, MmTime, WaveFormatEx,
    WaveHdr,
};
use wasapi::guid as g;
use wasapi::hr;

use crate::com::{self, Endpoint, ID_UNITS};
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{
    self, GuestPtr, GuestSlice, Locked, call1, call2, call3, call4, call5, call9, vtbl, write_ptr, write_u32,
};
use crate::{base, f, mme, worker};

const MAX_DEVICES: usize = 32;
const MAX_STREAMS: usize = 64;

/// The client's buffer: 100 ms (D514 item 2).
const BUFFER_HNS: u64 = 1_000_000;
/// `AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`
/// (D501 item 1).
const STREAM_FLAGS: u64 = 0x0004_0000 | 0x8000_0000 | 0x0800_0000;

const MAX_CHANNELS: usize = 32;

/// The `IAudioClient` vtable of `client`, and its services'.
fn ac(client: u64) -> GuestPtr<IAudioClientVtbl> {
    vtbl(client)
}

fn rc(render: u64) -> GuestPtr<IAudioRenderClientVtbl> {
    vtbl(render)
}

fn sv(simple: u64) -> GuestPtr<ISimpleAudioVolumeVtbl> {
    vtbl(simple)
}

fn cv(channel: u64) -> GuestPtr<IChannelAudioVolumeVtbl> {
    vtbl(channel)
}

/// The devices and the open streams.
struct State {
    count: u32,
    devices: [Endpoint; MAX_DEVICES],
    /// The default's index, or -1.
    default: i32,
    /// The volume set by device ID, per device, and by `WAVE_MAPPER`.
    volume: [u32; MAX_DEVICES],
    mapper_volume: u32,
    /// The open streams; each one's address is its handle.
    streams: [Option<Box<Stream, ProcessHeap>>; MAX_STREAMS],
}

impl State {
    /// The open stream whose handle is `h`.
    fn stream(&mut self, h: u64) -> Option<&mut Stream> {
        self.streams.iter_mut().flatten().map(|b| &mut **b).find(|o| h != 0 && handle(o) == h)
    }

    /// Unregister the stream whose handle is `h`; its owner.
    fn take(&mut self, h: u64) -> Option<Box<Stream, ProcessHeap>> {
        self.streams.iter_mut().find(|b| b.as_deref().is_some_and(|o| h != 0 && handle(o) == h))?.take()
    }
}

/// One stream (D514).
struct Stream {
    target: Target,
    /// The open's `uDeviceID`, for `waveOutGetID`.
    id: u32,
    callback: Callback,
    instance: u64,
    format: Format,
    client: u64,
    render: u64,
    simple: u64,
    channel: u64,
    capacity: u32,
    paused: bool,
    /// A fixed client whose endpoint went (D513 item 9).
    lost: bool,
    /// Headers of a reset or a loss being returned (close waits for them).
    returning: bool,
    /// When the played position last moved (interrupt time, 0: never).
    moved_at: u64,
    rate: u32,
    queue: Queue,
}

/// A stream's handle: its block's address.
fn handle(o: &Stream) -> u64 {
    core::ptr::from_ref(o) as u64
}

static STATE: Locked<State> = Locked::new();
/// user32's `PostMessageW` and `PostThreadMessageW` (0 until a window or
/// thread callback is opened, D500 item 7).
static POST_MESSAGE: AtomicU64 = AtomicU64::new(0);
static POST_THREAD_MESSAGE: AtomicU64 = AtomicU64::new(0);

/// Make the state (at attach); false without memory.
pub fn init() -> bool {
    STATE.init(State {
        count: 0,
        devices: [Endpoint::empty(); MAX_DEVICES],
        default: -1,
        volume: [w::FULL_VOLUME; MAX_DEVICES],
        mapper_volume: w::FULL_VOLUME,
        streams: [const { None }; MAX_STREAMS],
    })
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(f)
}

/// Is any stream open (the worker's wait)?
pub fn any_stream() -> bool {
    with(|st| st.streams.iter().any(Option::is_some))
}

// ------------------------------------------------------------ headers in guest memory

/// The program's `WAVEHDR`s, each field read and written on its own as
/// the queue asks: `reserved` is winmm's queue link (D514 item 1), and
/// nothing else of the header is written.
struct Mem;

/// The program's header at `h`.
fn hdr(h: u64) -> GuestPtr<WaveHdr> {
    GuestPtr::new(h)
}

impl Headers for Mem {
    fn flags(&self, h: u64) -> u32 {
        field!(hdr(h), WaveHdr.flags).read()
    }
    fn set_flags(&mut self, h: u64, f: u32) {
        field!(hdr(h), WaveHdr.flags).write(f);
    }
    fn length(&self, h: u64) -> u32 {
        field!(hdr(h), WaveHdr.buffer_length).read()
    }
    fn loops(&self, h: u64) -> u32 {
        field!(hdr(h), WaveHdr.loops).read()
    }
    fn link(&self, h: u64) -> u64 {
        nt_types::wide(field!(hdr(h), WaveHdr.reserved).read())
    }
    fn set_link(&mut self, h: u64, next: u64) {
        field!(hdr(h), WaveHdr.reserved).write(nt_types::narrow(next));
    }
}

/// The client's buffer at `base`.
struct Buffer {
    base: u64,
}

impl Sink for Buffer {
    fn copy(&mut self, at: u32, h: u64, from: u32, n: u32) {
        let data = nt_types::wide(field!(hdr(h), WaveHdr.data).read());
        let dst = self.base + u64::from(at);
        if data == 0 {
            ptr::fill(dst, u64::from(n), 0);
        } else {
            ptr::copy(dst, data + u64::from(from), u64::from(n));
        }
    }
}

// ------------------------------------------------------------ callbacks

/// Deliver `msg` of stream `hwo` (`hdr` for `WOM_DONE`), outside the lock.
fn deliver(cb: Callback, msg: u32, hwo: u64, instance: u64, hdr: u64) {
    match cb.delivery(msg, hwo, instance, hdr) {
        Delivery::Nothing => {}
        Delivery::Call { proc, args } => {
            call5(proc, args[0], args[1], args[2], args[3], args[4]);
        }
        Delivery::Post { hwnd, msg, wparam, lparam } => {
            let f = POST_MESSAGE.load(Ordering::Acquire);
            if f != 0 {
                call4(f, hwnd, u64::from(msg), wparam, lparam);
            }
        }
        Delivery::PostThread { tid, msg, wparam, lparam } => {
            let f = POST_THREAD_MESSAGE.load(Ordering::Acquire);
            if f != 0 {
                call4(f, u64::from(tid), u64::from(msg), wparam, lparam);
            }
        }
        Delivery::Set(h) => {
            k::SetEvent(h);
        }
    }
}

/// user32's posting functions, found once (D500 item 7).
fn load_user32() {
    if POST_MESSAGE.load(Ordering::Acquire) == 0 {
        POST_MESSAGE.store(com::proc("user32.dll", c"PostMessageW"), Ordering::Release);
        POST_THREAD_MESSAGE.store(com::proc("user32.dll", c"PostThreadMessageW"), Ordering::Release);
    }
}

/// Return the headers of a detached chain one at a time, each marked done
/// under the lock and its `WOM_DONE` delivered outside it, in order.
fn give_back_chain(s: u64, mut h: u64) {
    while h != 0 {
        let (next, cb, inst) = with(|st| {
            let next = w::give_back(&mut Mem, h);
            // Still open: a close waits until `returning` is cleared.
            let (cb, inst) = st.stream(s).map_or((Callback::Null, 0), |o| (o.callback, o.instance));
            (next, cb, inst)
        });
        deliver(cb, w::WOM_DONE, s, inst, h);
        h = next;
    }
    with(|st| {
        if let Some(o) = st.stream(s) {
            o.returning = false;
        }
    });
}

// ------------------------------------------------------------ the devices

/// Read the device list again (worker).
extern "system" fn cmd_refresh(_arg: Ptr) -> u64 {
    let mut list = [Endpoint::empty(); MAX_DEVICES];
    let n = com::endpoints(&mut list);
    let mut def = [0u16; ID_UNITS];
    let has = com::default_id(&mut def);
    with(|st| {
        st.devices = list;
        st.count = n as u32;
        st.default = -1;
        if has {
            let d = Endpoint { id: def, name: [0; com::NAME_UNITS] };
            if let Some(i) = list[..n].iter().position(|e| e.id() == d.id()) {
                st.default = i as i32;
            }
        }
    });
    n as u64
}

/// The wave output devices: the active render endpoints, read now (D513
/// item 1); 0 when the worker or COM cannot run (r1 `wave-numdevs 0` is
/// Windows' answer without a device).
pub fn count() -> u32 {
    worker::run(f!(cmd_refresh), 0).map_or(0, |n| n as u32)
}

/// Is `h` an open stream?
fn is_stream(h: u64) -> bool {
    with(|st| st.stream(h).is_some())
}

/// A device ID (or a value that is not a stream where the function also
/// takes an ID), among the devices now.
fn device(id: u64) -> Result<Device, u32> {
    m::device(id, count())
}

// ------------------------------------------------------------ capabilities

/// `waveOutGetDevCapsA`/`W(uDeviceID, pwoc, cbwoc)`: a size of 0, then NULL,
/// then the device or a stream's (D510 item 1, D513 item 3).
pub fn dev_caps(id: u64, caps: u64, size: u32, wide: bool) -> u32 {
    if let Some(r) = m::caps_check(caps == 0, size) {
        return r;
    }
    let target = match with(|st| st.stream(id).map(|o| o.target)) {
        Some(Target::Following) => Device::Mapper,
        Some(Target::Device(i)) => Device::Index(i),
        None => match device(id) {
            Ok(d) => d,
            Err(e) => return e,
        },
    };
    let (rec, n) = match target {
        Device::Mapper => w::caps(&[], true, wide),
        Device::Index(i) => with(|st| {
            let name = st.devices.get(i as usize).copied().unwrap_or(Endpoint::empty());
            w::caps(name.name(), false, wide)
        }),
    };
    // The program's size bounds the copy-out (r4 `caps-size-4-copies-4`).
    let n = n.min(size as usize);
    ptr::write_bytes(GuestPtr::new(caps), &rec[..n]);
    MMSYSERR_NOERROR
}

// ------------------------------------------------------------ open and close

/// The program's format at `p`, as many bytes as its tag needs (a
/// PCMWAVEFORMAT is 16 bytes and has no `cbSize`, D513 item 4): copied in
/// as the PCMWAVEFORMAT, then `cbSize` for another tag, then what follows
/// the WAVEFORMATEX.
fn read_format(p: u64) -> ([u8; 40], usize) {
    const PCM: usize = offset_of!(WaveFormatEx, cb_size);
    const EX: usize = size_of::<WaveFormatEx>();
    let mut b = [0u8; 40];
    let at = GuestPtr::<u8>::new(p);
    ptr::read_bytes_into(at, &mut b[..PCM]);
    let tag = u16::from_le_bytes([b[0], b[1]]);
    let mut n = PCM;
    if tag != w::WAVE_FORMAT_PCM {
        let cb = field!(GuestPtr::<WaveFormatEx>::new(p), WaveFormatEx.cb_size).read();
        b[PCM..EX].copy_from_slice(&cb.to_le_bytes());
        n = w::format_len(tag, cb);
        if n > EX {
            ptr::read_bytes_into(at.add(EX), &mut b[EX..n]);
        }
    }
    (b, n)
}

fn note_refusal(r: Refusal) {
    match r {
        Refusal::Acm => base::once(
            32,
            &[b"restriction winmm-acm absent: waveOutOpen refused a compressed format with WAVERR_BADFORMAT (no ACM, D501, D513)"],
        ),
        Refusal::Beyond => base::once(
            64,
            &[b"restriction winmm-format absent: waveOutOpen refused a format Windows accepts and the audio service cannot carry, WAVERR_BADFORMAT (D468, D513)"],
        ),
        Refusal::Windows(_) => {}
    }
}

/// `waveOutOpen(phwo, uDeviceID, pwfx, dwCallback, dwInstance, fdwOpen)`
/// (D513 item 5).
pub fn open(out: u64, id: u32, format: u64, cb: u64, instance: u64, flags: u32) -> u32 {
    if let Some(r) = m::wave_open_check(out == 0, format == 0, flags) {
        mme::null_out(out);
        return r;
    }
    let query = w::query(flags);
    let target = match w::open_target(id, flags, count()) {
        Ok(t) => t,
        Err(e) => {
            mme::null_out(out);
            return e;
        }
    };
    if !query && w::needs_window_test(flags, cb) && !mme::is_window(cb) {
        return MMSYSERR_INVALPARAM;
    }
    let (b, n) = read_format(format);
    let device = matches!(target, Target::Device(_));
    let fmt = match w::check_format(&b[..n], device, !query, flags & w::WAVE_FORMAT_DIRECT != 0) {
        Ok(f) => f,
        Err(r) => {
            note_refusal(r);
            mme::null_out(out);
            return r.code();
        }
    };
    if query {
        return MMSYSERR_NOERROR;
    }
    let callback = Callback::parse(flags, cb);
    if matches!(callback, Callback::Window(_) | Callback::Thread(_)) {
        load_user32();
    }
    let stream = Stream {
        target,
        id,
        callback,
        instance,
        format: fmt,
        client: 0,
        render: 0,
        simple: 0,
        channel: 0,
        capacity: 0,
        paused: false,
        lost: false,
        returning: false,
        moved_at: 0,
        rate: w::RATE_ONE,
        queue: Queue::new(),
    };
    let Ok(owner) = guest_common::try_box!(stream, ProcessHeap::new()) else {
        mme::null_out(out);
        return MMSYSERR_NOMEM;
    };
    let s = handle(&owner);
    // The worker registers the stream in the state, or leaves it here to be
    // freed.
    let mut a = OpenArgs { stream: Some(owner) };
    let r = worker::run(f!(cmd_open), ptr::addr_of(&mut a)).map_or(MMSYSERR_NODRIVER, |r| r as u32);
    if r != MMSYSERR_NOERROR {
        mme::null_out(out);
        return r;
    }
    // The program's handle until `waveOutClose`.
    write_ptr(out, s);
    // On the caller's thread, inside waveOutOpen (r4 `cb-function-trace
    // open:inst:0:0:caller:in-open`).
    deliver(callback, w::WOM_OPEN, s, instance, 0);
    MMSYSERR_NOERROR
}

/// An open's HRESULT as an MMRESULT.
fn open_code(h: u32) -> u32 {
    match h {
        hr::AUDCLNT_E_UNSUPPORTED_FORMAT | hr::E_INVALIDARG => WAVERR_BADFORMAT,
        hr::E_OUTOFMEMORY => MMSYSERR_NOMEM,
        _ => MMSYSERR_NODRIVER,
    }
}

fn service_of(client: u64, iid: &g::Guid) -> u64 {
    let mut o = 0u64;
    call3(
        nt_types::wide(field!(ac(client), IAudioClientVtbl.get_service).read()),
        client,
        iid.as_ptr() as u64,
        ptr::addr_of(&mut o),
    );
    o
}

/// `waveOutOpen`'s stream, lent to the worker.
struct OpenArgs {
    stream: Option<Box<Stream, ProcessHeap>>,
}

/// Make the stream's client and register the stream (worker).
extern "system" fn cmd_open(a: Ptr) -> u64 {
    let a = nt_types::wide(a);
    ptr::lent(a, open_stream)
}

fn open_stream(a: &mut OpenArgs) -> u64 {
    let Some(o) = a.stream.as_deref_mut() else { return u64::from(MMSYSERR_NODRIVER) };
    let client = match o.target {
        Target::Following => com::activate_following(),
        Target::Device(i) => match with(|st| (i < st.count).then(|| st.devices[i as usize].id)) {
            Some(id) => com::activate_fixed(&id),
            None => return u64::from(MMSYSERR_BADDEVICEID),
        },
    };
    let client = match client {
        Ok(c) => c,
        Err(h) => return u64::from(open_code(h)),
    };
    let (fmt, _) = o.format.bytes();
    // `Initialize(this, mode, flags, hnsBuffer, hnsPeriod, format, session)`:
    // a `REFERENCE_TIME` takes one slot of the Win64 convention and two of
    // stdcall, which are its low and high halves.
    #[cfg(target_pointer_width = "64")]
    let args = [client, 0, STREAM_FLAGS, BUFFER_HNS, 0, fmt.as_ptr() as u64, 0, 0, 0];
    #[cfg(target_pointer_width = "32")]
    let args = [client, 0, STREAM_FLAGS, BUFFER_HNS, 0, 0, 0, fmt.as_ptr() as u64, 0];
    let h = call9(nt_types::wide(field!(ac(client), IAudioClientVtbl.initialize).read()), args) as u32;
    let mut capacity = 0u32;
    let h = if h == hr::S_OK {
        call2(
            nt_types::wide(field!(ac(client), IAudioClientVtbl.get_buffer_size).read()),
            client,
            ptr::addr_of(&mut capacity),
        ) as u32
    } else {
        h
    };
    let h = if h == hr::S_OK {
        call2(
            nt_types::wide(field!(ac(client), IAudioClientVtbl.set_event_handle).read()),
            client,
            worker::wake_event(),
        ) as u32
    } else {
        h
    };
    let render = if h == hr::S_OK { service_of(client, &g::IID_IAUDIORENDERCLIENT) } else { 0 };
    if h != hr::S_OK || render == 0 {
        com::release(client);
        return u64::from(open_code(h));
    }
    o.client = client;
    o.render = render;
    o.simple = service_of(client, &g::IID_ISIMPLEAUDIOVOLUME);
    o.channel = service_of(client, &g::IID_ICHANNELAUDIOVOLUME);
    o.capacity = capacity;
    call1(nt_types::wide(field!(ac(client), IAudioClientVtbl.start).read()), client);
    let target = o.target;
    let stored = with(|st| {
        let slot = st.streams.iter().position(Option::is_none)?;
        let v = match target {
            Target::Following => st.mapper_volume,
            Target::Device(i) => st.volume.get(i as usize).copied().unwrap_or(w::FULL_VOLUME),
        };
        st.streams[slot] = a.stream.take();
        // The volume set before the open, now the stream is registered.
        if v != w::FULL_VOLUME
            && let Some(o) = st.streams[slot].as_deref()
        {
            set_session_volume(o, v);
        }
        Some(())
    });
    if stored.is_none() {
        base::once(128, &[b"winmm: 64 waveOut streams are open; waveOutOpen refused (D513)"]);
        if let Some(o) = a.stream.as_deref_mut() {
            release_client(o);
        }
        return u64::from(MMSYSERR_NOMEM);
    }
    0
}

fn release_client(o: &mut Stream) {
    if o.client != 0 {
        call1(nt_types::wide(field!(ac(o.client), IAudioClientVtbl.stop).read()), o.client);
    }
    for p in [o.render, o.simple, o.channel, o.client] {
        com::release(p);
    }
    o.client = 0;
    o.render = 0;
    o.simple = 0;
    o.channel = 0;
}

/// Close the stream (worker): `WAVERR_STILLPLAYING` with a queued header.
/// What the client consumed last still has to leave SDL's resampler and
/// device buffer (D468, D473): a close lets it play (D514 item 4).
const DRAIN: u64 = 60 * mm::time::TICKS_PER_MS;

extern "system" fn cmd_close(s: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let wait = with(|st| {
        let Some(o) = st.stream(s) else { return 0 };
        if o.paused || o.lost || o.moved_at == 0 || o.queue.queued() {
            return 0;
        }
        (o.moved_at + DRAIN).saturating_sub(base::now())
    });
    if wait > 0 {
        k::Sleep(wait.div_ceil(mm::time::TICKS_PER_MS) as u32);
    }
    let (r, closed) = with(|st| {
        let Some(o) = st.stream(s) else { return (MMSYSERR_INVALHANDLE, None) };
        if o.queue.queued() || o.returning {
            return (WAVERR_STILLPLAYING, None);
        }
        let mut closed = st.take(s);
        if let Some(o) = closed.as_deref_mut() {
            release_client(o);
        }
        (MMSYSERR_NOERROR, closed)
    });
    // Unregistered above: the handle's block is this call's to free.
    drop(closed);
    u64::from(r)
}

/// `waveOutClose(hwo)`: `WOM_CLOSE` on the caller's thread before it
/// returns (r4 `close:inst:0:0:caller |close-returned`).
pub fn close(h: u64) -> u32 {
    let Some((cb, inst)) = with(|st| st.stream(h).map(|o| (o.callback, o.instance))) else {
        return MMSYSERR_INVALHANDLE;
    };
    let r = worker::run(f!(cmd_close), h).map_or(MMSYSERR_INVALHANDLE, |r| r as u32);
    if r == MMSYSERR_NOERROR {
        deliver(cb, w::WOM_CLOSE, h, inst, 0);
    }
    r
}

// ------------------------------------------------------------ headers

/// A header pointer and size the calls accept (48 bytes or more).
fn header_ok(hdr: u64, size: u32) -> bool {
    hdr != 0 && size >= WAVEHDR_SIZE
}

/// `waveOutPrepareHeader(hwo, pwh, cbwh)`: the handle, then the header
/// (D514 item 1).
pub fn prepare(h: u64, hdr: u64, size: u32) -> u32 {
    if !is_stream(h) {
        return MMSYSERR_INVALHANDLE;
    }
    if !header_ok(hdr, size) {
        return MMSYSERR_INVALPARAM;
    }
    with(|_| match w::prepare(Mem.flags(hdr)) {
        Ok(f) => {
            Mem.set_flags(hdr, f);
            MMSYSERR_NOERROR
        }
        Err(e) => e,
    })
}

/// `waveOutUnprepareHeader(hwo, pwh, cbwh)`: the header, then the handle
/// (D510 item 1, D514 item 1).
pub fn unprepare(h: u64, hdr: u64, size: u32) -> u32 {
    if !header_ok(hdr, size) {
        return MMSYSERR_INVALPARAM;
    }
    if let Some(r) = w::unprepare_first(Mem.flags(hdr)) {
        return r;
    }
    with(|st| {
        if st.stream(h).is_none() {
            return MMSYSERR_INVALHANDLE;
        }
        match w::unprepare(Mem.flags(hdr)) {
            Ok(f) => {
                Mem.set_flags(hdr, f);
                MMSYSERR_NOERROR
            }
            Err(e) => e,
        }
    })
}

/// `waveOutWrite(hwo, pwh, cbwh)`: the header first (r1
/// `wave-handle-*-write 34`), then the handle; the worker feeds it.
pub fn write(h: u64, hdr: u64, size: u32) -> u32 {
    let flags = field!(self::hdr(hdr), WaveHdr.flags);
    if let Some(r) = m::send_check(mme::header(hdr, size, WAVEHDR_SIZE, flags), WAVERR_UNPREPARED) {
        return r;
    }
    let r = with(|st| {
        let Some(o) = st.stream(h) else { return MMSYSERR_INVALHANDLE };
        if o.lost {
            return MMSYSERR_NODRIVER;
        }
        match w::write(Mem.flags(hdr)) {
            Ok(f) => {
                Mem.set_flags(hdr, f);
                o.queue.push(&mut Mem, hdr);
                MMSYSERR_NOERROR
            }
            Err(e) => e,
        }
    });
    if r == MMSYSERR_NOERROR {
        worker::poke();
    }
    r
}

// ------------------------------------------------------------ the feed (worker)

/// The client's padding; `Err` with the HRESULT.
fn padding(o: &Stream) -> Result<u32, u32> {
    let mut p = 0u32;
    let h = call2(
        nt_types::wide(field!(ac(o.client), IAudioClientVtbl.get_current_padding).read()),
        o.client,
        ptr::addr_of(&mut p),
    ) as u32;
    if h == hr::S_OK { Ok(p) } else { Err(h) }
}

/// The played position from the padding, and when it last moved.
fn advance(o: &mut Stream, pad: u32) {
    let before = o.queue.played();
    if o.queue.update(pad) > before {
        o.moved_at = base::now();
    }
}

/// Refill stream `s` and update its played position; a detached chain
/// when its fixed device went (D513 item 9).
fn feed(s: u64) -> u64 {
    with(|st| {
        let Some(o) = st.stream(s) else { return 0 };
        if o.lost || o.client == 0 {
            return 0;
        }
        let pad = match padding(o) {
            Ok(p) => p,
            Err(h) => {
                if h == hr::AUDCLNT_E_DEVICE_INVALIDATED {
                    o.lost = true;
                    o.returning = true;
                    return o.queue.detach();
                }
                return 0;
            }
        };
        advance(o, pad);
        let room = o.capacity.saturating_sub(pad);
        if room > 0 && o.queue.has_data() {
            let mut p = 0u64;
            let render = o.render;
            let get = nt_types::wide(field!(rc(render), IAudioRenderClientVtbl.get_buffer).read());
            if call3(get, render, u64::from(room), ptr::addr_of(&mut p)) as u32 == hr::S_OK && p != 0 {
                let frames = o.queue.fill(&mut Mem, &mut Buffer { base: p }, room, o.format.block_align());
                call3(
                    nt_types::wide(field!(rc(render), IAudioRenderClientVtbl.release_buffer).read()),
                    render,
                    u64::from(frames),
                    0,
                );
            }
        }
        0
    })
}

/// Every stream: refill, then return the played headers one at a time
/// (worker).
pub fn service() {
    for slot in 0..MAX_STREAMS {
        let s = with(|st| st.streams[slot].as_deref().map_or(0, handle));
        if s == 0 {
            continue;
        }
        let lost = feed(s);
        if lost != 0 {
            give_back_chain(s, lost);
        }
        loop {
            let next = with(|st| {
                let o = st.streams[slot].as_deref_mut().filter(|o| handle(o) == s)?;
                o.queue.pop_done(&mut Mem).map(|h| (h, o.callback, o.instance))
            });
            let Some((hdr, cb, inst)) = next else { break };
            deliver(cb, w::WOM_DONE, s, inst, hdr);
        }
    }
}

// ------------------------------------------------------------ control

/// Run a command on stream `h` on the worker (`MMSYSERR_INVALHANDLE` when
/// it is not one).
fn on_stream(f: u64, h: u64) -> u32 {
    if !is_stream(h) {
        return MMSYSERR_INVALHANDLE;
    }
    worker::run(f, h).map_or(MMSYSERR_INVALHANDLE, |r| r as u32)
}

/// Check `s` and run `f` on it under the lock.
fn checked(s: u64, f: impl FnOnce(&mut Stream) -> u32) -> u32 {
    with(|st| {
        let Some(o) = st.stream(s) else { return MMSYSERR_INVALHANDLE };
        if o.lost { MMSYSERR_NODRIVER } else { f(o) }
    })
}

extern "system" fn cmd_pause(s: Ptr) -> u64 {
    let s = nt_types::wide(s);
    u64::from(checked(s, |o| {
        if !o.paused {
            call1(nt_types::wide(field!(ac(o.client), IAudioClientVtbl.stop).read()), o.client);
            o.paused = true;
        }
        MMSYSERR_NOERROR
    }))
}

extern "system" fn cmd_restart(s: Ptr) -> u64 {
    let s = nt_types::wide(s);
    u64::from(checked(s, |o| {
        if o.paused {
            call1(nt_types::wide(field!(ac(o.client), IAudioClientVtbl.start).read()), o.client);
            o.paused = false;
        }
        MMSYSERR_NOERROR
    }))
}

/// Reset (worker): every queued header returned in order before it ends
/// (D514 item 4).
extern "system" fn cmd_reset(s: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let mut chain = 0u64;
    let r = checked(s, |o| {
        call1(nt_types::wide(field!(ac(o.client), IAudioClientVtbl.stop).read()), o.client);
        call1(nt_types::wide(field!(ac(o.client), IAudioClientVtbl.reset).read()), o.client);
        chain = o.queue.detach();
        o.returning = chain != 0;
        o.paused = false;
        call1(nt_types::wide(field!(ac(o.client), IAudioClientVtbl.start).read()), o.client);
        MMSYSERR_NOERROR
    });
    if chain != 0 {
        give_back_chain(s, chain);
    }
    u64::from(r)
}

pub fn pause(h: u64) -> u32 {
    on_stream(f!(cmd_pause), h)
}

pub fn restart(h: u64) -> u32 {
    on_stream(f!(cmd_restart), h)
}

pub fn reset(h: u64) -> u32 {
    on_stream(f!(cmd_reset), h)
}

/// `waveOutBreakLoop(hwo)` (D514 item 3).
pub fn break_loop(h: u64) -> u32 {
    checked(h, |o| {
        o.queue.break_loop();
        MMSYSERR_NOERROR
    })
}

// ------------------------------------------------------------ position

#[repr(C)]
struct PositionArgs {
    stream: u64,
    frames: u64,
    block: u32,
    result: u32,
}

extern "system" fn cmd_position(a: Ptr) -> u64 {
    let a = nt_types::wide(a);
    ptr::lent(a, position_of)
}

fn position_of(a: &mut PositionArgs) -> u64 {
    let s = a.stream;
    let mut frames = 0u64;
    let mut block = 0u32;
    a.result = checked(s, |o| {
        if let Ok(p) = padding(o) {
            advance(o, p);
        }
        frames = o.queue.played();
        block = o.format.block_align();
        MMSYSERR_NOERROR
    });
    a.frames = frames;
    a.block = block;
    0
}

/// `waveOutGetPosition(hwo, pmmt, cbmmt)` (D514 item 5).
pub fn position(h: u64, mmt: u64, size: u32) -> u32 {
    if !is_stream(h) {
        return MMSYSERR_INVALHANDLE;
    }
    if let Some(r) = w::position_check(mmt == 0, size) {
        return r;
    }
    let mut a = PositionArgs { stream: h, frames: 0, block: 0, result: MMSYSERR_INVALHANDLE };
    if worker::run(f!(cmd_position), ptr::addr_of(&mut a)).is_none() {
        return MMSYSERR_INVALHANDLE;
    }
    if a.result != MMSYSERR_NOERROR {
        return a.result;
    }
    // `wType` and the union's first DWORD, each on its own: the union's
    // last 4 bytes stay as they were.
    let p = GuestPtr::<MmTime>::new(mmt);
    let (t, v) = w::position(field!(p, MmTime.kind).read(), a.frames, a.block);
    field!(p, MmTime.kind).write(t);
    field!(p, MmTime.value).write(v);
    MMSYSERR_NOERROR
}

// ------------------------------------------------------------ volume (D513 item 7)

/// The session's volume word through stream `o`'s services.
fn session_volume(o: &Stream) -> u32 {
    if o.simple == 0 || o.channel == 0 {
        return w::FULL_VOLUME;
    }
    let mut master = 1.0f32;
    call2(
        nt_types::wide(field!(sv(o.simple), ISimpleAudioVolumeVtbl.get_master_volume).read()),
        o.simple,
        ptr::addr_of(&mut master),
    );
    let mut n = 0u32;
    call2(
        nt_types::wide(field!(cv(o.channel), IChannelAudioVolumeVtbl.get_channel_count).read()),
        o.channel,
        ptr::addr_of(&mut n),
    );
    let n = (n as usize).min(MAX_CHANNELS);
    let mut levels = [1.0f32; MAX_CHANNELS];
    if n > 0 {
        call3(
            nt_types::wide(field!(cv(o.channel), IChannelAudioVolumeVtbl.get_all_volumes).read()),
            o.channel,
            n as u64,
            levels.as_mut_ptr() as u64,
        );
    }
    w::volume_word(master, levels[0], (n > 1).then_some(levels[1]))
}

/// Set the session's volumes through stream `o`'s services.
fn set_session_volume(o: &Stream, word: u32) {
    if o.simple == 0 || o.channel == 0 {
        return;
    }
    let mut n = 0u32;
    call2(
        nt_types::wide(field!(cv(o.channel), IChannelAudioVolumeVtbl.get_channel_count).read()),
        o.channel,
        ptr::addr_of(&mut n),
    );
    let n = (n as usize).min(MAX_CHANNELS);
    let (master, l, r) = w::session_levels(word, n as u32);
    ptr::GuestFn::<ptr::SetMasterVolume>::new(nt_types::wide(
        field!(sv(o.simple), ISimpleAudioVolumeVtbl.set_master_volume).read(),
    ))
    .call((nt_types::narrow(o.simple), master, 0));
    if n > 0 {
        let mut levels = [1.0f32; MAX_CHANNELS];
        call3(
            nt_types::wide(field!(cv(o.channel), IChannelAudioVolumeVtbl.get_all_volumes).read()),
            o.channel,
            n as u64,
            levels.as_mut_ptr() as u64,
        );
        levels[0] = l;
        if n > 1 {
            levels[1] = r;
        }
        call4(
            nt_types::wide(field!(cv(o.channel), IChannelAudioVolumeVtbl.set_all_volumes).read()),
            o.channel,
            n as u64,
            levels.as_ptr() as u64,
            0,
        );
    }
}

#[repr(C)]
struct VolumeArgs {
    /// A stream, or 0 with `device` set.
    stream: u64,
    /// `MAPPER` or a device index.
    device: u32,
    set: u32,
    word: u32,
    result: u32,
}

/// Does stream `o` play to device `d` (the mapper: the following streams
/// and the default's)?
fn plays_to(o: &Stream, d: u32, default: i32) -> bool {
    match o.target {
        Target::Following => d == MAPPER || d as i32 == default,
        Target::Device(i) => i == d || (d == MAPPER && i as i32 == default),
    }
}

extern "system" fn cmd_volume(a: Ptr) -> u64 {
    let a = nt_types::wide(a);
    ptr::lent(a, volume_of)
}

fn volume_of(a: &mut VolumeArgs) -> u64 {
    let set = a.set != 0;
    let word = a.word;
    let (stream_h, device) = (a.stream, a.device);
    let mut out = 0u32;
    a.result = with(|st| {
        if stream_h != 0 {
            let Some(o) = st.stream(stream_h) else { return MMSYSERR_INVALHANDLE };
            if o.lost {
                return MMSYSERR_NODRIVER;
            }
            if set {
                set_session_volume(o, word);
            } else {
                out = session_volume(o);
            }
            return MMSYSERR_NOERROR;
        }
        let slot = if device == MAPPER { None } else { Some(device as usize) };
        let default = st.default;
        let mut first = None;
        for o in st.streams.iter().flatten() {
            if !o.lost && plays_to(o, device, default) {
                if set {
                    set_session_volume(o, word);
                } else if first.is_none() {
                    first = Some(session_volume(o));
                }
            }
        }
        match (set, slot) {
            (true, None) => st.mapper_volume = word,
            (true, Some(i)) => {
                if let Some(v) = st.volume.get_mut(i) {
                    *v = word;
                }
            }
            (false, None) => out = first.unwrap_or(st.mapper_volume),
            (false, Some(i)) => out = first.unwrap_or(st.volume.get(i).copied().unwrap_or(w::FULL_VOLUME)),
        }
        MMSYSERR_NOERROR
    });
    a.word = out;
    0
}

/// `waveOutGetVolume` (`set` false, `value` the out pointer) and
/// `waveOutSetVolume` (`value` the word): a stream or a device ID.
pub fn volume(h: u64, set: bool, value: u64) -> u32 {
    let mut a = VolumeArgs { stream: 0, device: 0, set: u32::from(set), word: value as u32, result: 0 };
    if is_stream(h) {
        a.stream = h;
    } else {
        match device(h) {
            Err(e) => return e,
            Ok(Device::Mapper) => a.device = MAPPER,
            Ok(Device::Index(i)) => a.device = i,
        }
    }
    if !set && value == 0 {
        return MMSYSERR_INVALPARAM;
    }
    if worker::run(f!(cmd_volume), ptr::addr_of(&mut a)).is_none() {
        return MMSYSERR_NODRIVER;
    }
    if a.result == MMSYSERR_NOERROR && !set {
        write_u32(value, a.word);
    }
    a.result
}

// ------------------------------------------------------------ pitch, rate, ID (D513 item 8)

/// `waveOutGetPitch` and `waveOutSetPitch`: not supported.
pub fn pitch(h: u64) -> u32 {
    if is_stream(h) { MMSYSERR_NOTSUPPORTED } else { MMSYSERR_INVALHANDLE }
}

/// `waveOutGetPlaybackRate(hwo, pdwRate)`.
pub fn get_rate(h: u64, out: u64) -> u32 {
    let r = with(|st| st.stream(h).map(|o| o.rate));
    match r {
        None => MMSYSERR_INVALHANDLE,
        Some(_) if out == 0 => MMSYSERR_INVALPARAM,
        Some(v) => {
            write_u32(out, v);
            MMSYSERR_NOERROR
        }
    }
}

/// `waveOutSetPlaybackRate(hwo, dwRate)`: kept, never applied.
pub fn set_rate(h: u64, rate: u32) -> u32 {
    let r = checked(h, |o| {
        o.rate = rate;
        MMSYSERR_NOERROR
    });
    if r == MMSYSERR_NOERROR && rate != w::RATE_ONE {
        base::once(
            256,
            &[b"restriction winmm-playback-rate absent: waveOutSetPlaybackRate accepted a rate it does not apply (D513)"],
        );
    }
    r
}

/// `waveOutGetID(hwo, puDeviceID)`.
pub fn get_id(h: u64, out: u64) -> u32 {
    let Some(id) = with(|st| st.stream(h).map(|o| o.id)) else { return MMSYSERR_INVALHANDLE };
    if out == 0 {
        return MMSYSERR_INVALPARAM;
    }
    write_u32(out, id);
    MMSYSERR_NOERROR
}

// ------------------------------------------------------------ waveOutMessage (D513 item 6)

/// Copy `units` and a NUL to `out`, one unit at a time.
fn put_string(out: u64, units: &[u16]) {
    let dst = GuestSlice::new(GuestPtr::<u16>::new(out), units.len() + 1);
    for (i, &c) in units.iter().chain(core::iter::once(&0)).enumerate() {
        dst.set(i, c);
    }
}

/// `waveOutMessage(hwo, uMsg, dw1, dw2)`.
pub fn message(h: u64, msg: u32, dw1: u64, dw2: u64) -> u32 {
    if is_stream(h) {
        return MMSYSERR_NOTSUPPORTED;
    }
    let d = match device(h) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let mapper = d == Device::Mapper;
    let (id, default) = with(|st| {
        let id = match d {
            Device::Index(i) => st.devices.get(i as usize).copied().unwrap_or(Endpoint::empty()),
            Device::Mapper => Endpoint::empty(),
        };
        (id, st.default)
    });
    let mut path = [0u16; w::PATH_UNITS];
    let text = |t: Text, path: &mut [u16; w::PATH_UNITS]| -> usize {
        match (t, mapper) {
            (_, true) => 0,
            (Text::FunctionInstance, false) => {
                let n = id.id().len();
                path[..n].copy_from_slice(id.id());
                n
            }
            (Text::DeviceInterface, false) => w::interface_path(id.id(), path),
        }
    };
    match w::message(msg, mapper) {
        Message::Answer(c) => c,
        Message::Preferred => {
            if dw1 == 0 {
                return MMSYSERR_INVALPARAM;
            }
            write_u32(dw1, default as u32);
            if dw2 != 0 {
                write_u32(dw2, 0);
            }
            MMSYSERR_NOERROR
        }
        Message::Size(t) => {
            let n = text(t, &mut path);
            match w::string_answer(false, dw1 == 0, n, 0) {
                Ok(bytes) => {
                    write_u32(dw1, bytes);
                    MMSYSERR_NOERROR
                }
                Err(e) => e,
            }
        }
        Message::Copy(t) => {
            let n = text(t, &mut path);
            match w::string_answer(true, dw1 == 0, n, dw2) {
                Ok(_) => {
                    put_string(dw1, &path[..n]);
                    MMSYSERR_NOERROR
                }
                Err(e) => e,
            }
        }
    }
}

/// `waveOutGetErrorTextW` (`wide`) and `waveOutGetErrorTextA`.
pub fn error_text(code: u32, buffer: u64, size: u32, wide: bool) -> u32 {
    mme::error_text(Family::Wave, code, buffer, size, wide)
}
