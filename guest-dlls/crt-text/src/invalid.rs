//! Invalid parameters in the calling runtime (D104, D177).

use crate::{Crt, errno};

/// Report an invalid parameter: the runtime's handler, if it has one.
pub fn parameter_for(st: impl Crt) {
    st.invalid_parameter();
}

/// Fail an argument check: report, set `EINVAL`, and give `ret`.
pub fn fail_in<T>(st: impl Crt, ret: T) -> T {
    fail_with(st, errno::EINVAL, ret)
}

/// [`fail_in`] with another `errno`.
pub fn fail_with<T>(st: impl Crt, e: i32, ret: T) -> T {
    parameter_for(st);
    errno::set_in(st, e);
    ret
}
