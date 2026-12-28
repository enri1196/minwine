//! The Dynamic Data Exchange Management Library (M11, P13, D1316): its
//! instances, strings, data handles and service names. The conversations are
//! in [`crate::old::ddeconv`].
//!
//! DDEML is the protocol of the WM_DDE_* messages with the windows hidden:
//! each instance has a message-only window ("MinwineDde", found by the
//! others by that name) that WM_DDE_INITIATE is sent to, and each side of a
//! conversation another one. A string handle is a global atom. The names of
//! the windows' classes are minwine's: Windows' are not documented. That a
//! string handle is an atom is not either; programs do not see it.
//!
//! State is the process's, behind one lock never held over a call to the
//! program or to a window. As Learn has it, only the thread that called
//! DdeInitialize uses an instance; another's calls fail.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use ::dde::names::{self, Name, Names};
use ::dde::{err, push, xtyp};
use nt_types::abi::{Msg, WndClassExW};
use nt_types::window::{self as op, dde as carried};
use nt_types::{Ptr, SPtr};

use crate::old::dde::{Bytes, atom_add, atom_delete, atom_keep, atom_name, copy_bytes};
use crate::old::ddeconv::{Connect, Conv};
use crate::old::imports::{self as k, HeapBlock, ProcessHeap};
use crate::old::ptr::{self, GuestFn, GuestPtr, GuestSlice, Monitor};
use crate::old::{call_e, dde as wire};

pub(crate) const HEAP: ProcessHeap = ProcessHeap::new();

const fn name<const N: usize>(s: &[u8]) -> [u16; N] {
    let mut out = [0u16; N];
    let mut i = 0;
    while i < s.len() {
        out[i] = s[i] as u16;
        i += 1;
    }
    out
}

pub(crate) const INSTANCE_CLASS: [u16; 11] = name(b"MinwineDde");
/// The conversation windows' classes: client or server, ANSI or Unicode.
pub(crate) const CONV_CLASSES: [[u16; 19]; 4] =
    [name(b"MinwineDdeClientA"), name(b"MinwineDdeClientW"), name(b"MinwineDdeServerA"), name(b"MinwineDdeServerW")];

/// Private messages of an instance's window: a service name of another
/// instance came or went (the two atoms, counted for this message), and a
/// conversation (wParam) may go on.
const NAME_CAME: u32 = 0x401;
const NAME_WENT: u32 = 0x402;
pub(crate) const GO_ON: u32 = 0x403;
/// The timer that looks for partners that died, and its period.
const TIMER: u64 = 1;
const TIMER_MS: u32 = 1000;

const CP_WINANSI: i32 = 1004;
const CP_WINUNICODE: i32 = 1200;
/// `CBR_BLOCK`.
pub(crate) const BLOCK: u64 = usize::MAX as u64;
const APPCLASS_MONITOR: u32 = 1;
const HDATA_APPOWNED: u32 = 1;

pub(crate) struct Instance {
    pub id: u32,
    pub thread: u32,
    pub callback: u64,
    pub unicode: bool,
    pub flags: u32,
    pub window: u64,
    pub error: u32,
    pub names: Names<ProcessHeap>,
    /// The string handles the program made, one entry for each time.
    strings: Vec<u16, ProcessHeap>,
    /// A synchronous transaction waits.
    pub waiting: bool,
    timer: bool,
}

/// What callers need of an instance, copied out.
#[derive(Clone, Copy)]
pub(crate) struct View {
    pub id: u32,
    pub callback: u64,
    pub unicode: bool,
    pub flags: u32,
    pub window: u64,
}

/// A data object.
struct Data {
    id: u64,
    instance: u32,
    block: HeapBlock,
    len: usize,
    format: u16,
    /// HDATA_APPOWNED: the program frees it, however often it is passed.
    owned: bool,
    /// Passed to a function or a callback: read-only from then on.
    passed: bool,
    /// The library's, for the length of a callback: DdeFreeDataHandle leaves
    /// it.
    lent: bool,
}

pub(crate) struct State {
    next: u32,
    pub instances: Vec<Instance, ProcessHeap>,
    pub convs: Vec<Conv, ProcessHeap>,
    pub connects: Vec<Connect, ProcessHeap>,
    /// Conversation lists and their instances.
    pub lists: Vec<(u64, u32), ProcessHeap>,
    data: Vec<Data, ProcessHeap>,
    /// The CONVCONTEXT of a client of another process, while its
    /// WM_DDE_INITIATE is handled.
    pub context: Vec<(u64, [u32; 9]), ProcessHeap>,
}

impl State {
    fn new() -> State {
        State {
            next: 0x1_0000,
            instances: Vec::new_in(HEAP),
            convs: Vec::new_in(HEAP),
            connects: Vec::new_in(HEAP),
            lists: Vec::new_in(HEAP),
            data: Vec::new_in(HEAP),
            context: Vec::new_in(HEAP),
        }
    }

    /// A new handle or identifier: never 0 or -1, and above every atom.
    pub fn id(&mut self) -> u32 {
        self.next = if self.next >= 0x7FFF_FFF0 { 0x1_0000 } else { self.next + 1 };
        self.next
    }

    pub fn instance(&mut self, id: u32) -> Option<&mut Instance> {
        self.instances.iter_mut().find(|i| i.id == id)
    }
}

static STATE: Monitor<Option<State>> = Monitor::new(None);

/// Run `f` on the library's state. Nothing `f` calls comes back here.
pub(crate) fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(s.get_or_insert_with(State::new))).expect("the DDEML state is not reentered")
}

/// Instance `id`, when it is this thread's.
pub(crate) fn view(id: u32) -> Option<View> {
    let me = k::GetCurrentThreadId();
    state(|s| {
        let i = s.instance(id).filter(|i| i.thread == me)?;
        Some(View { id: i.id, callback: i.callback, unicode: i.unicode, flags: i.flags, window: i.window })
    })
}

/// Note `error` for DdeGetLastError of instance `id`; 0 with it, the answer
/// of a call that failed.
pub(crate) fn fail(id: u32, error: u32) -> u64 {
    state(|s| {
        if let Some(i) = s.instance(id) {
            i.error = error;
        }
    });
    0
}

/// As [`fail`], for a call that names no instance: this thread's first.
pub(crate) fn fail_here(error: u32) -> u64 {
    let me = k::GetCurrentThreadId();
    state(|s| {
        if let Some(i) = s.instances.iter_mut().find(|i| i.thread == me) {
            i.error = error;
        }
    });
    0
}

/// Call the program's DdeCallback, unless the instance's flags keep the
/// transaction from it (then 0).
#[allow(clippy::too_many_arguments)]
pub(crate) fn callback(
    v: &View,
    kind: u32,
    format: u16,
    conv: u64,
    h1: u16,
    h2: u16,
    data: u64,
    d1: u64,
    d2: u64,
) -> u64 {
    if !names::wanted(v.flags, kind) {
        return 0;
    }
    let n = nt_types::narrow;
    nt_types::wide(
        GuestFn::<extern "system" fn(u32, u32, Ptr, Ptr, Ptr, Ptr, Ptr, Ptr) -> Ptr>::new(v.callback).call((
            kind,
            u32::from(format),
            n(conv),
            n(u64::from(h1)),
            n(u64::from(h2)),
            n(data),
            n(d1),
            n(d2),
        )),
    )
}

// ------------------------------------------------------------ data

/// A new data object with `bytes`; 0 without memory.
pub(crate) fn new_data(instance: u32, bytes: &[u8], format: u16, lent: bool) -> u64 {
    let Some(block) = HeapBlock::new((bytes.len() as u64).max(1)) else { return 0 };
    ptr::write_bytes(GuestPtr::new(block.addr()), bytes);
    let d = Data { id: 0, instance, block, len: bytes.len(), format, owned: false, passed: true, lent };
    add_data(d)
}

fn add_data(mut d: Data) -> u64 {
    state(|s| {
        d.id = u64::from(s.id());
        let id = d.id;
        if push(&mut s.data, d) { id } else { 0 }
    })
}

pub(crate) fn drop_data(id: u64) {
    // Out of the list first: the block is freed outside the lock.
    let _gone = state(|s| s.data.iter().position(|d| d.id == id).map(|at| s.data.swap_remove(at)));
}

/// The bytes and format of data object `id`, which the program passed on:
/// it is gone unless the program owns it.
pub(crate) fn pass_data(id: u64) -> Option<(Bytes, u16)> {
    let (at, len, format, owned) = state(|s| {
        let d = s.data.iter_mut().find(|d| d.id == id)?;
        d.passed = true;
        Some((d.block.addr(), d.len, d.format, d.owned))
    })?;
    let bytes = copy_bytes(at, len);
    if !owned {
        drop_data(id);
    }
    bytes.map(|b| (b, format))
}

/// `HDDEDATA DdeCreateDataHandle(DWORD, LPBYTE, DWORD, DWORD, HSZ, UINT,
/// UINT)`: `cb` bytes from `offset` on of the buffer; without a buffer the
/// object's bytes are 0.
#[unsafe(no_mangle)]
pub extern "system" fn DdeCreateDataHandle(
    instance: u32,
    source: Ptr,
    cb: u32,
    offset: u32,
    _item: Ptr,
    format: u32,
    flags: u32,
) -> u64 {
    if view(instance).is_none() || flags & !HDATA_APPOWNED != 0 {
        return fail(instance, err::INVALIDPARAMETER);
    }
    let source = nt_types::wide(source);
    let Some(block) = HeapBlock::new_zeroed(u64::from(cb).max(1)) else { return fail(instance, err::MEMORY_ERROR) };
    if source != 0 {
        ptr::copy(block.addr(), source + u64::from(offset), u64::from(cb));
    }
    let id = add_data(Data {
        id: 0,
        instance,
        block,
        len: cb as usize,
        format: format as u16,
        owned: flags & HDATA_APPOWNED != 0,
        passed: false,
        lent: false,
    });
    if id == 0 { fail(instance, err::MEMORY_ERROR) } else { id }
}

/// `HDDEDATA DdeAddData(HDDEDATA, LPBYTE, DWORD, DWORD)`: `cb` bytes at
/// `offset` of the object, which grows as it must. The handle stays the same.
#[unsafe(no_mangle)]
pub extern "system" fn DdeAddData(data: Ptr, source: Ptr, cb: u32, offset: u32) -> u64 {
    let (id, source) = (nt_types::wide(data), nt_types::wide(source));
    let Some((instance, at, len, passed)) =
        state(|s| s.data.iter().find(|d| d.id == id).map(|d| (d.instance, d.block.addr(), d.len, d.passed)))
    else {
        return fail_here(err::INVALIDPARAMETER);
    };
    let Some(end) = offset.checked_add(cb).filter(|_| !passed && (source != 0 || cb == 0)) else {
        return fail(instance, err::INVALIDPARAMETER);
    };
    let mut to = at;
    let mut grown = None;
    if end as usize > len {
        let Some(b) = HeapBlock::new_zeroed(u64::from(end)) else { return fail(instance, err::MEMORY_ERROR) };
        ptr::copy(b.addr(), at, len as u64);
        to = b.addr();
        grown = Some(b);
    }
    ptr::copy(to + u64::from(offset), source, u64::from(cb));
    if let Some(b) = grown {
        // The old block goes outside the lock.
        let _old = state(|s| {
            let d = s.data.iter_mut().find(|d| d.id == id)?;
            d.len = end as usize;
            Some(core::mem::replace(&mut d.block, b))
        });
    }
    id
}

/// `DWORD DdeGetData(HDDEDATA, LPBYTE, DWORD, DWORD)`: the bytes copied from
/// `offset` on, or without a buffer the object's size.
#[unsafe(no_mangle)]
pub extern "system" fn DdeGetData(data: Ptr, out: Ptr, max: u32, offset: u32) -> u32 {
    let (id, out) = (nt_types::wide(data), nt_types::wide(out));
    let Some((at, len)) = state(|s| s.data.iter().find(|d| d.id == id).map(|d| (d.block.addr(), d.len as u32))) else {
        return fail_here(err::INVALIDPARAMETER) as u32;
    };
    if out == 0 {
        return len;
    }
    let n = len.saturating_sub(offset).min(max);
    ptr::copy(out, at + u64::from(offset.min(len)), u64::from(n));
    n
}

/// `LPBYTE DdeAccessData(HDDEDATA, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeAccessData(data: Ptr, size: Ptr) -> u64 {
    let (id, size) = (nt_types::wide(data), nt_types::wide(size));
    let Some((at, len)) = state(|s| s.data.iter().find(|d| d.id == id).map(|d| (d.block.addr(), d.len as u32))) else {
        return fail_here(err::INVALIDPARAMETER);
    };
    if size != 0 {
        ptr::write_u32(size, len);
    }
    at
}

/// `BOOL DdeUnaccessData(HDDEDATA)`: the object stays where it is, so there
/// is nothing to undo.
#[unsafe(no_mangle)]
pub extern "system" fn DdeUnaccessData(data: Ptr) -> u32 {
    let id = nt_types::wide(data);
    if state(|s| s.data.iter().any(|d| d.id == id)) { 1 } else { fail_here(err::INVALIDPARAMETER) as u32 }
}

/// `BOOL DdeFreeDataHandle(HDDEDATA)`. A handle a callback was given is the
/// library's: freeing it there does nothing.
#[unsafe(no_mangle)]
pub extern "system" fn DdeFreeDataHandle(data: Ptr) -> u32 {
    let id = nt_types::wide(data);
    match state(|s| s.data.iter().find(|d| d.id == id).map(|d| d.lent)) {
        None => fail_here(err::INVALIDPARAMETER) as u32,
        Some(true) => 1,
        Some(false) => {
            drop_data(id);
            1
        }
    }
}

// ------------------------------------------------------------ strings

/// The string of a function is in UTF-16: by its code page when it is one of
/// the two Learn names, else by the function's own character set (inferred
/// for a code page that contradicts the function).
fn is_wide(code_page: i32, function: bool) -> bool {
    match code_page {
        CP_WINANSI => false,
        CP_WINUNICODE => true,
        _ => function,
    }
}

fn create_string(instance: u32, text: u64, code_page: i32, function: bool) -> u64 {
    if view(instance).is_none() || text == 0 {
        return fail(instance, err::INVALIDPARAMETER);
    }
    let converted = if is_wide(code_page, function) { None } else { crate::old::proc::a_to_w(text) };
    let at = converted.as_ref().map_or(text, |b| b.addr());
    let mut buf = [0u16; 256];
    let n = GuestSlice::new(GuestPtr::<u16>::new(at), 256).iter().position(|u| u == 0).unwrap_or(256);
    // At most 255 characters (Learn).
    let atom = if n == 256 {
        0
    } else {
        GuestSlice::new(GuestPtr::new(at), n).read_into(&mut buf[..n]);
        atom_add(&buf[..n])
    };
    if atom == 0 {
        return fail(instance, err::INVALIDPARAMETER);
    }
    if !state(|s| s.instance(instance).is_some_and(|i| push(&mut i.strings, atom))) {
        atom_delete(atom);
        return fail(instance, err::MEMORY_ERROR);
    }
    u64::from(atom)
}

/// `HSZ DdeCreateStringHandleW(DWORD, LPCWSTR, int)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeCreateStringHandleW(instance: u32, text: Ptr, code_page: i32) -> u64 {
    create_string(instance, nt_types::wide(text), code_page, true)
}

/// `HSZ DdeCreateStringHandleA(DWORD, LPCSTR, int)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeCreateStringHandleA(instance: u32, text: Ptr, code_page: i32) -> u64 {
    create_string(instance, nt_types::wide(text), code_page, false)
}

/// `BOOL DdeKeepStringHandle(DWORD, HSZ)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeKeepStringHandle(instance: u32, hsz: Ptr) -> u32 {
    let atom = nt_types::wide(hsz) as u16;
    if view(instance).is_none() || !atom_keep(atom) {
        return fail(instance, err::INVALIDPARAMETER) as u32;
    }
    if !state(|s| s.instance(instance).is_some_and(|i| push(&mut i.strings, atom))) {
        atom_delete(atom);
        return fail(instance, err::MEMORY_ERROR) as u32;
    }
    1
}

/// `BOOL DdeFreeStringHandle(DWORD, HSZ)`: one the program made or kept. One
/// a callback was only given is not its to free, and fails.
#[unsafe(no_mangle)]
pub extern "system" fn DdeFreeStringHandle(instance: u32, hsz: Ptr) -> u32 {
    let atom = nt_types::wide(hsz) as u16;
    let mine = view(instance).is_some()
        && state(|s| {
            let list = &mut s.instance(instance)?.strings;
            list.iter().position(|&a| a == atom).map(|at| list.swap_remove(at))
        })
        .is_some();
    if !mine {
        return fail(instance, err::INVALIDPARAMETER) as u32;
    }
    atom_delete(atom);
    1
}

/// `DWORD DdeQueryString(DWORD, HSZ, LPTSTR, DWORD, int)`: the characters
/// copied, or without a buffer the string's length, neither with the NUL.
fn query_string(instance: u32, hsz: u64, out: u64, max: u32, code_page: i32, function: bool) -> u32 {
    let Some(name) = view(instance).and_then(|_| atom_name(hsz as u16)) else {
        return fail(instance, err::INVALIDPARAMETER) as u32;
    };
    if is_wide(code_page, function) {
        let n = name.len() as u32;
        if out == 0 {
            return n;
        }
        let k = n.min(max.saturating_sub(1));
        if max != 0 {
            GuestSlice::new(GuestPtr::new(out), k as usize).copy_from(&name[..k as usize]);
            GuestPtr::<u16>::new(out).add(k as usize).write(0);
        }
        return k;
    }
    let mut bytes = [0u8; 512];
    let n = k::WideCharToMultiByte(
        0,
        0,
        name.as_ptr() as u64,
        name.len() as i32,
        bytes.as_mut_ptr() as u64,
        bytes.len() as i32,
        0,
        0,
    )
    .max(0) as u32;
    if out == 0 {
        return n;
    }
    let k = n.min(max.saturating_sub(1));
    if max != 0 {
        ptr::write_bytes(GuestPtr::new(out), &bytes[..k as usize]);
        GuestPtr::<u8>::new(out).add(k as usize).write(0);
    }
    k
}

#[unsafe(no_mangle)]
pub extern "system" fn DdeQueryStringW(instance: u32, hsz: Ptr, out: Ptr, max: u32, code_page: i32) -> u32 {
    query_string(instance, nt_types::wide(hsz), nt_types::wide(out), max, code_page, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn DdeQueryStringA(instance: u32, hsz: Ptr, out: Ptr, max: u32, code_page: i32) -> u32 {
    query_string(instance, nt_types::wide(hsz), nt_types::wide(out), max, code_page, false)
}

/// `int DdeCmpStringHandles(HSZ, HSZ)`: atoms of the same name in any case
/// are the same.
#[unsafe(no_mangle)]
pub extern "system" fn DdeCmpStringHandles(a: Ptr, b: Ptr) -> i32 {
    match nt_types::wide(a).cmp(&nt_types::wide(b)) {
        core::cmp::Ordering::Less => -1,
        core::cmp::Ordering::Equal => 0,
        core::cmp::Ordering::Greater => 1,
    }
}

// ------------------------------------------------------------ instances

static CLASSES: AtomicBool = AtomicBool::new(false);

type WindowProc = extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64;

fn register_classes() {
    // Two threads that come here first both register them: the second one's
    // are refused, and none goes on before the classes are there.
    if CLASSES.load(Ordering::Acquire) {
        return;
    }
    let one = |name: &[u16], procedure: WindowProc| {
        let mut wc = WndClassExW {
            cb_size: size_of::<WndClassExW>() as u32,
            wnd_proc: nt_types::narrow(procedure as usize as u64),
            instance: nt_types::narrow(crate::old::state::module()),
            class_name: nt_types::narrow(name.as_ptr() as u64),
            ..WndClassExW::default()
        };
        // 2: a system class (op::REGISTER), Unicode.
        call_e(op::REGISTER, &[ptr::addr_of(&mut wc), 2]);
    };
    one(&INSTANCE_CLASS, instance_proc);
    for c in &CONV_CLASSES {
        one(c, crate::old::ddeconv::conversation_proc);
    }
    CLASSES.store(true, Ordering::Release);
}

/// A message-only window of class `class`; 0 when there is none.
pub(crate) fn new_window(class: &[u16]) -> u64 {
    crate::old::CreateWindowExW(
        0,
        nt_types::narrow(class.as_ptr() as u64),
        0,
        0,
        0,
        0,
        0,
        0,
        nt_types::narrow(u64::MAX - 2),
        0,
        nt_types::narrow(crate::old::state::module()),
        0,
    )
}

fn initialize(id_at: u64, callback: u64, flags: u32, reserved: u32, unicode: bool) -> u32 {
    if id_at == 0 || callback == 0 || reserved != 0 {
        return err::INVALIDPARAMETER;
    }
    if flags & APPCLASS_MONITOR != 0 {
        wire::log(b"DdeInitialize(APPCLASS_MONITOR): no DDE monitoring here (D1316)");
        return err::SYS_ERROR;
    }
    let known = ptr::read_u32(id_at);
    if known != 0 {
        // A second call changes the flags; nothing else (Learn).
        if view(known).is_none() {
            return err::INVALIDPARAMETER;
        }
        state(|s| s.instance(known).map(|i| i.flags = flags));
        return err::NONE;
    }
    register_classes();
    let window = new_window(&INSTANCE_CLASS);
    if window == 0 {
        return err::SYS_ERROR;
    }
    let id = state(|s| {
        let id = s.id();
        let i = Instance {
            id,
            thread: k::GetCurrentThreadId(),
            callback,
            unicode,
            flags,
            window,
            error: err::NONE,
            names: Names::new(HEAP),
            strings: Vec::new_in(HEAP),
            waiting: false,
            timer: false,
        };
        push(&mut s.instances, i).then_some(id)
    });
    let Some(id) = id else {
        crate::old::DestroyWindow(nt_types::narrow(window));
        return err::MEMORY_ERROR;
    };
    ptr::write_u32(id_at, id);
    err::NONE
}

/// `UINT DdeInitializeW(LPDWORD, PFNCALLBACK, DWORD, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeInitializeW(id: Ptr, callback: Ptr, flags: u32, reserved: u32) -> u32 {
    initialize(nt_types::wide(id), nt_types::wide(callback), flags, reserved, true)
}

/// `UINT DdeInitializeA(LPDWORD, PFNCALLBACK, DWORD, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeInitializeA(id: Ptr, callback: Ptr, flags: u32, reserved: u32) -> u32 {
    initialize(nt_types::wide(id), nt_types::wide(callback), flags, reserved, false)
}

/// `BOOL DdeUninitialize(DWORD)`: the conversations end and everything the
/// instance has goes. Learn has it wait for the partners; here it does not,
/// they are told and lose nothing.
#[unsafe(no_mangle)]
pub extern "system" fn DdeUninitialize(instance: u32) -> u32 {
    let Some(v) = view(instance) else { return 0 };
    crate::old::ddeconv::end_all(instance);
    unregister(&v, 0);
    let gone = state(|s| {
        s.lists.retain(|l| l.1 != instance);
        let mut blocks = Vec::new_in(HEAP);
        while let Some(at) = s.data.iter().position(|d| d.instance == instance) {
            let d = s.data.swap_remove(at);
            // Without memory for the list the block goes here.
            let _ = push(&mut blocks, d);
        }
        let i = s.instances.iter().position(|i| i.id == instance).map(|at| s.instances.swap_remove(at));
        (i, blocks)
    });
    if let Some(i) = &gone.0 {
        for &a in &i.strings {
            atom_delete(a);
        }
    }
    drain(v.window, NAME_CAME.min(NAME_WENT), NAME_CAME.max(NAME_WENT), |m| {
        if matches!(m.message, NAME_CAME | NAME_WENT) {
            atom_delete(nt_types::wide(m.w_param) as u16);
            atom_delete(nt_types::wide_s(m.l_param) as u16);
        }
    });
    crate::old::DestroyWindow(nt_types::narrow(v.window));
    1
}

/// Take the messages from `first` to `last` out of the queue for `window`,
/// which is about to go: what they carry would stay for ever.
pub(crate) fn drain(window: u64, first: u32, last: u32, drop: impl Fn(&Msg)) {
    const WM_QUIT: u32 = 0x12;
    const PM_REMOVE_NOYIELD: u32 = 3;
    loop {
        let mut m = Msg::default();
        let at = nt_types::narrow(ptr::addr_of(&mut m));
        if crate::old::PeekMessageW(at, nt_types::narrow(window), first, last, PM_REMOVE_NOYIELD) == 0 {
            return;
        }
        // It comes whatever is asked for: for the program's own loop.
        if m.message == WM_QUIT {
            crate::old::PostQuitMessage(nt_types::wide(m.w_param) as i32);
            return;
        }
        drop(&m);
    }
}

/// `UINT DdeGetLastError(DWORD)`: the last error, which is none from then on.
#[unsafe(no_mangle)]
pub extern "system" fn DdeGetLastError(instance: u32) -> u32 {
    match view(instance) {
        Some(_) => state(|s| s.instance(instance).map_or(0, |i| core::mem::take(&mut i.error))),
        None => err::INVALIDPARAMETER,
    }
}

// ------------------------------------------------------------ service names

/// The name of `base` that is instance window `window`'s alone: another
/// process's window has another handle.
fn own_name(base: u16, window: u64) -> u16 {
    let Some(mut name) = atom_name(base) else { return 0 };
    name.truncate(240);
    let mut tail = [0u16; 12];
    (tail[0], tail[1], tail[10]) = (u16::from(b':'), u16::from(b'('), u16::from(b')'));
    for (i, t) in tail[2..10].iter_mut().enumerate() {
        *t = u16::from(b"0123456789ABCDEF"[(window >> (28 - 4 * i)) as usize & 15]);
    }
    if name.try_reserve(11).is_err() {
        return 0;
    }
    name.extend_from_slice(&tail[..11]);
    atom_add(&name)
}

/// Tell every other instance that a name came or went.
fn announce(v: &View, n: Name, came: bool) {
    let mut h = 0;
    loop {
        h = wire::next_instance(h);
        if h == 0 {
            return;
        }
        if h == v.window {
            continue;
        }
        if wire::elsewhere(h) {
            let what = if came { carried::REGISTERED } else { carried::UNREGISTERED };
            wire::tell(h, v.window, n.base, n.own, what);
        } else if atom_keep(n.base) && atom_keep(n.own) {
            name_notice(h, n.base, n.own, came);
        }
    }
}

/// The notice for the instance of `window`, a window of this process: the
/// two atoms are counted for it.
pub(crate) fn name_notice(window: u64, base: u16, own: u16, came: bool) {
    let m = if came { NAME_CAME } else { NAME_WENT };
    if call_e(op::POST, &[window, u64::from(m), u64::from(base), u64::from(own)]).0 == 0 {
        atom_delete(base);
        atom_delete(own);
    }
}

/// Unregister `base`, or every name for 0; false when there was none.
fn unregister(v: &View, base: u16) -> bool {
    let mut any = false;
    while let Some(n) = state(|s| s.instance(v.id).and_then(|i| i.names.unregister(base))) {
        any = true;
        announce(v, n, false);
        atom_delete(n.base);
        atom_delete(n.own);
    }
    any
}

/// `HDDEDATA DdeNameService(DWORD, HSZ, HSZ, UINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeNameService(instance: u32, base: Ptr, reserved: Ptr, command: u32) -> u64 {
    const REGISTER: u32 = 1;
    const UNREGISTER: u32 = 2;
    const FILTER_ON: u32 = 4;
    const FILTER_OFF: u32 = 8;
    let base = nt_types::wide(base) as u16;
    let Some(v) = view(instance) else { return 0 };
    if nt_types::wide(reserved) != 0 || command & !0xF != 0 || command == 0 {
        return fail(instance, err::INVALIDPARAMETER);
    }
    if v.flags & names::CLIENT_ONLY != 0 {
        // A client-only instance is no server (Learn, DMLERR_DLL_USAGE).
        return fail(instance, err::DLL_USAGE);
    }
    if command & (FILTER_ON | FILTER_OFF) != 0 {
        state(|s| s.instance(instance).map(|i| i.names.filter = command & FILTER_ON != 0));
    }
    if command & REGISTER != 0 {
        if atom_name(base).is_none() {
            return fail(instance, err::INVALIDPARAMETER);
        }
        if state(|s| s.instance(instance).is_some_and(|i| i.names.has(base))) {
            return 1;
        }
        let n = Name { base, own: own_name(base, v.window) };
        let kept = n.own != 0 && atom_keep(base);
        if !kept || !state(|s| s.instance(instance).is_some_and(|i| i.names.register(n))) {
            atom_delete(n.own);
            if kept {
                atom_delete(base);
            }
            return fail(instance, err::MEMORY_ERROR);
        }
        announce(&v, n, true);
    } else if command & UNREGISTER != 0 && !unregister(&v, base) && base != 0 {
        return fail(instance, err::INVALIDPARAMETER);
    }
    1
}

// ------------------------------------------------------------ the instance's window

/// Run `f` with the CONVCONTEXT client window `client` of another process
/// sent along.
pub(crate) fn with_context<R>(client: u64, context: Option<&[u8]>, f: impl FnOnce() -> R) -> R {
    let mut c = [0u32; 9];
    let given = context.is_some_and(|b| b.len() == 36);
    if let (true, Some(b)) = (given, context) {
        for (w, b) in c.iter_mut().zip(b.as_chunks::<4>().0) {
            *w = u32::from_le_bytes(*b);
        }
    }
    let noted = given && state(|s| push(&mut s.context, (client, c)));
    let r = f();
    if noted {
        // Not the last one: another thread's may be behind it.
        state(|s| s.context.iter().rposition(|n| n.0 == client).map(|at| s.context.remove(at)));
    }
    r
}

/// Look for dead partners every second while instance `id` has
/// conversations.
pub(crate) fn watch(id: u32) {
    let start = state(|s| {
        let i = s.instance(id)?;
        (!core::mem::replace(&mut i.timer, true)).then_some(i.window)
    });
    if let Some(w) = start {
        crate::old::SetTimer(nt_types::narrow(w), nt_types::narrow(TIMER), TIMER_MS, 0);
    }
}

extern "system" fn instance_proc(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    const WM_TIMER: u32 = 0x113;
    let (h, wp) = (nt_types::wide_s(hwnd), nt_types::wide(wparam));
    let find = || state(|s| s.instances.iter().find(|i| i.window == h).map(|i| i.id)).and_then(view);
    match message {
        dde::msg::INITIATE => {
            if let Some(v) = find() {
                crate::old::ddeconv::initiated(&v, wp, wire::unsigned(lparam));
            }
            0
        }
        NAME_CAME | NAME_WENT => {
            let (base, own) = (wp as u16, nt_types::wide_s(lparam) as u16);
            if let Some(v) = find() {
                let kind = if message == NAME_CAME { xtyp::REGISTER } else { xtyp::UNREGISTER };
                callback(&v, kind, 0, 0, base, own, 0, 0, 0);
            }
            atom_delete(base);
            atom_delete(own);
            0
        }
        GO_ON => {
            crate::old::ddeconv::pump(wp);
            0
        }
        WM_TIMER => {
            if let Some(v) = find()
                && !crate::old::ddeconv::look_for_dead(v.id)
            {
                state(|s| s.instance(v.id).map(|i| i.timer = false));
                crate::old::KillTimer(hwnd, nt_types::narrow(TIMER));
            }
            0
        }
        _ => crate::old::DefWindowProcW(hwnd, message, wparam, lparam),
    }
}
