//! What user32's own code asks and does with a window, as methods of its handle
//! (D1499). Every method asks the host anew: a window may be gone after any call to
//! the program.

use nt_types::abi::MemoryBasicInformation;
use nt_types::window::{self as op, MessageRecord, query, record, relation};

use crate::bridge::{Win32, ask, error, set_last};
use crate::handle::{Handle, Hwnd};
use crate::imports as k;
use crate::message::{Charset, LParam, LResult, Message, WParam, WndProc};
use crate::proc::Target;
use crate::ptr::{GuestPtr, GuestSlice, thread_id};
use crate::strings::Text;

/// `GWL_*` and `GWLP_*`.
pub(crate) mod gwl {
    pub(crate) const STYLE: i32 = -16;
    pub(crate) const EXSTYLE: i32 = -20;
}

/// `WS_*`.
pub(crate) mod ws {
    pub(crate) const POPUP: u32 = 0x8000_0000;
    pub(crate) const CHILD: u32 = 0x4000_0000;
    pub(crate) const VISIBLE: u32 = 0x1000_0000;
    pub(crate) const CLIPSIBLINGS: u32 = 0x0400_0000;
    pub(crate) const CLIPCHILDREN: u32 = 0x0200_0000;
    /// WS_BORDER and WS_DLGFRAME.
    pub(crate) const CAPTION: u32 = 0x00C0_0000;
    /// WS_DLGFRAME; with WS_BORDER it is WS_CAPTION.
    pub(crate) const DLGFRAME: u32 = 0x0040_0000;
    pub(crate) const VSCROLL: u32 = 0x0020_0000;
    pub(crate) const HSCROLL: u32 = 0x0010_0000;
    pub(crate) const THICKFRAME: u32 = 0x0004_0000;
}

/// `WS_EX_*`.
pub(crate) mod ws_ex {
    pub(crate) const DLGMODALFRAME: u32 = 0x1;
    pub(crate) const NOPARENTNOTIFY: u32 = 0x4;
    pub(crate) const TOPMOST: u32 = 0x8;
    pub(crate) const TOOLWINDOW: u32 = 0x80;
    pub(crate) const WINDOWEDGE: u32 = 0x100;
    pub(crate) const LAYERED: u32 = 0x8_0000;
}

/// The windows around one, for [`Window::relatives`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Relatives {
    /// Its direct children, in z-order.
    Children,
    /// The windows it owns, in z-order.
    Owned,
}

pub(crate) trait Window: Copy {
    fn hwnd(self) -> Hwnd;

    /// Is it a window, of this process or another?
    fn exists(self) -> bool {
        ask(op::QUERY, (self.hwnd(), query::IS_WINDOW)).quiet()
    }

    /// The window, or ERROR_INVALID_WINDOW_HANDLE.
    fn checked(self) -> Result<Hwnd, Win32> {
        if self.exists() { Ok(self.hwnd()) } else { Err(error::INVALID_WINDOW_HANDLE) }
    }

    /// [`exists`](Self::exists); the error of a handle that names none becomes the
    /// last error.
    fn is_valid(self) -> bool {
        self.checked().map_err(set_last).is_ok()
    }

    /// The thread it belongs to; 0 when it is gone.
    fn thread(self) -> u32 {
        ask(op::QUERY, (self.hwnd(), query::THREAD)).quiet()
    }

    fn process(self) -> u32 {
        ask(op::QUERY, (self.hwnd(), query::PROCESS)).quiet()
    }

    /// Is it a window of the calling thread?
    fn is_of_this_thread(self) -> bool {
        self.thread() == thread_id()
    }

    /// Is it a window of another process (D538)?
    fn is_foreign(self) -> bool {
        !self.is_desktop() && self.process() != k::GetCurrentProcessId()
    }

    fn is_desktop(self) -> bool {
        self.hwnd() == desktop()
    }

    fn is_visible(self) -> bool {
        ask(op::QUERY, (self.hwnd(), query::VISIBLE)).quiet()
    }

    /// The parent of a child, the owner of a popup; NULL for none.
    fn parent(self) -> Hwnd {
        ask(op::QUERY, (self.hwnd(), query::PARENT)).quiet()
    }

    /// A child's control ID.
    fn control_id(self) -> u32 {
        ask(op::QUERY, (self.hwnd(), query::CONTROL_ID)).quiet()
    }

    /// One of its 32-bit `GWL_*` values; 0 when it is gone.
    fn long(self, index: i32) -> u32 {
        const READ: (u32, u32, u32) = (0, 0, 4);
        ask(op::LONG, (self.hwnd(), index, READ.0, READ.1, READ.2, Charset::Unicode)).quiet()
    }

    fn style(self) -> u32 {
        self.long(gwl::STYLE)
    }

    fn ex_style(self) -> u32 {
        self.long(gwl::EXSTYLE)
    }

    /// Does its style say that it is a child?
    fn is_child(self) -> bool {
        self.style() & ws::CHILD != 0
    }

    /// Is it in another window, whatever its style says, and not on the desktop?
    fn has_parent_window(self) -> bool {
        const GA_PARENT: u32 = 1;
        let parent = Hwnd::from_wide(crate::focus::GetAncestor(self.hwnd().raw(), GA_PARENT));
        !parent.is_null() && !parent.is_desktop()
    }

    /// Is its procedure one for UTF-16?
    fn is_unicode(self) -> bool {
        ask(op::IS_UNICODE, (self.hwnd(),)).quiet()
    }

    /// Is it on its way out: its DestroyWindow has begun?
    fn is_being_destroyed(self) -> bool {
        ask(op::RELATION, (self.hwnd(), relation::DESTROYING)).quiet()
    }

    /// Its procedure, when it is a window of this thread.
    fn target(self) -> Option<Target> {
        let mut r = MessageRecord::default();
        let found: bool = ask(op::PROC, (self.hwnd(), GuestPtr::of(&mut r))).quiet();
        found.then(|| target_of(&r))
    }

    /// Send a message whose text, if any, is in UTF-16.
    fn send(self, id: u32, wp: WParam, lp: LParam) -> LResult {
        crate::send::sent(Message::new(self.hwnd(), id, wp, lp), Charset::Unicode)
    }

    /// The windows around it as they are now; `None` without memory for them.
    fn relatives(self, which: Relatives) -> Option<Windows> {
        let selector = match which {
            Relatives::Children => relation::CHILDREN,
            Relatives::Owned => relation::OWNED,
        };
        let list = |to: GuestSlice<u64>| -> usize {
            ask(op::RELATION, (self.hwnd(), selector, to.ptr(), to.len() as u64)).quiet::<u64>() as usize
        };
        let mut room = 0;
        loop {
            let block = k::HeapBlock::new_zeroed((8 * room.max(1)) as u64)?;
            let n = list(GuestSlice::new(block.start(), room));
            if n <= room {
                return Some(Windows { block, n, next: 0 });
            }
            // More than there was room for, or more than before.
            room = n;
        }
    }

    /// Its text, as the host keeps it; `None` without memory.
    fn stored_text(self) -> Option<Text<u16>> {
        let mut room = ask(op::TEXT, (self.hwnd(), op::text::LENGTH)).told::<u64>() as usize;
        loop {
            let mut text = Text::<u16>::room(room)?;
            let got = ask(op::TEXT, (self.hwnd(), op::text::GET, text.ptr(), room as u64 + 1)).told::<u64>();
            // A text that is as long as the room may have been a longer one that was
            // set meanwhile.
            let now = ask(op::TEXT, (self.hwnd(), op::text::LENGTH)).quiet::<u64>() as usize;
            if got as usize == room && now > room {
                room = now;
                continue;
            }
            text.cut();
            return Some(text);
        }
    }
}

impl Window for Hwnd {
    fn hwnd(self) -> Hwnd {
        self
    }
}

/// The windows of [`Window::relatives`], as they were: one of them may be gone by its
/// turn.
pub(crate) struct Windows {
    block: k::HeapBlock,
    n: usize,
    next: usize,
}

impl Iterator for Windows {
    type Item = Hwnd;

    fn next(&mut self) -> Option<Hwnd> {
        let at = self.next;
        self.next += 1;
        (at < self.n).then(|| Hwnd::from_wide(self.block.start::<u64>().add(at).read()))
    }
}

/// The procedure in a record of the host's.
pub(crate) fn target_of(r: &MessageRecord) -> Target {
    Target { procedure: WndProc::new(r.proc), charset: Charset::of(r.flags & record::FLAG_UNICODE == 0) }
}

/// The desktop window.
pub(crate) fn desktop() -> Hwnd {
    ask(op::DESKTOP, ()).quiet()
}

/// Can the `n` bytes at `at` be written? Asked where Windows looks before it calls the
/// program, and a fault would come too late.
pub(crate) fn writable(at: GuestPtr<u8>, n: usize) -> bool {
    const BASIC: u32 = 0;
    const COMMIT: u32 = 0x1000;
    const GUARD: u32 = 0x100;
    /// PAGE_READWRITE, PAGE_WRITECOPY and the same two with PAGE_EXECUTE.
    const WRITE: u32 = 0x04 | 0x08 | 0x40 | 0x80;
    let mut left = at.addr();
    let Some(end) = left.checked_add(n as u64) else { return false };
    while left < end {
        let mut region = MemoryBasicInformation::default();
        let size = size_of::<MemoryBasicInformation>();
        let status = k::NtQueryVirtualMemory(
            Handle::from_wide(u64::MAX),
            GuestPtr::new(left),
            BASIC,
            GuestPtr::of(&mut region).cast(),
            size as u64,
            GuestPtr::null(),
        );
        if status != 0 || region.state != COMMIT || region.protect & WRITE == 0 || region.protect & GUARD != 0 {
            return false;
        }
        left = nt_types::wide(region.base_address) + nt_types::wide(region.region_size);
    }
    true
}
