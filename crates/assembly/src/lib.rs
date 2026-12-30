//! The names of .NET assemblies (M11, D1634), `no_std` without `alloc`: the
//! guest fusion.dll and mscoree.dll use it, and it is tested on the host.
//!
//! - [`Manifest`]: what the metadata of a file says it is (ECMA-335 II.22,
//!   II.24);
//! - [`Name`]: a name and the parts of it that are said, and its text, the
//!   display name (Learn, `AssemblyName.FullName`);
//! - [`Name::folder`] and [`Name::of_folder`]: its place in the global
//!   assembly cache of .NET Framework 1.0 to 3.5.

#![no_std]

#[cfg(test)]
extern crate std;

mod manifest;
mod name;
#[cfg(test)]
mod tests;

pub use manifest::{Bad, Manifest};
pub use name::{Arch, FOLDERS, Key, Name, Token, Version, part};
