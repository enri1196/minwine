//! The audio client: IAudioClient, IAudioClient2 and IAudioClient3 on one
//! object over one operation 114 stream (D483, D484, D485, D486), render or
//! capture (D488), in one session (D489). The decisions are
//! `wasapi::client`'s, `wasapi::format`'s and `wasapi::session`'s; this
//! module reads the guest's arguments, makes the operation 114 calls and
//! keeps the state.

use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::com::{IAudioClient3, IUnknown};
use guest_common::sync::LockedPtr;
use guest_common::{field, locked_field};
use nt_types::abi::{AudioClientProperties, Plain, WaveFormatEx};
use nt_types::window::audio as sel;
use wasapi::client::{self, CaptureGet, CapturePacket, Client, ClientState, Engine, Release, ResetAction, Service};
use wasapi::device::{self, Flow};
use wasapi::format::{self, Encoding, Malformed, Support, Wave};
use wasapi::guid::{
    Guid, IID_IAGILEOBJECT, IID_IAUDIOCLIENT, IID_IAUDIOCLIENT2, IID_IAUDIOCLIENT3, IID_IMARSHAL, IID_IUNKNOWN,
};
use wasapi::session::{self as ws, Handle, Key};
use wasapi::stream::{self, Status};
use wasapi::{hr, status};

use crate::base;
use crate::imports::{CoTaskBlock, GuestMutex, GuestMutexGuard, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice, read_bytes_into};
use crate::service::ClientService;
use crate::table::Table;
use crate::{f, service, session, sessobj};

const _: () = assert!(client::MAX_CHANNELS == sel::MAX_FACTORS);

nt_types::abi_struct! {
    // minwine's own 16-byte form of the stream's format (before:
    // `store_wave`'s offsets from `WAVE`), not a WAVEFORMATEX.
    #[layout(size = 16, no_padding)]
    #[repr(C)]
    pub struct WaveSlot {
        /// 1 float, 0 PCM.
        pub float: u8 = 0,
        /// 1 when [`mask`](Self::mask) holds the channel mask.
        pub has_mask: u8 = 1,
        pub channels: u16 = 2,
        pub rate: u32 = 4,
        pub bits: u16 = 8,
        pub valid: u16 = 10,
        pub mask: u32 = 12,
    }
}

/// A client: a zeroed 264-byte process-heap block whose address the
/// program holds as its IAudioClient (2, 3) pointer. The program and
/// other threads may reach it, so it is reached only through
/// `GuestPtr` projections (D688 rule 1): the count changes only
/// atomically through its field's address, what changes later is in
/// [`State`] under the client's lock, and the rest is set before the program
/// has it.
#[repr(C)]
pub struct AudioClient {
    pub vtbl: u64,
    pub refs: u32,
    /// The endpoint's `EDataFlow`.
    pub flow: u32,
    /// The endpoint's GUID; all zero for a following client.
    pub guid: Guid,
    /// The aggregated free-threaded marshaler's inner IUnknown.
    pub ftm: GuestPtr<IUnknown>,
    /// Keeps the block's size, from when the pointer took 8 bytes.
    #[cfg(target_arch = "x86")]
    pub _pad: u32,
    /// 1 for a following client (D494): it is bound to the default of
    /// its flow.
    pub follow: u32,
    /// Never written (zero).
    pub _reserved: u32,
    pub state: GuestMutex<State>,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<AudioClient>() == 264);

/// What of a client changes after its creation: under its lock only.
#[repr(C)]
pub struct State {
    /// The operation 114 stream (0 before Initialize).
    pub id: u64,
    /// The stream latency (100 ns).
    pub latency: u64,
    /// The device position of the epochs before the last Reset, in
    /// frames of the device's rate (D517).
    pub device_base: u64,
    /// The session's handle (0 before Initialize).
    pub session_handle: u64,
    /// The [`Client`] as its [`ClientState`]'s bytes, which a
    /// [`ClientGuard`] copies in and out.
    pub client: [u8; client::STATE_SIZE],
    /// The stream's format ([`ClientGuard::set_wave`]).
    pub wave: WaveSlot,
    /// The session GUID Initialize was given.
    pub session: Guid,
    /// The stream's capacity in frames.
    pub capacity: u32,
    /// The engine period in the stream's frames.
    pub period: u32,
    /// SetClientProperties' `eCategory` and `Options`, kept (D483
    /// item 6).
    pub category: u32,
    pub options: u32,
    /// The buffer, a block of the process heap the client owns until
    /// its last Release; the program writes or reads it through the
    /// address GetBuffer gives.
    pub buffer: GuestPtr<u8>,
    /// The live render or capture client service (NULL: none, D517).
    pub buffer_service: GuestPtr<ClientService>,
    /// The live IAudioClock (D519), as `buffer_service` for the buffer.
    pub clock_service: GuestPtr<ClientService>,
    /// Never written (zero): keeps the block's size.
    pub _reserved: [u8; 40 - 3 * size_of::<Ptr>()],
}

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// The reference count's address, for its atomic updates.
fn refs(o: GuestPtr<AudioClient>) -> u64 {
    field!(o, AudioClient.refs).addr()
}

/// `o.lock()` for a client.
trait LockClient {
    /// Take the client's lock, waiting while another thread holds it.
    fn lock(self) -> ClientGuard;
}

impl LockClient for GuestPtr<AudioClient> {
    fn lock(self) -> ClientGuard {
        let state = field!(self, AudioClient.state).lock();
        let bytes = locked_field!(state, State.client).read();
        ClientGuard { client: ClientState::read_from(&bytes).unwrap_or_default().into(), state }
    }
}

/// A client's [`State`], its lock held, with the [`Client`] in it copied in
/// for `wasapi::client` to decide on. When this drops, the copy is written
/// back and then the lock is released.
struct ClientGuard {
    client: Client,
    state: GuestMutexGuard<State>,
}

impl ClientGuard {
    /// The stream id.
    fn id(&self) -> u64 {
        locked_field!(self.state, State.id).read()
    }

    /// The stream's capacity in frames.
    fn capacity(&self) -> u32 {
        locked_field!(self.state, State.capacity).read()
    }

    /// The engine period in the stream's frames.
    fn period(&self) -> u32 {
        locked_field!(self.state, State.period).read()
    }

    fn buffer(&self) -> GuestPtr<u8> {
        locked_field!(self.state, State.buffer).read()
    }

    /// The client's session, once initialised.
    fn session(&self) -> Option<Handle> {
        Handle::from_raw(locked_field!(self.state, State.session_handle).read())
    }

    /// The stream's format, kept in [`WaveSlot`]: encoding (0 PCM, 1 float),
    /// a mask flag, channels, rate, bits, valid bits, mask.
    fn set_wave(&self, w: &Wave) {
        let slot = locked_field!(self.state, State.wave);
        locked_field!(slot, WaveSlot.float).write(u8::from(w.encoding == Encoding::Float));
        locked_field!(slot, WaveSlot.has_mask).write(u8::from(w.mask.is_some()));
        locked_field!(slot, WaveSlot.channels).write(w.channels);
        locked_field!(slot, WaveSlot.rate).write(w.rate);
        locked_field!(slot, WaveSlot.bits).write(w.bits);
        locked_field!(slot, WaveSlot.valid).write(w.valid);
        locked_field!(slot, WaveSlot.mask).write(w.mask.unwrap_or(0));
    }

    fn wave(&self) -> Wave {
        let slot = locked_field!(self.state, State.wave);
        Wave {
            encoding: if locked_field!(slot, WaveSlot.float).read() == 1 { Encoding::Float } else { Encoding::Pcm },
            mask: (locked_field!(slot, WaveSlot.has_mask).read() != 0)
                .then(|| locked_field!(slot, WaveSlot.mask).read()),
            channels: locked_field!(slot, WaveSlot.channels).read(),
            rate: locked_field!(slot, WaveSlot.rate).read(),
            bits: locked_field!(slot, WaveSlot.bits).read(),
            valid: locked_field!(slot, WaveSlot.valid).read(),
        }
    }
}

impl Deref for ClientGuard {
    type Target = Client;
    fn deref(&self) -> &Client {
        &self.client
    }
}

impl DerefMut for ClientGuard {
    fn deref_mut(&mut self) -> &mut Client {
        &mut self.client
    }
}

impl Drop for ClientGuard {
    fn drop(&mut self) {
        let mut bytes = [0u8; client::STATE_SIZE];
        ClientState::from(&self.client).write_to(&mut bytes);
        locked_field!(self.state, State.client).write(bytes);
    }
}

/// A new client for endpoint `guid` of `flow`, into `out` (D483 item 1).
pub fn create(flow: Flow, guid: &Guid, out: GuestPtr<GuestPtr<IAudioClient3>>) -> u32 {
    make(flow, Some(guid), out)
}

/// A new following client on the default of `flow`, into `out` (D494).
pub fn create_following(flow: Flow, out: GuestPtr<GuestPtr<IAudioClient3>>) -> u32 {
    make(flow, None, out)
}

/// A new client bound to endpoint `guid`, or following (`None`).
fn make(flow: Flow, guid: Option<&Guid>, out: GuestPtr<GuestPtr<IAudioClient3>>) -> u32 {
    let Some(object) = HeapBlock::new_zeroed(size_of::<AudioClient>() as u64) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = GuestPtr::<AudioClient>::new(object.addr());
    field!(o, AudioClient.vtbl).write(VTABLE.load(Ordering::Acquire));
    field!(o, AudioClient.refs).write(1);
    field!(o, AudioClient.flow).write(flow.edataflow());
    match guid {
        Some(g) => field!(o, AudioClient.guid).write(*g),
        None => field!(o, AudioClient.follow).write(1),
    }
    let inner = base::ftm(o.cast());
    if inner.is_null() {
        return hr::E_OUTOFMEMORY;
    }
    field!(o, AudioClient.ftm).write(inner);
    out.write(base::counted(object));
    hr::S_OK
}

// ------------------------------------------------------------ helpers

/// A following client: bound to the default of its flow (D494).
fn following(o: GuestPtr<AudioClient>) -> bool {
    field!(o, AudioClient.follow).read() != 0
}

/// The endpoint operation 114's OPEN and FORMAT name: the client's GUID, or
/// 0 for the default of the flow (a following stream, D468).
fn endpoint_arg(o: GuestPtr<AudioClient>) -> u64 {
    if following(o) { 0 } else { field!(o, AudioClient.guid).addr() }
}

fn flow_of(o: GuestPtr<AudioClient>) -> Flow {
    Flow::from_direction(field!(o, AudioClient.flow).read()).unwrap_or(Flow::Render)
}

/// The guest's format at `p` (D484 item 2); a bad pointer faults, as on
/// Windows. Copied in as before: the WAVEFORMATEX's 18 bytes, then, from
/// the start again, all of it (18 or a WAVEFORMATEXTENSIBLE's 40).
pub fn read_format(p: GuestPtr<WaveFormatEx>) -> Result<Wave, Malformed> {
    let mut head = [0u8; format::WAVEFORMATEX_SIZE];
    read_bytes_into(p.cast(), &mut head);
    let n = format::size_to_read(&head);
    let mut whole = [0u8; format::EXTENSIBLE_SIZE];
    read_bytes_into(p.cast(), &mut whole[..n]);
    format::parse(&whole[..n])
}

/// The endpoint now: its mix format and engine (D483 item 5, D484
/// item 1), or `AUDCLNT_E_DEVICE_INVALIDATED` when it is gone or absent.
/// A following client's is the default of its flow now (D494 item 1).
fn endpoint(o: GuestPtr<AudioClient>) -> Result<(Wave, Engine), u32> {
    current(o).map(|(_, mix, engine)| (mix, engine))
}

/// [`endpoint`] with the endpoint's GUID (a following client's default).
fn current(o: GuestPtr<AudioClient>) -> Result<(Guid, Wave, Engine), u32> {
    if !following(o) {
        let guid = field!(o, AudioClient.guid).read();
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
    let dev = t.device_format(i);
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
fn stream_status(s: &mut ClientGuard) -> Result<Status, u32> {
    let mut rec = [0u8; stream::STATUS_SIZE];
    let answer = base::call(&[sel::STATUS, s.id(), ptr::addr_of(&mut rec)]);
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
fn give_format(w: &Wave, out: GuestPtr<GuestPtr<WaveFormatEx>>) -> u32 {
    let p = CoTaskBlock::from_bytes(&w.extensible());
    let ok = p.is_some();
    out.write(GuestPtr::new(p.map_or(0, CoTaskBlock::into_raw)));
    if ok { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

// ------------------------------------------------------------ IUnknown

extern "system" fn query_interface(
    this: GuestPtr<AudioClient>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    if iid.is_null() {
        out.write(GuestPtr::null());
        return hr::E_POINTER;
    }
    let g = iid.read();
    if g == IID_IMARSHAL {
        return field!(this, AudioClient.ftm).read().query_interface(iid, out);
    }
    // IAgileObject, another pointer than the client (D517: native run r4
    // `client-qi-agile 0x0 set other`): the marshaler's IMarshal, whose
    // IUnknown methods are the client's, is that pointer (IAgileObject has
    // no method of its own).
    if g == IID_IAGILEOBJECT {
        let mut marshal = IID_IMARSHAL;
        return field!(this, AudioClient.ftm).read().query_interface(GuestPtr::of(&mut marshal), out);
    }
    if ![IID_IUNKNOWN, IID_IAUDIOCLIENT, IID_IAUDIOCLIENT2, IID_IAUDIOCLIENT3].contains(&g) {
        out.write(GuestPtr::null());
        return hr::E_NOINTERFACE;
    }
    add_ref(this);
    out.write(this.cast());
    hr::S_OK
}

pub extern "system" fn add_ref(this: GuestPtr<AudioClient>) -> u32 {
    ptr::fetch_add_u32(refs(this), 1).wrapping_add(1)
}

/// A reference for the session's GAIN push (D489 item 5), unless the client
/// is already on its way out (count 0): never revives a dying object.
pub fn try_add_ref(o: GuestPtr<AudioClient>) -> bool {
    loop {
        let n = ptr::load_u32(refs(o));
        if n == 0 {
            return false;
        }
        if ptr::cas_u32(refs(o), n, n + 1) {
            return true;
        }
    }
}

/// The last reference closes the stream (CLOSE) and frees the buffer;
/// services hold references, so this runs after the last of them (D486
/// item 2). The client leaves its session (D489 item 2).
pub extern "system" fn release(this: GuestPtr<AudioClient>) -> u32 {
    let n = ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        let s = this.lock();
        let (id, buffer, session, running) = (s.id(), s.buffer(), s.session(), s.phase == client::Phase::Running);
        drop(s);
        if id != 0 {
            let _ = base::call(&[sel::CLOSE, id]);
        }
        if let Some(h) = session {
            session::free_texts(session::with(|t| t.leave(h, this.addr(), running)));
        }
        drop(HeapBlock::from_raw(buffer.addr()));
        field!(this, AudioClient.ftm).read().release();
        base::free_object(this);
    }
    n
}

// ------------------------------------------------------------ IAudioClient

/// The format and flags checks, then OPEN (D483 item 4, D484 item 5). A
/// second Initialize marks the client (D526).
fn initialize(
    o: GuestPtr<AudioClient>,
    mode: u32,
    flags: u32,
    hns: i64,
    fmt: GuestPtr<WaveFormatEx>,
    session: GuestPtr<Guid>,
) -> u32 {
    let mut s = o.lock();
    if let Err(r) = s.check_initialize(!fmt.is_null(), mode, flags, hns) {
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
    // The program's session GUID: copied into the client, then read
    // again for the key, as before.
    if !session.is_null() {
        locked_field!(s.state, State.session).write(session.read());
    }
    let sguid = if session.is_null() { [0; 16] } else { session.read() };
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
    let h = match session::with(|t| t.join(&key, mix.channels, o.addr())) {
        Ok(h) => h,
        Err(e) => {
            let _ = base::call(&[sel::CLOSE, opened.id]);
            return e;
        }
    };
    locked_field!(s.state, State.session_handle).write(h.to_raw());
    locked_field!(s.state, State.period).write(engine.period_frames(w.rate));
    locked_field!(s.state, State.id).write(opened.id);
    locked_field!(s.state, State.capacity).write(opened.capacity);
    // The client's until its last `Release`.
    locked_field!(s.state, State.buffer).write(GuestPtr::new(buffer.into_raw()));
    locked_field!(s.state, State.latency).write(engine.period_hns() as u64);
    s.set_wave(&w);
    s.initialized_with(flags, w.channels);
    // A session whose volume was changed already applies to the new
    // stream (D489 item 5).
    let _ = apply_volumes(o, &mut s);
    hr::S_OK
}

/// `HRESULT Initialize(AUDCLNT_SHAREMODE, DWORD, REFERENCE_TIME,
/// REFERENCE_TIME, const WAVEFORMATEX *, LPCGUID)`: `hnsPeriodicity` is
/// ignored in shared mode (D483 item 5).
extern "system" fn initialize_m(
    this: GuestPtr<AudioClient>,
    mode: u32,
    flags: u32,
    hns: i64,
    _period: i64,
    fmt: GuestPtr<WaveFormatEx>,
    session: GuestPtr<Guid>,
) -> u32 {
    initialize(this, mode, flags, hns, fmt, session)
}

extern "system" fn get_buffer_size(this: GuestPtr<AudioClient>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let s = this.lock();
    match s.query() {
        Ok(()) => {
            out.write(s.capacity());
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `HRESULT GetStreamLatency(REFERENCE_TIME *)`: one engine period;
/// `AUDCLNT_E_DEVICE_INVALIDATED` after a second Initialize (D526).
extern "system" fn get_stream_latency(this: GuestPtr<AudioClient>, out: GuestPtr<u64>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let s = this.lock();
    match s.latency() {
        Ok(()) => {
            out.write(locked_field!(s.state, State.latency).read());
            hr::S_OK
        }
        Err(h) => h,
    }
}

extern "system" fn get_current_padding(this: GuestPtr<AudioClient>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let mut s = this.lock();
    if let Err(h) = s.query() {
        return h;
    }
    match stream_status(&mut s) {
        // A capture client's padding is its next packet (D488 item 3).
        Ok(st) if flow_of(this) == Flow::Capture => {
            out.write(s.next_packet(st.padding, s.period()));
            hr::S_OK
        }
        Ok(st) => {
            out.write(st.padding);
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `HRESULT IsFormatSupported(AUDCLNT_SHAREMODE, const WAVEFORMATEX *,
/// WAVEFORMATEX **)` (D484 item 4).
extern "system" fn is_format_supported(
    this: GuestPtr<AudioClient>,
    mode: u32,
    fmt: GuestPtr<WaveFormatEx>,
    closest: GuestPtr<GuestPtr<WaveFormatEx>>,
) -> u32 {
    if !closest.is_null() {
        closest.write(GuestPtr::null());
    }
    if let Err(h) = format::is_format_supported_args(mode, !fmt.is_null(), !closest.is_null()) {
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
extern "system" fn get_mix_format(this: GuestPtr<AudioClient>, out: GuestPtr<GuestPtr<WaveFormatEx>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    match endpoint(this) {
        Ok((mix, _)) => give_format(&mix, out),
        Err(h) => h,
    }
}

/// `HRESULT GetDevicePeriod(REFERENCE_TIME *, REFERENCE_TIME *)` (D483
/// item 5): E_POINTER only when both are NULL.
extern "system" fn get_device_period(
    this: GuestPtr<AudioClient>,
    default: GuestPtr<u64>,
    minimum: GuestPtr<u64>,
) -> u32 {
    if default.is_null() && minimum.is_null() {
        return hr::E_POINTER;
    }
    let (_, engine) = match endpoint(this) {
        Ok(m) => m,
        Err(h) => return h,
    };
    let p = engine.period_hns() as u64;
    for out in [default, minimum] {
        if !out.is_null() {
            out.write(p);
        }
    }
    hr::S_OK
}

extern "system" fn start(this: GuestPtr<AudioClient>) -> u32 {
    let mut s = this.lock();
    if let Err(h) = s.start() {
        return h;
    }
    let answer = base::call(&[sel::START_STREAM, s.id()]);
    let h = stream_code(&mut s, answer);
    if h == hr::S_OK {
        s.started();
        if let Some(sh) = s.session() {
            session::with(|t| t.set_running(sh, true));
        }
    }
    h
}

extern "system" fn stop(this: GuestPtr<AudioClient>) -> u32 {
    let mut s = this.lock();
    match s.stop() {
        Err(h) => h,
        Ok(false) => hr::S_FALSE,
        Ok(true) => {
            // An invalidated stream plays nothing: the client is stopped
            // either way (D483 item 3).
            let answer = base::call(&[sel::STOP_STREAM, s.id()]);
            let h = stream_code(&mut s, answer);
            if h == hr::S_OK || s.invalidated {
                s.stopped();
                if let Some(sh) = s.session() {
                    session::with(|t| t.set_running(sh, false));
                }
                hr::S_OK
            } else {
                h
            }
        }
    }
}

extern "system" fn reset(this: GuestPtr<AudioClient>) -> u32 {
    let mut s = this.lock();
    match s.reset() {
        Err(h) => h,
        // S_OK, not the page's S_FALSE (D519: native run r5
        // `render-reset-fresh 0x0`, `m9_wasapi`'s `Reset again got 0x0`);
        // nothing to reset in the stream.
        Ok(ResetAction::AlreadyReset) => hr::S_OK,
        Ok(ResetAction::Reset) => {
            // The device position goes on across a Reset (D517): keep the
            // epoch's frames, read before the RESET zeroes them.
            let kept = stream_status(&mut s).map(|st| epoch_device_frames(this, &s, &st));
            let answer = base::call(&[sel::RESET, s.id()]);
            let h = stream_code(&mut s, answer);
            if h == hr::S_OK {
                if let Ok(n) = kept {
                    let base = locked_field!(s.state, State.device_base);
                    base.write(base.read().saturating_add(n));
                }
                s.reset_done();
            }
            h
        }
    }
}

/// The frames of the current epoch at the device's rate (the stream's
/// rate when PipeWire reports none): what was played (render) or recorded
/// (capture), rounded down.
fn epoch_device_frames(o: GuestPtr<AudioClient>, s: &ClientGuard, st: &Status) -> u64 {
    let frames = if flow_of(o) == Flow::Capture { st.captured } else { st.consumed };
    let rate = s.wave().rate;
    client::convert_down(frames, rate, st.device_rate.unwrap_or(rate))
}

/// `HRESULT SetEventHandle(HANDLE)` (D485 item 4): EVENT keeps the event
/// object, so the DLL keeps no handle.
extern "system" fn set_event_handle(this: GuestPtr<AudioClient>, handle: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let mut s = this.lock();
    if let Err(h) = s.set_event(handle) {
        return h;
    }
    let h = base::code_with(base::call(&[sel::EVENT, s.id(), handle]), status::event_hresult);
    if h == hr::S_OK {
        s.event_set = true;
    }
    h
}

/// `HRESULT GetService(REFIID, void **)` (D486 item 1).
extern "system" fn get_service(
    this: GuestPtr<AudioClient>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    if iid.is_null() {
        return hr::E_POINTER;
    }
    let s = this.lock();
    let (what, session) = (s.service(&iid.read(), flow_of(this)), s.session());
    drop(s);
    match what {
        Err(h) => h,
        Ok(svc @ (Service::SimpleVolume | Service::ChannelVolume | Service::SessionControl)) => match session {
            Some(h) => sessobj::from_client(svc, h, out),
            None => hr::AUDCLNT_E_NOT_INITIALIZED,
        },
        Ok(svc @ (Service::Render | Service::Capture | Service::Clock)) => kept_service(this, svc, out),
        Ok(svc) => service::create(svc, this, out),
    }
}

/// The client's slot of a service kept while it lives: the buffer's or the
/// clock's.
fn slot_of(state: &GuestMutexGuard<State>, svc: Service) -> LockedPtr<'_, GuestPtr<ClientService>> {
    if svc == Service::Clock {
        locked_field!(state, State.clock_service)
    } else {
        locked_field!(state, State.buffer_service)
    }
}

/// The render or capture client, or the clock: the one alive, else a new
/// one (D517: native run r4 `render-getservice-twice same` while the first
/// was held; D519: run r5 `capture-getservice-twice same`,
/// `clock-getservice-twice same`). Under the client's lock, which the
/// service's last Release takes to clear the slot, so a service on its way
/// out (count 0) is never handed out again.
fn kept_service(o: GuestPtr<AudioClient>, svc: Service, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    let state = field!(o, AudioClient.state).lock();
    let slot = slot_of(&state, svc);
    let live = slot.read();
    if !live.is_null() && service::try_add_ref(live) {
        out.write(live.cast());
        return hr::S_OK;
    }
    let h = service::create(svc, o, out);
    if h == hr::S_OK {
        slot.write(out.read().cast());
    }
    h
}

/// The kept service `svc` of client `o` is going: forget it unless a newer
/// one took its place.
pub fn kept_service_gone(o: GuestPtr<AudioClient>, svc: GuestPtr<ClientService>) {
    let state = field!(o, AudioClient.state).lock();
    for slot in [slot_of(&state, Service::Render), slot_of(&state, Service::Clock)] {
        if slot.read() == svc {
            slot.write(GuestPtr::null());
        }
    }
}

// ------------------------------------------------------------ IAudioClient2

/// `HRESULT IsOffloadCapable(AUDIO_STREAM_CATEGORY, BOOL *)`: FALSE.
extern "system" fn is_offload_capable(_this: GuestPtr<AudioClient>, _category: u32, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(0);
    hr::S_OK
}

/// `HRESULT SetClientProperties(const AudioClientProperties *)` (D483
/// item 6).
extern "system" fn set_client_properties(this: GuestPtr<AudioClient>, props: GuestPtr<AudioClientProperties>) -> u32 {
    if props.is_null() {
        return hr::E_POINTER;
    }
    // The program's fields one at a time, in this order, as before:
    // cbSize, Options (16-byte form only), bIsOffload, then eCategory.
    let size = field!(props, AudioClientProperties.cb_size).read();
    let options = if size >= client::PROPERTIES_SIZE { field!(props, AudioClientProperties.options).read() } else { 0 };
    let s = this.lock();
    let offload = field!(props, AudioClientProperties.is_offload).read() as u32;
    match client::client_properties(s.initialized(), size, offload, options) {
        Ok(()) => {
            locked_field!(s.state, State.category).write(field!(props, AudioClientProperties.category).read());
            locked_field!(s.state, State.options).write(options);
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// A format as `Initialize` would take it, without opening anything.
fn checked_format(this: GuestPtr<AudioClient>, fmt: GuestPtr<WaveFormatEx>) -> Result<(Wave, Engine), u32> {
    if fmt.is_null() {
        return Err(hr::E_POINTER);
    }
    let (mix, engine) = endpoint(this)?;
    let w = format::initialize_format(read_format(fmt), &mix, true)?;
    Ok((w, engine))
}

/// `HRESULT GetBufferSizeLimits(const WAVEFORMATEX *, BOOL,
/// REFERENCE_TIME *, REFERENCE_TIME *)` (D483 item 6).
extern "system" fn get_buffer_size_limits(
    this: GuestPtr<AudioClient>,
    fmt: GuestPtr<WaveFormatEx>,
    _event: u32,
    min: GuestPtr<u64>,
    max: GuestPtr<u64>,
) -> u32 {
    if min.is_null() || max.is_null() {
        return hr::E_POINTER;
    }
    match checked_format(this, fmt) {
        Ok((w, engine)) => {
            let (lo, hi) = engine.buffer_limits(w.rate);
            min.write(lo as u64);
            max.write(hi as u64);
            hr::S_OK
        }
        Err(h) => h,
    }
}

// ------------------------------------------------------------ IAudioClient3

/// `HRESULT GetSharedModeEnginePeriod(const WAVEFORMATEX *, UINT32 *,
/// UINT32 *, UINT32 *, UINT32 *)` (D483 item 7): one period.
extern "system" fn get_shared_mode_engine_period(
    this: GuestPtr<AudioClient>,
    fmt: GuestPtr<WaveFormatEx>,
    default: GuestPtr<u32>,
    fundamental: GuestPtr<u32>,
    min: GuestPtr<u32>,
    max: GuestPtr<u32>,
) -> u32 {
    if default.is_null() || fundamental.is_null() || min.is_null() || max.is_null() {
        return hr::E_POINTER;
    }
    match checked_format(this, fmt) {
        Ok((w, engine)) => {
            let p = engine.period_frames(w.rate);
            for out in [default, fundamental, min, max] {
                out.write(p);
            }
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `HRESULT GetCurrentSharedModeEnginePeriod(WAVEFORMATEX **, UINT32 *)`.
extern "system" fn get_current_shared_mode_engine_period(
    this: GuestPtr<AudioClient>,
    pp: GuestPtr<GuestPtr<WaveFormatEx>>,
    period: GuestPtr<u32>,
) -> u32 {
    if pp.is_null() || period.is_null() {
        return hr::E_POINTER;
    }
    pp.write(GuestPtr::null());
    match endpoint(this) {
        Ok((mix, engine)) => {
            period.write(engine.period_frames(mix.rate));
            give_format(&mix, pp)
        }
        Err(h) => h,
    }
}

/// `HRESULT InitializeSharedAudioStream(DWORD, UINT32, const WAVEFORMATEX
/// *, LPCGUID)` (D483 item 7): Initialize in shared mode with a duration
/// of 0, after the flag and period checks.
extern "system" fn initialize_shared_audio_stream(
    this: GuestPtr<AudioClient>,
    flags: u32,
    period: u32,
    fmt: GuestPtr<WaveFormatEx>,
    session: GuestPtr<Guid>,
) -> u32 {
    if this.lock().initialized() {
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
pub fn get_buffer(o: GuestPtr<AudioClient>, frames: u32, out: GuestPtr<GuestPtr<u8>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let mut s = o.lock();
    let h = match s.get_buffer(frames) {
        // 0 frames: S_OK with NULL written (D517: native run r4
        // `render-getbuffer-zero 0x0 null`), nothing checked out.
        Ok(false) => {
            out.write(GuestPtr::null());
            return hr::S_OK;
        }
        Ok(true) => match stream_status(&mut s) {
            Ok(st) => {
                let capacity = s.capacity();
                match s.check_out(frames, capacity, st.padding) {
                    Ok(()) => {
                        out.write(s.buffer());
                        return hr::S_OK;
                    }
                    Err(h) => h,
                }
            }
            Err(h) => h,
        },
        Err(h) => h,
    };
    out.write(GuestPtr::null());
    h
}

/// IAudioRenderClient::ReleaseBuffer: one WRITE of the released frames.
pub fn release_buffer(o: GuestPtr<AudioClient>, frames: u32, flags: u32) -> u32 {
    let mut s = o.lock();
    match s.release_buffer(frames, flags) {
        Err(h) => h,
        Ok(Release::Nothing) => hr::S_OK,
        Ok(Release::Write { frames, silent }) => {
            let wflags = if silent { sel::SILENT } else { 0 };
            let answer = base::call(&[sel::WRITE, s.id(), s.buffer().addr(), u64::from(frames), wflags]);
            stream_code(&mut s, answer)
        }
    }
}

/// IAudioClock::GetFrequency: bytes per second (D486 item 3).
pub fn clock_frequency(o: GuestPtr<AudioClient>, out: GuestPtr<u64>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let s = o.lock();
    match s.query() {
        Ok(()) => {
            out.write(client::clock_frequency(&s.wave()));
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// The position in frames and its query time, monotonic within an epoch.
fn position(o: GuestPtr<AudioClient>, s: &mut ClientGuard) -> Result<(u64, Status), u32> {
    s.query()?;
    let st = stream_status(s)?;
    // Capture counts what PipeWire recorded (D488 item 8).
    let frames = if flow_of(o) == Flow::Capture { st.captured } else { st.consumed };
    Ok((s.position(st.epoch, frames), st))
}

/// IAudioClock::GetPosition: bytes, and STATUS's query time (100 ns).
pub fn clock_position(o: GuestPtr<AudioClient>, out: GuestPtr<u64>, qpc: GuestPtr<u64>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let mut s = o.lock();
    match position(o, &mut s) {
        Ok((frames, st)) => {
            out.write(client::clock_bytes(frames, &s.wave()));
            if !qpc.is_null() {
                qpc.write(st.query_time);
            }
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// IAudioClock2::GetDevicePosition: the position in frames of the
/// device rate since Initialize, Resets included, and `S_OK` before Start
/// too (D517: native run r4 `clock2-device-position-hr 0x0` with 19046
/// frames after a Stop and a Reset that took GetPosition back to 0;
/// `m9_wasapi`'s `GetDevicePosition before Start got 0x0`).
pub fn device_position(o: GuestPtr<AudioClient>, out: GuestPtr<u64>, qpc: GuestPtr<u64>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let mut s = o.lock();
    match position(o, &mut s) {
        Ok((frames, st)) => {
            let rate = s.wave().rate;
            let now = client::convert_down(frames, rate, st.device_rate.unwrap_or(rate));
            out.write(locked_field!(s.state, State.device_base).read().saturating_add(now));
            if !qpc.is_null() {
                qpc.write(st.query_time);
            }
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// IAudioStreamVolume::GetChannelCount.
pub fn channel_count(o: GuestPtr<AudioClient>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let s = o.lock();
    match s.query() {
        Ok(()) => {
            out.write(u32::from(s.channels));
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// The session's volume of the client (1.0 everywhere without one).
fn session_volume(s: &ClientGuard) -> ws::Volume {
    s.session().and_then(|h| session::with(|t| t.volume(h))).unwrap_or(ws::Volume::new(s.channels))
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
/// item 5): the per-channel factors and the scalar gain. A capture stream
/// gets none: its volumes are applied to the packets (D488 item 9).
fn apply_volumes(o: GuestPtr<AudioClient>, s: &mut ClientGuard) -> u32 {
    if flow_of(o) == Flow::Capture {
        return hr::S_OK;
    }
    let n = usize::from(s.channels).min(client::MAX_CHANNELS);
    let g = ws::render_gain(&s.volumes[..n], &session_volume(s));
    note_unmapped(g.unmapped);
    let mut factors = g.factors;
    let answer =
        base::call(&[sel::GAIN, s.id(), u64::from(g.scalar.to_bits()), ptr::addr_of(&mut factors), g.count as u64]);
    stream_code(s, answer)
}

/// A session level changed: the client's GAIN again (D489 item 5).
pub fn session_changed(o: GuestPtr<AudioClient>) {
    let mut s = o.lock();
    if s.initialized() && !s.invalidated {
        let _ = apply_volumes(o, &mut s);
    }
}

/// IAudioStreamVolume::SetChannelVolume.
pub fn set_channel_volume(o: GuestPtr<AudioClient>, i: u32, level: f32) -> u32 {
    let mut s = o.lock();
    let before = *s;
    match s.set_channel_volume(i, level) {
        Ok(()) => {
            let h = apply_volumes(o, &mut s);
            if h != hr::S_OK {
                s.volumes = before.volumes;
            }
            h
        }
        Err(h) => h,
    }
}

/// IAudioStreamVolume::GetChannelVolume.
pub fn channel_volume(o: GuestPtr<AudioClient>, i: u32, out: GuestPtr<f32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let s = o.lock();
    match s.channel_volume(i) {
        Ok(v) => {
            out.write(v);
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// IAudioStreamVolume::SetAllVolumes.
pub fn set_all_volumes(o: GuestPtr<AudioClient>, count: u32, levels: GuestPtr<f32>) -> u32 {
    if levels.is_null() {
        return hr::E_POINTER;
    }
    let mut v = [0f32; client::MAX_CHANNELS];
    let n = (count as usize).min(client::MAX_CHANNELS);
    for (l, given) in v[..n].iter_mut().zip(GuestSlice::new(levels, n).iter()) {
        *l = given;
    }
    let mut s = o.lock();
    // A count past 8 is past the channels: refused whole.
    let given = if count as usize > client::MAX_CHANNELS { &v[..0] } else { &v[..n] };
    let before = *s;
    match s.set_all_volumes(given) {
        Ok(()) => {
            let h = apply_volumes(o, &mut s);
            if h != hr::S_OK {
                s.volumes = before.volumes;
            }
            h
        }
        Err(h) => h,
    }
}

/// IAudioStreamVolume::GetAllVolumes.
pub fn all_volumes(o: GuestPtr<AudioClient>, count: u32, out: GuestPtr<f32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let s = o.lock();
    match s.all_volumes(count) {
        Ok(v) => {
            let levels = GuestSlice::new(out, v.len());
            for (i, &l) in v.iter().enumerate() {
                levels.set(i, l);
            }
            hr::S_OK
        }
        Err(h) => h,
    }
}

// ------------------------------------------------------------ IAudioCaptureClient (D488)

/// The next capture packet's size (`GetNextPacketSize`).
pub fn next_packet_size(o: GuestPtr<AudioClient>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let mut s = o.lock();
    if let Err(h) = s.query() {
        return h;
    }
    let ready = if s.held != 0 {
        0
    } else {
        match stream_status(&mut s) {
            Ok(st) => st.padding,
            Err(h) => return h,
        }
    };
    out.write(s.next_packet(ready, s.period()));
    hr::S_OK
}

/// `IAudioCaptureClient::GetBuffer` (D488 item 4).
pub fn capture_get_buffer(
    o: GuestPtr<AudioClient>,
    data: GuestPtr<GuestPtr<u8>>,
    frames: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    position: GuestPtr<u64>,
    qpc: GuestPtr<u64>,
) -> u32 {
    if data.is_null() || frames.is_null() || flags.is_null() {
        return hr::E_POINTER;
    }
    let mut s = o.lock();
    let (p, h) = match s.capture_get() {
        Err(h) => return h,
        Ok(CaptureGet::Kept) => (s.capture_kept(), hr::S_OK),
        Ok(CaptureGet::Read) => match read_packet(&mut s) {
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
    frames.write(p.frames);
    if p.frames == 0 {
        // AUDCLNT_S_BUFFER_EMPTY: NULL data, the flags and positions
        // untouched (D517: native run r4 `capture-getbuffer-empty
        // 0x8890001 null`, `-frames-flags 0 77`).
        data.write(GuestPtr::null());
    } else {
        flags.write(p.flags);
        data.write(s.buffer());
        if !position.is_null() {
            position.write(p.position);
        }
        if !qpc.is_null() {
            qpc.write(p.qpc);
        }
    }
    h
}

/// STATUS, READ of the next packet into the client's buffer, its position
/// and flags, and the volumes applied to the copy (D488 items 4 and 9).
fn read_packet(s: &mut ClientGuard) -> Result<CapturePacket, u32> {
    let st = stream_status(s)?;
    let n = s.next_packet(st.padding, s.period());
    let empty = CapturePacket { frames: 0, flags: 0, position: 0, qpc: 0 };
    if n == 0 {
        return Ok(empty);
    }
    let answer = base::call(&[sel::READ, s.id(), s.buffer().addr(), u64::from(n)]);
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
    let after = if discontinuity { stream_status(s).ok().map(|t| (t.captured, t.padding)) } else { None };
    let (position, flags) = client::capture_position(first, got, discontinuity, after);
    let w = s.wave();
    let n = usize::from(s.channels).min(client::MAX_CHANNELS);
    let (factors, unmapped) = ws::capture_factors(&s.volumes[..n], &session_volume(s));
    note_unmapped(unmapped);
    let len = got as usize * w.block_align() as usize;
    // D688 rule 7's named hot path: the packet scaled in place, under the
    // client's lock, with no packet checked out (`CaptureGet::Read`).
    ptr::capture_packet(s.buffer(), len, |packet| client::scale(packet, &w, &factors[..n]));
    Ok(CapturePacket { frames: got, flags, position, qpc: st.query_time })
}

/// `IAudioCaptureClient::ReleaseBuffer` (D488 item 5).
pub fn capture_release_buffer(o: GuestPtr<AudioClient>, frames: u32) -> u32 {
    let mut s = o.lock();
    match s.capture_release(frames) {
        Ok(()) => hr::S_OK,
        Err(h) => h,
    }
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
