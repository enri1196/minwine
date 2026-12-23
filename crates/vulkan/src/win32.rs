//! The Win32 surface semantics on top of a Wayland surface (D754 §1).
//!
//! On Win32 the window decides a swapchain's size: `currentExtent`, the
//! minimum and the maximum extents are all the window's client size, and
//! (0, 0) while it is minimized (the Vulkan specification, "Win32
//! Platform", doc). A Wayland driver answers `0xFFFFFFFF` (the application
//! picks), so the host rewrites its answer from the owner's snapshot.

use nt_types::vulkan::result;

use crate::surface::Snapshot;

/// `VkExtent2D`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub width: u32,
    pub height: u32,
}

/// The three extents of `VkSurfaceCapabilitiesKHR` minwine rewrites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extents {
    pub current: Extent,
    pub min: Extent,
    pub max: Extent,
}

/// The window's drawable size as Win32 reports it: (0, 0) when minimized.
pub fn window_extent(snapshot: &Snapshot) -> Extent {
    if snapshot.minimized {
        Extent { width: 0, height: 0 }
    } else {
        Extent { width: snapshot.width, height: snapshot.height }
    }
}

/// The extents a Win32 surface reports (doc): all three are the window's.
pub fn extents(snapshot: &Snapshot) -> Extents {
    let e = window_extent(snapshot);
    Extents { current: e, min: e, max: e }
}

/// `vkCreateSwapchainKHR`'s `imageExtent` against the window: anything but
/// its size, and any size while it is minimized, is out of date (inferred:
/// what Windows' drivers answer; the specification makes it invalid use).
pub fn check_swapchain_extent(requested: Extent, snapshot: &Snapshot) -> Result<(), i32> {
    let window = window_extent(snapshot);
    if window.width == 0 || window.height == 0 || requested != window {
        return Err(result::ERROR_OUT_OF_DATE_KHR);
    }
    Ok(())
}

/// `vkAcquireNextImageKHR` and `vkQueuePresentKHR` on a swapchain created
/// at `created_at` (a snapshot's size generation): out of date once the
/// window's size moved (inferred; the Wayland driver would carry on and
/// resize the window to the swapchain).
pub fn check_present(created_at: u32, snapshot: &Snapshot) -> Result<(), i32> {
    if snapshot.size_generation != created_at || snapshot.minimized {
        return Err(result::ERROR_OUT_OF_DATE_KHR);
    }
    Ok(())
}

/// `VkPresentModeKHR` (doc, the registry).
pub mod present_mode {
    pub const IMMEDIATE: u32 = 0;
    pub const MAILBOX: u32 = 1;
    pub const FIFO: u32 = 2;
    pub const FIFO_RELAXED: u32 = 3;
    pub const FIFO_LATEST_READY: u32 = 1_000_361_000;
}

/// Presents in this mode wait for the display's refresh.
pub fn is_fifo(mode: u32) -> bool {
    use present_mode::{FIFO, FIFO_LATEST_READY, FIFO_RELAXED};
    matches!(mode, FIFO | FIFO_RELAXED | FIFO_LATEST_READY)
}

/// The present mode the host gets for a mode the program names on a Win32
/// surface, given the host's modes for it: the one place that decides it
/// (D1086). Windows drivers have `IMMEDIATE` in practice and programs count
/// on it; a compositor without tearing presents has none, and `MAILBOX` then
/// waits no more than `IMMEDIATE` would (`FIFO`, which every surface has,
/// when that is missing too). Any other mode is the program's. An empty
/// `host` (its query failed) changes nothing.
pub fn effective_present_mode(requested: u32, host: &[u32]) -> u32 {
    use present_mode::{FIFO, IMMEDIATE, MAILBOX};
    if requested != IMMEDIATE || host.is_empty() || host.contains(&IMMEDIATE) {
        requested
    } else if host.contains(&MAILBOX) {
        MAILBOX
    } else {
        FIFO
    }
}

/// A host's list of present modes as a Win32 surface answers it: wherever
/// the mode that stands for `IMMEDIATE` is, `IMMEDIATE` is too, after the
/// host's own. `of_surface` is the surface's whole list, which decides that
/// mode; `list` may be a part of it (the modes compatible with one).
pub fn offered_present_modes(list: &[u32], of_surface: &[u32]) -> Vec<u32> {
    let mut out = list.to_vec();
    let stand_in = effective_present_mode(present_mode::IMMEDIATE, of_surface);
    if list.contains(&stand_in) && !list.contains(&present_mode::IMMEDIATE) {
        out.push(present_mode::IMMEDIATE);
    }
    out
}

/// Merges a host driver's result with the window's: a host error wins, a
/// window that moved turns success (or `VK_SUBOPTIMAL_KHR`) into out of
/// date.
pub fn merge_present(host: i32, window: Result<(), i32>) -> i32 {
    match window {
        Err(e) if host >= 0 => e,
        _ => host,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNAP: Snapshot = Snapshot { width: 1280, height: 720, scale: 1.0, minimized: false, size_generation: 4 };

    #[test]
    fn extents_are_the_window_size() {
        let e = extents(&SNAP);
        let w = Extent { width: 1280, height: 720 };
        assert_eq!(e, Extents { current: w, min: w, max: w });
        let zero = Extent { width: 0, height: 0 };
        let e = extents(&Snapshot { minimized: true, ..SNAP });
        assert_eq!(e, Extents { current: zero, min: zero, max: zero });
    }

    #[test]
    fn swapchain_extent_must_match() {
        assert_eq!(check_swapchain_extent(Extent { width: 1280, height: 720 }, &SNAP), Ok(()));
        assert_eq!(
            check_swapchain_extent(Extent { width: 1280, height: 721 }, &SNAP),
            Err(result::ERROR_OUT_OF_DATE_KHR)
        );
        let min = Snapshot { minimized: true, ..SNAP };
        assert_eq!(check_swapchain_extent(Extent { width: 0, height: 0 }, &min), Err(result::ERROR_OUT_OF_DATE_KHR));
    }

    #[test]
    fn immediate_stands_for_mailbox_or_fifo_when_the_host_lacks_it() {
        use present_mode::{FIFO, IMMEDIATE, MAILBOX};
        const RELAXED: u32 = 3;
        const LATEST_READY: u32 = 1_000_361_000;
        assert_eq!(effective_present_mode(IMMEDIATE, &[IMMEDIATE, MAILBOX, FIFO]), IMMEDIATE);
        assert_eq!(effective_present_mode(IMMEDIATE, &[FIFO, MAILBOX]), MAILBOX);
        assert_eq!(effective_present_mode(IMMEDIATE, &[FIFO, RELAXED]), FIFO);
        assert_eq!(effective_present_mode(IMMEDIATE, &[]), IMMEDIATE, "the host's modes are unknown");
        for mode in [MAILBOX, FIFO, RELAXED, LATEST_READY] {
            assert_eq!(effective_present_mode(mode, &[FIFO]), mode, "the program's own, even one the host lacks");
        }
        let surface = [FIFO, MAILBOX, LATEST_READY];
        assert_eq!(offered_present_modes(&surface, &surface), [FIFO, MAILBOX, LATEST_READY, IMMEDIATE]);
        assert_eq!(offered_present_modes(&[FIFO], &surface), [FIFO], "MAILBOX is not in this part");
        assert_eq!(offered_present_modes(&[FIFO], &[FIFO]), [FIFO, IMMEDIATE]);
        let all = [IMMEDIATE, MAILBOX, FIFO];
        assert_eq!(offered_present_modes(&all, &all), all, "the host's own, once");
        assert_eq!(offered_present_modes(&[MAILBOX], &all), [MAILBOX], "the host has a real IMMEDIATE");
        assert_eq!(offered_present_modes(&[], &[]), [0u32; 0]);
    }

    #[test]
    fn present_goes_out_of_date_when_the_size_moves() {
        assert_eq!(check_present(4, &SNAP), Ok(()));
        assert_eq!(check_present(3, &SNAP), Err(result::ERROR_OUT_OF_DATE_KHR));
        assert_eq!(check_present(4, &Snapshot { minimized: true, ..SNAP }), Err(result::ERROR_OUT_OF_DATE_KHR));
        const SUBOPTIMAL: i32 = 1_000_001_003;
        assert_eq!(merge_present(result::SUCCESS, Ok(())), result::SUCCESS);
        assert_eq!(merge_present(SUBOPTIMAL, Err(result::ERROR_OUT_OF_DATE_KHR)), result::ERROR_OUT_OF_DATE_KHR);
        assert_eq!(
            merge_present(result::ERROR_SURFACE_LOST_KHR, Err(result::ERROR_OUT_OF_DATE_KHR)),
            result::ERROR_SURFACE_LOST_KHR
        );
    }
}
