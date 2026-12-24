//! Our rpcrt4.dll (M11; D808, D963 to D967): `UuidCreate`, the UUID and
//! string-binding functions, and a local RPC runtime: `ncalrpc` between
//! minwine processes, carried on a named pipe per endpoint in the
//! connection-oriented PDUs of C706 (D964), with MIDL's interpreted stubs
//! in NDR 2.0 and NDR64 (D965).
//!
//! - [`binding`]: client binding handles, their connections, and the
//!   management calls.
//! - [`server`]: endpoints, interfaces, listening, and the dispatch of
//!   calls to the stubs.
//! - [`stub`]: `NdrClientCall2`/`3`, `NdrServerCall2`, `NdrServerCallAll`
//!   over the `rpc` crate's interpreter.
//!   Its `ptr.rs` has the variadic entry stubs and the guarded call (D967).
//!
//! The i686 build has the UUID, string and binding functions only (D1130):
//! the interpreter knows the x64 argument area and layouts alone.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod abi;
mod binding;
mod imports;
mod ptr;
#[cfg(not(target_arch = "x86"))]
mod server;
#[cfg(not(target_arch = "x86"))]
mod stub;

/// What the 32-bit build has of the server runtime (D1130): nothing listens
/// and no call is active. The `RpcServer*` functions are left out.
#[cfg(target_arch = "x86")]
mod server {
    pub fn current_call() -> u64 {
        0
    }

    pub fn listening() -> bool {
        false
    }
}

use alloc::vec::Vec;
use nt_types::Ptr;

use guest_common::ptr::{GuestPtr, GuestSlice, read_bytes_into, write_bytes};
use imports::HeapBlock;
use imports::ProcessHeap;
use rpc::Uuid;
use rpc::status::*;

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

pub(crate) type Units = Vec<u16, ProcessHeap>;
pub(crate) type Bytes = Vec<u8, ProcessHeap>;

pub(crate) fn heap() -> ProcessHeap {
    ProcessHeap::new()
}

pub(crate) fn units() -> Units {
    Vec::new_in(heap())
}

pub(crate) fn bytes() -> Bytes {
    Vec::new_in(heap())
}

/// `EXCEPTION_NONCONTINUABLE`.
const EXCEPTION_NONCONTINUABLE: u32 = 1;

/// Raise `status` as an RPC exception (`RpcRaiseException`).
pub(crate) fn raise(status: u32) -> ! {
    loop {
        imports::RaiseException(status, EXCEPTION_NONCONTINUABLE, 0, 0);
    }
}

/// minwine's log line for the runtime (D66).
pub(crate) fn log(parts: &[&[u8]]) {
    let mut all: [&[u8]; 8] = [b""; 8];
    all[0] = b"rpcrt4: ";
    for (slot, p) in all[1..].iter_mut().zip(parts) {
        *slot = p;
    }
    guest_common::log::log(&all[..parts.len().min(7) + 1]);
}

/// A value in hexadecimal, for log lines.
pub(crate) fn hex(v: u64, out: &mut [u8; 16]) -> &[u8] {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut n = 16;
    let mut v = v;
    loop {
        n -= 1;
        out[n] = D[(v & 0xf) as usize];
        v >>= 4;
        if v == 0 || n == 0 {
            break;
        }
    }
    &out[n..]
}

// ------------------------------------------------------------ strings

/// The NUL-terminated wide string at `p`, or `None` for NULL.
pub(crate) fn wide_in(p: u64) -> Option<Units> {
    if p == 0 {
        return None;
    }
    let mut v = units();
    v.extend(guest_common::ptr::wide_str(GuestPtr::new(p)).iter());
    Some(v)
}

/// The NUL-terminated ANSI string at `p`, one unit per byte (D963: the
/// text of string bindings is ASCII; other bytes pass through unchanged
/// both ways).
pub(crate) fn ansi_in(p: u64) -> Option<Units> {
    if p == 0 {
        return None;
    }
    let text = GuestSlice::<u8>::new(GuestPtr::new(p), guest_common::ptr::strlen(p));
    let mut v = units();
    v.extend(text.iter().map(u16::from));
    Some(v)
}

/// A new string from the process heap for the program, freed by
/// `RpcStringFree`: wide, or one byte per unit for `ansi`. 0 when out of
/// memory.
pub(crate) fn string_out(text: &[u16], ansi: bool) -> u64 {
    string_block(text, ansi).map_or(0, HeapBlock::into_raw)
}

/// The block [`string_out`] hands out, still owned here.
fn string_block(text: &[u16], ansi: bool) -> Option<HeapBlock> {
    if !ansi {
        return HeapBlock::from_units(text.iter().copied());
    }
    let block = HeapBlock::new(text.len() as u64 + 1)?;
    let out = GuestSlice::<u8>::new(GuestPtr::new(block.addr()), text.len() + 1);
    for (i, &c) in text.iter().chain(core::iter::once(&0)).enumerate() {
        out.set(i, c as u8);
    }
    Some(block)
}

fn text_in(p: u64, ansi: bool) -> Option<Units> {
    if ansi { ansi_in(p) } else { wide_in(p) }
}

/// The UUID at `p`.
pub(crate) fn uuid_at(p: u64) -> Uuid {
    let mut b = [0u8; 16];
    read_bytes_into(GuestPtr::new(p), &mut b);
    Uuid::from_bytes(b)
}

pub(crate) fn put_uuid(p: u64, u: Uuid) {
    write_bytes(GuestPtr::new(p), &u.to_bytes());
}

// ------------------------------------------------------------ UUIDs

/// `RPC_STATUS UuidCreate(UUID *Uuid)`: a random UUID, version 4 and the
/// RFC 4122 variant (Learn: "UuidCreate ... generates a UUID that cannot
/// be traced to the ethernet address of the computer"; that Windows sets
/// version 4 is inferred from the UUIDs it hands out, not observed here).
/// The random bytes are bcryptprimitives' `ProcessPrng`.
#[unsafe(no_mangle)]
pub extern "system" fn UuidCreate(uuid: Ptr) -> u32 {
    let uuid = nt_types::wide(uuid);
    if uuid == 0 {
        return RPC_S_INVALID_ARG;
    }
    let mut bytes = [0u8; 16];
    imports::ProcessPrng(GuestPtr::of(&mut bytes).addr(), 16);
    bytes[7] = bytes[7] & 0x0F | 0x40; // Data3's version nibble
    bytes[8] = bytes[8] & 0x3F | 0x80; // the variant
    write_bytes(GuestPtr::new(uuid), &bytes);
    RPC_S_OK
}

fn uuid_to_string(uuid: u64, out: u64, ansi: bool) -> u32 {
    if uuid == 0 || out == 0 {
        return RPC_S_INVALID_ARG;
    }
    let text = uuid_at(uuid).to_text();
    let mut u = [0u16; rpc::uuid::TEXT_LEN];
    for (d, s) in u.iter_mut().zip(text) {
        *d = u16::from(s);
    }
    let p = string_out(&u, ansi);
    guest_common::ptr::store_ptr(out, p);
    if p == 0 { RPC_S_OUT_OF_MEMORY } else { RPC_S_OK }
}

/// `RPC_STATUS UuidToStringA(const UUID *Uuid, RPC_CSTR *StringUuid)`:
/// the lower-case text form in a new string (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn UuidToStringA(uuid: Ptr, out: Ptr) -> u32 {
    let uuid = nt_types::wide(uuid);
    let out = nt_types::wide(out);
    uuid_to_string(uuid, out, true)
}

/// `RPC_STATUS UuidToStringW(const UUID *Uuid, RPC_WSTR *StringUuid)`
#[unsafe(no_mangle)]
pub extern "system" fn UuidToStringW(uuid: Ptr, out: Ptr) -> u32 {
    let uuid = nt_types::wide(uuid);
    let out = nt_types::wide(out);
    uuid_to_string(uuid, out, false)
}

fn uuid_from_string(text: u64, uuid: u64, ansi: bool) -> u32 {
    if uuid == 0 {
        return RPC_S_INVALID_ARG;
    }
    // Learn: a NULL string is the nil UUID.
    let Some(t) = text_in(text, ansi) else {
        put_uuid(uuid, Uuid::NIL);
        return RPC_S_OK;
    };
    match rpc::strbind::parse_uuid(&t) {
        Some(u) => {
            put_uuid(uuid, u);
            RPC_S_OK
        }
        None => RPC_S_INVALID_STRING_UUID,
    }
}

/// `RPC_STATUS UuidFromStringA(RPC_CSTR StringUuid, UUID *Uuid)`
#[unsafe(no_mangle)]
pub extern "system" fn UuidFromStringA(text: Ptr, uuid: Ptr) -> u32 {
    let text = nt_types::wide(text);
    let uuid = nt_types::wide(uuid);
    uuid_from_string(text, uuid, true)
}

/// `RPC_STATUS UuidFromStringW(RPC_WSTR StringUuid, UUID *Uuid)`
#[unsafe(no_mangle)]
pub extern "system" fn UuidFromStringW(text: Ptr, uuid: Ptr) -> u32 {
    let text = nt_types::wide(text);
    let uuid = nt_types::wide(uuid);
    uuid_from_string(text, uuid, false)
}

fn string_free(p: u64) -> u32 {
    if p == 0 {
        return RPC_S_OK;
    }
    // The string this DLL handed out, freed as it drops.
    drop(HeapBlock::from_raw(guest_common::ptr::load_ptr(p)));
    guest_common::ptr::store_ptr(p, 0);
    RPC_S_OK
}

/// `RPC_STATUS RpcStringFreeA(RPC_CSTR *String)`: frees a string this DLL
/// returned and sets the pointer to NULL.
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringFreeA(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    string_free(p)
}

/// `RPC_STATUS RpcStringFreeW(RPC_WSTR *String)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringFreeW(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    string_free(p)
}

// ------------------------------------------------------------ string bindings

fn compose(obj: u64, protseq: u64, addr: u64, ep: u64, opts: u64, out: u64, ansi: bool) -> u32 {
    let f = |p| text_in(p, ansi).unwrap_or_else(units);
    let s = rpc::strbind::compose(&f(obj), &f(protseq), &f(addr), &f(ep), &f(opts), &heap());
    if out == 0 {
        return RPC_S_OK;
    }
    let p = string_out(&s, ansi);
    guest_common::ptr::store_ptr(out, p);
    if p == 0 { RPC_S_OUT_OF_MEMORY } else { RPC_S_OK }
}

/// `RPC_STATUS RpcStringBindingComposeA(RPC_CSTR ObjUuid, RPC_CSTR ProtSeq,
/// RPC_CSTR NetworkAddr, RPC_CSTR Endpoint, RPC_CSTR Options, RPC_CSTR *StringBinding)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringBindingComposeA(
    obj: Ptr,
    protseq: Ptr,
    addr: Ptr,
    ep: Ptr,
    opts: Ptr,
    out: Ptr,
) -> u32 {
    let obj = nt_types::wide(obj);
    let protseq = nt_types::wide(protseq);
    let addr = nt_types::wide(addr);
    let ep = nt_types::wide(ep);
    let opts = nt_types::wide(opts);
    let out = nt_types::wide(out);
    compose(obj, protseq, addr, ep, opts, out, true)
}

/// `RPC_STATUS RpcStringBindingComposeW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringBindingComposeW(
    obj: Ptr,
    protseq: Ptr,
    addr: Ptr,
    ep: Ptr,
    opts: Ptr,
    out: Ptr,
) -> u32 {
    let obj = nt_types::wide(obj);
    let protseq = nt_types::wide(protseq);
    let addr = nt_types::wide(addr);
    let ep = nt_types::wide(ep);
    let opts = nt_types::wide(opts);
    let out = nt_types::wide(out);
    compose(obj, protseq, addr, ep, opts, out, false)
}

fn binding_parse(text: u64, obj: u64, protseq: u64, addr: u64, ep: u64, opts: u64, ansi: bool) -> u32 {
    let Some(t) = text_in(text, ansi) else { return RPC_S_INVALID_STRING_BINDING };
    let parts = match rpc::strbind::parse(&t, &heap()) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let outs = [
        (obj, &parts.object_text),
        (protseq, &parts.protseq),
        (addr, &parts.network_addr),
        (ep, &parts.endpoint),
        (opts, &parts.options),
    ];
    // Every string is made before any is stored: out of memory frees
    // those made so far as they drop.
    let mut done: [Option<HeapBlock>; 5] = Default::default();
    for (slot, (out, text)) in done.iter_mut().zip(&outs) {
        if *out == 0 {
            continue;
        }
        let Some(b) = string_block(text, ansi) else { return RPC_S_OUT_OF_MEMORY };
        *slot = Some(b);
    }
    for (block, (out, _)) in done.into_iter().zip(&outs) {
        if let Some(b) = block {
            guest_common::ptr::store_ptr(*out, b.into_raw());
        }
    }
    RPC_S_OK
}

/// `RPC_STATUS RpcStringBindingParseA(RPC_CSTR StringBinding, RPC_CSTR *ObjUuid,
/// RPC_CSTR *Protseq, RPC_CSTR *NetworkAddr, RPC_CSTR *Endpoint, RPC_CSTR *NetworkOptions)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringBindingParseA(text: Ptr, obj: Ptr, protseq: Ptr, addr: Ptr, ep: Ptr, opts: Ptr) -> u32 {
    let text = nt_types::wide(text);
    let obj = nt_types::wide(obj);
    let protseq = nt_types::wide(protseq);
    let addr = nt_types::wide(addr);
    let ep = nt_types::wide(ep);
    let opts = nt_types::wide(opts);
    binding_parse(text, obj, protseq, addr, ep, opts, true)
}

/// `RPC_STATUS RpcStringBindingParseW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringBindingParseW(text: Ptr, obj: Ptr, protseq: Ptr, addr: Ptr, ep: Ptr, opts: Ptr) -> u32 {
    let text = nt_types::wide(text);
    let obj = nt_types::wide(obj);
    let protseq = nt_types::wide(protseq);
    let addr = nt_types::wide(addr);
    let ep = nt_types::wide(ep);
    let opts = nt_types::wide(opts);
    binding_parse(text, obj, protseq, addr, ep, opts, false)
}

/// `void RpcRaiseException(RPC_STATUS exception)`: a noncontinuable
/// exception with the status as its code.
#[unsafe(no_mangle)]
pub extern "system" fn RpcRaiseException(status: u32) {
    raise(status)
}
