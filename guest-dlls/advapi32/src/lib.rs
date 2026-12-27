//! Our advapi32.dll (M9 Task 19, D307), its registry functions first. The
//! ones of `api-ms-win-core-registry-l1` (and `RegOverridePredefKey`,
//! whose predefined-key table is kernelbase's) are forwarders to
//! kernelbase (`exports.def`); `registry.rs` holds those of
//! `api-ms-win-core-registry-l2`: the Win 3.1 forms, the transacted forms,
//! remote registries, reflection, replace and the plain save. The
//! read-only token functions of D543 forward to kernelbase too. The
//! CryptoAPI's random-number part and `RtlGenRandom` are here (D738 item
//! 6), and its MD5, SHA-1 and SHA-256 hashing (D747), and `GetUserNameA/W`
//! (D782, `user.rs`), and
//! `ConvertStringSecurityDescriptorToSecurityDescriptorA/W` (D793,
//! `security.rs`), and `LookupPrivilegeValueA/W` (D798 item 5,
//! `security.rs`; the privileges' adjustment, `ImpersonateSelf` and
//! `RevertToSelf` forward to kernelbase), and the named and handle
//! security functions and `SetEntriesInAclA/W` (D844, `secinfo.rs`).
//! D880 adds the event log's writer (`eventlog.rs`), the service manager's
//! client over an empty database (`services.rs`), `BuildTrusteeWithSidW`,
//! and forwarders to kernelbase's absolute descriptor and ACL functions.
//! D951 adds the account lookups and SID strings (`account.rs`) and
//! `ConvertSecurityDescriptorToStringSecurityDescriptorW` (`security.rs`).
//! D1281 adds the rest of security: the ANSI forms (`ansi.rs`), privilege
//! names (`privname.rs`), trustees (`trustee.rs`), what an ACL says
//! (`aclentries.rs`), the source of inherited entries (`inheritance.rs`),
//! descriptors set over a tree (`tree.rs`) and conditional entries
//! (`condition.rs`); and `RegRenameKey` (`registry.rs`) and `IsTextUnicode`
//! (`text.rs`). Token functions that need NT calls minwine lacks are left.
//! D1309 completes the CryptoAPI: contexts, hashes and providers
//! (`crypt.rs`), keys (`cryptkey.rs`), key containers (`keyset.rs`), over
//! bcrypt.dll's RSA (`engine.rs`).
//! D1421 gives every handle, pointer and error its type (`handle.rs`, `ptr.rs`,
//! `error.rs`).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod account;
mod aclentries;
mod ansi;
mod condition;
mod credentials;
mod crypt;
mod cryptkey;
mod descriptor;
mod engine;
mod error;
mod eventlog;
mod exclusive;
mod handle;
mod imports;
mod inheritance;
mod keyset;
mod logon;
mod lsa;
mod object;
mod objsec;
mod old;
mod privname;
mod ptr;
mod registry;
mod secinfo;
mod security;
mod services;
mod shutdown;
mod store;
mod text;
mod tracing;
mod tree;
mod trustee;
mod user;

use error::Win32;
use ptr::GuestPtr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// cng links `alloc`; nothing here allocates through it (D682 item 3).
guest_common::explicit_allocators_only!();

// `RegLoadMUIStringA/W` (M9 Task 41 slice 3, D667 item 1): advapi32's own
// entries on 26100 (code, not forwarders, r1 `exports-advapi32-*`), each
// an assembly label `advapi32_<name>` that jumps through advapi32's import
// of kernelbase's function of the same name, exported as `<name> =
// advapi32_<name>`. A Rust function of that name would be the import's own
// symbol.
guest_common::own_entry! {
    import "advapi32_":
    RegLoadMUIStringA,
    RegLoadMUIStringW,
}

/// `BOOLEAN SystemFunction036(PVOID RandomBuffer, ULONG RandomBufferLength)`
/// (`RtlGenRandom`): TRUE, the bytes from `ProcessPrng`.
#[unsafe(no_mangle)]
pub extern "system" fn SystemFunction036(buffer: GuestPtr<u8>, len: u32) -> u8 {
    imports::ProcessPrng(buffer, u64::from(len)) as u8
}
