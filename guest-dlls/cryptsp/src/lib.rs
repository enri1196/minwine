//! cryptsp.dll (D880): the CryptoAPI's provider-side DLL. A Microsoft
//! `d3dcompiler_47.dll` imports its hashing functions from it. On Windows
//! advapi32 forwards these functions to cryptsp; in minwine they are
//! advapi32's (D738 item 6, D747), so cryptsp forwards to advapi32
//! (`exports.def`) and holds no code of its own.

#![no_std]

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();
