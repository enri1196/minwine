//! Invalid parameters in the calling runtime (D104, D177).

use crate::{Crt, errno};

/// Report an invalid parameter: the runtime's handler, if it has one.
pub fn parameter_for(st: impl Crt) {
    st.invalid_parameter();
}

/// Fail an argument check: set `errno` to `EINVAL`, report, and give `ret`. The
/// handler finds the new `errno` (native runs C1 and C2, D1461).
pub fn fail_in<T>(st: impl Crt, ret: T) -> T {
    fail_with(st, errno::EINVAL, ret)
}

/// [`fail_in`] with another `errno`.
pub fn fail_with<T>(st: impl Crt, e: i32, ret: T) -> T {
    errno::set_in(st, e);
    parameter_for(st);
    ret
}

/// [`fail_with`] for a function that sets `_doserrno` too, to `os`.
pub fn fail_dos<T>(st: impl Crt, os: u32, e: i32, ret: T) -> T {
    st.doserrno().write(os);
    fail_with(st, e, ret)
}

/// [`fail_in`] in the functions whose handler still finds the old `errno`: the
/// conversions of whole strings, a bad base, and the `printf` family (native
/// runs C1 and C2, D1461).
pub fn fail_late<T>(st: impl Crt, ret: T) -> T {
    fail_late_with(st, errno::EINVAL, ret)
}

/// [`fail_late`] with another `errno`.
pub fn fail_late_with<T>(st: impl Crt, e: i32, ret: T) -> T {
    parameter_for(st);
    errno::set_in(st, e);
    ret
}
