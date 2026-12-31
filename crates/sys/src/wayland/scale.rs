//! A window's scale: how many pixels its buffer has for a logical unit. The
//! compositor names it for each surface (`fractional-scale`, or `wl_surface`
//! since version 6); from an older one it is that of the outputs the window is
//! on. With `viewporter` a buffer of any size fills the window's logical size,
//! without it the scale is a whole number.

use super::toplevel::Size;
use crate::window::DisplayInfo;

/// Fractional-scale's unit: 120 is a scale of 1.
const ONE: u32 = 120;

/// Who named the scale; a later one of these counts more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Source {
    /// The outputs the window is on.
    Outputs,
    /// `wl_surface.preferred_buffer_scale`.
    Surface,
    /// `wp_fractional_scale_v1.preferred_scale`.
    Fractional,
}

#[derive(Debug)]
pub(super) struct Scale {
    /// The compositor's, in [`ONE`]ths.
    of_window: u32,
    from: Source,
    /// The buffer is in output pixels; else it is in logical units, which the
    /// compositor scales (D340).
    dense: bool,
    viewports: bool,
}

impl Scale {
    /// The scale of a window not shown yet: the largest of the outputs', so
    /// that its first picture is not blurred.
    pub(super) fn new(dense: bool, viewports: bool, outputs: &[DisplayInfo]) -> Scale {
        let mut s = Scale { of_window: ONE, from: Source::Outputs, dense, viewports };
        s.set(Source::Outputs, largest(outputs.iter()).unwrap_or(ONE));
        s
    }

    /// `from` names the scale, in 120ths. Whether the window's changed.
    pub(super) fn set(&mut self, from: Source, scale: u32) -> bool {
        if from < self.from || scale == 0 {
            return false;
        }
        self.from = from;
        let scale = if self.viewports { scale } else { scale.next_multiple_of(ONE) };
        let before = (self.of_buffer(), std::mem::replace(&mut self.of_window, scale));
        before.0 != self.of_buffer()
    }

    /// The scale of the outputs `ids` out of `outputs`, where nobody named a
    /// better one.
    pub(super) fn set_outputs(&mut self, ids: &[u32], outputs: &[DisplayInfo]) -> bool {
        match largest(outputs.iter().filter(|d| ids.contains(&d.id))) {
            Some(s) => self.set(Source::Outputs, s),
            None => false,
        }
    }

    fn of_buffer(&self) -> u32 {
        if self.dense { self.of_window } else { ONE }
    }

    /// In thousandths, for the program.
    pub(super) fn milli(&self) -> u32 {
        (self.of_buffer() * 1000 + ONE / 2) / ONE
    }

    /// The screen's in thousandths, whatever the buffer has; 1000 where only
    /// whole numbers are possible.
    pub(super) fn screen_milli(&self) -> u32 {
        if self.viewports { (self.of_window * 1000 + ONE / 2) / ONE } else { 1000 }
    }

    /// `wl_surface.set_buffer_scale`'s, for a window without a viewport.
    pub(super) fn whole(&self) -> i32 {
        (self.of_buffer() / ONE) as i32
    }

    /// The buffer's size for a window of `size`: rounded, halves up, as
    /// fractional-scale has it.
    pub(super) fn pixels(&self, size: Size) -> Size {
        let side = |v: i32| {
            let v = (i64::from(v) * i64::from(self.of_buffer()) + i64::from(ONE / 2)) / i64::from(ONE);
            i32::try_from(v).unwrap_or(i32::MAX).max(1)
        };
        (side(size.0), side(size.1))
    }
}

/// The largest scale of `outputs`, in 120ths.
fn largest<'a>(outputs: impl Iterator<Item = &'a DisplayInfo>) -> Option<u32> {
    outputs.map(|d| (d.scale_milli * ONE + 500) / 1000).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(id: u32, scale_milli: u32) -> DisplayInfo {
        DisplayInfo {
            id,
            name: String::new(),
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
            usable: [0, 0, 1920, 1080],
            pixels: (1920, 1080),
            scale_milli,
            refresh_mhz: 60_000,
            primary: false,
            compositor_primary: false,
        }
    }

    #[test]
    fn pixels_are_rounded_halves_up() {
        let mut s = Scale::new(true, true, &[]);
        assert_eq!((s.pixels((641, 480)), s.milli()), ((641, 480), 1000));
        assert!(s.set(Source::Fractional, 150));
        // 801.25 and 602.5.
        assert_eq!((s.pixels((641, 482)), s.milli()), ((801, 603), 1250));
        assert!(!s.set(Source::Fractional, 150), "nothing new");
        assert!(s.set(Source::Fractional, 240));
        assert_eq!((s.pixels((641, 482)), s.milli()), ((1282, 964), 2000));
        assert!(s.set(Source::Fractional, 60));
        assert_eq!(s.pixels((1, 1)), (1, 1), "never nothing");
    }

    #[test]
    fn a_buffer_in_logical_units_stays_so() {
        let mut s = Scale::new(false, true, &[output(1, 2000)]);
        assert!(!s.set(Source::Fractional, 180));
        assert_eq!((s.pixels((641, 480)), s.milli(), s.whole()), ((641, 480), 1000, 1));
        assert_eq!(s.screen_milli(), 1500);
    }

    #[test]
    fn whole_numbers_without_viewports() {
        let mut s = Scale::new(true, false, &[]);
        assert!(s.set(Source::Surface, 150));
        assert_eq!((s.pixels((641, 480)), s.whole()), ((1282, 960), 2));
        assert_eq!(s.screen_milli(), 1000);
        assert!(!s.set(Source::Surface, 240));
    }

    #[test]
    fn the_best_source_counts() {
        let outputs = [output(1, 1000), output(2, 1250), output(3, 2000)];
        let mut s = Scale::new(true, true, &outputs);
        assert_eq!(s.milli(), 2000, "before it is anywhere: the largest");
        assert!(s.set_outputs(&[1, 2], &outputs));
        assert_eq!(s.milli(), 1250);
        assert!(!s.set_outputs(&[], &outputs), "on none it keeps what it had");
        assert!(s.set(Source::Surface, 240));
        assert!(!s.set_outputs(&[1], &outputs));
        assert!(s.set(Source::Fractional, 180));
        assert!(!s.set(Source::Surface, 120));
        assert_eq!(s.milli(), 1500);
    }
}
