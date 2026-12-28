//! Dynamic Data Exchange by window messages (M11, P13, D1316): the helpers
//! that pack a WM_DDE_* message's `lParam`, and what carries such a message
//! to a window of another process.
//!
//! Within a process a WM_DDE_* message is a message like any other. Atoms and
//! global memory are the process's own (D862), so one for another process's
//! window becomes a record of names and bytes (`dde::wire`), sent as
//! WM_COPYDATA's data is (D540) in a private message; the user32 of the
//! receiving process makes atoms and blocks of its own and posts, or sends,
//! the message its window expects. The blocks the other side would have freed
//! are freed here (`dde::ledger`).
//!
//! What does not cross: more than 64 KiB in one message (minus the names),
//! and data whose clipboard format is a GDI handle or a metafile picture. Such
//! a PostMessage fails and says so in the log.

use alloc::vec::Vec;

use ::dde::ledger::{Ledger, Sent};
use ::dde::wire::{High, Record};
use ::dde::{Pack, bits, msg, packing, words};
use guest_common::field;
use nt_types::abi::CopyDataStruct;
use nt_types::window::{self as op, atom as sel, dde as carried, private, relation as rel, send as sf};
use nt_types::{Ptr, SPtr};

use crate::old::imports::{self as k, GlobalBlock, ProcessHeap};
use crate::old::ptr::{self, GuestPtr, Monitor};
use crate::old::{call, call_e};

pub(crate) type Bytes = Vec<u8, ProcessHeap>;
pub(crate) type Units = Vec<u16, ProcessHeap>;
type Wire = Record<ProcessHeap>;

const HEAP: ProcessHeap = ProcessHeap::new();

const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_SUPPORTED: u32 = 50;
/// `GMEM_MOVEABLE | GMEM_DDESHARE`.
const GMEM_DDE: u32 = 0x2002;
const HWND_BROADCAST: u64 = 0xFFFF;
const HWND_MESSAGE: u64 = u64::MAX - 2;
/// How long one window has for a broadcast WM_DDE_INITIATE. Learn gives
/// none, and SendMessage waits for ever; minwine goes on without a program
/// that hangs (its choice).
const INITIATE_MS: u32 = 5000;
const SMTO_ABORTIFHUNG: u32 = 2;

pub(crate) fn log(line: &[u8]) {
    guest_common::log::log(&[b"DDE: ", line]);
}

// ------------------------------------------------------------ global memory

/// A copy of the bytes of global block `h`; `None` when it is none, or
/// without memory.
pub(crate) fn block_bytes(h: u64) -> Option<Bytes> {
    let p = k::GlobalLock(h);
    if p == 0 {
        return None;
    }
    let v = copy_bytes(p, k::GlobalSize(h) as usize);
    k::GlobalUnlock(h);
    v
}

/// A copy of the `n` bytes at `p`; `None` without memory.
pub(crate) fn copy_bytes(p: u64, n: usize) -> Option<Bytes> {
    let mut v = Vec::new_in(HEAP);
    v.try_reserve_exact(n).ok()?;
    v.extend_from_slice(ptr::bytes(p, n));
    Some(v)
}

/// A new moveable block with `parts` one after the other; 0 without memory.
pub(crate) fn new_block(parts: &[&[u8]]) -> u64 {
    let n: usize = parts.iter().map(|p| p.len()).sum();
    let Some(block) = GlobalBlock::with_flags(GMEM_DDE, n.max(1) as u64) else { return 0 };
    let p = k::GlobalLock(block.addr());
    if p == 0 {
        return 0;
    }
    let mut at = p;
    for part in parts {
        ptr::write_bytes(GuestPtr::new(at), part);
        at += part.len() as u64;
    }
    k::GlobalUnlock(block.addr());
    block.into_raw()
}

/// Free global block `h` (0: none), which a DDE message left here.
pub(crate) fn free_block(h: u64) {
    drop(GlobalBlock::from_raw(h));
}

// ------------------------------------------------------------ PackDDElParam

const WORD: u64 = size_of::<Ptr>() as u64;

/// The two values of packed block `h`.
fn unpack_block(h: u64) -> Option<(u64, u64)> {
    let p = k::GlobalLock(h);
    if p == 0 {
        return None;
    }
    let v = (k::GlobalSize(h) >= 2 * WORD).then(|| (ptr::read_ptr(p), ptr::read_ptr(p + WORD)));
    k::GlobalUnlock(h);
    v
}

fn write_block(h: u64, lo: u64, hi: u64) -> bool {
    let p = k::GlobalLock(h);
    if p == 0 {
        return false;
    }
    ptr::write_ptr(p, lo);
    ptr::write_ptr(p + WORD, hi);
    k::GlobalUnlock(h);
    true
}

/// `lParam` of message `m` with the two values; 0 without memory.
pub(crate) fn pack(m: u32, lo: u64, hi: u64) -> u64 {
    match packing(m) {
        Pack::Block => {
            let block = GlobalBlock::with_flags(GMEM_DDE, 2 * WORD);
            block.filter(|b| write_block(b.addr(), lo, hi)).map_or(0, GlobalBlock::into_raw)
        }
        Pack::High => hi,
        Pack::Words => words(lo, hi),
    }
}

/// The two values of `lParam`; `None` for a bad block.
pub(crate) fn unpack(m: u32, lp: u64) -> Option<(u64, u64)> {
    match packing(m) {
        Pack::Block => unpack_block(lp),
        Pack::High => Some((0, lp)),
        Pack::Words => Some((lp & 0xFFFF, (lp >> 16) & 0xFFFF)),
    }
}

/// Free what [`pack`] made; the values are the caller's still.
pub(crate) fn free_packed(m: u32, lp: u64) -> bool {
    if packing(m) != Pack::Block {
        return true;
    }
    let is_one = k::GlobalSize(lp) != 0;
    if is_one {
        free_block(lp);
    }
    is_one
}

/// `LPARAM PackDDElParam(UINT, UINT_PTR, UINT_PTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn PackDDElParam(message: u32, lo: Ptr, hi: Ptr) -> u64 {
    signed(message, pack(message, nt_types::wide(lo), nt_types::wide(hi)))
}

/// Two words as a 64-bit program gets them: MAKELONG's LONG, sign-extended.
/// Native run r2 (52106714478, D1419) has another value than the zero-extended
/// one; that it is this one is inferred.
fn signed(message: u32, lp: u64) -> u64 {
    if packing(message) == Pack::Words { lp as u32 as i32 as i64 as u64 } else { lp }
}

/// `BOOL UnpackDDElParam(UINT, LPARAM, PUINT_PTR, PUINT_PTR)`. Either
/// pointer may be NULL (inferred); a failure writes nothing.
#[unsafe(no_mangle)]
pub extern "system" fn UnpackDDElParam(message: u32, lparam: SPtr, lo: Ptr, hi: Ptr) -> u32 {
    let Some((l, h)) = unpack(message, unsigned(lparam)) else { return 0 };
    for (at, v) in [(nt_types::wide(lo), l), (nt_types::wide(hi), h)] {
        if at != 0 {
            ptr::write_ptr(at, v);
        }
    }
    1
}

/// `BOOL FreeDDElParam(UINT, LPARAM)`.
#[unsafe(no_mangle)]
pub extern "system" fn FreeDDElParam(message: u32, lparam: SPtr) -> u32 {
    u32::from(free_packed(message, unsigned(lparam)))
}

/// `LPARAM ReuseDDElParam(LPARAM, UINT, UINT, UINT_PTR, UINT_PTR)`: the
/// received message's block is used again when both messages have one, else
/// freed.
#[unsafe(no_mangle)]
pub extern "system" fn ReuseDDElParam(lparam: SPtr, message_in: u32, message_out: u32, lo: Ptr, hi: Ptr) -> u64 {
    let (lp, lo, hi) = (unsigned(lparam), nt_types::wide(lo), nt_types::wide(hi));
    if packing(message_in) == Pack::Block {
        if packing(message_out) == Pack::Block {
            return if write_block(lp, lo, hi) { lp } else { 0 };
        }
        free_packed(message_in, lp);
    }
    signed(message_out, pack(message_out, lo, hi))
}

/// An `LPARAM` that is a handle or two words: not sign-extended.
pub(crate) fn unsigned(lp: SPtr) -> u64 {
    nt_types::wide(nt_types::narrow(nt_types::wide_s(lp)))
}

// ------------------------------------------------------------ atoms

/// The first string atom; below are the integer atoms, which every process
/// reads alike and nothing counts.
const FIRST_STRING: u16 = 0xC000;

fn atom_op(selector: u64, a: u64, b: u64) -> (u64, u32) {
    call_e(op::ATOM, &[selector, sel::GLOBAL, a, b])
}

/// The global atom of a name, counted once more; 0 for a bad name.
pub(crate) fn atom_add(name: &[u16]) -> u16 {
    if name.is_empty() || name.len() >= sel::NAME_UNITS {
        return 0;
    }
    let (a, e) = atom_op(sel::ADD, name.as_ptr() as u64, name.len() as u64);
    if e == 0 { a as u16 } else { 0 }
}

/// The name of `atom` ("#1234" for an integer atom); `None` for no atom.
pub(crate) fn atom_name(atom: u16) -> Option<Units> {
    let mut name = [0u16; sel::NAME_UNITS];
    let (n, e) = atom_op(sel::NAME, u64::from(atom), name.as_mut_ptr() as u64);
    if atom == 0 || e != 0 {
        return None;
    }
    let mut v = Vec::new_in(HEAP);
    let n = (n as usize).min(sel::NAME_UNITS);
    v.try_reserve_exact(n).ok()?;
    v.extend_from_slice(&name[..n]);
    Some(v)
}

/// Count `atom` once more; false when there is no such atom.
pub(crate) fn atom_keep(atom: u16) -> bool {
    atom != 0 && (atom < FIRST_STRING || atom_name(atom).is_some_and(|n| atom_add(&n) != 0))
}

pub(crate) fn atom_delete(atom: u16) {
    if atom >= FIRST_STRING {
        atom_op(sel::DELETE, u64::from(atom), 0);
    }
}

// ------------------------------------------------------------ to another process

static LEDGER: Monitor<Option<Ledger<ProcessHeap>>> = Monitor::new(None);

fn ledger<R>(f: impl FnOnce(&mut Ledger<ProcessHeap>) -> R) -> Option<R> {
    LEDGER.with(|l| f(l.get_or_insert_with(|| Ledger::new(HEAP))))
}

/// `hwnd` is a window of another process.
pub(crate) fn elsewhere(hwnd: u64) -> bool {
    let (pid, e) = call_e(op::QUERY, &[hwnd, nt_types::window::query::PROCESS]);
    e == 0 && pid != 0 && pid as u32 != k::GetCurrentProcessId() && hwnd != crate::old::geometry::GetDesktopWindow()
}

/// A clipboard format whose data is a handle of the process's.
fn handle_format(f: u16) -> bool {
    // CF_BITMAP, CF_METAFILEPICT, CF_PALETTE, CF_ENHMETAFILE,
    // CF_OWNERDISPLAY and the CF_DSP* ones.
    matches!(f, 2 | 3 | 9 | 14 | 0x80 | 0x82 | 0x83 | 0x8E)
}

fn put_format(r: &mut Wire, f: u16) -> Option<()> {
    if f < 0xC000 {
        r.format = f;
        return Some(());
    }
    let mut name = [0u16; 256];
    let n =
        crate::old::clipboard::GetClipboardFormatNameW(u32::from(f), nt_types::narrow(name.as_mut_ptr() as u64), 256);
    let mut v = Vec::new_in(HEAP);
    v.try_reserve_exact(n.max(0) as usize).ok()?;
    v.extend_from_slice(&name[..n.max(0) as usize]);
    r.format_name = Some(v);
    Some(())
}

fn format_of(r: &Wire) -> u16 {
    let Some(n) = &r.format_name else { return r.format };
    let mut name = [0u16; 256];
    let k = n.len().min(255);
    name[..k].copy_from_slice(&n[..k]);
    crate::old::clipboard::RegisterClipboardFormatW(nt_types::narrow(name.as_ptr() as u64)) as u16
}

fn atom_out(atom: u16) -> Option<High<ProcessHeap>> {
    if atom < FIRST_STRING { Some(High::Value(atom)) } else { atom_name(atom).map(High::Name) }
}

fn atom_in(h: &High<ProcessHeap>) -> u16 {
    match h {
        High::Value(v) => *v,
        High::Name(n) => atom_add(n),
        High::Handle(_) => 0,
    }
}

/// Send record `r` to window `to` of another process: the answer, or `None`
/// with the last error.
fn carry(to: u64, from: u64, r: &Wire, what: u64, kind: u64, smto: u32, ms: u32) -> Option<u64> {
    let Some(bytes) = dde::wire::encode(r, HEAP) else {
        ptr::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
        return None;
    };
    let mut cds = CopyDataStruct {
        data: nt_types::narrow(what),
        cb_data: bytes.len() as u32,
        lp_data: nt_types::narrow(bytes.as_ptr() as u64),
        ..CopyDataStruct::default()
    };
    let done = if kind == sf::CALLBACK { ptr::fn_addr(posted as *const ()) } else { 0 };
    let v = crate::old::send(to, private::DDE, from, ptr::addr_of(&mut cds), kind, smto, ms, done, 0, false);
    if v.is_none() && ptr::last_error() == ERROR_INVALID_PARAMETER {
        log(b"a message with more data than fits in one to another process was refused");
    }
    v
}

/// The SENDASYNCPROC of a posted message: its answer says nothing.
extern "system" fn posted(_hwnd: SPtr, _message: u32, _data: Ptr, _result: SPtr) {}

/// Send WM_DDE_INITIATE, or the WM_DDE_ACK that answers it, with the atoms in
/// `lp` to window `to` of another process. `context` is a DDEML client's
/// CONVCONTEXT.
#[allow(clippy::too_many_arguments)]
pub(crate) fn send_elsewhere(
    to: u64,
    m: u32,
    from: u64,
    lp: u64,
    context: Option<&[u8]>,
    kind: u64,
    smto: u32,
    ms: u32,
) -> Option<u64> {
    let (lo, hi) = (lp as u16, (lp >> 16) as u16);
    let mut r = Wire::new(m);
    let filled = (|| {
        r.low = atom_out(lo)?;
        r.high = atom_out(hi)?;
        if let Some(c) = context {
            let mut v = Vec::new_in(HEAP);
            v.try_reserve_exact(c.len()).ok()?;
            v.extend_from_slice(c);
            r.data = Some(v);
        }
        Some(())
    })();
    if filled.is_none() {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return None;
    }
    let kind = if kind == sf::NOTIFY { sf::CALLBACK } else { kind };
    let v = carry(to, from, &r, carried::SENT, kind, smto, ms)?;
    if m == msg::ACK {
        // The receiver deletes the answer's atoms (Learn, WM_DDE_ACK).
        atom_delete(lo);
        atom_delete(hi);
    }
    Some(v)
}

/// A WM_DDE_* message sent (SendMessage and the like) to window `to`: `None`
/// when it is one of this process, whose message goes the usual way, else what
/// `send` answers. A sent WM_DDE_* other than WM_DDE_INITIATE and its answer
/// is no DDE: Learn has them posted.
pub(crate) fn sent(to: u64, m: u32, from: u64, lp: u64, kind: u64, smto: u32, ms: u32) -> Option<Option<u64>> {
    if !matches!(m, msg::INITIATE | msg::ACK) {
        return None;
    }
    if to == HWND_BROADCAST && m == msg::INITIATE {
        broadcast(from, lp, None, || false);
        return Some(Some(1));
    }
    elsewhere(to).then(|| send_elsewhere(to, m, from, lp, None, kind, smto, ms))
}

/// Send WM_DDE_INITIATE from window `from` to every top-level window and
/// every DDEML instance of the processes of the prefix, until `stop`.
/// SendMessage's own broadcast waits for nobody (D334), and the atoms may go
/// once an initiating SendMessage returned.
pub(crate) fn broadcast(from: u64, lp: u64, context: Option<&[u8]>, mut stop: impl FnMut() -> bool) {
    let mut one = |h: u64| {
        if h == from {
            return false;
        }
        if elsewhere(h) {
            send_elsewhere(h, msg::INITIATE, from, lp, context, sf::TIMEOUT, SMTO_ABORTIFHUNG, INITIATE_MS);
        } else {
            crate::old::send(h, msg::INITIATE, from, lp, sf::TIMEOUT, SMTO_ABORTIFHUNG, INITIATE_MS, 0, 0, false);
        }
        stop()
    };
    let mut h = 0;
    loop {
        h = next_instance(h);
        if h == 0 {
            break;
        }
        if one(h) {
            return;
        }
    }
    let Some((_block, list)) = crate::old::focus::snapshot(0, rel::TOP_LEVEL, 0) else { return };
    for h in list.iter() {
        if one(h) {
            return;
        }
    }
}

/// The window of a DDEML instance after `after` (0 for the first), of any
/// process; 0 for none.
pub(crate) fn next_instance(after: u64) -> u64 {
    call_e(op::CLASS, &[op::class::FIND, HWND_MESSAGE, after, crate::old::ddeml::INSTANCE_CLASS.as_ptr() as u64, 0]).0
}

/// Tell the DDEML instance `to` of another process that a service name was
/// registered or unregistered (`what`).
pub(crate) fn tell(to: u64, from: u64, base: u16, own: u16, what: u64) {
    let mut r = Wire::new(msg::INITIATE);
    if let (Some(a), Some(b)) = (atom_out(base), atom_out(own)) {
        (r.low, r.high) = (a, b);
        carry(to, from, &r, what, sf::CALLBACK, 0, 0);
    }
}

/// PostMessage of WM_DDE_* message `m` to window `to`: `None` when it is one
/// of this process, else whether it went. As when the message stays in the
/// process, a failure leaves everything the caller's.
pub(crate) fn posted_elsewhere(to: u64, m: u32, from: u64, lp: u64) -> Option<bool> {
    if to == 0 || to == HWND_BROADCAST || !elsewhere(to) {
        if m == msg::TERMINATE && crate::old::state::IsWindow(nt_types::narrow(to)) == 0 {
            settle(from, to);
        }
        return None;
    }
    let lp = nt_types::wide(nt_types::narrow(lp));
    let kept = ptr::last_error();
    match post_record(to, m, from, lp) {
        Ok(()) => {
            ptr::set_last_error(kept);
            Some(true)
        }
        Err(e) => {
            ptr::set_last_error(e);
            Some(false)
        }
    }
}

fn post_record(to: u64, m: u32, from: u64, lp: u64) -> Result<(), u32> {
    let (lo, hi) = unpack(m, lp).ok_or(ERROR_INVALID_PARAMETER)?;
    let mut r = Wire::new(m);
    // The item's atom, WM_DDE_EXECUTE's block, the block that carries data.
    let (mut item, mut commands, mut block) = (hi as u16, 0, 0);
    match m {
        msg::TERMINATE => item = 0,
        msg::ACK => {
            r.bits = lo as u16;
            if let Some(original) = ledger(|l| l.original(from, to, hi)).flatten() {
                (item, commands) = (0, hi);
                r.high = High::Handle(original);
            }
        }
        msg::REQUEST | msg::UNADVISE => put_format(&mut r, lo as u16).ok_or(ERROR_NOT_ENOUGH_MEMORY)?,
        msg::EXECUTE => {
            item = 0;
            r.handle = hi;
            r.data = Some(block_bytes(hi).ok_or(ERROR_INVALID_PARAMETER)?);
            block = hi;
        }
        _ if lo != 0 => {
            let (option, format, b) = open_block(lo).ok_or(ERROR_INVALID_PARAMETER)?;
            r.bits = option;
            if m != msg::ADVISE && handle_format(format) {
                log(b"data of a format that is a handle does not go to another process");
                return Err(ERROR_NOT_SUPPORTED);
            }
            put_format(&mut r, format).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
            r.data = Some(b);
            block = lo;
        }
        _ => {}
    }
    if commands == 0 {
        r.high = atom_out(item).ok_or(ERROR_INVALID_PARAMETER)?;
    }
    if carry(to, from, &r, carried::POSTED, sf::CALLBACK, 0, 0).is_none() {
        return Err(ptr::last_error());
    }
    // The message is on its way: what the receiver would free goes here.
    free_packed(m, lp);
    if ledger(|l| l.hold(from, to, m, r.bits, item)) != Some(true) {
        atom_delete(item);
    }
    let left = match m {
        msg::ACK => ledger(|l| l.answered(true, from, to, lo as u16, item, commands)).flatten(),
        msg::TERMINATE => {
            free_left(from, to);
            None
        }
        _ => match ledger(|l| l.sent(from, to, m, r.bits, item, block)) {
            Some(Sent::Free) => Some(block),
            _ => None,
        },
    };
    free_block(left.unwrap_or(0));
    Ok(())
}

/// Free the copies the conversation of `me` and `peer` leaves here.
fn free_left(me: u64, peer: u64) {
    while let Some(h) = ledger(|l| l.ended(me, peer)).flatten() {
        free_block(h);
    }
    while let Some(a) = ledger(|l| l.ended_item(me, peer)).flatten() {
        atom_delete(a);
    }
}

/// The conversation of `me` and `peer` is over on both sides.
pub(crate) fn settle(me: u64, peer: u64) {
    free_left(me, peer);
    ledger(|l| l.silent(me, peer));
}

/// A `private::DDE` record for window `hwnd` of this thread, from window
/// `from` of another process.
pub(crate) fn arrived(hwnd: u64, from: u64, cds: u64) -> u64 {
    if cds == 0 {
        return 0;
    }
    let c = GuestPtr::<CopyDataStruct>::new(cds);
    let what = nt_types::wide(field!(c, CopyDataStruct.data).read());
    let at = nt_types::wide(field!(c, CopyDataStruct.lp_data).read());
    let bytes = ptr::bytes(at, field!(c, CopyDataStruct.cb_data).read() as usize);
    let Some(r) = dde::wire::decode(bytes, HEAP) else {
        log(b"a record from another process could not be read: dropped");
        return 0;
    };
    match what {
        carried::POSTED => {
            deliver(hwnd, from, &r);
            0
        }
        carried::SENT => {
            let (lo, hi) = (atom_in(&r.low), atom_in(&r.high));
            let lp = words(u64::from(lo), u64::from(hi));
            let send = || {
                crate::old::SendMessageW(
                    nt_types::narrow(hwnd),
                    r.message,
                    nt_types::narrow(from),
                    nt_types::narrow(lp),
                )
            };
            if r.message != msg::INITIATE {
                return send();
            }
            let v = crate::old::ddeml::with_context(from, r.data.as_deref(), send);
            atom_delete(lo);
            atom_delete(hi);
            v
        }
        carried::REGISTERED | carried::UNREGISTERED => {
            crate::old::ddeml::name_notice(hwnd, atom_in(&r.low), atom_in(&r.high), what == carried::REGISTERED);
            0
        }
        _ => 0,
    }
}

/// Post the message of record `r`, with atoms and blocks of this process.
fn deliver(hwnd: u64, from: u64, r: &Wire) {
    let m = r.message;
    let item = atom_in(&r.high);
    let answer = m == msg::ACK || (m == msg::DATA && r.bits & bits::RESPONSE != 0);
    if answer && ledger(|l| l.let_go(hwnd, from, item)) == Some(true) {
        atom_delete(item);
    }
    let (mut lo, mut hi, mut block) = (u64::from(r.bits), u64::from(item), 0);
    match m {
        msg::ACK => {
            if let High::Handle(h) = r.high {
                hi = h;
            }
            // Before the program sees the answer: what the other side was
            // to free is freed.
            let commands = if hi > 0xFFFF { hi } else { 0 };
            if let Some(h) = ledger(|l| l.answered(false, hwnd, from, r.bits, item, commands)).flatten() {
                free_block(h);
            }
        }
        msg::REQUEST | msg::UNADVISE => lo = u64::from(format_of(r)),
        msg::EXECUTE => {
            block = new_block(&[r.data.as_deref().unwrap_or(&[])]);
            hi = block;
        }
        msg::TERMINATE => {
            ledger(|l| l.silent(hwnd, from));
        }
        _ => {
            if let Some(d) = &r.data {
                block = new_block(&[&r.bits.to_le_bytes(), &format_of(r).to_le_bytes(), d]);
            }
            lo = block;
        }
    }
    let missing = r.data.is_some() && block == 0;
    let noted = missing || ledger(|l| l.received(hwnd, from, m, r.bits, item, block, r.handle)).unwrap_or(false);
    let lp = if missing || !noted { 0 } else { pack(m, lo, hi) };
    let packed = lp != 0 || packing(m) != Pack::Block;
    if !missing && noted && packed && call(op::POST, &[hwnd, u64::from(m), from, lp]) != 0 {
        return;
    }
    log(b"a message from another process could not be delivered");
    if packed && lp != 0 {
        free_packed(m, lp);
    }
    free_block(block);
    atom_delete(item);
}

/// The option word of WM_DDE_ADVISE, WM_DDE_DATA or WM_DDE_POKE and its
/// format, then the data, from its block.
pub(crate) fn open_block(h: u64) -> Option<(u16, u16, Bytes)> {
    let p = k::GlobalLock(h);
    if p == 0 {
        return None;
    }
    let n = k::GlobalSize(h) as usize;
    let word = |i: usize| GuestPtr::<u16>::new(p).add(i).read();
    let v = if n < 4 { None } else { copy_bytes(p + 4, n - 4).map(|b| (word(0), word(1), b)) };
    k::GlobalUnlock(h);
    v
}

/// The receiver of a block with option word `b` frees it, having answered
/// `status` when an answer was asked for.
pub(crate) fn receiver_frees(b: u16, answered: Option<u16>) -> bool {
    b & bits::RELEASE != 0 && answered.is_none_or(|s| s & bits::ACK != 0)
}

// ------------------------------------------------------------ quality of service

/// The quality of service of client windows (DdeSetQualityOfService), as the
/// three words of a SECURITY_QUALITY_OF_SERVICE. Every program of a prefix is
/// the same user, so nothing reads it but this function.
static QUALITY: Monitor<Option<Qualities>> = Monitor::new(None);
type Qualities = Vec<(u64, [u32; 3]), ProcessHeap>;

/// Learn's default: SecurityImpersonation, static tracking, effective only.
pub(crate) const DEFAULT_QUALITY: [u32; 3] = [12, 2, 0x0100];

/// `BOOL DdeSetQualityOfService(HWND, const SECURITY_QUALITY_OF_SERVICE *,
/// PSECURITY_QUALITY_OF_SERVICE)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeSetQualityOfService(hwnd: SPtr, new: Ptr, previous: Ptr) -> u32 {
    let (new, previous) = (nt_types::wide(new), nt_types::wide(previous));
    if crate::old::state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    if new == 0 {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let hwnd = nt_types::wide_s(hwnd);
    let q = GuestPtr::<[u32; 3]>::new(new).read();
    let old = QUALITY.with(|l| {
        let l = l.get_or_insert_with(|| Vec::new_in(HEAP));
        l.retain(|e| crate::old::state::IsWindow(nt_types::narrow(e.0)) != 0);
        match l.iter_mut().find(|e| e.0 == hwnd) {
            Some(e) => Some(core::mem::replace(&mut e.1, q)),
            None => dde::push(l, (hwnd, q)).then_some(DEFAULT_QUALITY),
        }
    });
    let Some(Some(old)) = old else {
        ptr::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
        return 0;
    };
    if previous != 0 {
        GuestPtr::<[u32; 3]>::new(previous).write(old);
    }
    1
}
