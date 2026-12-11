//! Our rpcrt4.dll (M11, D808): `UuidCreate`, which God of War (2018)
//! imports. No RPC runtime.

#![no_std]
#![allow(non_snake_case)]

#[allow(dead_code)]
mod imports;

use guest_common::ptr::{GuestPtr, write_bytes};

guest_common::dll_entry!();

/// `RPC_S_OK`.
const RPC_S_OK: u32 = 0;
/// `RPC_S_INVALID_ARG` (inferred for a NULL pointer).
const RPC_S_INVALID_ARG: u32 = 87;

/// `RPC_STATUS UuidCreate(UUID *Uuid)`: a random UUID, version 4 and the
/// RFC 4122 variant (Learn: "UuidCreate ... generates a UUID that cannot
/// be traced to the ethernet address of the computer"; that Windows sets
/// version 4 is inferred from the UUIDs it hands out, not observed here).
/// The random bytes are bcryptprimitives' `ProcessPrng`.
#[unsafe(no_mangle)]
pub extern "system" fn UuidCreate(uuid: u64) -> u32 {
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
