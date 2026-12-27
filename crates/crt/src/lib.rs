//! The logic behind ucrtbase, vcruntime140 and msvcrt, without guest
//! memory (D103).
//!
//! Guest DLLs are `no_std` with `test = false`, so what can be tested on
//! the host lives here, as `rtl` does for ntdll. This crate is `no_std`,
//! has no allocator and no `unsafe`. Guest memory, arguments and code-page
//! conversion reach it through traits the DLLs implement.
//!
//! - [`printf`]: the engine behind `__stdio_common_v*printf` (D106);
//! - [`scanf`]: the engine behind msvcrt's `sscanf` and UCRT's `__stdio_common_v*scanf` (D106, D183);
//! - [`float`]: decimal digits and layouts for `%e`, `%f`, `%g`, `%a`;
//! - [`argv`]: splitting a command line into `argv` (D104);
//! - [`strto`]: `strtol`, `strtod` and friends (D106), and [`longdouble`]:
//!   `_atoldbl` (D1323);
//! - [`rterr`]: the text of msvcrt's runtime errors (`_amsg_exit`, D118);
//! - [`cxxeh`]: the Microsoft C++ exception engine of vcruntime140 and
//!   vcruntime140_1 (D165, D168);
//! - [`iostream`]: msvcp140's `num_put` and `num_get` conversions (D169);
//! - [`syserr`]: msvcp140's error texts and Win32 error mapping (D169);
//! - [`multprec`]: msvcp140's `_MP_*` multiprecision helpers, and
//!   [`xlocinfo`]: its `_Mbrtowc` and `_Locinfo` names (D796);
//! - [`sort`]: `qsort`, `bsearch` and `rand`; [`fileinfo`]: open flags and
//!   `_stat64`; [`calendar`]: `gmtime`, `localtime`, `mktime`, `strftime` (D178);
//! - [`signals`]: the signal of an exception (D1329); [`secure`]: the bounded `_s` string copies, restartable UTF-8 and
//!   `clock` (D182);
//! - [`nls`]: kernelbase's English (United States) locale information,
//!   date and time pictures and word sort (D183); [`collation`]: the root
//!   DUCET collation behind CompareStringW (D185), and [`find`]: the
//!   searches of FindNLSStringEx and FindStringOrdinal (D1117); [`conio`]: UCRT conio's
//!   extended keys, pushback and line rules (D656); [`fdinherit`]: the
//!   descriptor table a child receives in `lpReserved2` (D674 item 7);
//!   [`spawn`]: the command line, environment block, program search and
//!   `_pipe` modes of the spawn and exec family (D675, D676);
//!   [`dosmap`]: the Win32 error to `errno` table (D104, D675 item 7);
//! - [`calsys`]: the calendars of kernel32's CALDATETIME functions, and
//!   [`duration`]: its duration pictures; [`nls_user`]: what `SetLocaleInfo`
//!   changes (D1279);
//! - [`cstring`]: the string and memory functions of `string.h` over a
//!   caller's memory, [`ntcrt`] and [`ntprintf`]: the character classes,
//!   numbers and formatted output of ntdll's own C runtime (D1271);
//! - [`abi`]: the CRT's public structures (`FILE`, `_stat64`, `lconv`,
//!   `tm`, ...) as `#[repr(C)]` types (D688 rule 5).

#![no_std]

pub mod abi;
pub mod aligned;
pub mod allocation;
pub mod argv;
pub mod calendar;
pub mod calsys;
pub mod cxxeh;
pub mod dosmap;
pub mod duration;
pub mod errtext;
pub mod float;
pub mod iostream;
pub mod longdouble;
pub mod math;
pub mod mbstring;
pub mod multprec;
pub mod pathroot;
pub mod printf;
pub mod rterr;
pub mod scanf;
pub mod secure;
pub mod signals;
pub mod splitpath;
pub mod strto;
pub mod syserr;

pub mod classification;
pub mod collation;
pub mod conio;
pub mod cstring;
pub mod fdinherit;
pub mod fileinfo;
pub mod find;
pub mod locale;
pub mod nls;
pub mod nls_user;
pub mod ntcrt;
pub mod ntprintf;
pub mod sort;
pub mod spawn;
pub mod time;
pub mod windows_collation;
pub mod xlocinfo;
