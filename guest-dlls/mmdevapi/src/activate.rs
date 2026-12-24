//! ActivateAudioInterfaceAsync (D493): the call's checks, the operation
//! object (IActivateAudioInterfaceAsyncOperation) and its completion
//! thread. The decisions are `wasapi::activate`'s; this module copies the
//! guest's path and parameters during the call, makes the operation and
//! the thread, and activates on that thread.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;
use nt_types::abi::{
    AudioClientActivationParams, Guid as AbiGuid, IActivateAudioInterfaceAsyncOperationVtbl,
    IActivateAudioInterfaceCompletionHandlerVtbl, IUnknownVtbl, PropVariant,
};
use wasapi::activate::{self as wa, Params, Refusal, Target};
use wasapi::device::Flow;
use wasapi::guid::{IID_IACTIVATEAUDIOINTERFACEASYNCOPERATION, IID_IAGILEOBJECT, IID_IMARSHAL, IID_IUNKNOWN};
use wasapi::hr;

use crate::base::{self, read_guid};
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, vtbl, write_ptr};
use crate::table::Table;
use crate::{client, f};

nt_types::abi_struct! {
    // Before: `REFS` 8, `STATE` 12, `RESULT` 16, `FTM` 24, `IFACE` 32,
    // `HANDLER` 40, `FLOW` 48, `KIND` 52, `GUID` 56, `PARAMS` 72,
    // `PARAMS_LOOPBACK` 76, `IDENT` 80 and `SIZE` 88.
    #[layout(size = 88, no_padding)]
    /// The operation: a zeroed 88-byte process-heap block whose address
    /// the program holds as its IActivateAudioInterfaceAsyncOperation
    /// pointer, and plus 80 as its IUnknown: QueryInterface for IUnknown
    /// answers that pointer, not the operation's (D512: Windows' IUnknown
    /// is another pointer than the operation, run r3's
    /// `m9_wasapi_activate`). The program and the completion thread reach
    /// it, so it is reached only through `GuestPtr` projections; `refs`
    /// changes and `state` is stored only atomically, through their
    /// fields' addresses. The hole is never written (zero).
    #[repr(C)]
    pub struct Operation {
        pub vtbl: u64 = 0,
        pub refs: u32 = 8,
        /// `PENDING`, then `COMPLETE` (a SeqCst store).
        pub state: u32 = 12,
        /// The activation's HRESULT.
        pub result: u32 = 16,
        pub _reserved: u32 = 20,
        /// The aggregated free-threaded marshaler's inner IUnknown.
        pub ftm: u64 = 24,
        /// The activated client (0 without one).
        pub iface: u64 = 32,
        /// The program's handler, one reference held.
        pub handler: u64 = 40,
        /// The endpoint's `EDataFlow`.
        pub flow: u32 = 48,
        /// What to activate: [`KIND_REFUSED`] at the call,
        /// [`KIND_FOLLOWING`] or [`KIND_FIXED`].
        pub kind: u32 = 52,
        /// A fixed activation's endpoint GUID.
        pub guid: AbiGuid = 56,
        /// The parameters' answer: an HRESULT, 0 when they were accepted.
        pub params: u32 = 72,
        /// Whether that answer is the left-out process loopback (D507).
        pub params_loopback: u32 = 76,
        /// The vtable of the object's IUnknown (that pointer).
        pub vt_ident: u64 = 80,
    }
}

/// The IUnknown pointer's offset in the object (D512).
const IDENT: u64 = offset_of!(Operation, vt_ident) as u64;

const KIND_REFUSED: u32 = 0;
const KIND_FOLLOWING: u32 = 1;
const KIND_FIXED: u32 = 2;

static VTABLE: AtomicU64 = AtomicU64::new(0);
static VT_IDENT: AtomicU64 = AtomicU64::new(0);
/// Operation `o`'s fields.
fn at(o: u64) -> GuestPtr<Operation> {
    GuestPtr::new(o)
}

/// The reference count's address, for its atomic updates.
fn refs(o: u64) -> u64 {
    field!(at(o), Operation.refs).addr()
}

/// 1 once the DLL is pinned for the completion threads (D493 item 5).
static PINNED: AtomicU32 = AtomicU32::new(0);

/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;
const COINIT_MULTITHREADED: u32 = 0;

/// The path's units, copied up to its NUL; one unit more than
/// `MAX_PATH_UNITS` when it is longer (refused whole, D493 item 6).
fn copy_path(p: u64, buf: &mut [u16; wa::MAX_PATH_UNITS + 1]) -> usize {
    let path = GuestPtr::<u16>::new(p);
    let mut n = 0;
    while n < buf.len() {
        let c = path.add(n).read();
        if c == 0 {
            break;
        }
        buf[n] = c;
        n += 1;
    }
    n
}

/// The PROPVARIANT at `p` as D493 item 8 reads it, one field at a time in
/// this order: `vt`, `blob.cbSize` (the union's first `ULONG`),
/// `blob.pBlobData`, and a 12-byte blob's activation type.
fn copy_params(p: u64) -> Params {
    if p == 0 {
        return Params::None;
    }
    let pv = GuestPtr::<PropVariant>::new(p);
    let vt = field!(pv, PropVariant.vt).read();
    if vt != wa::VT_BLOB {
        return Params::Variant { vt, size: 0, data: false, kind: 0 };
    }
    let size = field!(pv, PropVariant.value).cast::<u32>().read();
    let data = nt_types::wide(field!(pv, PropVariant.data).read());
    let blob = GuestPtr::<AudioClientActivationParams>::new(data);
    let kind = if size == wa::ACTIVATION_PARAMS_SIZE && data != 0 {
        field!(blob, AudioClientActivationParams.activation_type).read()
    } else {
        0
    };
    Params::Variant { vt, size, data: data != 0, kind }
}

fn note_loopback() {
    base::once(
        512,
        &[b"restriction wasapi-process-loopback absent: ActivateAudioInterfaceAsync refused process-loopback capture with E_INVALIDARG (D477, D493)"],
    );
}

/// The DLL is pinned before the first completion thread starts.
fn pin() {
    if PINNED.swap(1, Ordering::AcqRel) != 0 {
        return;
    }
    // Not counted by DllCanUnloadNow (D512).
    let mut module = 0u64;
    k::GetModuleHandleExW(PIN_FROM_ADDRESS, f!(worker), ptr::addr_of(&mut module));
}

/// Does `handler` answer `iid`? The reference it gives is released.
fn answers(handler: u64, iid: wasapi::guid::Guid) -> bool {
    let mut g = iid;
    let mut o = 0u64;
    let h = base::query_interface(handler, ptr::addr_of(&mut g), ptr::addr_of(&mut o));
    if o != 0 {
        base::release(o);
    }
    h == hr::S_OK && o != 0
}

/// `HRESULT ActivateAudioInterfaceAsync(LPCWSTR, REFIID, PROPVARIANT *,
/// IActivateAudioInterfaceCompletionHandler *,
/// IActivateAudioInterfaceAsyncOperation **)` (D493 items 2 to 9, as
/// amended by D507 and D512).
pub fn call(path: u64, iid: u64, params: u64, handler: u64, out: u64) -> u32 {
    // A NULL path or handler (E_INVALIDARG) or operation pointer
    // (E_POINTER): `*out` untouched (D507, D512).
    if let Err(h) = wa::call_args(path != 0, handler != 0, out != 0) {
        return h;
    }
    write_ptr(out, 0);
    // A handler that is not agile: no operation, no completion (D507).
    if let Err(h) = wa::agile(answers(handler, IID_IAGILEOBJECT), answers(handler, IID_IMARSHAL)) {
        return h;
    }
    // The operation's reference on the handler, taken before the IID is
    // read: a NULL IID faults with it held, as on Windows (D512: run r3
    // `async-null-handler-refs-after 2`). Held until the operation is freed
    // (D493 item 4).
    base::add_ref(handler);
    // Read at once: a NULL IID faults in the caller, as on Windows (D507).
    // Its last field first, so NULL faults at address 12 (an access
    // violation) and never reaches a NULL check of a debug build.
    base::touch_iid(iid);
    let iid = read_guid(iid);
    // Copied now: the program may free them once the call returns. A blob
    // that cannot be copied fails the call (D512).
    let params = copy_params(params);
    if let Err(h) = wa::copy_params(params) {
        base::release(handler);
        return h;
    }
    let mut units = [0u16; wa::MAX_PATH_UNITS + 1];
    let n = copy_path(path, &mut units);
    let plan = wa::plan(wa::parse_path(&units[..n]), params, &iid);
    let Some(object) = HeapBlock::new_zeroed(size_of::<Operation>() as u64) else {
        base::release(handler);
        return hr::E_OUTOFMEMORY;
    };
    let o = at(object.addr());
    field!(o, Operation.vtbl).write(VTABLE.load(Ordering::Acquire));
    field!(o, Operation.vt_ident).write(VT_IDENT.load(Ordering::Acquire));
    // The program's reference and the completion thread's.
    field!(o, Operation.refs).write(2);
    match plan {
        Ok(p) => {
            match p.target {
                Target::Following(flow) => {
                    field!(o, Operation.flow).write(flow.edataflow());
                    field!(o, Operation.kind).write(KIND_FOLLOWING);
                }
                Target::Fixed(flow, g) => {
                    field!(o, Operation.flow).write(flow.edataflow());
                    field!(o, Operation.kind).write(KIND_FIXED);
                    field!(o, Operation.guid).write(AbiGuid::from_bytes(g));
                }
            }
            if let Err(r) = p.params {
                field!(o, Operation.params).write(r.hr);
                field!(o, Operation.params_loopback).write(u32::from(r.loopback));
            }
        }
        Err(r) => {
            if r.loopback {
                note_loopback();
            }
            field!(o, Operation.kind).write(KIND_REFUSED);
            field!(o, Operation.result).write(r.hr);
        }
    }
    let inner = base::ftm(o.addr());
    if inner == 0 {
        drop(object);
        base::release(handler);
        return hr::E_OUTOFMEMORY;
    }
    field!(o, Operation.ftm).write(inner);
    field!(o, Operation.handler).write(handler);
    let o = base::counted(object);
    pin();
    let t = k::CreateThread(0, 0, f!(worker), o, 0, 0);
    if t == 0 {
        // No completion will come: both references go now.
        release(nt_types::narrow(o));
        release(nt_types::narrow(o));
        return hr::E_OUTOFMEMORY;
    }
    k::CloseHandle(t);
    write_ptr(out, o);
    hr::S_OK
}

/// The activation itself, on the completion thread: the device, then the
/// parameters, then the client (D507). The client into `*iface`.
fn activate(o: u64, iface: &mut u64) -> u32 {
    let op = at(o);
    let kind = field!(op, Operation.kind).read();
    if kind == KIND_REFUSED {
        return field!(op, Operation.result).read();
    }
    let flow = Flow::from_direction(field!(op, Operation.flow).read()).unwrap_or(Flow::Render);
    let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
    let state = if kind == KIND_FOLLOWING {
        t.default(flow).map(|e| e.state)
    } else {
        let g = field!(op, Operation.guid).read().to_bytes();
        t.find(flow, &g).and_then(|i| t.get(i)).map(|e| e.state)
    };
    drop(t);
    let params = match field!(op, Operation.params).read() {
        0 => Ok(()),
        h => Err(Refusal { hr: h, loopback: field!(op, Operation.params_loopback).read() != 0 }),
    };
    if let Err(r) = wa::finish(wa::device_result(state), params) {
        if r.loopback {
            note_loopback();
        }
        return r.hr;
    }
    let mut c = 0u64;
    let h = if kind == KIND_FOLLOWING {
        client::create_following(flow, ptr::addr_of(&mut c))
    } else {
        client::create(flow, &field!(op, Operation.guid).read().to_bytes(), ptr::addr_of(&mut c))
    };
    if h == hr::S_OK {
        *iface = c;
    }
    h
}

/// The completion thread (D493 item 5): the MTA, the activation, the
/// result stored, then the handler called once.
extern "system" fn worker(o: Ptr) -> u32 {
    let o = nt_types::wide(o);
    // minwine's own thread: its MTA is not the program's (D561).
    k::minwine_com_internal_thread();
    let init = k::CoInitializeEx(0, COINIT_MULTITHREADED);
    let mut iface = 0u64;
    let h = activate(o, &mut iface);
    let op = at(o);
    field!(op, Operation.result).write(h);
    field!(op, Operation.iface).write(iface);
    // Complete from here: GetActivateResult answers (SeqCst store).
    ptr::store_u32(field!(op, Operation.state).addr(), wa::COMPLETE);
    let handler = field!(op, Operation.handler).read();
    type Handler = IActivateAudioInterfaceCompletionHandlerVtbl;
    ptr::call2(nt_types::wide(field!(vtbl::<Handler>(handler), Handler.activate_completed).read()), handler, o);
    release(nt_types::narrow(o));
    if !hr::failed(init) {
        k::CoUninitialize();
    }
    0
}

// ------------------------------------------------------------ IActivateAudioInterfaceAsyncOperation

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
    if g == IID_IMARSHAL {
        return base::ftm_marshal(field!(at(this), Operation.ftm).read(), iid, out);
    }
    let p = if g == IID_IUNKNOWN {
        field!(at(this), Operation.vt_ident).addr()
    } else if g == IID_IACTIVATEAUDIOINTERFACEASYNCOPERATION {
        this
    } else {
        write_ptr(out, 0);
        return hr::E_NOINTERFACE;
    };
    add_ref(nt_types::narrow(this));
    write_ptr(out, p);
    hr::S_OK
}

// The object's IUnknown (D512): the same object 80 bytes in.

extern "system" fn ident_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    query_interface(nt_types::narrow(this - IDENT), nt_types::narrow(iid), nt_types::narrow(out))
}

extern "system" fn ident_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    add_ref(nt_types::narrow(this - IDENT))
}

extern "system" fn ident_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    release(nt_types::narrow(this - IDENT))
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(refs(this), 1).wrapping_add(1)
}

/// The last reference releases the client, the handler and the marshaler.
extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        let op = at(this);
        let c = field!(op, Operation.iface).read();
        if c != 0 {
            base::release(c);
        }
        base::release(field!(op, Operation.handler).read());
        base::release(field!(op, Operation.ftm).read());
        base::free_object(this);
    }
    n
}

/// A u64 or u32 stored at a guest pointer, its last byte first: a NULL
/// pointer faults at a non-zero address (an access violation in the
/// caller, as on Windows, D512), never at a debug build's NULL check. The
/// last byte's store is volatile (`ptr::write_u8`), so the compiler keeps
/// it although the whole store after it covers the byte.
fn store_ptr(p: u64, v: u64) {
    let out = GuestPtr::<Ptr>::new(p);
    let v = nt_types::narrow(v);
    ptr::write_u8(last_byte(out).addr(), (v >> (Ptr::BITS - 8)) as u8);
    out.write(v);
}

fn store_u32(p: u64, v: u32) {
    let out = GuestPtr::<u32>::new(p);
    ptr::write_u8(last_byte(out).addr(), (v >> 24) as u8);
    out.write(v);
}

/// The last byte of the `T` at `p`.
fn last_byte<T>(p: GuestPtr<T>) -> GuestPtr<u8> {
    p.cast::<u8>().add(size_of::<T>() - 1)
}

/// `HRESULT GetActivateResult(HRESULT *activateResult, IUnknown
/// **activatedInterface)` (D493 item 4, amended by D507 and D512): the
/// interface is written first, then the result; NULL pointers fault.
extern "system" fn get_activate_result(this: Ptr, result: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let result = nt_types::wide(result);
    let out = nt_types::wide(out);
    let op = at(this);
    if let Err(h) = wa::get_result(ptr::load_u32(field!(op, Operation.state).addr())) {
        // Before the completion: the interface NULL, the result untouched
        // (D507).
        store_ptr(out, 0);
        return h;
    }
    let h = field!(op, Operation.result).read();
    let c = field!(op, Operation.iface).read();
    if c != 0 && !hr::failed(h) {
        store_ptr(out, c);
        base::add_ref(c);
    } else {
        store_ptr(out, 0);
    }
    store_u32(result, h);
    hr::S_OK
}

pub fn init() -> bool {
    let v = base::vtable_of(IActivateAudioInterfaceAsyncOperationVtbl {
        unknown: base::unknown(f!(query_interface), f!(add_ref), f!(release)),
        get_activate_result: nt_types::narrow(f!(get_activate_result)),
    });
    VTABLE.store(v, Ordering::Release);
    let i =
        base::vtable_of::<IUnknownVtbl>(base::unknown(f!(ident_query_interface), f!(ident_add_ref), f!(ident_release)));
    VT_IDENT.store(i, Ordering::Release);
    v != 0 && i != 0
}
