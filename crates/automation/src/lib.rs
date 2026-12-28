//! What oleaut32 computes (P15, D1320).
//!
//! `no_std`, no `unsafe`. The pieces:
//!
//! - [`locale`]: the texts of a locale these functions need, asked for one
//!   at a time;
//! - [`arith`]: the operators of two VARIANTs and of one;
//! - [`digits`] and [`format`]: numbers, dates and texts by the formats of
//!   Visual Basic;
//! - [`font`]: what a font object keeps and saves;
//! - [`image`]: icon and GIF files;
//! - [`jpeg`]: JPEG files, by zune-jpeg (D1490);
//! - [`hash`]: the hash of a name;
//! - [`date`]: the calendar parts of a DATE, and date text in;
//! - [`picture`]: dates and times by a locale's pictures;
//! - [`number`]: number text in, as digits and a power of ten, and the
//!   VARIANT types such a number becomes;
//! - [`typelib`]: type libraries and their files (D1321), with `alloc` and
//!   generic over the allocator.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod arith;
pub mod date;
pub mod digits;
pub mod font;
pub mod format;
pub mod hash;
mod hash_tables;
pub mod image;
pub mod jpeg;
pub mod locale;
pub mod number;
pub mod picture;
pub mod typelib;

#[cfg(test)]
mod arith_tests;
#[cfg(test)]
mod format_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod typelib_tests;
