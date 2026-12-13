//! Microsoft redistributables from the copies the user's Steam downloaded
//! (D444 item 2, D859). minwine never ships or downloads them: it unpacks
//! the installer Steam put on the user's machine and takes a few DLLs.
//!
//! - [`cab`]: cabinet files ([MS-CAB]), one cabinet of a set, its folders,
//!   files and data blocks, with stored and MSZIP data.
//! - [`burn`]: a WiX Burn bundle's `.wixburn` section and its attached
//!   containers, the layout observed in `VC_redist.x64.exe` 14.52.37025.0.
//! - [`vc`]: the rule that takes the x64 DLLs D859 names from the Visual
//!   C++ v14 redistributable.
//!
//! Where the bundle is found is `crates/steam`'s (`common_redist`); where
//! the DLLs go is the CLI's (`prefix.rs`).

pub mod burn;
pub mod cab;
pub mod vc;

/// Synthetic bundles for tests here and in the CLI (feature `fixtures`).
#[cfg(any(test, feature = "fixtures"))]
#[doc(hidden)]
pub mod fixture;
