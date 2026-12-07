//! Our msimg32.dll (M9 Task 46, D737): `AlphaBlend`, `TransparentBlt` and
//! `GradientFill`, which are gdi32's `GdiAlphaBlend`, `GdiTransparentBlt`
//! and `GdiGradientFill`, so its exports are forwarders. Notepad++ imports
//! `AlphaBlend`; SumatraPDF delay-loads it.

#![no_std]

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// Forwarders only: nothing to initialise.
guest_common::dll_entry!();
