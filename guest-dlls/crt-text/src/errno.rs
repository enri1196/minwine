//! `errno` values, and `errno` in the calling runtime.

use crate::Crt;

pub const ENOENT: i32 = 2;
pub const EBADF: i32 = 9;
pub const ECHILD: i32 = 10;
pub const ENOMEM: i32 = 12;
pub const EACCES: i32 = 13;
pub const EEXIST: i32 = 17;
pub const EINVAL: i32 = 22;
pub const EDOM: i32 = 33;
pub const ERANGE: i32 = 34;
pub const EILSEQ: i32 = 42;

pub fn set_in(st: impl Crt, e: i32) {
    st.errno().write(e);
}

pub fn get_in(st: impl Crt) -> i32 {
    st.errno().read()
}
