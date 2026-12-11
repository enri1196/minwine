//! A new fiber's or thread's stack sizes (kernelbase `CreateFiberEx`,
//! D795; the runtime's `NtCreateThreadEx`, D805).
//!
//! Learn ("Thread Stack Size", which `CreateFiber` and `CreateFiberEx`
//! point to): a size of zero takes the executable's default from its
//! header; the commit size is rounded up to a page and the reserve size to
//! the allocation granularity; and when the commit size is at least the
//! reserve size, the reserve becomes the commit size rounded up to a
//! multiple of 1 MB.
//!
//! The commit size decides only the reserve here: minwine commits a fiber's
//! stack whole but for its lowest page, as it does a thread's (no
//! `PAGE_GUARD` growth), so the reserve is what a program sees.

use nt_types::layout::{ALLOCATION_GRANULARITY, PAGE_SIZE};

/// The multiple a commit size at least the reserve size rounds the
/// reserve up to (Learn, "Thread Stack Size").
pub const RESERVE_ROUND: u64 = 0x10_0000;

/// A fiber stack's sizes, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackSizes {
    /// Rounded up to a page.
    pub commit: u64,
    /// Rounded up to the allocation granularity, and never below it.
    pub reserve: u64,
}

/// The sizes of a stack asked for with `commit` and `reserve` (0: the
/// image's `image_commit` and `image_reserve`, `SizeOfStackCommit` and
/// `SizeOfStackReserve`). `None` when a size overflows.
pub fn stack_sizes(commit: u64, reserve: u64, image_commit: u64, image_reserve: u64) -> Option<StackSizes> {
    let commit = if commit == 0 { image_commit } else { commit };
    let mut reserve = if reserve == 0 { image_reserve } else { reserve };
    if commit >= reserve {
        reserve = commit.checked_next_multiple_of(RESERVE_ROUND)?;
    }
    let commit = commit.max(PAGE_SIZE).checked_next_multiple_of(PAGE_SIZE)?;
    let reserve = reserve.max(ALLOCATION_GRANULARITY).checked_next_multiple_of(ALLOCATION_GRANULARITY)?;
    Some(StackSizes { commit, reserve })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 0x10_0000;

    #[test]
    fn zero_takes_the_image_defaults() {
        assert_eq!(stack_sizes(0, 0, 0x1000, MB), Some(StackSizes { commit: 0x1000, reserve: MB }));
        assert_eq!(stack_sizes(0, 0, 0x1000, 2 * MB), Some(StackSizes { commit: 0x1000, reserve: 2 * MB }));
    }

    #[test]
    fn commit_rounds_to_a_page_and_reserve_to_the_granularity() {
        assert_eq!(stack_sizes(0x1001, 0x2_0001, 0x1000, MB), Some(StackSizes { commit: 0x2000, reserve: 0x3_0000 }));
        assert_eq!(stack_sizes(1, 1, 0x1000, MB), Some(StackSizes { commit: 0x1000, reserve: MB }));
    }

    #[test]
    fn a_commit_at_least_the_reserve_rounds_the_reserve_to_1_mb() {
        // CreateFiber(dwStackSize) asks for a commit with the image's
        // reserve.
        assert_eq!(stack_sizes(MB, 0, 0x1000, MB), Some(StackSizes { commit: MB, reserve: MB }));
        assert_eq!(stack_sizes(MB + 1, 0, 0x1000, MB), Some(StackSizes { commit: MB + 0x1000, reserve: 2 * MB }));
        assert_eq!(stack_sizes(0x3_0000, 0x2_0000, 0x1000, MB), Some(StackSizes { commit: 0x3_0000, reserve: MB }));
    }

    #[test]
    fn a_reserve_below_the_granularity_is_raised_to_it() {
        assert_eq!(stack_sizes(0, 0, 0, 0), Some(StackSizes { commit: 0x1000, reserve: 0x1_0000 }));
    }

    #[test]
    fn overflow_is_none() {
        assert_eq!(stack_sizes(u64::MAX, 0, 0x1000, MB), None);
        assert_eq!(stack_sizes(0x1000, u64::MAX, 0x1000, MB), None);
    }
}
