//! M9 Task 26 (D368): the process's clipboard, Windows-local logic.
//!
//! The state is the opener, the owner window, the sequence number and the
//! formats, each a guest HGLOBAL the program gave (GetClipboardData answers
//! the same handle), a delayed mark, or a synthesized text format made at
//! its first request. Every rule is a line of native run r3 of
//! `m9_focus_probe` (run 44389690549) unless it says otherwise. The host
//! decides; user32 does the guest's part (GlobalFree, the code page
//! conversions, the messages) as each call's answer tells it.

pub const CLIPBOARD_NOT_OPEN: u32 = 1418;
pub const ACCESS_DENIED: u32 = 5;
pub const NOT_FOUND: u32 = 1168;
pub const INVALID_PARAMETER: u32 = 87;
pub const INVALID_HANDLE: u32 = 6;
pub const INSUFFICIENT_BUFFER: u32 = 122;

pub const CF_TEXT: u32 = 1;
pub const CF_OEMTEXT: u32 = 7;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_LOCALE: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Data {
    /// A guest HGLOBAL (or a GDI handle for the GDI formats).
    Handle(u64),
    /// SetClipboardData(format, NULL): the owner renders it on request.
    Delayed,
    /// Made from the text format at its first request (CloseClipboard
    /// adds it); `Some` once made.
    Synth(Option<u64>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    format: u32,
    data: Data,
}

/// What GetClipboardData asks user32 to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Get {
    /// Answer this handle (0: nothing, the last error untouched).
    Handle(u64),
    /// Send WM_RENDERFORMAT(format) to the owner, then ask again.
    Render { owner: u64, format: u32 },
    /// Convert text format `from` (handle `source`) into the format asked
    /// and store the result ([`Clipboard::store_synth`]).
    Convert { from: u32, source: u64 },
}

/// The process clipboard.
#[derive(Debug, Default)]
pub struct Clipboard {
    opener: Option<(u32, u64)>,
    pub owner: u64,
    pub seq: u32,
    formats: Vec<Entry>,
    changed: bool,
    /// The owner's thread may store formats while it renders
    /// (WM_RENDERFORMAT, WM_RENDERALLFORMATS) without having opened.
    rendering: Option<u32>,
    pub listeners: Vec<u64>,
    /// The viewer chain's head (Windows keeps only the head; the chain is
    /// the viewers' own business).
    pub viewer: u64,
    /// Registered names (RegisterClipboardFormat, RegisterWindowMessage),
    /// atoms from 0xC000, compared case-insensitively.
    names: Vec<Vec<u16>>,
}

fn fold(t: &[u16]) -> String {
    String::from_utf16_lossy(t).to_uppercase()
}

/// The text formats synthesized from `source`, in the order CloseClipboard
/// adds them (r3 cb-formats 13 16 1 7, cb-formats-text 1 16 7 13).
fn synthesized(source: u32) -> &'static [u32] {
    match source {
        CF_UNICODETEXT => &[CF_LOCALE, CF_TEXT, CF_OEMTEXT],
        CF_TEXT => &[CF_LOCALE, CF_OEMTEXT, CF_UNICODETEXT],
        CF_OEMTEXT => &[CF_LOCALE, CF_UNICODETEXT, CF_TEXT],
        _ => &[],
    }
}

impl Clipboard {
    fn entry(&self, format: u32) -> Option<&Entry> {
        self.formats.iter().find(|e| e.format == format)
    }

    fn opened_by(&self, tid: u32) -> Result<(), u32> {
        match self.opener {
            Some((t, _)) if t == tid => Ok(()),
            _ => Err(CLIPBOARD_NOT_OPEN),
        }
    }

    /// OpenClipboard: again by the opener succeeds unless the window
    /// changes to NULL; by another thread while open, ERROR_ACCESS_DENIED.
    pub fn open(&mut self, tid: u32, hwnd: u64) -> Result<(), u32> {
        if let Some((t, w)) = self.opener {
            if t != tid || (hwnd == 0 && w != 0) {
                return Err(ACCESS_DENIED);
            }
            self.opener = Some((t, hwnd));
            return Ok(());
        }
        // The owner opening during WM_RENDERALLFORMATS (r3 renderall-open:1).
        self.opener = Some((tid, hwnd));
        self.changed = false;
        Ok(())
    }

    /// GetOpenClipboardWindow: the opener's window, for any thread.
    pub fn open_window(&self) -> u64 {
        self.opener.map_or(0, |(_, w)| w)
    }

    /// EmptyClipboard: the opener's window becomes the owner; the previous
    /// owner (to get WM_DESTROYCLIPBOARD, even the same window) and the
    /// handles to free.
    pub fn empty(&mut self, tid: u32) -> Result<(u64, Vec<u64>), u32> {
        self.opened_by(tid)?;
        let prev = self.owner;
        self.owner = self.opener.map_or(0, |(_, w)| w);
        let free = self.take_all();
        self.seq = self.seq.wrapping_add(1);
        self.changed = true;
        Ok((prev, free))
    }

    fn take_all(&mut self) -> Vec<u64> {
        let mut free = Vec::new();
        for e in self.formats.drain(..) {
            match e.data {
                Data::Handle(h) | Data::Synth(Some(h)) if h != 0 => free.push(h),
                _ => {}
            }
        }
        free
    }

    /// SetClipboardData: the handle stored (0 for a delayed format) and
    /// the handle it replaced, to free. Format 0 is ERROR_CLIPBOARD_NOT_OPEN
    /// (r3 cb-set-zero-format 0 1418). The owner may store while rendering.
    pub fn set(&mut self, tid: u32, owner_tid: Option<u32>, format: u32, handle: u64) -> Result<(u64, u64), u32> {
        let rendering = self.rendering.is_some() && owner_tid == Some(tid);
        if !rendering {
            self.opened_by(tid)?;
        }
        if format == 0 {
            return Err(CLIPBOARD_NOT_OPEN);
        }
        let data = if handle == 0 { Data::Delayed } else { Data::Handle(handle) };
        let mut old = 0;
        match self.formats.iter_mut().find(|e| e.format == format) {
            Some(e) => {
                if let Data::Handle(h) | Data::Synth(Some(h)) = e.data
                    && h != handle
                {
                    old = h;
                }
                e.data = data;
            }
            None => self.formats.push(Entry { format, data }),
        }
        if !rendering {
            self.seq = self.seq.wrapping_add(1);
            self.changed = true;
        }
        Ok((handle, old))
    }

    /// CloseClipboard: after a change the synthesized text formats appear
    /// (one sequence step each) and the listeners and viewers are told
    /// (true).
    pub fn close(&mut self, tid: u32) -> Result<bool, u32> {
        self.opened_by(tid)?;
        self.opener = None;
        if !std::mem::take(&mut self.changed) {
            return Ok(false);
        }
        self.add_synthesized();
        Ok(true)
    }

    fn add_synthesized(&mut self) {
        let Some(src) = self
            .formats
            .iter()
            .find(|e| matches!(e.format, CF_UNICODETEXT | CF_TEXT | CF_OEMTEXT) && !matches!(e.data, Data::Synth(_)))
            .map(|e| e.format)
        else {
            return;
        };
        for &f in synthesized(src) {
            if self.entry(f).is_none() {
                self.formats.push(Entry { format: f, data: Data::Synth(None) });
                self.seq = self.seq.wrapping_add(1);
            }
        }
    }

    /// The text format synthesized ones come from.
    fn text_source(&self) -> Option<u32> {
        self.formats
            .iter()
            .find(|e| matches!(e.format, CF_UNICODETEXT | CF_TEXT | CF_OEMTEXT) && !matches!(e.data, Data::Synth(_)))
            .map(|e| e.format)
    }

    /// GetClipboardData. `rendered`: a WM_RENDERFORMAT for this request was
    /// just sent (a format still delayed after it answers NULL, r3
    /// cb-self-get-unrendered zero 0).
    pub fn get(&mut self, tid: u32, format: u32, rendered: bool) -> Result<Get, u32> {
        self.opened_by(tid)?;
        let e = *self.entry(format).ok_or(NOT_FOUND)?;
        match e.data {
            Data::Handle(h) => Ok(Get::Handle(h)),
            Data::Delayed if rendered || self.owner == 0 => Ok(Get::Handle(0)),
            Data::Delayed => {
                self.rendering = Some(format);
                Ok(Get::Render { owner: self.owner, format })
            }
            Data::Synth(Some(h)) => Ok(Get::Handle(h)),
            Data::Synth(None) => {
                let from = self.text_source().ok_or(NOT_FOUND)?;
                match self.entry(from).map(|e| e.data) {
                    Some(Data::Handle(source)) if from != CF_LOCALE => Ok(Get::Convert { from, source }),
                    // A delayed source renders once for its synthesized
                    // formats (D368).
                    Some(Data::Delayed) if !rendered && self.owner != 0 => {
                        self.rendering = Some(from);
                        Ok(Get::Render { owner: self.owner, format: from })
                    }
                    _ => Ok(Get::Handle(0)),
                }
            }
        }
    }

    /// The render asked for is over.
    pub fn render_done(&mut self) {
        self.rendering = None;
    }

    /// A synthesized format made by user32.
    pub fn store_synth(&mut self, format: u32, handle: u64) {
        if let Some(e) = self.formats.iter_mut().find(|e| e.format == format) {
            e.data = Data::Synth(Some(handle));
        }
    }

    /// IsClipboardFormatAvailable (no need to open).
    pub fn available(&self, format: u32) -> bool {
        format != 0 && self.entry(format).is_some()
    }

    pub fn count(&self, tid: u32) -> Result<usize, u32> {
        let _ = tid;
        Ok(self.formats.len())
    }

    /// EnumClipboardFormats: the format after `prev` (0: the first); 0 at
    /// the end.
    pub fn next_format(&self, tid: u32, prev: u32) -> Result<u32, u32> {
        self.opened_by(tid)?;
        if prev == 0 {
            return Ok(self.formats.first().map_or(0, |e| e.format));
        }
        let i = self.formats.iter().position(|e| e.format == prev);
        Ok(i.and_then(|i| self.formats.get(i + 1)).map_or(0, |e| e.format))
    }

    /// The owner window goes (D368): before its WM_DESTROY it renders all
    /// its delayed formats if it has any (true: send WM_RENDERALLFORMATS).
    pub fn owner_destroying(&mut self, hwnd: u64) -> bool {
        if self.owner != hwnd || hwnd == 0 {
            return false;
        }
        let delayed = self.formats.iter().any(|e| e.data == Data::Delayed);
        if delayed {
            self.rendering = Some(0);
        }
        delayed
    }

    /// After WM_RENDERALLFORMATS (or with none): the owner is 0, the still
    /// delayed formats go (r3 cb-owner-after-destroy 0,
    /// cb-available-probe-after-destroy 0).
    pub fn owner_gone(&mut self, hwnd: u64) {
        if self.owner != hwnd {
            return;
        }
        self.rendering = None;
        self.owner = 0;
        self.formats.retain(|e| e.data != Data::Delayed);
        if let Some((_, w)) = self.opener
            && w == hwnd
        {
            self.opener = None;
        }
    }

    /// A window went: it leaves the listeners and the viewer head.
    pub fn forget(&mut self, hwnd: u64) {
        self.listeners.retain(|h| *h != hwnd);
        if self.viewer == hwnd {
            self.viewer = 0;
        }
    }

    /// A thread ended with the clipboard open: it is closed.
    pub fn end_thread(&mut self, tid: u32) {
        if self.opener.is_some_and(|(t, _)| t == tid) {
            self.opener = None;
            self.changed = false;
        }
    }

    // ------------------------------------------------------------ listeners and viewers

    /// AddClipboardFormatListener: once (ERROR_INVALID_PARAMETER twice).
    pub fn add_listener(&mut self, hwnd: u64) -> Result<(), u32> {
        if self.listeners.contains(&hwnd) {
            return Err(INVALID_PARAMETER);
        }
        self.listeners.push(hwnd);
        Ok(())
    }

    pub fn remove_listener(&mut self, hwnd: u64) -> Result<(), u32> {
        let n = self.listeners.len();
        self.listeners.retain(|h| *h != hwnd);
        if self.listeners.len() == n { Err(INVALID_PARAMETER) } else { Ok(()) }
    }

    /// SetClipboardViewer: the window becomes the head; the previous head.
    pub fn set_viewer(&mut self, hwnd: u64) -> u64 {
        std::mem::replace(&mut self.viewer, hwnd)
    }

    /// ChangeClipboardChain(hwnd, next): the head unlinked is replaced by
    /// its next; otherwise the head is told (WM_CHANGECBCHAIN): the head
    /// to tell, if any.
    pub fn change_chain(&mut self, hwnd: u64, next: u64) -> Option<u64> {
        if self.viewer == hwnd {
            self.viewer = next;
            return None;
        }
        (self.viewer != 0).then_some(self.viewer)
    }

    // ------------------------------------------------------------ registered formats

    /// RegisterClipboardFormat and RegisterWindowMessage: the atom of a
    /// name (0 for an empty one).
    pub fn register(&mut self, name: &[u16]) -> Result<u32, u32> {
        if name.is_empty() {
            return Ok(0);
        }
        let f = fold(name);
        if let Some(i) = self.names.iter().position(|n| fold(n) == f) {
            return Ok(0xC000 + i as u32);
        }
        if self.names.len() >= 0x3FFF || name.len() > 255 {
            return Err(INVALID_PARAMETER);
        }
        self.names.push(name.to_vec());
        Ok(0xC000 + (self.names.len() - 1) as u32)
    }

    /// GetClipboardFormatName: a predefined format is
    /// ERROR_INVALID_PARAMETER, one never registered ERROR_INVALID_HANDLE.
    pub fn format_name(&self, format: u32) -> Result<&[u16], u32> {
        if format < 0xC000 {
            return Err(INVALID_PARAMETER);
        }
        self.names.get((format - 0xC000) as usize).map(Vec::as_slice).ok_or(INVALID_HANDLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u32 = 10;
    const O: u32 = 20;
    const W: u64 = 0x4d57_0000_0001_0001;
    const W2: u64 = 0x4d57_0000_0001_0002;

    fn formats(c: &mut Clipboard, tid: u32) -> Vec<u32> {
        let mut v = Vec::new();
        let mut f = 0;
        loop {
            f = c.next_format(tid, f).unwrap();
            if f == 0 {
                return v;
            }
            v.push(f);
        }
    }

    /// cb-*: open, empty, set, close, synthesized formats, sequence.
    #[test]
    fn the_clipboard_follows_run_r3() {
        let mut c = Clipboard::default();
        assert_eq!(c.seq, 0);
        assert_eq!(c.empty(T).map(|_| ()), Err(CLIPBOARD_NOT_OPEN));
        assert_eq!(c.set(T, None, 13, 1).map(|_| ()), Err(CLIPBOARD_NOT_OPEN));
        assert_eq!(c.close(T), Err(CLIPBOARD_NOT_OPEN));
        c.open(T, W).unwrap();
        assert_eq!(c.open_window(), W);
        c.open(T, W).unwrap();
        assert_eq!(c.open(T, 0), Err(ACCESS_DENIED));
        assert_eq!(c.open(O, W2), Err(ACCESS_DENIED));
        assert_eq!(c.empty(O).map(|_| ()), Err(CLIPBOARD_NOT_OPEN));
        assert_eq!(c.empty(T), Ok((0, vec![])));
        assert_eq!((c.seq, c.owner), (1, W));
        assert_eq!(c.set(T, None, 13, 0x100), Ok((0x100, 0)));
        assert_eq!(c.seq, 2);
        assert!(c.available(13) && !c.available(1), "synthesized at close");
        assert_eq!(formats(&mut c, T), vec![13]);
        assert_eq!(c.get(T, 1, false), Err(NOT_FOUND));
        assert_eq!(c.close(T), Ok(true));
        assert_eq!(c.seq, 5, "1 per synthesized format");
        assert_eq!(c.close(T), Err(CLIPBOARD_NOT_OPEN));
        c.open(T, 0).unwrap();
        assert_eq!(formats(&mut c, T), vec![13, 16, 1, 7]);
        assert_eq!(c.get(T, 13, false), Ok(Get::Handle(0x100)));
        assert_eq!(c.get(T, 1, false), Ok(Get::Convert { from: 13, source: 0x100 }));
        c.store_synth(1, 0x200);
        assert_eq!(c.get(T, 1, false), Ok(Get::Handle(0x200)));
        assert_eq!(c.close(T), Ok(false));
        assert_eq!(c.seq, 5, "reading changes nothing");
        // Emptying frees every handle, the synthesized ones too.
        c.open(T, W).unwrap();
        let (_, mut free) = c.empty(T).unwrap();
        free.sort();
        assert_eq!(free, vec![0x100, 0x200]);
        c.set(T, None, 1, 0x300).unwrap();
        c.close(T).unwrap();
        c.open(T, W).unwrap();
        assert_eq!(formats(&mut c, T), vec![1, 16, 7, 13]);
        assert_eq!(c.set(T, None, 0, 0x400), Err(CLIPBOARD_NOT_OPEN));
        c.close(T).unwrap();
    }

    /// cb-set-delayed, cb-other-get-delayed*, cb-self-get-unrendered*,
    /// cb-destroy-owner-trace.
    #[test]
    fn delayed_rendering_and_the_owner_going_follow_run_r3() {
        let mut c = Clipboard::default();
        c.open(T, W).unwrap();
        c.empty(T).unwrap();
        assert_eq!(c.set(T, None, 13, 0), Ok((0, 0)));
        assert_eq!(c.set(T, None, 0xC139, 0), Ok((0, 0)));
        c.close(T).unwrap();
        assert_eq!(c.count(T), Ok(5));
        c.open(O, 0).unwrap();
        assert_eq!(c.get(O, 13, false), Ok(Get::Render { owner: W, format: 13 }));
        // The owner stores while rendering, without having opened.
        assert_eq!(c.set(T, Some(T), 13, 0x500), Ok((0x500, 0)));
        c.render_done();
        assert_eq!(c.get(O, 13, true), Ok(Get::Handle(0x500)));
        assert_eq!(c.get(O, 1, false), Ok(Get::Convert { from: 13, source: 0x500 }));
        assert_eq!(c.get(O, 0xC139, false), Ok(Get::Render { owner: W, format: 0xC139 }));
        c.render_done();
        // A render that stores nothing: NULL, and asked again next time.
        assert_eq!(c.get(O, 0xC139, true), Ok(Get::Handle(0)));
        assert_eq!(c.get(O, 0xC139, false), Ok(Get::Render { owner: W, format: 0xC139 }));
        c.render_done();
        c.close(O).unwrap();
        // The owner goes: WM_RENDERALLFORMATS, the delayed format dropped.
        assert!(c.owner_destroying(W));
        c.owner_gone(W);
        assert_eq!(c.owner, 0);
        assert!(c.available(13) && !c.available(0xC139));
    }

    /// cb-register-*, cb-formatname-*, cb-listener-*, cb-viewer-*.
    #[test]
    fn names_listeners_and_viewers_follow_run_r3() {
        let mut c = Clipboard::default();
        let name: Vec<u16> = "M9FocusProbe Format".encode_utf16().collect();
        let a = c.register(&name).unwrap();
        assert!(a >= 0xC000);
        let upper: Vec<u16> = "M9FOCUSPROBE FORMAT".encode_utf16().collect();
        assert_eq!(c.register(&upper), Ok(a));
        assert_eq!(c.register(&[]), Ok(0));
        assert_eq!(c.format_name(a), Ok(&name[..]));
        assert_eq!(c.format_name(13), Err(INVALID_PARAMETER));
        assert_eq!(c.format_name(0xFFF0), Err(INVALID_HANDLE));
        assert_eq!(c.add_listener(W), Ok(()));
        assert_eq!(c.add_listener(W), Err(INVALID_PARAMETER));
        assert_eq!(c.remove_listener(W), Ok(()));
        assert_eq!(c.remove_listener(W), Err(INVALID_PARAMETER));
        assert_eq!(c.set_viewer(W), 0);
        assert_eq!(c.change_chain(W, 0), None, "the only viewer: nothing sent");
        assert_eq!(c.viewer, 0);
    }
}
