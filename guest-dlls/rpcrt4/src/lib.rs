//! Our rpcrt4.dll (M11; D808, D963 to D967, D1353): `UuidCreate`, the UUID and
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
//! - [`pipe`], [`handle`] and [`text`]: the owned pipe ends, the handle types,
//!   and the program's strings.
//!
//! The i686 build has the UUID, string and binding functions only (D1148):
//! the interpreter knows the x64 argument area and layouts alone.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod abi;
mod binding;
mod handle;
mod imports;
mod pipe;
mod ptr;
#[cfg(not(target_arch = "x86"))]
mod server;
#[cfg(not(target_arch = "x86"))]
mod stub;
mod text;

/// What the 32-bit build has of the server runtime (D1148): nothing listens
/// and no call is active. The `RpcServer*` functions are left out.
#[cfg(target_arch = "x86")]
mod server {
    use crate::handle::BindingHandle;

    pub fn current_call() -> BindingHandle {
        BindingHandle::NULL
    }

    pub fn listening() -> bool {
        false
    }
}

use nt_types::abi::Guid;
use rpc::Uuid;
use rpc::status::*;

use crate::imports::ProcessHeap;
use crate::ptr::GuestPtr;
use crate::text::{Char, RpcString, Units, text_in};

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

pub(crate) fn heap() -> ProcessHeap {
    ProcessHeap::new()
}

/// An export's `RPC_STATUS`.
pub(crate) fn status(r: Result<(), u32>) -> u32 {
    r.map_or_else(|e| e, |()| RPC_S_OK)
}

/// `EXCEPTION_NONCONTINUABLE`.
const EXCEPTION_NONCONTINUABLE: u32 = 1;

/// Raise `status` as an RPC exception (`RpcRaiseException`). Nothing is
/// dropped on the way out: only an export's outermost function calls this,
/// once what it owned is gone.
pub(crate) fn raise(status: u32) -> ! {
    loop {
        imports::RaiseException(status, EXCEPTION_NONCONTINUABLE, 0, GuestPtr::null());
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

/// The first 96 characters of an endpoint's name, for log lines.
pub(crate) struct Shown([u8; 96], usize);

impl Shown {
    pub(crate) fn new(text: &[u16]) -> Shown {
        let mut narrow = [0u8; 96];
        for (d, &u) in narrow.iter_mut().zip(text) {
            *d = u as u8;
        }
        Shown(narrow, text.len().min(96))
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0[..self.1]
    }
}

// ------------------------------------------------------------ UUIDs

/// The UUID at `p`.
pub(crate) fn uuid_in(p: GuestPtr<Guid>) -> Uuid {
    Uuid::from_bytes(p.cast().read())
}

pub(crate) fn uuid_out(p: GuestPtr<Guid>, uuid: Uuid) {
    p.cast().write(uuid.to_bytes());
}

/// `RPC_STATUS UuidCreate(UUID *Uuid)`: a random UUID, version 4 and the
/// RFC 4122 variant (Learn: "UuidCreate ... generates a UUID that cannot
/// be traced to the ethernet address of the computer"; that Windows sets
/// version 4 is inferred from the UUIDs it hands out, not observed here).
/// The random bytes are bcryptprimitives' `ProcessPrng`.
#[unsafe(no_mangle)]
pub extern "system" fn UuidCreate(uuid: GuestPtr<Guid>) -> u32 {
    if uuid.is_null() {
        return RPC_S_INVALID_ARG;
    }
    let mut bytes = [0u8; 16];
    imports::ProcessPrng(ptr::start_of_mut(&mut bytes), 16);
    bytes[7] = bytes[7] & 0x0F | 0x40; // Data3's version nibble
    bytes[8] = bytes[8] & 0x3F | 0x80; // the variant
    uuid_out(uuid, Uuid::from_bytes(bytes));
    RPC_S_OK
}

fn uuid_to_string<C: Char>(uuid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<C>>) -> Result<(), u32> {
    if uuid.is_null() || out.is_null() {
        return Err(RPC_S_INVALID_ARG);
    }
    let string = RpcString::new(&uuid_in(uuid).to_text().map(u16::from));
    give(string, out)
}

/// Store a string for the program at `out`, or NULL there and the error.
fn give<C: Char>(string: Result<RpcString<C>, u32>, out: GuestPtr<GuestPtr<C>>) -> Result<(), u32> {
    match string {
        Ok(s) => {
            out.write(s.into_raw());
            Ok(())
        }
        Err(e) => {
            out.write(GuestPtr::null());
            Err(e)
        }
    }
}

/// `RPC_STATUS UuidToStringA(const UUID *Uuid, RPC_CSTR *StringUuid)`:
/// the lower-case text form in a new string (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn UuidToStringA(uuid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<u8>>) -> u32 {
    status(uuid_to_string(uuid, out))
}

/// `RPC_STATUS UuidToStringW(const UUID *Uuid, RPC_WSTR *StringUuid)`
#[unsafe(no_mangle)]
pub extern "system" fn UuidToStringW(uuid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    status(uuid_to_string(uuid, out))
}

fn uuid_from_string<C: Char>(text: GuestPtr<C>, uuid: GuestPtr<Guid>) -> Result<(), u32> {
    if uuid.is_null() {
        return Err(RPC_S_INVALID_ARG);
    }
    // Learn: a NULL string is the nil UUID.
    let parsed = match text_in(text)? {
        Some(text) => rpc::strbind::parse_uuid(&text).ok_or(RPC_S_INVALID_STRING_UUID)?,
        None => Uuid::NIL,
    };
    uuid_out(uuid, parsed);
    Ok(())
}

/// `RPC_STATUS UuidFromStringA(RPC_CSTR StringUuid, UUID *Uuid)`
#[unsafe(no_mangle)]
pub extern "system" fn UuidFromStringA(text: GuestPtr<u8>, uuid: GuestPtr<Guid>) -> u32 {
    status(uuid_from_string(text, uuid))
}

/// `RPC_STATUS UuidFromStringW(RPC_WSTR StringUuid, UUID *Uuid)`
#[unsafe(no_mangle)]
pub extern "system" fn UuidFromStringW(text: GuestPtr<u16>, uuid: GuestPtr<Guid>) -> u32 {
    status(uuid_from_string(text, uuid))
}

fn string_free<C>(string: GuestPtr<GuestPtr<C>>) -> u32 {
    if !string.is_null() {
        text::free(string.read());
        string.write(GuestPtr::null());
    }
    RPC_S_OK
}

/// `RPC_STATUS RpcStringFreeA(RPC_CSTR *String)`: frees a string this DLL
/// returned and sets the pointer to NULL.
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringFreeA(string: GuestPtr<GuestPtr<u8>>) -> u32 {
    string_free(string)
}

/// `RPC_STATUS RpcStringFreeW(RPC_WSTR *String)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringFreeW(string: GuestPtr<GuestPtr<u16>>) -> u32 {
    string_free(string)
}

// ------------------------------------------------------------ string bindings

fn compose<C: Char>(parts: [GuestPtr<C>; 5], out: GuestPtr<GuestPtr<C>>) -> Result<(), u32> {
    let part = |i: usize| -> Result<Units, u32> { Ok(text_in(parts[i])?.unwrap_or(Units::new_in(heap()))) };
    let (object, protseq, addr, endpoint, options) = (part(0)?, part(1)?, part(2)?, part(3)?, part(4)?);
    if out.is_null() {
        return Ok(());
    }
    let text = rpc::strbind::compose(&object, &protseq, &addr, &endpoint, &options, &heap());
    give(RpcString::new(&text), out)
}

/// `RPC_STATUS RpcStringBindingComposeA(RPC_CSTR ObjUuid, RPC_CSTR ProtSeq,
/// RPC_CSTR NetworkAddr, RPC_CSTR Endpoint, RPC_CSTR Options, RPC_CSTR *StringBinding)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringBindingComposeA(
    object: GuestPtr<u8>,
    protseq: GuestPtr<u8>,
    addr: GuestPtr<u8>,
    endpoint: GuestPtr<u8>,
    options: GuestPtr<u8>,
    out: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    status(compose([object, protseq, addr, endpoint, options], out))
}

/// `RPC_STATUS RpcStringBindingComposeW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringBindingComposeW(
    object: GuestPtr<u16>,
    protseq: GuestPtr<u16>,
    addr: GuestPtr<u16>,
    endpoint: GuestPtr<u16>,
    options: GuestPtr<u16>,
    out: GuestPtr<GuestPtr<u16>>,
) -> u32 {
    status(compose([object, protseq, addr, endpoint, options], out))
}

/// Parse `text` into the strings that the program asks for in `outs`: the
/// object UUID, the protocol sequence, the network address, the endpoint and
/// the options.
fn binding_parse<C: Char>(text: GuestPtr<C>, outs: [GuestPtr<GuestPtr<C>>; 5]) -> Result<(), u32> {
    let text = text_in(text)?.ok_or(RPC_S_INVALID_STRING_BINDING)?;
    let parts = rpc::strbind::parse(&text, &heap())?;
    let texts = [&parts.object_text, &parts.protseq, &parts.network_addr, &parts.endpoint, &parts.options];
    // Every string is made before any is stored: out of memory frees
    // those made so far as they drop.
    let mut strings: [Option<RpcString<C>>; 5] = [const { None }; 5];
    for (string, (out, text)) in strings.iter_mut().zip(outs.iter().zip(texts)) {
        if !out.is_null() {
            *string = Some(RpcString::new(text)?);
        }
    }
    for (string, out) in strings.into_iter().zip(outs) {
        if let Some(string) = string {
            out.write(string.into_raw());
        }
    }
    Ok(())
}

/// `RPC_STATUS RpcStringBindingParseA(RPC_CSTR StringBinding, RPC_CSTR *ObjUuid,
/// RPC_CSTR *Protseq, RPC_CSTR *NetworkAddr, RPC_CSTR *Endpoint, RPC_CSTR *NetworkOptions)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringBindingParseA(
    text: GuestPtr<u8>,
    object: GuestPtr<GuestPtr<u8>>,
    protseq: GuestPtr<GuestPtr<u8>>,
    addr: GuestPtr<GuestPtr<u8>>,
    endpoint: GuestPtr<GuestPtr<u8>>,
    options: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    status(binding_parse(text, [object, protseq, addr, endpoint, options]))
}

/// `RPC_STATUS RpcStringBindingParseW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcStringBindingParseW(
    text: GuestPtr<u16>,
    object: GuestPtr<GuestPtr<u16>>,
    protseq: GuestPtr<GuestPtr<u16>>,
    addr: GuestPtr<GuestPtr<u16>>,
    endpoint: GuestPtr<GuestPtr<u16>>,
    options: GuestPtr<GuestPtr<u16>>,
) -> u32 {
    status(binding_parse(text, [object, protseq, addr, endpoint, options]))
}

/// `void RpcRaiseException(RPC_STATUS exception)`: a noncontinuable
/// exception with the status as its code.
#[unsafe(no_mangle)]
pub extern "system" fn RpcRaiseException(status: u32) {
    raise(status)
}
