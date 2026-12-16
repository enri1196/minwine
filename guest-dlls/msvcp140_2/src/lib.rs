//! Our msvcp140_2.dll (M11, D902): a DLL with no exports whose only content
//! is its `VS_VERSIONINFO` resource at the Visual C++ redistributable's
//! version (D855), so a program that checks the runtime's file version
//! before it loads the DLL (Clair Obscur: Expedition 33's bootstrapper)
//! finds it. Until D902 it was an absent DLL (D735, D852), which has no
//! resources.

#![no_std]

// No process state: the entry point only returns TRUE.
guest_common::dll_entry!();
