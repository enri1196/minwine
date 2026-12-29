//! The 23 waveOut functions with devices (D513, D514): the active render
//! endpoints of our mmdevapi.dll, streams as its IAudioClients, the
//! program's `WAVEHDR`s queued and fed on the worker thread
//! ([`crate::worker`]), and the callbacks. With no device every answer is
//! still D510's (an ID past the count, a handle that is not a stream, a
//! header the checks refuse). The decisions are `crates/winmm`'s (`mme`,
//! `wave`).
//!
//! The state (the device list and the open streams) is one static under one
//! SRW lock ([`STATE`]); each stream is a box of its own, owned by the
//! state, whose address is its handle. COM calls are made on the worker,
//! under the lock; program callbacks never run under it.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use alloc::boxed::Box;
use guest_common::com::{
    Guid, IAudioClient, IAudioRenderClient, IChannelAudioVolume, ISimpleAudioVolume, given, guid_at,
};
use guest_common::field;
use guest_common::hwnd::Hwnd;
use mm::code::{
    MMSYSERR_BADDEVICEID, MMSYSERR_INVALHANDLE, MMSYSERR_INVALPARAM, MMSYSERR_NODRIVER, MMSYSERR_NOERROR,
    MMSYSERR_NOMEM, MMSYSERR_NOTSUPPORTED, WAVERR_BADFORMAT, WAVERR_STILLPLAYING, WAVERR_UNPREPARED,
};
use mm::mme::{self as m, Device, WAVEHDR_SIZE};
use mm::text::Family;
use mm::wave::{self as w, Callback, Delivery, Format, Headers, Message, Queue, Refusal, Sink, Target, Text};
use nt_types::abi::{MmTime, WaveFormatEx, WaveHdr};
use wasapi::guid as g;
use wasapi::hr;

use crate::com::{self, Endpoint, ID_UNITS};
use crate::handle::HWaveOut;
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::ptr::{self, GuestFn, GuestPtr};
use crate::strings::{self, Str};
use crate::{Handle, base, mme, worker};

const MAX_DEVICES: usize = 32;
const MAX_STREAMS: usize = 64;

const AUDCLNT_SHAREMODE_SHARED: u32 = 0;
/// The client's buffer: 100 ms (D514 item 2).
const BUFFER_HNS: i64 = 1_000_000;
/// `AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`
/// (D501 item 1).
const STREAM_FLAGS: u32 = 0x0004_0000 | 0x8000_0000 | 0x0800_0000;

const MAX_CHANNELS: usize = 32;

/// `waveOutProc`: the stream, the message, its `dwInstance`, and for
/// `WOM_DONE` the header.
type WaveOutProc = extern "system" fn(stream: HWaveOut, msg: u32, instance: Ptr, param1: Ptr, param2: Ptr);
type PostMessage = extern "system" fn(window: Hwnd, msg: u32, wparam: Ptr, lparam: Ptr) -> u32;
type PostThreadMessage = extern "system" fn(thread: u32, msg: u32, wparam: Ptr, lparam: Ptr) -> u32;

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
    const fn new() -> State {
        State {
            count: 0,
            devices: [Endpoint::empty(); MAX_DEVICES],
            default: -1,
            volume: [w::FULL_VOLUME; MAX_DEVICES],
            mapper_volume: w::FULL_VOLUME,
            streams: [const { None }; MAX_STREAMS],
        }
    }

    /// The open stream whose handle is `h`.
    fn stream(&self, h: HWaveOut) -> Option<&Stream> {
        self.streams.iter().flatten().map(|b| &**b).find(|o| o.handle() == h)
    }

    /// [`stream`](Self::stream), to change it.
    fn stream_mut(&mut self, h: HWaveOut) -> Option<&mut Stream> {
        self.streams.iter_mut().flatten().map(|b| &mut **b).find(|o| o.handle() == h)
    }

    /// The open stream whose handle is `h`, unless its endpoint went.
    fn playing(&mut self, h: HWaveOut) -> Result<&mut Stream, u32> {
        let o = self.stream_mut(h).ok_or(MMSYSERR_INVALHANDLE)?;
        if o.lost { Err(MMSYSERR_NODRIVER) } else { Ok(o) }
    }

    /// Unregister the stream whose handle is `h`; its owner.
    fn take(&mut self, h: HWaveOut) -> Option<Box<Stream, ProcessHeap>> {
        self.streams.iter_mut().find(|b| b.as_deref().is_some_and(|o| o.handle() == h))?.take()
    }

    /// The volume set for `target` before a stream to it was open.
    fn kept_volume(&self, target: Target) -> u32 {
        match target {
            Target::Following => self.mapper_volume,
            Target::Device(i) => self.volume.get(i as usize).copied().unwrap_or(w::FULL_VOLUME),
        }
    }
}

/// One stream (D514).
struct Stream {
    target: Target,
    /// The open's `uDeviceID`, for `waveOutGetID`.
    id: u32,
    callback: Callback,
    /// The program's `dwInstance`, for its callback.
    instance: Ptr,
    format: Format,
    /// The client and its services, each NULL until the open makes it.
    client: GuestPtr<IAudioClient>,
    render: GuestPtr<IAudioRenderClient>,
    simple: GuestPtr<ISimpleAudioVolume>,
    channel: GuestPtr<IChannelAudioVolume>,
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

impl Stream {
    /// The stream's handle: its block's address.
    fn handle(&self) -> HWaveOut {
        HWaveOut::from_wide(core::ptr::from_ref(self) as u64)
    }
}

static STATE: RwLock<State> = RwLock::new(State::new());
/// user32's `PostMessageW` and `PostThreadMessageW` (0 until a window or
/// thread callback is opened, D500 item 7).
static POST_MESSAGE: AtomicU64 = AtomicU64::new(0);
static POST_THREAD_MESSAGE: AtomicU64 = AtomicU64::new(0);

/// Is any stream open (the worker's wait)?
pub fn any_stream() -> bool {
    STATE.read().streams.iter().any(Option::is_some)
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

/// The client's buffer.
struct Buffer(GuestPtr<u8>);

impl Sink for Buffer {
    fn copy(&mut self, at: u32, h: u64, from: u32, n: u32) {
        let data = nt_types::wide(field!(hdr(h), WaveHdr.data).read());
        let dst = self.0.add(at as usize).addr();
        if data == 0 {
            ptr::fill(dst, u64::from(n), 0);
        } else {
            ptr::copy(dst, data + u64::from(from), u64::from(n));
        }
    }
}

// ------------------------------------------------------------ callbacks

/// Deliver `msg` of stream `hwo` (`hdr` for `WOM_DONE`), outside the lock.
fn deliver(cb: Callback, msg: u32, hwo: HWaveOut, instance: Ptr, hdr: GuestPtr<WaveHdr>) {
    let n = nt_types::narrow;
    match cb.delivery(msg, hwo.wide(), nt_types::wide(instance), hdr.addr()) {
        Delivery::Nothing => {}
        Delivery::Call { proc, args: [hwo, msg, instance, param1, param2] } => {
            let hwo = HWaveOut::from_wide(hwo);
            GuestFn::<WaveOutProc>::new(proc).call((hwo, msg as u32, n(instance), n(param1), n(param2)));
        }
        Delivery::Post { hwnd, msg, wparam, lparam } => {
            if let Some(post) = base::found::<PostMessage>(&POST_MESSAGE) {
                post.call((Hwnd::from_wide(hwnd), msg, n(wparam), n(lparam)));
            }
        }
        Delivery::PostThread { tid, msg, wparam, lparam } => {
            if let Some(post) = base::found::<PostThreadMessage>(&POST_THREAD_MESSAGE) {
                post.call((tid, msg, n(wparam), n(lparam)));
            }
        }
        Delivery::Set(event) => {
            k::SetEvent(Handle::from_wide(event));
        }
    }
}

/// user32's posting functions, found once (D500 item 7).
fn load_user32() {
    if POST_MESSAGE.load(Ordering::Acquire) == 0 {
        POST_MESSAGE.store(base::proc("user32.dll", c"PostMessageW"), Ordering::Release);
        POST_THREAD_MESSAGE.store(base::proc("user32.dll", c"PostThreadMessageW"), Ordering::Release);
    }
}

/// Return the headers of a detached chain one at a time, each marked done
/// under the lock and its `WOM_DONE` delivered outside it, in order.
fn give_back_chain(s: HWaveOut, mut hdr: GuestPtr<WaveHdr>) {
    while !hdr.is_null() {
        let (next, cb, instance) = {
            let state = STATE.write();
            let next = w::give_back(&mut Mem, hdr.addr());
            // Still open: a close waits until `returning` is cleared.
            let (cb, instance) = state.stream(s).map_or((Callback::Null, 0), |o| (o.callback, o.instance));
            (GuestPtr::new(next), cb, instance)
        };
        deliver(cb, w::WOM_DONE, s, instance, hdr);
        hdr = next;
    }
    let mut state = STATE.write();
    if let Some(o) = state.stream_mut(s) {
        o.returning = false;
    }
}

// ------------------------------------------------------------ the devices

/// Read the device list again (worker); how many.
fn refresh() -> u32 {
    let mut list = [Endpoint::empty(); MAX_DEVICES];
    let n = com::endpoints(&mut list);
    let mut def = [0u16; ID_UNITS];
    let has = com::default_id(&mut def);
    let mut state = STATE.write();
    state.devices = list;
    state.count = n as u32;
    state.default = -1;
    if has {
        let d = Endpoint { id: def, name: [0; com::NAME_UNITS] };
        if let Some(i) = list[..n].iter().position(|e| e.id() == d.id()) {
            state.default = i as i32;
        }
    }
    n as u32
}

/// The wave output devices: the active render endpoints, read now (D513
/// item 1); 0 when the worker or COM cannot run (r1 `wave-numdevs 0` is
/// Windows' answer without a device).
pub fn count() -> u32 {
    worker::run(refresh).unwrap_or(0)
}

/// Is `h` an open stream?
fn is_stream(h: HWaveOut) -> bool {
    STATE.read().stream(h).is_some()
}

/// The device whose number a function got in place of a stream, among the
/// devices now.
fn device(h: HWaveOut) -> Result<Device, u32> {
    m::device(h.wide(), count())
}

// ------------------------------------------------------------ capabilities

/// `waveOutGetDevCapsA`/`W(uDeviceID, pwoc, cbwoc)`: a size of 0, then NULL,
/// then the device or a stream's (D510 item 1, D513 item 3). `caps` is a
/// `WAVEOUTCAPSW` when `wide`, else a `WAVEOUTCAPSA`.
pub fn dev_caps(id: HWaveOut, caps: GuestPtr<u8>, size: u32, wide: bool) -> u32 {
    if let Some(r) = m::caps_check(caps.is_null(), size) {
        return r;
    }
    let target = STATE.read().stream(id).map(|o| o.target);
    let target = match target {
        Some(Target::Following) => Device::Mapper,
        Some(Target::Device(i)) => Device::Index(i),
        None => match device(id) {
            Ok(d) => d,
            Err(e) => return e,
        },
    };
    let (rec, n) = match target {
        Device::Mapper => w::caps(&[], true, wide),
        Device::Index(i) => {
            let state = STATE.read();
            let name = state.devices.get(i as usize).copied().unwrap_or(Endpoint::empty());
            w::caps(name.name(), false, wide)
        }
    };
    // The program's size bounds the copy-out (r4 `caps-size-4-copies-4`).
    let n = n.min(size as usize);
    ptr::write_bytes(caps, &rec[..n]);
    MMSYSERR_NOERROR
}

// ------------------------------------------------------------ open and close

/// The program's format, as many bytes as its tag needs (a
/// PCMWAVEFORMAT is 16 bytes and has no `cbSize`, D513 item 4): copied in
/// as the PCMWAVEFORMAT, then `cbSize` for another tag, then what follows
/// the WAVEFORMATEX.
fn read_format(format: GuestPtr<WaveFormatEx>) -> ([u8; 40], usize) {
    const PCM: usize = offset_of!(WaveFormatEx, cb_size);
    const EX: usize = size_of::<WaveFormatEx>();
    let mut b = [0u8; 40];
    let at = format.cast::<u8>();
    ptr::read_bytes_into(at, &mut b[..PCM]);
    let tag = u16::from_le_bytes([b[0], b[1]]);
    let mut n = PCM;
    if tag != w::WAVE_FORMAT_PCM {
        let cb = field!(format, WaveFormatEx.cb_size).read();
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
/// (D513 item 5). `callback` is a window, a thread's ID, a function or an
/// event, as `flags` says.
pub fn open(
    out: GuestPtr<HWaveOut>,
    id: u32,
    format: GuestPtr<WaveFormatEx>,
    callback: u64,
    instance: Ptr,
    flags: u32,
) -> u32 {
    if let Some(r) = m::wave_open_check(out.is_null(), format.is_null(), flags) {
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
    if !query && w::needs_window_test(flags, callback) && !mme::is_window(Hwnd::from_wide(callback)) {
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
    let callback = Callback::parse(flags, callback);
    if matches!(callback, Callback::Window(_) | Callback::Thread(_)) {
        load_user32();
    }
    let stream = Stream {
        target,
        id,
        callback,
        instance,
        format: fmt,
        client: GuestPtr::null(),
        render: GuestPtr::null(),
        simple: GuestPtr::null(),
        channel: GuestPtr::null(),
        capacity: 0,
        paused: false,
        lost: false,
        returning: false,
        moved_at: 0,
        rate: w::RATE_ONE,
        queue: Queue::new(),
    };
    let Ok(stream) = guest_common::try_box!(stream, ProcessHeap::new()) else {
        mme::null_out(out);
        return MMSYSERR_NOMEM;
    };
    let s = match worker::run(move || open_stream(stream)).unwrap_or(Err(MMSYSERR_NODRIVER)) {
        Ok(s) => s,
        Err(e) => {
            mme::null_out(out);
            return e;
        }
    };
    // The program's handle until `waveOutClose`.
    out.write(s);
    // On the caller's thread, inside waveOutOpen (r4 `cb-function-trace
    // open:inst:0:0:caller:in-open`).
    deliver(callback, w::WOM_OPEN, s, instance, GuestPtr::null());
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

/// The `T` that `client` serves for `iid`, or NULL.
fn service_of<T>(client: GuestPtr<IAudioClient>, iid: &'static Guid) -> GuestPtr<T> {
    let mut service = GuestPtr::<T>::null();
    client.get_service(guid_at(iid), GuestPtr::of(&mut service).cast());
    service
}

/// Start `client` with `format` and the worker's event: how many frames its
/// buffer holds, and where they are written.
fn initialize(client: GuestPtr<IAudioClient>, format: &Format) -> Result<(u32, GuestPtr<IAudioRenderClient>), u32> {
    let check = |h: u32| if h == hr::S_OK { Ok(()) } else { Err(h) };
    let (mut format, _) = format.bytes();
    let format = GuestPtr::of(&mut format).cast();
    check(client.initialize(AUDCLNT_SHAREMODE_SHARED, STREAM_FLAGS, BUFFER_HNS, 0, format, GuestPtr::null()))?;
    let mut capacity = 0u32;
    check(client.get_buffer_size(GuestPtr::of(&mut capacity)))?;
    check(client.set_event_handle(worker::wake_event()))?;
    let render = given(hr::S_OK, service_of(client, &g::IID_IAUDIORENDERCLIENT))?;
    Ok((capacity, render))
}

/// Make the client of `stream` and register the stream, whose handle this
/// gives (worker).
fn open_stream(mut stream: Box<Stream, ProcessHeap>) -> Result<HWaveOut, u32> {
    let client = match stream.target {
        Target::Following => com::activate_following(),
        Target::Device(i) => {
            let id = {
                let state = STATE.read();
                (i < state.count).then(|| state.devices[i as usize].id)
            };
            com::activate_fixed(id.ok_or(MMSYSERR_BADDEVICEID)?)
        }
    };
    let client = client.map_err(open_code)?;
    let (capacity, render) = initialize(client, &stream.format).map_err(|h| {
        client.release();
        open_code(h)
    })?;
    stream.client = client;
    stream.render = render;
    stream.simple = service_of(client, &g::IID_ISIMPLEAUDIOVOLUME);
    stream.channel = service_of(client, &g::IID_ICHANNELAUDIOVOLUME);
    stream.capacity = capacity;
    client.start();
    let mut state = STATE.write();
    let Some(slot) = state.streams.iter().position(Option::is_none) else {
        drop(state);
        base::once(128, &[b"winmm: 64 waveOut streams are open; waveOutOpen refused (D513)"]);
        stream.release_client();
        return Err(MMSYSERR_NOMEM);
    };
    // The volume set before the open.
    let volume = state.kept_volume(stream.target);
    if volume != w::FULL_VOLUME {
        stream.set_session_volume(volume);
    }
    let s = stream.handle();
    state.streams[slot] = Some(stream);
    Ok(s)
}

impl Stream {
    /// Stop the client and let go of it and its services.
    fn release_client(&mut self) {
        if !self.client.is_null() {
            self.client.stop();
        }
        self.render.release();
        self.simple.release();
        self.channel.release();
        self.client.release();
        self.client = GuestPtr::null();
        self.render = GuestPtr::null();
        self.simple = GuestPtr::null();
        self.channel = GuestPtr::null();
    }
}

/// What the client consumed last still has to leave the service's resampler and
/// device buffer (D468, D473): a close lets it play (D514 item 4).
const DRAIN: u64 = 60 * mm::time::TICKS_PER_MS;

/// Close the stream (worker): `WAVERR_STILLPLAYING` with a queued header.
fn close_stream(s: HWaveOut) -> Result<(), u32> {
    let wait = {
        let state = STATE.read();
        match state.stream(s) {
            Some(o) if !(o.paused || o.lost || o.moved_at == 0 || o.queue.queued()) => {
                (o.moved_at + DRAIN).saturating_sub(base::now())
            }
            _ => 0,
        }
    };
    if wait > 0 {
        k::Sleep(wait.div_ceil(mm::time::TICKS_PER_MS) as u32);
    }
    let closed = {
        let mut state = STATE.write();
        let o = state.stream(s).ok_or(MMSYSERR_INVALHANDLE)?;
        if o.queue.queued() || o.returning {
            return Err(WAVERR_STILLPLAYING);
        }
        let mut closed = state.take(s);
        if let Some(o) = closed.as_deref_mut() {
            o.release_client();
        }
        closed
    };
    // Unregistered above: the handle's block is this call's to free.
    drop(closed);
    Ok(())
}

/// `waveOutClose(hwo)`: `WOM_CLOSE` on the caller's thread before it
/// returns (r4 `close:inst:0:0:caller |close-returned`).
pub fn close(h: HWaveOut) -> u32 {
    let callback = STATE.read().stream(h).map(|o| (o.callback, o.instance));
    let Some((cb, instance)) = callback else { return MMSYSERR_INVALHANDLE };
    let r = worker::run(|| close_stream(h)).unwrap_or(Err(MMSYSERR_INVALHANDLE));
    if r.is_ok() {
        deliver(cb, w::WOM_CLOSE, h, instance, GuestPtr::null());
    }
    mme::code(r)
}

// ------------------------------------------------------------ headers

/// A header pointer and size the calls accept (48 bytes or more).
fn header_ok(hdr: GuestPtr<WaveHdr>, size: u32) -> bool {
    !hdr.is_null() && size >= WAVEHDR_SIZE
}

/// Give a header the flags that `next` makes of its own.
fn change_flags(hdr: GuestPtr<WaveHdr>, next: fn(u32) -> Result<u32, u32>) -> Result<(), u32> {
    let flags = field!(hdr, WaveHdr.flags);
    flags.write(next(flags.read())?);
    Ok(())
}

/// `waveOutPrepareHeader(hwo, pwh, cbwh)`: the handle, then the header
/// (D514 item 1).
pub fn prepare(h: HWaveOut, hdr: GuestPtr<WaveHdr>, size: u32) -> u32 {
    if !is_stream(h) {
        return MMSYSERR_INVALHANDLE;
    }
    if !header_ok(hdr, size) {
        return MMSYSERR_INVALPARAM;
    }
    // The headers' flags change under the state's lock.
    let _state = STATE.write();
    mme::code(change_flags(hdr, w::prepare))
}

/// `waveOutUnprepareHeader(hwo, pwh, cbwh)`: the header, then the handle
/// (D510 item 1, D514 item 1).
pub fn unprepare(h: HWaveOut, hdr: GuestPtr<WaveHdr>, size: u32) -> u32 {
    if !header_ok(hdr, size) {
        return MMSYSERR_INVALPARAM;
    }
    if let Some(r) = w::unprepare_first(field!(hdr, WaveHdr.flags).read()) {
        return r;
    }
    let state = STATE.write();
    if state.stream(h).is_none() {
        return MMSYSERR_INVALHANDLE;
    }
    mme::code(change_flags(hdr, w::unprepare))
}

/// Queue a header on stream `h`.
fn enqueue(h: HWaveOut, hdr: GuestPtr<WaveHdr>) -> Result<(), u32> {
    let mut state = STATE.write();
    let o = state.playing(h)?;
    change_flags(hdr, w::write)?;
    o.queue.push(&mut Mem, hdr.addr());
    Ok(())
}

/// `waveOutWrite(hwo, pwh, cbwh)`: the header first (r1
/// `wave-handle-*-write 34`), then the handle; the worker feeds it.
pub fn write(h: HWaveOut, hdr: GuestPtr<WaveHdr>, size: u32) -> u32 {
    let flags = field!(hdr, WaveHdr.flags);
    if let Some(r) = m::send_check(mme::header(hdr, size, WAVEHDR_SIZE, flags), WAVERR_UNPREPARED) {
        return r;
    }
    let r = enqueue(h, hdr);
    if r.is_ok() {
        worker::poke();
    }
    mme::code(r)
}

// ------------------------------------------------------------ the feed (worker)

impl Stream {
    /// The client's padding; `Err` with the HRESULT.
    fn padding(&self) -> Result<u32, u32> {
        let mut frames = 0u32;
        let h = self.client.get_current_padding(GuestPtr::of(&mut frames));
        if h == hr::S_OK { Ok(frames) } else { Err(h) }
    }

    /// The played position from the padding, and when it last moved.
    fn advance(&mut self, padding: u32) {
        let before = self.queue.played();
        if self.queue.update(padding) > before {
            self.moved_at = base::now();
        }
    }
}

/// Refill stream `s` and update its played position; a detached chain
/// when its fixed device went (D513 item 9), else NULL.
fn feed(s: HWaveOut) -> GuestPtr<WaveHdr> {
    let mut state = STATE.write();
    let Some(o) = state.stream_mut(s) else { return GuestPtr::null() };
    if o.lost || o.client.is_null() {
        return GuestPtr::null();
    }
    let padding = match o.padding() {
        Ok(p) => p,
        Err(hr::AUDCLNT_E_DEVICE_INVALIDATED) => {
            o.lost = true;
            o.returning = true;
            return GuestPtr::new(o.queue.detach());
        }
        Err(_) => return GuestPtr::null(),
    };
    o.advance(padding);
    let room = o.capacity.saturating_sub(padding);
    if room > 0 && o.queue.has_data() {
        let mut data = GuestPtr::<u8>::null();
        if o.render.get_buffer(room, GuestPtr::of(&mut data)) == hr::S_OK && !data.is_null() {
            let frames = o.queue.fill(&mut Mem, &mut Buffer(data), room, o.format.block_align());
            o.render.release_buffer(frames, 0);
        }
    }
    GuestPtr::null()
}

/// The next played header of stream `s`, in `slot`, and whom to tell.
fn next_done(slot: usize, s: HWaveOut) -> Option<(GuestPtr<WaveHdr>, Callback, Ptr)> {
    let mut state = STATE.write();
    let o = state.streams[slot].as_deref_mut().filter(|o| o.handle() == s)?;
    let hdr = o.queue.pop_done(&mut Mem)?;
    Some((GuestPtr::new(hdr), o.callback, o.instance))
}

/// Every stream: refill, then return the played headers one at a time
/// (worker).
pub fn service() {
    for slot in 0..MAX_STREAMS {
        let s = STATE.read().streams[slot].as_deref().map(Stream::handle);
        let Some(s) = s else { continue };
        let lost = feed(s);
        if !lost.is_null() {
            give_back_chain(s, lost);
        }
        while let Some((hdr, cb, instance)) = next_done(slot, s) {
            deliver(cb, w::WOM_DONE, s, instance, hdr);
        }
    }
}

// ------------------------------------------------------------ control

/// Do `work` for stream `h` on the worker (`MMSYSERR_INVALHANDLE` when it is
/// not one).
fn on_stream(h: HWaveOut, work: fn(HWaveOut) -> Result<(), u32>) -> u32 {
    if !is_stream(h) {
        return MMSYSERR_INVALHANDLE;
    }
    mme::code(worker::run(|| work(h)).unwrap_or(Err(MMSYSERR_INVALHANDLE)))
}

fn pause_stream(s: HWaveOut) -> Result<(), u32> {
    let mut state = STATE.write();
    let o = state.playing(s)?;
    if !o.paused {
        o.client.stop();
        o.paused = true;
    }
    Ok(())
}

fn restart_stream(s: HWaveOut) -> Result<(), u32> {
    let mut state = STATE.write();
    let o = state.playing(s)?;
    if o.paused {
        o.client.start();
        o.paused = false;
    }
    Ok(())
}

/// Reset (worker): every queued header returned in order before it ends
/// (D514 item 4).
fn reset_stream(s: HWaveOut) -> Result<(), u32> {
    let chain = {
        let mut state = STATE.write();
        let o = state.playing(s)?;
        o.client.stop();
        o.client.reset();
        let chain = GuestPtr::new(o.queue.detach());
        o.returning = !chain.is_null();
        o.paused = false;
        o.client.start();
        chain
    };
    if !chain.is_null() {
        give_back_chain(s, chain);
    }
    Ok(())
}

pub fn pause(h: HWaveOut) -> u32 {
    on_stream(h, pause_stream)
}

pub fn restart(h: HWaveOut) -> u32 {
    on_stream(h, restart_stream)
}

pub fn reset(h: HWaveOut) -> u32 {
    on_stream(h, reset_stream)
}

/// `waveOutBreakLoop(hwo)` (D514 item 3).
pub fn break_loop(h: HWaveOut) -> u32 {
    let mut state = STATE.write();
    mme::code(state.playing(h).map(|o| o.queue.break_loop()))
}

// ------------------------------------------------------------ position

/// The frames stream `s` played, and the bytes in one (worker).
fn played(s: HWaveOut) -> Result<(u64, u32), u32> {
    let mut state = STATE.write();
    let o = state.playing(s)?;
    if let Ok(p) = o.padding() {
        o.advance(p);
    }
    Ok((o.queue.played(), o.format.block_align()))
}

/// `waveOutGetPosition(hwo, pmmt, cbmmt)` (D514 item 5).
pub fn position(h: HWaveOut, mmt: GuestPtr<MmTime>, size: u32) -> u32 {
    if !is_stream(h) {
        return MMSYSERR_INVALHANDLE;
    }
    if let Some(r) = w::position_check(mmt.is_null(), size) {
        return r;
    }
    let (frames, block) = match worker::run(|| played(h)).unwrap_or(Err(MMSYSERR_INVALHANDLE)) {
        Ok(p) => p,
        Err(e) => return e,
    };
    // `wType` and the union's first DWORD, each on its own: the union's
    // last 4 bytes stay as they were.
    let (t, v) = w::position(field!(mmt, MmTime.kind).read(), frames, block);
    field!(mmt, MmTime.kind).write(t);
    field!(mmt, MmTime.value).write(v);
    MMSYSERR_NOERROR
}

// ------------------------------------------------------------ volume (D513 item 7)

impl Stream {
    /// How many channels the session's volume has, at most [`MAX_CHANNELS`].
    fn volume_channels(&self) -> usize {
        let mut n = 0u32;
        self.channel.get_channel_count(GuestPtr::of(&mut n));
        (n as usize).min(MAX_CHANNELS)
    }

    /// The volumes of the session's first `n` channels, 1.0 where it has none.
    fn channel_levels(&self, n: usize) -> [f32; MAX_CHANNELS] {
        let mut levels = [1.0f32; MAX_CHANNELS];
        if n > 0 {
            self.channel.get_all_volumes(n as u32, GuestPtr::of(&mut levels).cast());
        }
        levels
    }

    /// The session's volume word through the stream's services.
    fn session_volume(&self) -> u32 {
        if self.simple.is_null() || self.channel.is_null() {
            return w::FULL_VOLUME;
        }
        let mut master = 1.0f32;
        self.simple.get_master_volume(GuestPtr::of(&mut master));
        let n = self.volume_channels();
        let levels = self.channel_levels(n);
        w::volume_word(master, levels[0], (n > 1).then_some(levels[1]))
    }

    /// Set the session's volumes through the stream's services.
    fn set_session_volume(&self, word: u32) {
        if self.simple.is_null() || self.channel.is_null() {
            return;
        }
        let n = self.volume_channels();
        let (master, left, right) = w::session_levels(word, n as u32);
        self.simple.set_master_volume(master, GuestPtr::null());
        if n > 0 {
            let mut levels = self.channel_levels(n);
            levels[0] = left;
            if n > 1 {
                levels[1] = right;
            }
            self.channel.set_all_volumes(n as u32, GuestPtr::of(&mut levels).cast(), GuestPtr::null());
        }
    }

    /// Does the stream play to device `d` (the mapper: the following streams
    /// and the default's)?
    fn plays_to(&self, d: Device, default: i32) -> bool {
        match (self.target, d) {
            (Target::Following, Device::Mapper) => true,
            (Target::Following, Device::Index(d)) => d as i32 == default,
            (Target::Device(i), Device::Mapper) => i as i32 == default,
            (Target::Device(i), Device::Index(d)) => i == d,
        }
    }
}

/// What a volume is of: a stream, or a device (every stream that plays to
/// it).
#[derive(Clone, Copy)]
enum Player {
    Stream(HWaveOut),
    Device(Device),
}

impl Player {
    /// What `h` names: a stream or a device's number.
    fn named(h: HWaveOut) -> Result<Player, u32> {
        if is_stream(h) { Ok(Player::Stream(h)) } else { device(h).map(Player::Device) }
    }
}

/// The volume word of `player` (worker).
fn read_volume(player: Player) -> Result<u32, u32> {
    let mut state = STATE.write();
    let device = match player {
        Player::Stream(s) => return state.playing(s).map(|o| o.session_volume()),
        Player::Device(d) => d,
    };
    let mut streams = state.streams.iter().flatten();
    match streams.find(|o| !o.lost && o.plays_to(device, state.default)) {
        Some(o) => Ok(o.session_volume()),
        None => Ok(state.kept_volume(match device {
            Device::Mapper => Target::Following,
            Device::Index(i) => Target::Device(i),
        })),
    }
}

/// Give `player` the volume `word` (worker).
fn change_volume(player: Player, word: u32) -> Result<(), u32> {
    let mut state = STATE.write();
    let device = match player {
        Player::Stream(s) => return state.playing(s).map(|o| o.set_session_volume(word)),
        Player::Device(d) => d,
    };
    for o in state.streams.iter().flatten() {
        if !o.lost && o.plays_to(device, state.default) {
            o.set_session_volume(word);
        }
    }
    match device {
        Device::Mapper => state.mapper_volume = word,
        Device::Index(i) => {
            if let Some(v) = state.volume.get_mut(i as usize) {
                *v = word;
            }
        }
    }
    Ok(())
}

/// `waveOutGetVolume(hwo, pdwVolume)`: of a stream or a device's number.
pub fn get_volume(h: HWaveOut, out: GuestPtr<u32>) -> u32 {
    let player = match Player::named(h) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if out.is_null() {
        return MMSYSERR_INVALPARAM;
    }
    match worker::run(|| read_volume(player)).unwrap_or(Err(MMSYSERR_NODRIVER)) {
        Ok(word) => {
            out.write(word);
            MMSYSERR_NOERROR
        }
        Err(e) => e,
    }
}

/// `waveOutSetVolume(hwo, dwVolume)`: of a stream or a device's number.
pub fn set_volume(h: HWaveOut, word: u32) -> u32 {
    let player = match Player::named(h) {
        Ok(p) => p,
        Err(e) => return e,
    };
    mme::code(worker::run(|| change_volume(player, word)).unwrap_or(Err(MMSYSERR_NODRIVER)))
}

// ------------------------------------------------------------ pitch, rate, ID (D513 item 8)

/// `waveOutGetPitch` and `waveOutSetPitch`: not supported.
pub fn pitch(h: HWaveOut) -> u32 {
    if is_stream(h) { MMSYSERR_NOTSUPPORTED } else { MMSYSERR_INVALHANDLE }
}

/// `waveOutGetPlaybackRate(hwo, pdwRate)`.
pub fn get_rate(h: HWaveOut, out: GuestPtr<u32>) -> u32 {
    let rate = STATE.read().stream(h).map(|o| o.rate);
    answer(rate, out)
}

/// `value`, a stream's, to the program's `out`; `None`: not a stream.
fn answer(value: Option<u32>, out: GuestPtr<u32>) -> u32 {
    let Some(value) = value else { return MMSYSERR_INVALHANDLE };
    if out.is_null() {
        return MMSYSERR_INVALPARAM;
    }
    out.write(value);
    MMSYSERR_NOERROR
}

/// `waveOutSetPlaybackRate(hwo, dwRate)`: kept, never applied.
pub fn set_rate(h: HWaveOut, rate: u32) -> u32 {
    let r = {
        let mut state = STATE.write();
        state.playing(h).map(|o| o.rate = rate)
    };
    if r.is_ok() && rate != w::RATE_ONE {
        base::once(
            256,
            &[b"restriction winmm-playback-rate absent: waveOutSetPlaybackRate accepted a rate it does not apply (D513)"],
        );
    }
    mme::code(r)
}

/// `waveOutGetID(hwo, puDeviceID)`.
pub fn get_id(h: HWaveOut, out: GuestPtr<u32>) -> u32 {
    let id = STATE.read().stream(h).map(|o| o.id);
    answer(id, out)
}

// ------------------------------------------------------------ waveOutMessage (D513 item 6)

/// `waveOutMessage(hwo, uMsg, dw1, dw2)`: `dw1` is where the answer goes, in
/// the form that `msg` has, and `dw2` a size or a second place.
pub fn message(h: HWaveOut, msg: u32, dw1: u64, dw2: u64) -> u32 {
    if is_stream(h) {
        return MMSYSERR_NOTSUPPORTED;
    }
    let d = match device(h) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let mapper = d == Device::Mapper;
    let (id, default) = {
        let state = STATE.read();
        let id = match d {
            Device::Index(i) => state.devices.get(i as usize).copied().unwrap_or(Endpoint::empty()),
            Device::Mapper => Endpoint::empty(),
        };
        (id, state.default)
    };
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
            GuestPtr::<u32>::new(dw1).write(default as u32);
            if dw2 != 0 {
                GuestPtr::<u32>::new(dw2).write(0);
            }
            MMSYSERR_NOERROR
        }
        Message::Size(t) => {
            let n = text(t, &mut path);
            match w::string_answer(false, dw1 == 0, n, 0) {
                Ok(bytes) => {
                    GuestPtr::<u32>::new(dw1).write(bytes);
                    MMSYSERR_NOERROR
                }
                Err(e) => e,
            }
        }
        Message::Copy(t) => {
            let n = text(t, &mut path);
            match w::string_answer(true, dw1 == 0, n, dw2) {
                Ok(_) => {
                    strings::copy_out(GuestPtr::new(dw1), &path[..n]);
                    MMSYSERR_NOERROR
                }
                Err(e) => e,
            }
        }
    }
}

/// `waveOutGetErrorTextA` and `waveOutGetErrorTextW`.
pub fn error_text(code: u32, buffer: Str, size: u32) -> u32 {
    mme::error_text(Family::Wave, code, buffer, size)
}
