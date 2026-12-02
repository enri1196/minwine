//! ActivateAudioInterfaceAsync (D493): the call's checks, the operation
//! object (IActivateAudioInterfaceAsyncOperation) and its completion
//! thread. The decisions are `wasapi::activate`'s; this module copies the
//! guest's path and parameters during the call, makes the operation and
//! the thread, and activates on that thread.
//!
//! Layout of the operation (heap): the vtable at 0, the reference count at
//! 8, the state at 12 (`PENDING`, then `COMPLETE`), the result at 16, the
//! aggregated free-threaded marshaler's inner IUnknown at 24, the activated
//! client at 32 (0 without one), the program's handler at 40 (one
//! reference held), the flow at 48, what to activate at 52 (0 refused at
//! the call, 1 following, 2 fixed), the endpoint's GUID at 56, the
//! parameters' answer at 72 (an HRESULT, 0 when they were accepted),
//! whether that answer is the left-out process loopback at 76 (D507), and
//! the vtable of the object's IUnknown at 80: QueryInterface for IUnknown
//! answers that pointer, not the operation's (D512: Windows' IUnknown is
//! another pointer than the operation, run r3's `m9_wasapi_activate`).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use wasapi::activate::{self as wa, Params, Refusal, Target};
use wasapi::device::Flow;
use wasapi::guid::{IID_IACTIVATEAUDIOINTERFACEASYNCOPERATION, IID_IAGILEOBJECT, IID_IMARSHAL, IID_IUNKNOWN};
use wasapi::hr;

use crate::base::{self, read_guid};
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, read_u16, read_u32, read_u64, write_u32, write_u64};
use crate::table::Table;
use crate::{client, f};

const REFS: u64 = 8;
const STATE: u64 = 12;
const RESULT: u64 = 16;
const FTM: u64 = 24;
const IFACE: u64 = 32;
const HANDLER: u64 = 40;
const FLOW: u64 = 48;
const KIND: u64 = 52;
const GUID: u64 = 56;
const PARAMS: u64 = 72;
const PARAMS_LOOPBACK: u64 = 76;
const IDENT: u64 = 80;
const SIZE: u64 = 88;

const KIND_REFUSED: u32 = 0;
const KIND_FOLLOWING: u32 = 1;
const KIND_FIXED: u32 = 2;

/// `IActivateAudioInterfaceCompletionHandler::ActivateCompleted`'s slot.
const ACTIVATE_COMPLETED: usize = 3;

static VTABLE: AtomicU64 = AtomicU64::new(0);
static VT_IDENT: AtomicU64 = AtomicU64::new(0);
/// 1 once the DLL is pinned for the completion threads (D493 item 5).
static PINNED: AtomicU32 = AtomicU32::new(0);

/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;
const COINIT_MULTITHREADED: u32 = 0;

/// The path's units, copied up to its NUL; one unit more than
/// `MAX_PATH_UNITS` when it is longer (refused whole, D493 item 6).
fn copy_path(p: u64, buf: &mut [u16; wa::MAX_PATH_UNITS + 1]) -> usize {
    let mut n = 0;
    while n < buf.len() {
        let c = read_u16(p + 2 * n as u64);
        if c == 0 {
            break;
        }
        buf[n] = c;
        n += 1;
    }
    n
}

/// The PROPVARIANT at `p` as D493 item 8 reads it: `vt` at 0,
/// `blob.cbSize` at 8, `blob.pBlobData` at 16, and a 12-byte blob's
/// activation type.
fn copy_params(p: u64) -> Params {
    if p == 0 {
        return Params::None;
    }
    let vt = read_u16(p);
    if vt != wa::VT_BLOB {
        return Params::Variant { vt, size: 0, data: false, kind: 0 };
    }
    let size = read_u32(p + 8);
    let data = read_u64(p + 16);
    let kind = if size == wa::ACTIVATION_PARAMS_SIZE && data != 0 { read_u32(data) } else { 0 };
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
    let h = ptr::call3(base::method(handler, 0), handler, ptr::addr_of(&mut g), ptr::addr_of(&mut o)) as u32;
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
    write_u64(out, 0);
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
    // violation) and never reaches a NULL check of a debug build;
    // black_box keeps the read.
    core::hint::black_box(read_u32(iid + 12));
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
    let Some(object) = HeapBlock::new_zeroed(SIZE) else {
        base::release(handler);
        return hr::E_OUTOFMEMORY;
    };
    let o = object.addr();
    write_u64(o, VTABLE.load(Ordering::Acquire));
    write_u64(o + IDENT, VT_IDENT.load(Ordering::Acquire));
    // The program's reference and the completion thread's.
    write_u32(o + REFS, 2);
    match plan {
        Ok(p) => {
            match p.target {
                Target::Following(flow) => {
                    write_u32(o + FLOW, flow.edataflow());
                    write_u32(o + KIND, KIND_FOLLOWING);
                }
                Target::Fixed(flow, g) => {
                    write_u32(o + FLOW, flow.edataflow());
                    write_u32(o + KIND, KIND_FIXED);
                    ptr::bytes_mut(o + GUID, 16).copy_from_slice(&g);
                }
            }
            if let Err(r) = p.params {
                write_u32(o + PARAMS, r.hr);
                write_u32(o + PARAMS_LOOPBACK, u32::from(r.loopback));
            }
        }
        Err(r) => {
            if r.loopback {
                note_loopback();
            }
            write_u32(o + KIND, KIND_REFUSED);
            write_u32(o + RESULT, r.hr);
        }
    }
    let inner = base::ftm(o);
    if inner == 0 {
        drop(object);
        base::release(handler);
        return hr::E_OUTOFMEMORY;
    }
    write_u64(o + FTM, inner);
    write_u64(o + HANDLER, handler);
    let o = base::counted(object);
    pin();
    let t = k::CreateThread(0, 0, f!(worker), o, 0, 0);
    if t == 0 {
        // No completion will come: both references go now.
        release(o);
        release(o);
        return hr::E_OUTOFMEMORY;
    }
    k::CloseHandle(t);
    write_u64(out, o);
    hr::S_OK
}

/// The activation itself, on the completion thread: the device, then the
/// parameters, then the client (D507). The client into `*iface`.
fn activate(o: u64, iface: &mut u64) -> u32 {
    let kind = read_u32(o + KIND);
    if kind == KIND_REFUSED {
        return read_u32(o + RESULT);
    }
    let flow = Flow::from_direction(read_u32(o + FLOW)).unwrap_or(Flow::Render);
    let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
    let state = if kind == KIND_FOLLOWING {
        t.default(flow).map(|e| e.state)
    } else {
        let g = read_guid(o + GUID);
        t.find(flow, &g).and_then(|i| t.get(i)).map(|e| e.state)
    };
    drop(t);
    let params = match read_u32(o + PARAMS) {
        0 => Ok(()),
        h => Err(Refusal { hr: h, loopback: read_u32(o + PARAMS_LOOPBACK) != 0 }),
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
        client::create(flow, &read_guid(o + GUID), ptr::addr_of(&mut c))
    };
    if h == hr::S_OK {
        *iface = c;
    }
    h
}

/// The completion thread (D493 item 5): the MTA, the activation, the
/// result stored, then the handler called once.
extern "system" fn worker(o: u64) -> u32 {
    // minwine's own thread: its MTA is not the program's (D561).
    k::minwine_com_internal_thread();
    let init = k::CoInitializeEx(0, COINIT_MULTITHREADED);
    let mut iface = 0u64;
    let h = activate(o, &mut iface);
    write_u32(o + RESULT, h);
    write_u64(o + IFACE, iface);
    // Complete from here: GetActivateResult answers (SeqCst store).
    ptr::store_u32(o + STATE, wa::COMPLETE);
    let handler = read_u64(o + HANDLER);
    ptr::call2(base::method(handler, ACTIVATE_COMPLETED), handler, o);
    release(o);
    if !hr::failed(init) {
        k::CoUninitialize();
    }
    0
}

// ------------------------------------------------------------ IActivateAudioInterfaceAsyncOperation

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
    let p = if g == IID_IUNKNOWN {
        this + IDENT
    } else if g == IID_IACTIVATEAUDIOINTERFACEASYNCOPERATION {
        this
    } else {
        write_u64(out, 0);
        return hr::E_NOINTERFACE;
    };
    add_ref(this);
    write_u64(out, p);
    hr::S_OK
}

// The object's IUnknown (D512): the same object 80 bytes in.

extern "system" fn ident_query_interface(this: u64, iid: u64, out: u64) -> u32 {
    query_interface(this - IDENT, iid, out)
}

extern "system" fn ident_add_ref(this: u64) -> u32 {
    add_ref(this - IDENT)
}

extern "system" fn ident_release(this: u64) -> u32 {
    release(this - IDENT)
}

extern "system" fn add_ref(this: u64) -> u32 {
    ptr::fetch_add_u32(this + REFS, 1).wrapping_add(1)
}

/// The last reference releases the client, the handler and the marshaler.
extern "system" fn release(this: u64) -> u32 {
    let n = ptr::fetch_add_u32(this + REFS, u32::MAX).wrapping_sub(1);
    if n == 0 {
        let c = read_u64(this + IFACE);
        if c != 0 {
            base::release(c);
        }
        base::release(read_u64(this + HANDLER));
        base::release(read_u64(this + FTM));
        base::free_object(this);
    }
    n
}

/// A u64 or u32 stored at a guest pointer, its last byte first: a NULL
/// pointer faults at a non-zero address (an access violation in the
/// caller, as on Windows, D512), never at a debug build's NULL check.
fn store_u64(p: u64, v: u64) {
    ptr::write_u8(p + 7, (v >> 56) as u8);
    write_u64(p, v);
}

fn store_u32(p: u64, v: u32) {
    ptr::write_u8(p + 3, (v >> 24) as u8);
    write_u32(p, v);
}

/// `HRESULT GetActivateResult(HRESULT *activateResult, IUnknown
/// **activatedInterface)` (D493 item 4, amended by D507 and D512): the
/// interface is written first, then the result; NULL pointers fault.
extern "system" fn get_activate_result(this: u64, result: u64, out: u64) -> u32 {
    if let Err(h) = wa::get_result(ptr::load_u32(this + STATE)) {
        // Before the completion: the interface NULL, the result untouched
        // (D507).
        store_u64(out, 0);
        return h;
    }
    let h = read_u32(this + RESULT);
    let c = read_u64(this + IFACE);
    if c != 0 && !hr::failed(h) {
        store_u64(out, c);
        base::add_ref(c);
    } else {
        store_u64(out, 0);
    }
    store_u32(result, h);
    hr::S_OK
}

pub fn init() -> bool {
    let v = base::vtable(&[f!(query_interface), f!(add_ref), f!(release), f!(get_activate_result)]);
    VTABLE.store(v, Ordering::Release);
    let i = base::vtable(&[f!(ident_query_interface), f!(ident_add_ref), f!(ident_release)]);
    VT_IDENT.store(i, Ordering::Release);
    v != 0 && i != 0
}
