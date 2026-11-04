//! The logic behind ucrtbase, vcruntime140 and msvcrt, without guest
//! memory (D103).
//!
//! Guest DLLs are `no_std` with `test = false`, so what can be tested on
//! the host lives here, as `rtl` does for ntdll. This crate is `no_std`,
//! has no allocator and no `unsafe`. Guest memory, arguments and code-page
//! conversion reach it through traits the DLLs implement.
//!
//! - [`printf`]: the engine behind `__stdio_common_v*printf` (D106);
//! - [`scanf`]: the engine behind msvcrt's `sscanf` (D106);
//! - [`float`]: decimal digits and layouts for `%e`, `%f`, `%g`, `%a`;
//! - [`argv`]: splitting a command line into `argv` (D104);
//! - [`strto`]: `strtol`, `strtod` and friends (D106);
//! - [`rterr`]: the text of msvcrt's runtime errors (`_amsg_exit`, D118);
//! - [`cxxeh`]: the Microsoft C++ exception engine of vcruntime140 and
//!   vcruntime140_1 (D165, D168);
//! - [`iostream`]: msvcp140's `num_put` and `num_get` conversions (D169);
//! - [`syserr`]: msvcp140's error texts and Win32 error mapping (D169).

#![no_std]

pub mod argv;
pub mod cxxeh;
pub mod float;
pub mod iostream;
pub mod math;
pub mod printf;
pub mod rterr;
pub mod scanf;
pub mod strto;
pub mod syserr;
