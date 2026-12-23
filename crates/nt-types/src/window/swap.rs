//! gdi32's SwapBuffers at a swap interval of 1 (D1089): what it asks with
//! [`PACE_SWAP`](super::PACE_SWAP), and the interval of `opengl32.dll`
//! around the swap, here because the guest DLLs have no host tests.

/// Before a swap: 1 once the compositor drew the window's last frame, after
/// 50 ms at most; 0 at once when no paced Vulkan device presents the window.
pub const WAIT: u64 = 0;
/// After a swap that was not paced: the Vulkan device that presents the
/// window is paced from now on (1), or there is none (0).
pub const PRESENTED: u64 = 1;
/// The interval is 0 now: no device is paced any more. No device context.
pub const OFF: u64 = 2;
/// What the handle is to OpenGL (D1092): [`NO_DC`], [`MEMORY_DC`] or
/// [`WINDOW_DC`].
pub const KIND: u64 = 3;

/// NULL, no device context, or one deleted, released or of a window that is
/// gone.
pub const NO_DC: u64 = 0;
pub const MEMORY_DC: u64 = 1;
/// A window's or the screen's.
pub const WINDOW_DC: u64 = 2;

/// The swaps under way for which the OpenGL's own wait is off.
///
/// That wait is the OpenGL's interval, one value for the process, which its
/// swap reads: it is 0 for the length of a swap the runtime paces, and 1
/// again when the last of them is over. All of it is called with one lock
/// held; the swaps themselves are not.
#[derive(Debug, Default)]
pub struct Unwaited {
    swaps: u32,
}

impl Unwaited {
    pub const fn new() -> Unwaited {
        Unwaited { swaps: 0 }
    }

    /// The program's interval, given the value the OpenGL has: a 0 while a
    /// swap is under way is the one set here.
    pub fn interval(&self, value: i32) -> i32 {
        if value == 0 && self.swaps != 0 { 1 } else { value }
    }

    /// A swap the runtime paces starts. False when the interval (`value` the
    /// OpenGL's) is not 1, and then there is no [`Unwaited::end`].
    pub fn begin(&mut self, value: i32, set: impl FnOnce(i32)) -> bool {
        if self.interval(value) != 1 {
            return false;
        }
        if value == 1 {
            set(0);
        }
        self.swaps += 1;
        true
    }

    /// It is over, however it ended. The last one gives the 1 back, unless
    /// the program set another interval meanwhile.
    pub fn end(&mut self, get: impl FnOnce() -> i32, set: impl FnOnce(i32)) {
        self.swaps = self.swaps.saturating_sub(1);
        if self.swaps == 0 && get() == 0 {
            set(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use core::cell::Cell;

    use super::*;

    /// An OpenGL's interval, as `get` and `set` reach it.
    fn end(u: &mut Unwaited, value: &Cell<i32>) {
        u.end(|| value.get(), |v| value.set(v));
    }

    fn begin(u: &mut Unwaited, value: &Cell<i32>) -> bool {
        u.begin(value.get(), |v| value.set(v))
    }

    #[test]
    fn a_swap_runs_at_interval_0_and_gives_the_1_back() {
        let (mut u, value) = (Unwaited::new(), Cell::new(1));
        assert!(begin(&mut u, &value));
        assert_eq!((value.get(), u.interval(value.get())), (0, 1));
        end(&mut u, &value);
        assert_eq!((value.get(), u.interval(value.get())), (1, 1));
    }

    #[test]
    fn other_intervals_are_left_alone() {
        for i in [0, 2, 3, -1] {
            let (mut u, value) = (Unwaited::new(), Cell::new(i));
            assert!(!begin(&mut u, &value));
            assert_eq!((value.get(), u.interval(i)), (i, i));
        }
    }

    #[test]
    fn two_swaps_at_once_share_the_0() {
        let (mut u, value) = (Unwaited::new(), Cell::new(1));
        assert!(begin(&mut u, &value) && begin(&mut u, &value));
        end(&mut u, &value);
        assert_eq!(value.get(), 0, "the other swap has not read it yet");
        assert!(begin(&mut u, &value), "a third joins them");
        end(&mut u, &value);
        end(&mut u, &value);
        assert_eq!(value.get(), 1);
    }

    #[test]
    fn an_interval_the_program_sets_meanwhile_stays() {
        for i in [1, 2, 5] {
            let (mut u, value) = (Unwaited::new(), Cell::new(1));
            assert!(begin(&mut u, &value));
            value.set(i);
            assert_eq!(u.interval(value.get()), i);
            assert_eq!(begin(&mut u, &value), i == 1, "a swap that starts after it");
            if i == 1 {
                end(&mut u, &value);
            }
            end(&mut u, &value);
            assert_eq!(value.get(), i);
        }
        // Not to be told from the 0 set here: the program's is lost (D1089).
        let (mut u, value) = (Unwaited::new(), Cell::new(1));
        assert!(begin(&mut u, &value));
        value.set(0);
        end(&mut u, &value);
        assert_eq!(value.get(), 1);
    }
}
