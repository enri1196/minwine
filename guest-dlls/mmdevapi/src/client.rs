//! The audio client: IAudioClient, IAudioClient2 and IAudioClient3 on one
//! object over one operation 114 stream (D483, D484, D485, D486), render or
//! capture (D488), in one session (D489). The decisions are
//! `wasapi::client`'s, `wasapi::format`'s and `wasapi::session`'s; this
//! module reads the guest's arguments, makes the operation 114 calls and
//! keeps the state.
//!
//! Layout (heap): the vtable at 0, the reference count at 8, the flow at
//! 12, the endpoint's GUID at 16, the aggregated free-threaded marshaler's
//! inner IUnknown at 32, the SRW lock at 40, the stream id at 48 (0 before
//! Initialize), the capacity at 56, the buffer at 64, the stream's format
//! at 72 (see [`store_wave`]), the stream latency at 96, the session GUID
//! at 104, the client properties at 120, the session's handle at 128 (0
//! before Initialize), the engine period in the stream's frames at 136, the
//! [`Client`] state at 144, and after it 1 for a following client (D494),
//! whose GUID is all zero: it is bound to the default of its flow; then the
//! live render or capture client service (0: none, D517) and the device
//! position of the epochs before the last Reset, in frames of SDL's device
//! rate (D517).

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::abi::Plain;
use nt_types::window::audio as sel;
use wasapi::client::{self, CaptureGet, CapturePacket, Client, ClientState, Engine, Release, ResetAction, Service};
use wasapi::device::{self, Flow};
use wasapi::format::{self, Encoding, Malformed, Support, Wave};
use wasapi::guid::{
    Guid, IID_IAGILEOBJECT, IID_IAUDIOCLIENT, IID_IAUDIOCLIENT2, IID_IAUDIOCLIENT3, IID_IMARSHAL, IID_IUNKNOWN,
};
use wasapi::session::{self as ws, Handle, Key};
use wasapi::stream::{self, Status};
use wasapi::{hr, status, table};

use crate::base::{self, read_guid};
use crate::imports::{self as k, CoTaskBlock, HeapBlock};
use crate::ptr::{self, read_u16, read_u32, read_u64, write_u8, write_u16, write_u32, write_u64};
use crate::table::Table;
use crate::{f, service, session, sessobj};

const _: () = assert!(client::MAX_CHANNELS == sel::MAX_FACTORS);

const REFS: u64 = 8;
const FLOW: u64 = 12;
const GUID: u64 = 16;
const FTM: u64 = 32;
const LOCK: u64 = 40;
const ID: u64 = 48;
const CAPACITY: u64 = 56;
const BUFFER: u64 = 64;
const WAVE: u64 = 72;
const LATENCY: u64 = 96;
const SESSION: u64 = 104;
const PROPERTIES: u64 = 120;
const SESSIONH: u64 = 128;
const PERIOD: u64 = 136;
const STATE: u64 = 144;
const FOLLOW: u64 = (STATE + client::STATE_SIZE as u64 + 7) & !7;
const BUFFER_SERVICE: u64 = FOLLOW + 8;
const DEVICE_BASE: u64 = BUFFER_SERVICE + 8;
/// The live IAudioClock (D519), as [`BUFFER_SERVICE`] for the buffer.
const CLOCK_SERVICE: u64 = DEVICE_BASE + 8;
const SIZE: u64 = CLOCK_SERVICE + 8;

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// A new client for endpoint `guid` of `flow`, into `out` (D483 item 1).
pub fn create(flow: Flow, guid: &wasapi::guid::Guid, out: u64) -> u32 {
    make(flow, Some(guid), out)
}

/// A new following client on the default of `flow`, into `out` (D494).
pub fn create_following(flow: Flow, out: u64) -> u32 {
    make(flow, None, out)
}

/// A new client bound to endpoint `guid`, or following (`None`).
fn make(flow: Flow, guid: Option<&Guid>, out: u64) -> u32 {
    let Some(object) = HeapBlock::new_zeroed(SIZE) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = object.addr();
    write_u64(o, VTABLE.load(Ordering::Acquire));
    write_u32(o + REFS, 1);
    write_u32(o + FLOW, flow.edataflow());
    match guid {
        Some(g) => {
            for (j, &b) in g.iter().enumerate() {
                write_u8(o + GUID + j as u64, b);
            }
        }
        None => write_u32(o + FOLLOW, 1),
    }
    let inner = base::ftm(o);
    if inner == 0 {
        return hr::E_OUTOFMEMORY;
    }
    write_u64(o + FTM, inner);
    write_u64(out, base::counted(object));
    hr::S_OK
}

// ------------------------------------------------------------ helpers

/// A following client: bound to the default of its flow (D494).
fn following(o: u64) -> bool {
    read_u32(o + FOLLOW) != 0
}

/// The endpoint operation 114's OPEN and FORMAT name: the client's GUID, or
/// 0 for the default of the flow (a following stream, D468).
fn endpoint_arg(o: u64) -> u64 {
    if following(o) { 0 } else { o + GUID }
}

fn flow_of(o: u64) -> Flow {
    Flow::from_direction(read_u32(o + FLOW)).unwrap_or(Flow::Render)
}

/// Run `f` on the client's state under its lock.
fn locked<T>(o: u64, f: impl FnOnce(&mut Client) -> T) -> T {
    k::RtlAcquireSRWLockExclusive(o + LOCK);
    let mut s = Client::from(ClientState::read_from(ptr::bytes(o + STATE, client::STATE_SIZE)).unwrap_or_default());
    let r = f(&mut s);
    ClientState::from(&s).write_to(ptr::bytes_mut(o + STATE, client::STATE_SIZE));
    k::RtlReleaseSRWLockExclusive(o + LOCK);
    r
}

/// The stream's format, kept at [`WAVE`]: encoding (0 PCM, 1 float), a
/// mask flag, channels, rate, bits, valid bits, mask.
fn store_wave(o: u64, w: &Wave) {
    write_u8(o + WAVE, u8::from(w.encoding == Encoding::Float));
    write_u8(o + WAVE + 1, u8::from(w.mask.is_some()));
    write_u16(o + WAVE + 2, w.channels);
    write_u32(o + WAVE + 4, w.rate);
    write_u16(o + WAVE + 8, w.bits);
    write_u16(o + WAVE + 10, w.valid);
    write_u32(o + WAVE + 12, w.mask.unwrap_or(0));
}

fn wave_of(o: u64) -> Wave {
    Wave {
        encoding: if ptr::read_u8(o + WAVE) == 1 { Encoding::Float } else { Encoding::Pcm },
        mask: (ptr::read_u8(o + WAVE + 1) != 0).then(|| read_u32(o + WAVE + 12)),
        channels: read_u16(o + WAVE + 2),
        rate: read_u32(o + WAVE + 4),
        bits: read_u16(o + WAVE + 8),
        valid: read_u16(o + WAVE + 10),
    }
}

/// The guest's format at `p` (D484 item 2); a bad pointer faults, as on
/// Windows.
pub fn read_format(p: u64) -> Result<Wave, Malformed> {
    let n = format::size_to_read(ptr::bytes(p, format::WAVEFORMATEX_SIZE));
    format::parse(ptr::bytes(p, n))
}

/// The endpoint now: its mix format and engine (D483 item 5, D484
/// item 1), or `AUDCLNT_E_DEVICE_INVALIDATED` when it is gone or absent.
/// A following client's is the default of its flow now (D494 item 1).
fn endpoint(o: u64) -> Result<(Wave, Engine), u32> {
    current(o).map(|(_, mix, engine)| (mix, engine))
}

/// [`endpoint`] with the endpoint's GUID (a following client's default).
fn current(o: u64) -> Result<(Guid, Wave, Engine), u32> {
    if !following(o) {
        let guid = read_guid(o + GUID);
        return endpoint_of(flow_of(o), &guid).map(|(mix, engine)| (guid, mix, engine));
    }
    let flow = flow_of(o);
    let t = Table::read().ok_or(hr::E_OUTOFMEMORY)?;
    let e = t.default(flow).ok_or(hr::AUDCLNT_E_DEVICE_INVALIDATED)?;
    endpoint_of(flow, &e.guid).map(|(mix, engine)| (e.guid, mix, engine))
}

/// [`endpoint`] for endpoint `guid` of `flow` (the session managers' too).
pub fn endpoint_of(flow: Flow, guid: &Guid) -> Result<(Wave, Engine), u32> {
    let t = Table::read().ok_or(hr::E_OUTOFMEMORY)?;
    let i = t.find(flow, guid).ok_or(hr::AUDCLNT_E_DEVICE_INVALIDATED)?;
    let e = t.get(i).ok_or(hr::AUDCLNT_E_DEVICE_INVALIDATED)?;
    if e.state != device::DEVICE_STATE_ACTIVE {
        return Err(hr::AUDCLNT_E_DEVICE_INVALIDATED);
    }
    let dev = table::device_format(ptr::bytes(t.rec(i), table::NAME));
    Ok((format::mix(dev.map_or(0, |d| d.channels)), Engine::of(dev)))
}

/// A stream call's HRESULT; `STATUS_DEVICE_REMOVED` marks the client
/// invalidated (D486 item 6).
fn stream_code(s: &mut Client, answer: Option<u64>) -> u32 {
    if base::status_of(answer) == status::STATUS_DEVICE_REMOVED {
        s.invalidated = true;
    }
    base::code(answer)
}

/// STATUS of the client's stream; an invalidated stream marks the client
/// and answers `AUDCLNT_E_DEVICE_INVALIDATED`.
fn stream_status(o: u64, s: &mut Client) -> Result<Status, u32> {
    let mut rec = [0u8; stream::STATUS_SIZE];
    let answer = base::call(&[sel::STATUS, read_u64(o + ID), ptr::addr_of(&mut rec)]);
    let h = stream_code(s, answer);
    if h != hr::S_OK {
        return Err(h);
    }
    let st = stream::status(&rec).ok_or(hr::E_FAIL)?;
    if st.invalidated() {
        s.invalidated = true;
        return Err(hr::AUDCLNT_E_DEVICE_INVALIDATED);
    }
    Ok(st)
}

/// A CoTaskMem copy of `w` as a WAVEFORMATEXTENSIBLE into `out`.
fn give_format(w: &Wave, out: u64) -> u32 {
    let p = CoTaskBlock::from_bytes(&w.extensible());
    let ok = p.is_some();
    write_u64(out, p.map_or(0, CoTaskBlock::into_raw));
    if ok { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

// ------------------------------------------------------------ IUnknown

extern "system" fn query_interface(this: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_u64(out, 0);
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IMARSHAL {
        return base::ftm_marshal(read_u64(this + FTM), iid, out);
    }
    // IAgileObject, another pointer than the client (D517: native run r4
    // `client-qi-agile 0x0 set other`): the marshaler's IMarshal, whose
    // IUnknown methods are the client's, is that pointer (IAgileObject has
    // no method of its own).
    if g == IID_IAGILEOBJECT {
        let mut marshal_iid = [0u8; 16];
        marshal_iid.copy_from_slice(&IID_IMARSHAL);
        return base::ftm_marshal(read_u64(this + FTM), ptr::addr_of(&mut marshal_iid), out);
    }
    if ![IID_IUNKNOWN, IID_IAUDIOCLIENT, IID_IAUDIOCLIENT2, IID_IAUDIOCLIENT3].contains(&g) {
        write_u64(out, 0);
        return hr::E_NOINTERFACE;
    }
    add_ref(this);
    write_u64(out, this);
    hr::S_OK
}

pub extern "system" fn add_ref(this: u64) -> u32 {
    ptr::fetch_add_u32(this + REFS, 1).wrapping_add(1)
}

/// A reference for the session's GAIN push (D489 item 5), unless the client
/// is already on its way out (count 0): never revives a dying object.
pub fn try_add_ref(o: u64) -> bool {
    loop {
        let n = ptr::load_u32(o + REFS);
        if n == 0 {
            return false;
        }
        if ptr::cas_u32(o + REFS, n, n + 1) {
            return true;
        }
    }
}

/// The client's session, once initialised.
fn session_of(o: u64) -> Option<Handle> {
    Handle::from_raw(read_u64(o + SESSIONH))
}

/// The last reference closes the stream (CLOSE) and frees the buffer;
/// services hold references, so this runs after the last of them (D486
/// item 2). The client leaves its session (D489 item 2).
pub extern "system" fn release(this: u64) -> u32 {
    let n = ptr::fetch_add_u32(this + REFS, u32::MAX).wrapping_sub(1);
    if n == 0 {
        let id = read_u64(this + ID);
        if id != 0 {
            let _ = base::call(&[sel::CLOSE, id]);
        }
        if let Some(h) = session_of(this) {
            let state = ClientState::read_from(ptr::bytes(this + STATE, client::STATE_SIZE)).unwrap_or_default();
            let running = Client::from(state).phase == client::Phase::Running;
            session::free_texts(session::with(|t| t.leave(h, this, running)));
        }
        drop(HeapBlock::from_raw(read_u64(this + BUFFER)));
        base::release(read_u64(this + FTM));
        base::free_object(this);
    }
    n
}

// ------------------------------------------------------------ IAudioClient

/// The format and flags checks, then OPEN (D483 item 4, D484 item 5). A
/// second Initialize marks the client (D526).
fn initialize(o: u64, mode: u32, flags: u32, hns: i64, fmt: u64, session: u64) -> u32 {
    locked(o, |s| {
        if let Err(r) = s.check_initialize(fmt != 0, mode, flags, hns) {
            if r.log_flag {
                base::once(
                    16,
                    &[b"restriction wasapi-stream-flag absent: IAudioClient::Initialize refused AUDCLNT_STREAMFLAGS_LOOPBACK or RATEADJUST with E_INVALIDARG (D477, D483, D517)"],
                );
            }
            return r.hr;
        }
        let (endpoint_guid, mix, engine) = match current(o) {
            Ok(m) => m,
            Err(h) => return h,
        };
        let (w, capacity) = match client::initialize_open(read_format(fmt), &mix, flags, hns, &engine) {
            Ok(x) => x,
            Err(h) => return h,
        };
        let Some(slots) = w.op114(sel::NO_MASK) else { return hr::AUDCLNT_E_UNSUPPORTED_FORMAT };
        if session != 0 {
            ptr::copy(o + SESSION, session, 16);
        }
        let mut sguid: Guid = [0; 16];
        if session != 0 {
            sguid.copy_from_slice(ptr::bytes(session, 16));
        }
        // A following client's session is on the default at Initialize
        // (D494 item 3).
        let key = Key {
            flow: flow_of(o),
            endpoint: endpoint_guid,
            session: sguid,
            cross: flags & client::STREAMFLAGS_CROSSPROCESS != 0,
        };
        let mut rec = [0u8; stream::OPEN_SIZE];
        let answer = base::call(&[
            sel::OPEN,
            u64::from(flow_of(o).edataflow()),
            endpoint_arg(o),
            slots[0],
            slots[1],
            slots[2],
            slots[3],
            slots[4],
            slots[5],
            u64::from(capacity),
            0,
            ptr::addr_of(&mut rec),
        ]);
        let h = base::code_with(answer, status::open_hresult);
        if h != hr::S_OK {
            return h;
        }
        let Some(opened) = stream::opened(&rec) else { return hr::E_FAIL };
        let Some(buffer) = HeapBlock::new_zeroed(u64::from(opened.capacity) * u64::from(w.block_align())) else {
            let _ = base::call(&[sel::CLOSE, opened.id]);
            return hr::E_OUTOFMEMORY;
        };
        // The stream joins its session (D489 item 1).
        let h = match session::with(|t| t.join(&key, mix.channels, o)) {
            Ok(h) => h,
            Err(e) => {
                let _ = base::call(&[sel::CLOSE, opened.id]);
                return e;
            }
        };
        write_u64(o + SESSIONH, h.to_raw());
        write_u32(o + PERIOD, engine.period_frames(w.rate));
        write_u64(o + ID, opened.id);
        write_u32(o + CAPACITY, opened.capacity);
        // The client's until its last `Release`.
        write_u64(o + BUFFER, buffer.into_raw());
        write_u64(o + LATENCY, engine.period_hns() as u64);
        store_wave(o, &w);
        s.initialized_with(flags, w.channels);
        // A session whose volume was changed already applies to the new
        // stream (D489 item 5).
        let _ = apply_volumes(o, s);
        hr::S_OK
    })
}

/// `HRESULT Initialize(AUDCLNT_SHAREMODE, DWORD, REFERENCE_TIME,
/// REFERENCE_TIME, const WAVEFORMATEX *, LPCGUID)`: `hnsPeriodicity` is
/// ignored in shared mode (D483 item 5).
extern "system" fn initialize_m(
    this: u64,
    mode: u32,
    flags: u32,
    hns: i64,
    _period: i64,
    fmt: u64,
    session: u64,
) -> u32 {
    initialize(this, mode, flags, hns, fmt, session)
}

extern "system" fn get_buffer_size(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(this, |s| match s.query() {
        Ok(()) => {
            write_u32(out, read_u32(this + CAPACITY));
            hr::S_OK
        }
        Err(h) => h,
    })
}

/// `HRESULT GetStreamLatency(REFERENCE_TIME *)`: one engine period;
/// `AUDCLNT_E_DEVICE_INVALIDATED` after a second Initialize (D526).
extern "system" fn get_stream_latency(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(this, |s| match s.latency() {
        Ok(()) => {
            write_u64(out, read_u64(this + LATENCY));
            hr::S_OK
        }
        Err(h) => h,
    })
}

extern "system" fn get_current_padding(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(this, |s| {
        if let Err(h) = s.query() {
            return h;
        }
        match stream_status(this, s) {
            // A capture client's padding is its next packet (D488 item 3).
            Ok(st) if flow_of(this) == Flow::Capture => {
                write_u32(out, s.next_packet(st.padding, read_u32(this + PERIOD)));
                hr::S_OK
            }
            Ok(st) => {
                write_u32(out, st.padding);
                hr::S_OK
            }
            Err(h) => h,
        }
    })
}

/// `HRESULT IsFormatSupported(AUDCLNT_SHAREMODE, const WAVEFORMATEX *,
/// WAVEFORMATEX **)` (D484 item 4).
extern "system" fn is_format_supported(this: u64, mode: u32, fmt: u64, closest: u64) -> u32 {
    if closest != 0 {
        write_u64(closest, 0);
    }
    if let Err(h) = format::is_format_supported_args(mode, fmt != 0, closest != 0) {
        return h;
    }
    let (mix, _) = match endpoint(this) {
        Ok(m) => m,
        Err(h) => return h,
    };
    let parsed = read_format(fmt);
    match format::shared_support(parsed, &mix) {
        Support::Unsupported => hr::AUDCLNT_E_UNSUPPORTED_FORMAT,
        Support::Invalid => hr::E_INVALIDARG,
        Support::Closest(c) => {
            let h = give_format(&c, closest);
            if h == hr::S_OK { hr::S_FALSE } else { h }
        }
        Support::Exact => {
            let Ok(w) = parsed else { return hr::AUDCLNT_E_UNSUPPORTED_FORMAT };
            // A representation operation 114 lacks (64-bit float) is still
            // answered S_OK, as Windows does (D517); Initialize refuses it.
            if !w.engine_accepts() {
                return hr::S_OK;
            }
            // The mix format's speaker order: the mask is not compared (D517).
            let Some(slots) = Wave { mask: None, ..w }.op114(sel::NO_MASK) else {
                return hr::AUDCLNT_E_UNSUPPORTED_FORMAT;
            };
            let answer = base::call(&[
                sel::FORMAT,
                u64::from(flow_of(this).edataflow()),
                endpoint_arg(this),
                slots[0],
                slots[1],
                slots[2],
                slots[3],
                slots[4],
                slots[5],
            ]);
            base::code_with(answer, status::format_hresult)
        }
    }
}

/// `HRESULT GetMixFormat(WAVEFORMATEX **)` (D484 item 1).
extern "system" fn get_mix_format(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u64(out, 0);
    match endpoint(this) {
        Ok((mix, _)) => give_format(&mix, out),
        Err(h) => h,
    }
}

/// `HRESULT GetDevicePeriod(REFERENCE_TIME *, REFERENCE_TIME *)` (D483
/// item 5): E_POINTER only when both are NULL.
extern "system" fn get_device_period(this: u64, default: u64, minimum: u64) -> u32 {
    if default == 0 && minimum == 0 {
        return hr::E_POINTER;
    }
    let (_, engine) = match endpoint(this) {
        Ok(m) => m,
        Err(h) => return h,
    };
    let p = engine.period_hns() as u64;
    for out in [default, minimum] {
        if out != 0 {
            write_u64(out, p);
        }
    }
    hr::S_OK
}

extern "system" fn start(this: u64) -> u32 {
    locked(this, |s| {
        if let Err(h) = s.start() {
            return h;
        }
        let h = stream_code(s, base::call(&[sel::START_STREAM, read_u64(this + ID)]));
        if h == hr::S_OK {
            s.started();
            if let Some(sh) = session_of(this) {
                session::with(|t| t.set_running(sh, true));
            }
        }
        h
    })
}

extern "system" fn stop(this: u64) -> u32 {
    locked(this, |s| match s.stop() {
        Err(h) => h,
        Ok(false) => hr::S_FALSE,
        Ok(true) => {
            // An invalidated stream plays nothing: the client is stopped
            // either way (D483 item 3).
            let h = stream_code(s, base::call(&[sel::STOP_STREAM, read_u64(this + ID)]));
            if h == hr::S_OK || s.invalidated {
                s.stopped();
                if let Some(sh) = session_of(this) {
                    session::with(|t| t.set_running(sh, false));
                }
                hr::S_OK
            } else {
                h
            }
        }
    })
}

extern "system" fn reset(this: u64) -> u32 {
    locked(this, |s| match s.reset() {
        Err(h) => h,
        // S_OK, not the page's S_FALSE (D519: native run r5
        // `render-reset-fresh 0x0`, `m9_wasapi`'s `Reset again got 0x0`);
        // nothing to reset in the stream.
        Ok(ResetAction::AlreadyReset) => hr::S_OK,
        Ok(ResetAction::Reset) => {
            // The device position goes on across a Reset (D517): keep the
            // epoch's frames, read before the RESET zeroes them.
            let kept = stream_status(this, s).map(|st| epoch_device_frames(this, &st));
            let h = stream_code(s, base::call(&[sel::RESET, read_u64(this + ID)]));
            if h == hr::S_OK {
                if let Ok(n) = kept {
                    write_u64(this + DEVICE_BASE, read_u64(this + DEVICE_BASE).saturating_add(n));
                }
                s.reset_done();
            }
            h
        }
    })
}

/// The frames of the current epoch at SDL's device rate (the stream's
/// rate when SDL reports none): what was played (render) or recorded
/// (capture), rounded down.
fn epoch_device_frames(o: u64, st: &Status) -> u64 {
    let frames = if flow_of(o) == Flow::Capture { st.captured } else { st.consumed };
    let rate = wave_of(o).rate;
    client::convert_down(frames, rate, st.device_rate.unwrap_or(rate))
}

/// `HRESULT SetEventHandle(HANDLE)` (D485 item 4): EVENT keeps the event
/// object, so the DLL keeps no handle.
extern "system" fn set_event_handle(this: u64, handle: u64) -> u32 {
    locked(this, |s| {
        if let Err(h) = s.set_event(handle) {
            return h;
        }
        let h = base::code_with(base::call(&[sel::EVENT, read_u64(this + ID), handle]), status::event_hresult);
        if h == hr::S_OK {
            s.event_set = true;
        }
        h
    })
}

/// `HRESULT GetService(REFIID, void **)` (D486 item 1).
extern "system" fn get_service(this: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u64(out, 0);
    if iid == 0 {
        return hr::E_POINTER;
    }
    let what = locked(this, |s| s.service(&read_guid(iid), flow_of(this)));
    match what {
        Err(h) => h,
        Ok(svc @ (Service::SimpleVolume | Service::ChannelVolume | Service::SessionControl)) => {
            match session_of(this) {
                Some(h) => sessobj::from_client(svc, h, out),
                None => hr::AUDCLNT_E_NOT_INITIALIZED,
            }
        }
        Ok(svc @ (Service::Render | Service::Capture | Service::Clock)) => kept_service(this, svc, out),
        Ok(svc) => service::create(svc, this, out),
    }
}

/// The slot of a service kept while it lives: the buffer's or the clock's.
fn slot_of(svc: Service) -> u64 {
    if svc == Service::Clock { CLOCK_SERVICE } else { BUFFER_SERVICE }
}

/// The render or capture client, or the clock: the one alive, else a new
/// one (D517: native run r4 `render-getservice-twice same` while the first
/// was held; D519: run r5 `capture-getservice-twice same`,
/// `clock-getservice-twice same`). Under the client's lock, which the
/// service's last Release takes to clear the slot, so a service on its way
/// out (count 0) is never handed out again.
fn kept_service(o: u64, svc: Service, out: u64) -> u32 {
    let slot = o + slot_of(svc);
    k::RtlAcquireSRWLockExclusive(o + LOCK);
    let live = read_u64(slot);
    let h = if live != 0 && service::try_add_ref(live) {
        write_u64(out, live);
        hr::S_OK
    } else {
        let h = service::create(svc, o, out);
        if h == hr::S_OK {
            write_u64(slot, read_u64(out));
        }
        h
    };
    k::RtlReleaseSRWLockExclusive(o + LOCK);
    h
}

/// The kept service `svc` of client `o` is going: forget it unless a newer
/// one took its place.
pub fn kept_service_gone(o: u64, svc: u64) {
    k::RtlAcquireSRWLockExclusive(o + LOCK);
    for slot in [BUFFER_SERVICE, CLOCK_SERVICE] {
        if read_u64(o + slot) == svc {
            write_u64(o + slot, 0);
        }
    }
    k::RtlReleaseSRWLockExclusive(o + LOCK);
}

// ------------------------------------------------------------ IAudioClient2

/// `HRESULT IsOffloadCapable(AUDIO_STREAM_CATEGORY, BOOL *)`: FALSE.
extern "system" fn is_offload_capable(_this: u64, _category: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, 0);
    hr::S_OK
}

/// `HRESULT SetClientProperties(const AudioClientProperties *)` (D483
/// item 6).
extern "system" fn set_client_properties(this: u64, p: u64) -> u32 {
    if p == 0 {
        return hr::E_POINTER;
    }
    let size = read_u32(p);
    let options = if size >= client::PROPERTIES_SIZE { read_u32(p + 12) } else { 0 };
    locked(this, |s| match client::client_properties(s.initialized(), size, read_u32(p + 4), options) {
        Ok(()) => {
            write_u32(this + PROPERTIES, read_u32(p + 8));
            write_u32(this + PROPERTIES + 4, options);
            hr::S_OK
        }
        Err(h) => h,
    })
}

/// A format as `Initialize` would take it, without opening anything.
fn checked_format(this: u64, fmt: u64) -> Result<(Wave, Engine), u32> {
    if fmt == 0 {
        return Err(hr::E_POINTER);
    }
    let (mix, engine) = endpoint(this)?;
    let w = format::initialize_format(read_format(fmt), &mix, true)?;
    Ok((w, engine))
}

/// `HRESULT GetBufferSizeLimits(const WAVEFORMATEX *, BOOL,
/// REFERENCE_TIME *, REFERENCE_TIME *)` (D483 item 6).
extern "system" fn get_buffer_size_limits(this: u64, fmt: u64, _event: u32, min: u64, max: u64) -> u32 {
    if min == 0 || max == 0 {
        return hr::E_POINTER;
    }
    match checked_format(this, fmt) {
        Ok((w, engine)) => {
            let (lo, hi) = engine.buffer_limits(w.rate);
            write_u64(min, lo as u64);
            write_u64(max, hi as u64);
            hr::S_OK
        }
        Err(h) => h,
    }
}

// ------------------------------------------------------------ IAudioClient3

/// `HRESULT GetSharedModeEnginePeriod(const WAVEFORMATEX *, UINT32 *,
/// UINT32 *, UINT32 *, UINT32 *)` (D483 item 7): one period.
extern "system" fn get_shared_mode_engine_period(
    this: u64,
    fmt: u64,
    default: u64,
    fundamental: u64,
    min: u64,
    max: u64,
) -> u32 {
    if default == 0 || fundamental == 0 || min == 0 || max == 0 {
        return hr::E_POINTER;
    }
    match checked_format(this, fmt) {
        Ok((w, engine)) => {
            let p = engine.period_frames(w.rate);
            for out in [default, fundamental, min, max] {
                write_u32(out, p);
            }
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `HRESULT GetCurrentSharedModeEnginePeriod(WAVEFORMATEX **, UINT32 *)`.
extern "system" fn get_current_shared_mode_engine_period(this: u64, pp: u64, period: u64) -> u32 {
    if pp == 0 || period == 0 {
        return hr::E_POINTER;
    }
    write_u64(pp, 0);
    match endpoint(this) {
        Ok((mix, engine)) => {
            write_u32(period, engine.period_frames(mix.rate));
            give_format(&mix, pp)
        }
        Err(h) => h,
    }
}

/// `HRESULT InitializeSharedAudioStream(DWORD, UINT32, const WAVEFORMATEX
/// *, LPCGUID)` (D483 item 7): Initialize in shared mode with a duration
/// of 0, after the flag and period checks.
extern "system" fn initialize_shared_audio_stream(this: u64, flags: u32, period: u32, fmt: u64, session: u64) -> u32 {
    if locked(this, |s| s.initialized()) {
        return hr::AUDCLNT_E_ALREADY_INITIALIZED;
    }
    let engine_period = match checked_format(this, fmt) {
        Ok((w, engine)) => engine.period_frames(w.rate),
        Err(h) => return h,
    };
    if let Err(h) = client::shared_stream_checks(flags, period, engine_period) {
        return h;
    }
    initialize(this, format::SHAREMODE_SHARED, flags, 0, fmt, session)
}

// ------------------------------------------------------------ the services' calls (D485, D486)

/// IAudioRenderClient::GetBuffer.
pub fn get_buffer(o: u64, frames: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(o, |s| {
        let h = match s.get_buffer(frames) {
            // 0 frames: S_OK with NULL written (D517: native run r4
            // `render-getbuffer-zero 0x0 null`), nothing checked out.
            Ok(false) => {
                write_u64(out, 0);
                return hr::S_OK;
            }
            Ok(true) => match stream_status(o, s) {
                Ok(st) => match s.check_out(frames, read_u32(o + CAPACITY), st.padding) {
                    Ok(()) => {
                        write_u64(out, read_u64(o + BUFFER));
                        return hr::S_OK;
                    }
                    Err(h) => h,
                },
                Err(h) => h,
            },
            Err(h) => h,
        };
        write_u64(out, 0);
        h
    })
}

/// IAudioRenderClient::ReleaseBuffer: one WRITE of the released frames.
pub fn release_buffer(o: u64, frames: u32, flags: u32) -> u32 {
    locked(o, |s| match s.release_buffer(frames, flags) {
        Err(h) => h,
        Ok(Release::Nothing) => hr::S_OK,
        Ok(Release::Write { frames, silent }) => {
            let wflags = if silent { sel::SILENT } else { 0 };
            let answer = base::call(&[sel::WRITE, read_u64(o + ID), read_u64(o + BUFFER), u64::from(frames), wflags]);
            stream_code(s, answer)
        }
    })
}

/// IAudioClock::GetFrequency: bytes per second (D486 item 3).
pub fn clock_frequency(o: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(o, |s| match s.query() {
        Ok(()) => {
            write_u64(out, client::clock_frequency(&wave_of(o)));
            hr::S_OK
        }
        Err(h) => h,
    })
}

/// The position in frames and its query time, monotonic within an epoch.
fn position(o: u64, s: &mut Client) -> Result<(u64, Status), u32> {
    s.query()?;
    let st = stream_status(o, s)?;
    // Capture counts what SDL recorded (D488 item 8).
    let frames = if flow_of(o) == Flow::Capture { st.captured } else { st.consumed };
    Ok((s.position(st.epoch, frames), st))
}

/// IAudioClock::GetPosition: bytes, and STATUS's query time (100 ns).
pub fn clock_position(o: u64, out: u64, qpc: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(o, |s| match position(o, s) {
        Ok((frames, st)) => {
            write_u64(out, client::clock_bytes(frames, &wave_of(o)));
            if qpc != 0 {
                write_u64(qpc, st.query_time);
            }
            hr::S_OK
        }
        Err(h) => h,
    })
}

/// IAudioClock2::GetDevicePosition: the position in frames of SDL's
/// device rate since Initialize, Resets included, and `S_OK` before Start
/// too (D517: native run r4 `clock2-device-position-hr 0x0` with 19046
/// frames after a Stop and a Reset that took GetPosition back to 0;
/// `m9_wasapi`'s `GetDevicePosition before Start got 0x0`).
pub fn device_position(o: u64, out: u64, qpc: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(o, |s| match position(o, s) {
        Ok((frames, st)) => {
            let rate = wave_of(o).rate;
            let now = client::convert_down(frames, rate, st.device_rate.unwrap_or(rate));
            write_u64(out, read_u64(o + DEVICE_BASE).saturating_add(now));
            if qpc != 0 {
                write_u64(qpc, st.query_time);
            }
            hr::S_OK
        }
        Err(h) => h,
    })
}

/// IAudioStreamVolume::GetChannelCount.
pub fn channel_count(o: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(o, |s| match s.query() {
        Ok(()) => {
            write_u32(out, u32::from(s.channels));
            hr::S_OK
        }
        Err(h) => h,
    })
}

/// The session's volume of the client (1.0 everywhere without one).
fn session_volume(o: u64, channels: u16) -> ws::Volume {
    session_of(o).and_then(|h| session::with(|t| t.volume(h))).unwrap_or(ws::Volume::new(channels))
}

fn note_unmapped(unmapped: bool) {
    if unmapped {
        base::once(
            64,
            &[b"restriction wasapi-session-channel-volume absent: a session's unequal channel levels do not apply to a stream of another channel count (D489)"],
        );
    }
}

/// GAIN with the stream's and the session's levels (D486 item 4, D489
/// item 5): the per-channel factors and SDL's scalar gain. A capture stream
/// gets none: its volumes are applied to the packets (D488 item 9).
fn apply_volumes(o: u64, s: &mut Client) -> u32 {
    if flow_of(o) == Flow::Capture {
        return hr::S_OK;
    }
    let n = usize::from(s.channels).min(client::MAX_CHANNELS);
    let g = ws::render_gain(&s.volumes[..n], &session_volume(o, s.channels));
    note_unmapped(g.unmapped);
    let mut factors = g.factors;
    let answer = base::call(&[
        sel::GAIN,
        read_u64(o + ID),
        u64::from(g.scalar.to_bits()),
        ptr::addr_of(&mut factors),
        g.count as u64,
    ]);
    stream_code(s, answer)
}

/// A session level changed: the client's GAIN again (D489 item 5).
pub fn session_changed(o: u64) {
    locked(o, |s| {
        if s.initialized() && !s.invalidated {
            let _ = apply_volumes(o, s);
        }
    });
}

/// IAudioStreamVolume::SetChannelVolume.
pub fn set_channel_volume(o: u64, i: u32, level: f32) -> u32 {
    locked(o, |s| {
        let before = *s;
        match s.set_channel_volume(i, level) {
            Ok(()) => {
                let h = apply_volumes(o, s);
                if h != hr::S_OK {
                    s.volumes = before.volumes;
                }
                h
            }
            Err(h) => h,
        }
    })
}

/// IAudioStreamVolume::GetChannelVolume.
pub fn channel_volume(o: u64, i: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(o, |s| match s.channel_volume(i) {
        Ok(v) => {
            write_u32(out, v.to_bits());
            hr::S_OK
        }
        Err(h) => h,
    })
}

/// IAudioStreamVolume::SetAllVolumes.
pub fn set_all_volumes(o: u64, count: u32, levels: u64) -> u32 {
    if levels == 0 {
        return hr::E_POINTER;
    }
    let mut v = [0f32; client::MAX_CHANNELS];
    let n = (count as usize).min(client::MAX_CHANNELS);
    for (i, l) in v[..n].iter_mut().enumerate() {
        *l = f32::from_bits(read_u32(levels + 4 * i as u64));
    }
    locked(o, |s| {
        // A count past 8 is past the channels: refused whole.
        let given = if count as usize > client::MAX_CHANNELS { &v[..0] } else { &v[..n] };
        let before = *s;
        match s.set_all_volumes(given) {
            Ok(()) => {
                let h = apply_volumes(o, s);
                if h != hr::S_OK {
                    s.volumes = before.volumes;
                }
                h
            }
            Err(h) => h,
        }
    })
}

/// IAudioStreamVolume::GetAllVolumes.
pub fn all_volumes(o: u64, count: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(o, |s| match s.all_volumes(count) {
        Ok(v) => {
            for (i, l) in v.iter().enumerate() {
                write_u32(out + 4 * i as u64, l.to_bits());
            }
            hr::S_OK
        }
        Err(h) => h,
    })
}

// ------------------------------------------------------------ IAudioCaptureClient (D488)

/// The next capture packet's size (`GetNextPacketSize`).
pub fn next_packet_size(o: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(o, |s| {
        if let Err(h) = s.query() {
            return h;
        }
        let ready = if s.held != 0 {
            0
        } else {
            match stream_status(o, s) {
                Ok(st) => st.padding,
                Err(h) => return h,
            }
        };
        write_u32(out, s.next_packet(ready, read_u32(o + PERIOD)));
        hr::S_OK
    })
}

/// `IAudioCaptureClient::GetBuffer` (D488 item 4).
pub fn capture_get_buffer(o: u64, data: u64, frames: u64, flags: u64, position: u64, qpc: u64) -> u32 {
    if data == 0 || frames == 0 || flags == 0 {
        return hr::E_POINTER;
    }
    locked(o, |s| {
        let (p, h) = match s.capture_get() {
            Err(h) => return h,
            Ok(CaptureGet::Kept) => (s.capture_kept(), hr::S_OK),
            Ok(CaptureGet::Read) => match read_packet(o, s) {
                // An empty packet is AUDCLNT_S_BUFFER_EMPTY; another is
                // checked out.
                // The flags as kept: the first packet's discontinuity
                // (D519).
                Ok(p) => {
                    let h = s.capture_read(p);
                    (CapturePacket { flags: s.held_flags, ..p }, h)
                }
                Err(h) => return h,
            },
        };
        write_u32(frames, p.frames);
        if p.frames == 0 {
            // AUDCLNT_S_BUFFER_EMPTY: NULL data, the flags and positions
            // untouched (D517: native run r4 `capture-getbuffer-empty
            // 0x8890001 null`, `-frames-flags 0 77`).
            write_u64(data, 0);
        } else {
            write_u32(flags, p.flags);
            write_u64(data, read_u64(o + BUFFER));
            if position != 0 {
                write_u64(position, p.position);
            }
            if qpc != 0 {
                write_u64(qpc, p.qpc);
            }
        }
        h
    })
}

/// STATUS, READ of the next packet into the client's buffer, its position
/// and flags, and the volumes applied to the copy (D488 items 4 and 9).
fn read_packet(o: u64, s: &mut Client) -> Result<CapturePacket, u32> {
    let st = stream_status(o, s)?;
    let n = s.next_packet(st.padding, read_u32(o + PERIOD));
    let empty = CapturePacket { frames: 0, flags: 0, position: 0, qpc: 0 };
    if n == 0 {
        return Ok(empty);
    }
    let answer = base::call(&[sel::READ, read_u64(o + ID), read_u64(o + BUFFER), u64::from(n)]);
    let h = stream_code(s, answer);
    if h != hr::S_OK {
        return Err(h);
    }
    let v = answer.unwrap_or(0);
    let got = ((v & sel::COUNT_MASK) >> 32) as u32;
    if got == 0 {
        return Ok(empty);
    }
    let discontinuity = v & sel::DISCONTINUITY != 0;
    let first = st.captured.saturating_sub(u64::from(st.padding));
    let after = if discontinuity { stream_status(o, s).ok().map(|t| (t.captured, t.padding)) } else { None };
    let (position, flags) = client::capture_position(first, got, discontinuity, after);
    let w = wave_of(o);
    let n = usize::from(s.channels).min(client::MAX_CHANNELS);
    let (factors, unmapped) = ws::capture_factors(&s.volumes[..n], &session_volume(o, s.channels));
    note_unmapped(unmapped);
    let len = got as usize * w.block_align() as usize;
    client::scale(ptr::bytes_mut(read_u64(o + BUFFER), len), &w, &factors[..n]);
    Ok(CapturePacket { frames: got, flags, position, qpc: st.query_time })
}

/// `IAudioCaptureClient::ReleaseBuffer` (D488 item 5).
pub fn capture_release_buffer(o: u64, frames: u32) -> u32 {
    locked(o, |s| match s.capture_release(frames) {
        Ok(()) => hr::S_OK,
        Err(h) => h,
    })
}

pub fn init() -> bool {
    let v = base::vtable(&[
        f!(query_interface),
        f!(add_ref),
        f!(release),
        f!(initialize_m),
        f!(get_buffer_size),
        f!(get_stream_latency),
        f!(get_current_padding),
        f!(is_format_supported),
        f!(get_mix_format),
        f!(get_device_period),
        f!(start),
        f!(stop),
        f!(reset),
        f!(set_event_handle),
        f!(get_service),
        f!(is_offload_capable),
        f!(set_client_properties),
        f!(get_buffer_size_limits),
        f!(get_shared_mode_engine_period),
        f!(get_current_shared_mode_engine_period),
        f!(initialize_shared_audio_stream),
    ]);
    VTABLE.store(v, Ordering::Release);
    v != 0
}
