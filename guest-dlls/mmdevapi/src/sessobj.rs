//! The session objects (D489): IAudioSessionControl with
//! IAudioSessionControl2, ISimpleAudioVolume, IChannelAudioVolume, and the
//! session manager (IAudioSessionManager with IAudioSessionManager2). The
//! decisions are `wasapi::session`'s; the table is `session`'s.

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;
use nt_types::abi::{Guid as AbiGuid, IChannelAudioVolumeVtbl, ISimpleAudioVolumeVtbl};

use wasapi::client::{MAX_CHANNELS, STREAMFLAGS_CROSSPROCESS, Service};
use wasapi::device::Flow;
use wasapi::guid::{
    Guid, IID_IAUDIOSESSIONCONTROL, IID_IAUDIOSESSIONCONTROL2, IID_IAUDIOSESSIONMANAGER, IID_IAUDIOSESSIONMANAGER2,
    IID_ICHANNELAUDIOVOLUME, IID_IMARSHAL, IID_ISIMPLEAUDIOVOLUME, IID_IUNKNOWN,
};
use wasapi::hr;
use wasapi::session::{self as ws, Handle, Key, Ref, Text};

use crate::base::{self, read_guid};
use crate::imports::{self as k, CoTaskBlock, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice, write_ptr, write_u32};
use crate::{client, f, session};

nt_types::abi_struct! {
    // Before: `REFS` 8, `KIND` 12, `SESSIONH` 16 and `SIZE` 24.
    #[layout(size = 24, no_padding)]
    /// A session object: a zeroed 24-byte process-heap block whose address
    /// the program holds as its interface pointer. The program may hold
    /// it, so it is reached only through `GuestPtr` projections; `refs`
    /// changes only atomically, through its field's address.
    #[repr(C)]
    pub struct SessionObject {
        pub vtbl: u64 = 0,
        /// At 8 in both kinds of object, as [`SessionManager`]'s.
        pub refs: u32 = 8,
        /// What it is: [`CONTROL`], [`SIMPLE`] or [`CHANNEL`].
        pub kind: u32 = 12,
        /// The session's handle.
        pub session: u64 = 16,
    }
}

nt_types::abi_struct! {
    // Before: `REFS` 8, `M_FLOW` 12, `M_GUID` 16, `M_FTM` 32 and `M_SIZE`
    // 40.
    #[layout(size = 40, no_padding)]
    /// A session manager: a zeroed 40-byte process-heap block whose address
    /// the program holds as its IAudioSessionManager (2) pointer, reached
    /// only through `GuestPtr` projections; `refs` changes only
    /// atomically, through its field's address.
    #[repr(C)]
    pub struct SessionManager {
        pub vtbl: u64 = 0,
        pub refs: u32 = 8,
        /// The endpoint's `EDataFlow` (where a session object has its kind).
        pub flow: u32 = 12,
        /// The endpoint's GUID.
        pub guid: AbiGuid = 16,
        /// The aggregated free-threaded marshaler's inner IUnknown.
        pub ftm: u64 = 32,
    }
}

const CONTROL: u32 = 1;
const SIMPLE: u32 = 2;
const CHANNEL: u32 = 3;

static VT_CONTROL: AtomicU64 = AtomicU64::new(0);
static VT_SIMPLE: AtomicU64 = AtomicU64::new(0);
static VT_CHANNEL: AtomicU64 = AtomicU64::new(0);
static VT_MANAGER: AtomicU64 = AtomicU64::new(0);

/// Session object `o`'s fields.
fn at(o: u64) -> GuestPtr<SessionObject> {
    GuestPtr::new(o)
}

/// Session manager `o`'s fields.
fn manager_at(o: u64) -> GuestPtr<SessionManager> {
    GuestPtr::new(o)
}

/// The reference count's address, for its atomic updates (at 8 in both
/// kinds of object).
fn refs(o: u64) -> u64 {
    field!(at(o), SessionObject.refs).addr()
}

/// A session manager's reference count's address.
fn m_refs(o: u64) -> u64 {
    field!(manager_at(o), SessionManager.refs).addr()
}

/// A new session object of `kind` for `h`, whose reference the caller
/// already took, into `out`.
fn make(kind: u32, h: Handle, out: u64) -> u32 {
    let vt = match kind {
        CONTROL => &VT_CONTROL,
        SIMPLE => &VT_SIMPLE,
        _ => &VT_CHANNEL,
    };
    let Some(object) = HeapBlock::new_zeroed(size_of::<SessionObject>() as u64) else {
        session::free_texts(session::with(|t| t.drop_ref(h, ref_of(kind))));
        return hr::E_OUTOFMEMORY;
    };
    let o = at(object.addr());
    field!(o, SessionObject.vtbl).write(vt.load(Ordering::Acquire));
    field!(o, SessionObject.refs).write(1);
    field!(o, SessionObject.kind).write(kind);
    field!(o, SessionObject.session).write(h.to_raw());
    write_ptr(out, base::counted(object));
    hr::S_OK
}

fn ref_of(kind: u32) -> Ref {
    if kind == CONTROL { Ref::Control } else { Ref::Object }
}

/// `IAudioClient::GetService` for a session object (D489 item 9).
pub fn from_client(svc: Service, h: Handle, out: u64) -> u32 {
    let kind = match svc {
        Service::SimpleVolume => SIMPLE,
        Service::ChannelVolume => CHANNEL,
        _ => CONTROL,
    };
    if let Err(e) = session::with(|t| t.add_ref(h, ref_of(kind))) {
        return e;
    }
    make(kind, h, out)
}

fn handle(this: u64) -> Handle {
    Handle::from_raw(field!(at(this), SessionObject.session).read())
        .unwrap_or(Handle::from_raw(u64::MAX).expect("non-zero"))
}

/// The event context at `p` (NULL: none).
fn context(p: u64) -> Option<Guid> {
    (p != 0).then(|| read_guid(p))
}

/// A session level changed: each of its clients gets a new GAIN (D489
/// item 5). The clients are referenced while they are called; one on its
/// way out is skipped.
fn push(h: Handle) {
    let mut members = [0u64; ws::MAX_MEMBERS];
    let mut n = 0;
    session::with(|t| {
        for c in t.members(h) {
            if client::try_add_ref(c) {
                members[n] = c;
                n += 1;
            }
        }
    });
    for &c in &members[..n] {
        client::session_changed(c);
        client::release(nt_types::narrow(c));
    }
}

// ------------------------------------------------------------ IUnknown of the session objects

extern "system" fn query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_ptr(out, 0);
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    let ok = match field!(at(this), SessionObject.kind).read() {
        CONTROL => [IID_IUNKNOWN, IID_IAUDIOSESSIONCONTROL, IID_IAUDIOSESSIONCONTROL2].contains(&g),
        SIMPLE => g == IID_IUNKNOWN || g == IID_ISIMPLEAUDIOVOLUME,
        _ => g == IID_IUNKNOWN || g == IID_ICHANNELAUDIOVOLUME,
    };
    if !ok {
        write_ptr(out, 0);
        return hr::E_NOINTERFACE;
    }
    add_ref(nt_types::narrow(this));
    write_ptr(out, this);
    hr::S_OK
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(refs(this), 1).wrapping_add(1)
}

extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        let kind = field!(at(this), SessionObject.kind).read();
        let h = handle(this);
        base::free_object(this);
        session::free_texts(session::with(|t| t.drop_ref(h, ref_of(kind))));
    }
    n
}

/// A NULL value pointer given to a session object's method (D517, amending
/// D489 items 3, 4 and 6): `HRESULT_FROM_WIN32(RPC_X_NULL_REF_POINTER)`,
/// Windows' answer through its session objects' calls into the audio
/// service. Native run r4's `m9_wasapi_session` got it from
/// `GetMasterVolume(NULL)`, `SetAllVolumes(n, NULL)`,
/// `SetDisplayName(NULL)` and `GetState(NULL)`; run r5 (D519) confirmed it
/// for `SetIconPath`, `Get/SetGroupingParam`, `GetMute` and
/// IChannelAudioVolume's getters (`sess2-null-*`). The notification methods
/// keep `E_POINTER` (r4 `sess-control-register-null`, `-unregister-null`),
/// and so do IAudioSessionControl2's (r5), the session manager's (to check),
/// and `GetDisplayName(NULL)` and `GetIconPath(NULL)` (r5
/// `sess2-null-getdisplayname`, `-geticonpath 0x80004003`).
const NULL_VALUE: u32 = hr::RPC_X_NULL_REF_POINTER;

// ------------------------------------------------------------ IAudioSessionControl (D489 item 6)

extern "system" fn get_state(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return NULL_VALUE;
    }
    match session::with(|t| t.state(handle(this))) {
        Ok(s) => {
            write_u32(out, s);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// The units of the DLL's NUL-terminated string at `p` (0: empty), each
/// read when it is reached.
fn units(p: u64) -> impl Iterator<Item = u16> + Clone {
    let s = if p == 0 { GuestSlice::new(GuestPtr::null(), 0) } else { ptr::wide_str(GuestPtr::new(p)) };
    s.iter()
}

fn get_text(this: u64, which: Text, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    // Copied under the table's lock: another Set may free the old string.
    let r = session::with(|t| t.text(handle(this), which).map(|p| CoTaskBlock::from_units(units(p))));
    match r {
        Ok(None) => {
            write_ptr(out, 0);
            hr::E_OUTOFMEMORY
        }
        Ok(Some(s)) => {
            write_ptr(out, s.into_raw());
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// A heap copy of the guest's string at `p`, with its NUL.
fn heap_string(p: u64) -> Option<HeapBlock> {
    let n = ptr::wcslen(p) as u64;
    let c = HeapBlock::new_zeroed(2 * (n + 1))?;
    ptr::copy(c.addr(), p, 2 * n);
    Some(c)
}

fn same(a: u64, b: u64) -> bool {
    units(a).eq(units(b))
}

fn set_text(this: u64, which: Text, value: u64, ctx: u64) -> u32 {
    if value == 0 {
        return NULL_VALUE;
    }
    let (Some(new), Some(copy)) = (heap_string(value), heap_string(value)) else {
        return hr::E_OUTOFMEMORY;
    };
    let ctx = context(ctx);
    let h = handle(this);
    let r = session::with(|t| {
        let old = t.text(h, which)?;
        if same(old, new.addr()) {
            return Ok(None);
        }
        t.set_text(h, which, new.addr(), copy.addr(), ctx).map(Some)
    });
    match r {
        Ok(Some(old)) => {
            // The table keeps the new text and the event's copy; the old
            // text is this call's to free.
            let _ = (new.into_raw(), copy.into_raw());
            session::free_text(old);
            hr::S_OK
        }
        Ok(None) => hr::S_OK,
        Err(e) => e,
    }
}

extern "system" fn get_display_name(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    get_text(this, Text::DisplayName, out)
}

extern "system" fn set_display_name(this: Ptr, value: Ptr, ctx: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let value = nt_types::wide(value);
    let ctx = nt_types::wide(ctx);
    set_text(this, Text::DisplayName, value, ctx)
}

extern "system" fn get_icon_path(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    get_text(this, Text::IconPath, out)
}

extern "system" fn set_icon_path(this: Ptr, value: Ptr, ctx: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let value = nt_types::wide(value);
    let ctx = nt_types::wide(ctx);
    set_text(this, Text::IconPath, value, ctx)
}

extern "system" fn get_grouping_param(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return NULL_VALUE;
    }
    match session::with(|t| t.grouping(handle(this))) {
        Ok(g) => {
            GuestPtr::<AbiGuid>::new(out).write(AbiGuid::from_bytes(g));
            hr::S_OK
        }
        Err(e) => e,
    }
}

extern "system" fn set_grouping_param(this: Ptr, param: Ptr, ctx: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let param = nt_types::wide(param);
    let ctx = nt_types::wide(ctx);
    if param == 0 {
        return NULL_VALUE;
    }
    let (g, ctx) = (read_guid(param), context(ctx));
    match session::with(|t| t.set_grouping(handle(this), &g, ctx)) {
        Ok(_) => hr::S_OK,
        Err(e) => e,
    }
}

extern "system" fn register_notification(this: Ptr, client: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let client = nt_types::wide(client);
    session::register(handle(this), client)
}

extern "system" fn unregister_notification(this: Ptr, client: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let client = nt_types::wide(client);
    if client == 0 {
        return hr::E_POINTER;
    }
    session::unregister(handle(this), client)
}

// ------------------------------------------------------------ IAudioSessionControl2 (D489 item 6)

const MAX_PATH: usize = 260;

fn identifier(this: u64, out: u64, instance: bool) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_ptr(out, 0);
    let key = match session::with(|t| t.check(handle(this)).map(|()| t.key(handle(this)))) {
        Ok(Some(k)) => k,
        Ok(None) => return hr::E_FAIL,
        Err(e) => return e,
    };
    let mut image = [0u16; MAX_PATH];
    let n = k::GetModuleFileNameW(0, ptr::addr_of(&mut image), MAX_PATH as u32) as usize;
    let pid = instance.then(k::GetCurrentProcessId);
    let mut text = [0u16; 512];
    let len = ws::identifier(&mut text, &key, &image[..n.min(MAX_PATH)], pid);
    let s = CoTaskBlock::from_units(text[..len].iter().copied());
    let ok = s.is_some();
    write_ptr(out, s.map_or(0, CoTaskBlock::into_raw));
    if ok { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

extern "system" fn get_session_identifier(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    identifier(this, out, false)
}

extern "system" fn get_session_instance_identifier(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    identifier(this, out, true)
}

extern "system" fn get_process_id(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    if let Err(e) = session::with(|t| t.check(handle(this))) {
        return e;
    }
    write_u32(out, k::GetCurrentProcessId());
    hr::S_OK
}

/// minwine has no system sounds session.
extern "system" fn is_system_sounds_session(_this: Ptr) -> u32 {
    hr::S_FALSE
}

extern "system" fn set_ducking_preference(this: Ptr, opt_out: u32) -> u32 {
    let this = nt_types::wide(this);
    match session::with(|t| t.set_duck_opt_out(handle(this), opt_out != 0)) {
        Ok(()) => hr::S_OK,
        Err(e) => e,
    }
}

// ------------------------------------------------------------ ISimpleAudioVolume (D489 item 3)

extern "system" fn set_master_volume(this: Ptr, level: f32, ctx: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let ctx = nt_types::wide(ctx);
    let (h, ctx) = (handle(this), context(ctx));
    match session::with(|t| t.set_master(h, level, ctx)) {
        Ok(changed) => {
            if changed {
                push(h);
            }
            hr::S_OK
        }
        Err(e) => e,
    }
}

extern "system" fn get_master_volume(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return NULL_VALUE;
    }
    match session::with(|t| t.get_volume(handle(this))) {
        Ok(v) => {
            write_u32(out, v.master.to_bits());
            hr::S_OK
        }
        Err(e) => e,
    }
}

extern "system" fn set_mute(this: Ptr, mute: u32, ctx: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let ctx = nt_types::wide(ctx);
    let (h, ctx) = (handle(this), context(ctx));
    match session::with(|t| t.set_mute(h, mute != 0, ctx)) {
        Ok(changed) => {
            if changed {
                push(h);
            }
            hr::S_OK
        }
        Err(e) => e,
    }
}

extern "system" fn get_mute(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return NULL_VALUE;
    }
    match session::with(|t| t.get_volume(handle(this))) {
        Ok(v) => {
            write_u32(out, u32::from(v.mute));
            hr::S_OK
        }
        Err(e) => e,
    }
}

// ------------------------------------------------------------ IChannelAudioVolume (D489 item 4)

extern "system" fn get_channel_count(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return NULL_VALUE;
    }
    match session::with(|t| t.get_volume(handle(this))) {
        Ok(v) => {
            write_u32(out, u32::from(v.channels));
            hr::S_OK
        }
        Err(e) => e,
    }
}

extern "system" fn set_channel_volume(this: Ptr, i: u32, level: f32, ctx: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let ctx = nt_types::wide(ctx);
    let (h, ctx) = (handle(this), context(ctx));
    match session::with(|t| t.set_channel(h, i, level, ctx)) {
        Ok(()) => {
            push(h);
            hr::S_OK
        }
        Err(e) => e,
    }
}

extern "system" fn get_channel_volume(this: Ptr, i: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return NULL_VALUE;
    }
    match session::with(|t| t.get_volume(handle(this))) {
        Ok(v) if i < u32::from(v.channels) => {
            write_u32(out, v.levels[i as usize].to_bits());
            hr::S_OK
        }
        Ok(_) => hr::E_INVALIDARG,
        Err(e) => e,
    }
}

extern "system" fn set_all_volumes(this: Ptr, count: u32, levels: Ptr, ctx: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let levels = nt_types::wide(levels);
    let ctx = nt_types::wide(ctx);
    if levels == 0 {
        return NULL_VALUE;
    }
    let mut v = [0f32; MAX_CHANNELS];
    let n = (count as usize).min(MAX_CHANNELS);
    // The program's `float[]`, one level at a time, as their bits.
    let given = GuestSlice::new(GuestPtr::<u32>::new(levels), n);
    for (l, bits) in v[..n].iter_mut().zip(given.iter()) {
        *l = f32::from_bits(bits);
    }
    // A count past 8 is past the channels: refused whole.
    let given = if count as usize > MAX_CHANNELS { &v[..0] } else { &v[..n] };
    let (h, ctx) = (handle(this), context(ctx));
    match session::with(|t| t.set_all(h, given, ctx)) {
        Ok(()) => {
            push(h);
            hr::S_OK
        }
        Err(e) => e,
    }
}

extern "system" fn get_all_volumes(this: Ptr, count: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return NULL_VALUE;
    }
    match session::with(|t| t.get_volume(handle(this))) {
        Ok(v) if count == u32::from(v.channels) => {
            let levels = GuestSlice::new(GuestPtr::<u32>::new(out), usize::from(v.channels));
            for (i, l) in v.levels[..usize::from(v.channels)].iter().enumerate() {
                levels.set(i, l.to_bits());
            }
            hr::S_OK
        }
        Ok(_) => hr::E_INVALIDARG,
        Err(e) => e,
    }
}

// ------------------------------------------------------------ the session manager (D489 item 8)

/// A new session manager for endpoint `guid` of `flow` into `out`.
pub fn manager(flow: Flow, guid: &Guid, out: u64) -> u32 {
    if let Err(e) = session::with(|t| t.manager_made(flow, guid)) {
        return e;
    }
    let Some(object) = HeapBlock::new_zeroed(size_of::<SessionManager>() as u64) else {
        session::with(|t| t.manager_freed(flow, guid));
        return hr::E_OUTOFMEMORY;
    };
    let o = manager_at(object.addr());
    field!(o, SessionManager.vtbl).write(VT_MANAGER.load(Ordering::Acquire));
    field!(o, SessionManager.refs).write(1);
    field!(o, SessionManager.flow).write(flow.edataflow());
    field!(o, SessionManager.guid).write(AbiGuid::from_bytes(*guid));
    let inner = base::ftm(o.addr());
    if inner == 0 {
        drop(object);
        session::with(|t| t.manager_freed(flow, guid));
        return hr::E_OUTOFMEMORY;
    }
    field!(o, SessionManager.ftm).write(inner);
    write_ptr(out, base::counted(object));
    hr::S_OK
}

fn m_flow(o: u64) -> Flow {
    Flow::from_direction(field!(manager_at(o), SessionManager.flow).read()).unwrap_or(Flow::Render)
}

/// A session manager's endpoint GUID.
fn m_guid(o: u64) -> Guid {
    field!(manager_at(o), SessionManager.guid).read().to_bytes()
}

extern "system" fn m_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_ptr(out, 0);
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IMARSHAL {
        return base::ftm_marshal(field!(manager_at(this), SessionManager.ftm).read(), iid, out);
    }
    if ![IID_IUNKNOWN, IID_IAUDIOSESSIONMANAGER, IID_IAUDIOSESSIONMANAGER2].contains(&g) {
        write_ptr(out, 0);
        return hr::E_NOINTERFACE;
    }
    m_add_ref(nt_types::narrow(this));
    write_ptr(out, this);
    hr::S_OK
}

extern "system" fn m_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(m_refs(this), 1).wrapping_add(1)
}

extern "system" fn m_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(m_refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        let (flow, guid) = (m_flow(this), m_guid(this));
        base::release(field!(manager_at(this), SessionManager.ftm).read());
        base::free_object(this);
        session::with(|t| t.manager_freed(flow, &guid));
    }
    n
}

/// GetAudioSessionControl and GetSimpleAudioVolume: the session made when
/// absent (D489 item 8).
fn by_guid(this: u64, session_guid: u64, cross: bool, kind: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_ptr(out, 0);
    let (flow, endpoint) = (m_flow(this), m_guid(this));
    let channels = match client::endpoint_of(flow, &endpoint) {
        Ok((mix, _)) => mix.channels,
        Err(e) => return e,
    };
    let key = Key { flow, endpoint, session: if session_guid == 0 { [0; 16] } else { read_guid(session_guid) }, cross };
    match session::with(|t| t.open(&key, channels, ref_of(kind))) {
        Ok(h) => make(kind, h, out),
        Err(e) => e,
    }
}

extern "system" fn get_audio_session_control(this: Ptr, guid: Ptr, flags: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let guid = nt_types::wide(guid);
    let out = nt_types::wide(out);
    by_guid(this, guid, flags & STREAMFLAGS_CROSSPROCESS != 0, CONTROL, out)
}

extern "system" fn get_simple_audio_volume(this: Ptr, guid: Ptr, cross: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let guid = nt_types::wide(guid);
    let out = nt_types::wide(out);
    by_guid(this, guid, cross != 0, SIMPLE, out)
}

fn not_provided(what: &[u8]) -> u32 {
    base::once(
        128,
        &[
            b"restriction wasapi-session-enumeration absent: IAudioSessionManager2::",
            what,
            b" answers E_NOTIMPL (D477, D489)",
        ],
    );
    hr::E_NOTIMPL
}

extern "system" fn get_session_enumerator(_this: Ptr, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out != 0 {
        write_ptr(out, 0);
    }
    not_provided(b"GetSessionEnumerator")
}

extern "system" fn register_session_notification(_this: Ptr, _client: Ptr) -> u32 {
    not_provided(b"RegisterSessionNotification")
}

extern "system" fn unregister_session_notification(_this: Ptr, _client: Ptr) -> u32 {
    not_provided(b"UnregisterSessionNotification")
}

extern "system" fn register_duck_notification(_this: Ptr, _id: Ptr, _client: Ptr) -> u32 {
    not_provided(b"RegisterDuckNotification")
}

extern "system" fn unregister_duck_notification(_this: Ptr, _client: Ptr) -> u32 {
    not_provided(b"UnregisterDuckNotification")
}

pub fn init() -> bool {
    let c = base::vtable(&[
        f!(query_interface),
        f!(add_ref),
        f!(release),
        f!(get_state),
        f!(get_display_name),
        f!(set_display_name),
        f!(get_icon_path),
        f!(set_icon_path),
        f!(get_grouping_param),
        f!(set_grouping_param),
        f!(register_notification),
        f!(unregister_notification),
        f!(get_session_identifier),
        f!(get_session_instance_identifier),
        f!(get_process_id),
        f!(is_system_sounds_session),
        f!(set_ducking_preference),
    ]);
    let s = base::vtable_of(ISimpleAudioVolumeVtbl {
        unknown: base::unknown(f!(query_interface), f!(add_ref), f!(release)),
        set_master_volume: nt_types::narrow(f!(set_master_volume)),
        get_master_volume: nt_types::narrow(f!(get_master_volume)),
        set_mute: nt_types::narrow(f!(set_mute)),
        get_mute: nt_types::narrow(f!(get_mute)),
    });
    let ch = base::vtable_of(IChannelAudioVolumeVtbl {
        unknown: base::unknown(f!(query_interface), f!(add_ref), f!(release)),
        get_channel_count: nt_types::narrow(f!(get_channel_count)),
        set_channel_volume: nt_types::narrow(f!(set_channel_volume)),
        get_channel_volume: nt_types::narrow(f!(get_channel_volume)),
        set_all_volumes: nt_types::narrow(f!(set_all_volumes)),
        get_all_volumes: nt_types::narrow(f!(get_all_volumes)),
    });
    let m = base::vtable(&[
        f!(m_query_interface),
        f!(m_add_ref),
        f!(m_release),
        f!(get_audio_session_control),
        f!(get_simple_audio_volume),
        f!(get_session_enumerator),
        f!(register_session_notification),
        f!(unregister_session_notification),
        f!(register_duck_notification),
        f!(unregister_duck_notification),
    ]);
    VT_CONTROL.store(c, Ordering::Release);
    VT_SIMPLE.store(s, Ordering::Release);
    VT_CHANNEL.store(ch, Ordering::Release);
    VT_MANAGER.store(m, Ordering::Release);
    c != 0 && s != 0 && ch != 0 && m != 0
}
