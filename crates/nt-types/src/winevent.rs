//! WinEvents (P13, D1316): the record user32 carries an event in, from the
//! thread that raises it to the threads that hooked it, and which hook wants
//! which event. The numbers are `winuser.h`'s.

/// `EVENT_*`.
pub mod event {
    pub const SOUND: u32 = 0x1;
    pub const FOREGROUND: u32 = 0x3;
    pub const MENU_START: u32 = 0x4;
    pub const MENU_END: u32 = 0x5;
    pub const MENU_POPUP_START: u32 = 0x6;
    pub const MENU_POPUP_END: u32 = 0x7;
    pub const CAPTURE_START: u32 = 0x8;
    pub const CAPTURE_END: u32 = 0x9;
    pub const MOVE_SIZE_START: u32 = 0xA;
    pub const MOVE_SIZE_END: u32 = 0xB;
    pub const DIALOG_START: u32 = 0x10;
    pub const DIALOG_END: u32 = 0x11;
    pub const SCROLLING_START: u32 = 0x12;
    pub const SCROLLING_END: u32 = 0x13;
    pub const MINIMIZE_START: u32 = 0x16;
    pub const MINIMIZE_END: u32 = 0x17;
    pub const CREATE: u32 = 0x8000;
    pub const DESTROY: u32 = 0x8001;
    pub const SHOW: u32 = 0x8002;
    pub const HIDE: u32 = 0x8003;
    pub const REORDER: u32 = 0x8004;
    pub const FOCUS: u32 = 0x8005;
    pub const STATE_CHANGE: u32 = 0x800A;
    pub const LOCATION_CHANGE: u32 = 0x800B;
    pub const NAME_CHANGE: u32 = 0x800C;
    pub const PARENT_CHANGE: u32 = 0x800F;
    /// `EVENT_MAX`.
    pub const MAX: u32 = 0x7FFF_FFFF;
    /// Above every event: a `HSHELL_*` code for the shell hook windows.
    pub const SHELL: u32 = 0x8000_0000;
}

/// `OBJID_*`.
pub mod objid {
    pub const WINDOW: i32 = 0;
    pub const MENU: i32 = -3;
    pub const CLIENT: i32 = -4;
    pub const VSCROLL: i32 = -5;
    pub const HSCROLL: i32 = -6;
    pub const CARET: i32 = -8;
    pub const SOUND: i32 = -11;
    pub const SYSMENU: i32 = -1;
}

/// `HSHELL_*`.
pub mod shell {
    pub const WINDOW_CREATED: u32 = 1;
    pub const WINDOW_DESTROYED: u32 = 2;
    pub const WINDOW_ACTIVATED: u32 = 4;
    pub const REDRAW: u32 = 6;
    pub const FLASH: u32 = 0x8006;
}

/// `WINEVENT_*`.
pub mod flag {
    pub const SKIP_OWN_THREAD: u32 = 1;
    pub const SKIP_OWN_PROCESS: u32 = 2;
    pub const IN_CONTEXT: u32 = 4;
}

crate::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// One event, the data of a [`crate::window::private::WIN_EVENT`]:
    /// written whole by the user32 that raises it, read by the user32 of the
    /// thread that hooked it, in this process or another.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Event {
        /// The `EVENT_*` number, or [`event::SHELL`] and a `HSHELL_*` code.
        pub event: u32 = 0,
        /// The window's handle; its 32 bits are all of it.
        pub hwnd: u32 = 4,
        pub object: i32 = 8,
        pub child: i32 = 12,
        pub thread: u32 = 16,
        pub process: u32 = 20,
        /// GetTickCount when it was raised; between processes, whose tick
        /// counts start with them (D53), the system time's milliseconds.
        pub time: u32 = 24,
    }
}

/// What a hook asked for (SetWinEventHook), and who asked.
#[derive(Clone, Copy, Debug)]
pub struct Filter {
    pub min: u32,
    pub max: u32,
    /// 0 for every process, or thread.
    pub process: u32,
    pub thread: u32,
    pub flags: u32,
    pub own_process: u32,
    pub own_thread: u32,
}

impl Filter {
    /// Is `event` in the range of events?
    pub fn covers(&self, event: u32) -> bool {
        (self.min..=self.max).contains(&event)
    }

    /// Is `e` this hook's? Both ids count when both are given.
    pub fn wants(&self, e: &Event) -> bool {
        self.covers(e.event)
            && (self.process == 0 || self.process == e.process)
            && (self.thread == 0 || self.thread == e.thread)
            && (self.flags & flag::SKIP_OWN_PROCESS == 0 || self.own_process != e.process)
            && (self.flags & flag::SKIP_OWN_THREAD == 0 || self.own_thread != e.thread)
    }
}

/// The events SetWindowPos's `WINDOWPOS.flags` stand for once the window
/// changed, in the order they are raised (native run r2, D1419): (event,
/// about the parent). A `top`-level window that is shown is a new one among
/// the desktop's.
pub fn moved(flags: u32, top: bool) -> impl Iterator<Item = (u32, bool)> {
    const NOSIZE: u32 = 0x1;
    const NOMOVE: u32 = 0x2;
    const NOZORDER: u32 = 0x4;
    const SHOWWINDOW: u32 = 0x40;
    const HIDEWINDOW: u32 = 0x80;
    [
        (flags & HIDEWINDOW != 0, event::HIDE, false),
        (flags & SHOWWINDOW != 0, event::SHOW, false),
        (flags & NOZORDER == 0 || top && flags & SHOWWINDOW != 0, event::REORDER, true),
        (flags & (NOSIZE | NOMOVE) != NOSIZE | NOMOVE, event::LOCATION_CHANGE, false),
    ]
    .into_iter()
    .filter(|e| e.0)
    .map(|e| (e.1, e.2))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    const ALL: Filter =
        Filter { min: 1, max: event::MAX, process: 0, thread: 0, flags: 0, own_process: 7, own_thread: 70 };

    fn from(process: u32, thread: u32) -> Event {
        Event { event: event::FOCUS, process, thread, ..Event::default() }
    }

    #[test]
    fn a_hook_gets_the_events_of_its_range() {
        let f = Filter { min: 4, max: 5, ..ALL };
        assert!(!f.covers(3) && f.covers(4) && f.covers(5) && !f.covers(6));
        assert!(!ALL.covers(event::SHELL | shell::REDRAW), "a shell notice is no event");
    }

    #[test]
    fn a_hook_gets_the_events_of_its_process_and_thread() {
        assert!(ALL.wants(&from(7, 70)) && ALL.wants(&from(8, 80)));
        let f = Filter { process: 8, ..ALL };
        assert!(f.wants(&from(8, 80)) && f.wants(&from(8, 81)) && !f.wants(&from(7, 70)));
        let f = Filter { thread: 80, ..ALL };
        assert!(f.wants(&from(8, 80)) && !f.wants(&from(8, 81)));
    }

    #[test]
    fn a_hook_skips_its_own_thread_or_process() {
        let f = Filter { flags: flag::SKIP_OWN_THREAD, ..ALL };
        assert!(!f.wants(&from(7, 70)) && f.wants(&from(7, 71)));
        let f = Filter { flags: flag::SKIP_OWN_PROCESS, ..ALL };
        assert!(!f.wants(&from(7, 71)) && f.wants(&from(8, 80)));
    }

    #[test]
    fn a_position_change_is_the_events_its_flags_say() {
        let of = |f| moved(f, false).collect::<Vec<_>>();
        assert_eq!(of(0x7), []);
        assert_eq!(of(0x47), [(event::SHOW, false)]);
        assert_eq!(of(0x97), [(event::HIDE, false)]);
        assert_eq!(of(0x5), [(event::LOCATION_CHANGE, false)]);
        assert_eq!(of(0x3), [(event::REORDER, true)]);
        assert_eq!(of(0x0), [(event::REORDER, true), (event::LOCATION_CHANGE, false)]);
        let top = |f| moved(f, true).collect::<Vec<_>>();
        assert_eq!(top(0x47), [(event::SHOW, false), (event::REORDER, true)]);
        assert_eq!(top(0x97), [(event::HIDE, false)]);
    }
}
