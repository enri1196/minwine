//! What oleaut32 computes (P15, D1320).
//!
//! `no_std`, no `unsafe`. The pieces:
//!
//! - [`locale`]: the texts of a locale these functions need, asked for one
//!   at a time;
//! - [`arith`]: the operators of two VARIANTs and of one;
//! - [`date`]: the calendar parts of a DATE, and date text in;
//! - [`picture`]: dates and times by a locale's pictures;
//! - [`number`]: number text in, as digits and a power of ten, and the
//!   VARIANT types such a number becomes.

#![no_std]

pub mod arith;
pub mod date;
pub mod locale;
pub mod number;
pub mod picture;

#[cfg(test)]
mod arith_tests;
#[cfg(test)]
mod tests;
