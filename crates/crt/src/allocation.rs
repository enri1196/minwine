//! D104/D211: allocation failure calls the handler before reporting ENOMEM.

/// Retry after each failed attempt while the handler requests another attempt.
/// The caller sets errno only after this returns zero, so a recovering handler
/// does not observe a premature ENOMEM from this allocation.
pub fn retry(mut allocate: impl FnMut() -> u64, mut handler: impl FnMut() -> bool) -> u64 {
    loop {
        let block = allocate();
        if block != 0 || !handler() {
            return block;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn handler_runs_between_failure_and_successful_retry() {
        let step = Cell::new(0);
        assert_eq!(
            retry(
                || {
                    let n = step.get();
                    step.set(n + 1);
                    match n {
                        0 => 0,
                        2 => 42,
                        _ => panic!("allocation before handler"),
                    }
                },
                || {
                    assert_eq!(step.get(), 1);
                    step.set(2);
                    true
                }
            ),
            42
        );
        assert_eq!(step.get(), 3);
    }

    #[test]
    fn success_skips_handler_and_rejection_stops_retrying() {
        assert_eq!(retry(|| 42, || panic!("handler after success")), 42);
        let attempts = Cell::new(0);
        assert_eq!(
            retry(
                || {
                    attempts.set(attempts.get() + 1);
                    0
                },
                || false
            ),
            0
        );
        assert_eq!(attempts.get(), 1);
    }
}
