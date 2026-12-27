//! COM's pure logic (M9 Task 21, D318 to D321).
//!
//! `no_std`, no allocator, no `unsafe`: combase, ole32 and oleaut32 call it
//! with values they copied out of guest memory, and the host tests it with
//! the values the native probe runs printed
//! (`docs/m9-evidence/task21-com-probe-r*-windows/`). The pieces:
//!
//! - [`hr`]: the HRESULTs these functions return;
//! - [`guid`]: GUID text in and out, with Windows' partial writes;
//! - [`objref`]: the OBJREF marshal data of the standard marshaling subset;
//! - [`apartment`]: where a threading model puts an object;
//! - [`wait`]: `CoWaitForMultipleHandles`' argument and result rules;
//! - [`bstr`]: the BSTR block's layout;
//! - [`decimal`]: DECIMAL arithmetic;
//! - [`variant`]: `VariantChangeType`'s scalar conversions, number text in
//!   and out;
//! - [`propvariant`]: which VARTYPEs `PropVariantClear` takes and what it
//!   frees.

#![no_std]

pub mod apartment;
pub mod bstr;
pub mod decimal;
pub mod guid;
pub mod hr;
pub mod objref;
pub mod propvariant;
pub mod variant;
pub mod wait;

#[cfg(test)]
mod decimal_tests;
#[cfg(test)]
mod tests;
