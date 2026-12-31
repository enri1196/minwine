//! Windows-visible identities and class/lifetime state (D234–D235), and
//! since M9 Task 24 each window's client size and update region (D336).
//! Independent of SDL and NT handles. Callers release state locks before effects.
use crate::CallCtx;
use gdi::{rect::Rect, region::Region};
use guest_mem::{GuestMemory, GuestMemoryExt};
use nt_types::abi::{Plain, WndClassExW};
pub type Result<T> = std::result::Result<T, u32>;
pub const INVALID_WINDOW: u32 = 1400;
pub const INVALID_INDEX: u32 = 1413;
pub const ACCESS: u32 = 5;
pub const BAD_POINTER: u32 = 998;
/// CS_GLOBALCLASS: an application global class (D440).
pub const CS_GLOBALCLASS: u32 = 0x4000;

pub fn bytes(mem: &dyn GuestMemory, p: u64, n: usize) -> Result<Vec<u8>> {
    p.checked_add(n as u64).ok_or(BAD_POINTER)?;
    mem.read_vec(p, n).map_err(|_| BAD_POINTER)
}
pub fn wide(mem: &dyn GuestMemory, p: u64) -> Result<String> {
    if p == 0 {
        return Err(BAD_POINTER);
    }
    let mut words = Vec::new();
    for i in 0..4096u64 {
        let a = p.checked_add(i * 2).ok_or(BAD_POINTER)?;
        let w = mem.read_u16(a).map_err(|_| BAD_POINTER)?;
        if w == 0 {
            return Ok(String::from_utf16_lossy(&words));
        }
        words.push(w);
    }
    Err(87)
}
/// The longest window text minwine keeps, in UTF-16 units (D344): longer
/// text is cut there.
pub const MAX_TEXT: usize = 1 << 20;

/// A NUL-terminated UTF-16 string at `p` (0: empty), at most [`MAX_TEXT`]
/// units; a bad pointer is `ERROR_NOACCESS`.
pub fn wide_units(mem: &dyn GuestMemory, p: u64) -> Result<Vec<u16>> {
    let mut words = Vec::new();
    if p == 0 {
        return Ok(words);
    }
    while words.len() < MAX_TEXT {
        let a = p.checked_add(2 * words.len() as u64).ok_or(BAD_POINTER)?;
        let w = mem.read_u16(a).map_err(|_| BAD_POINTER)?;
        if w == 0 {
            break;
        }
        words.push(w);
    }
    Ok(words)
}
/// A class's string atom: `0xC000`, the times its slot was used before
/// (modulo 4), and the slot in the low bits. A program of the Unreal Engine 2
/// registers some 60 classes beside the system's and the common controls'
/// (D1226).
const CLASS_BITS: u32 = 12;
const MAX_CLASSES: usize = 1 << CLASS_BITS;

/// The slot of a string atom.
fn slot_of(atom: u16) -> usize {
    usize::from(atom) & (MAX_CLASSES - 1)
}

#[derive(Clone, Debug)]
pub struct Class {
    pub pid: u32,
    pub instance: u64,
    pub name: String,
    pub proc: u64,
    pub style: u32,
    pub class_extra: Vec<u8>,
    pub window_extra: usize,
    pub icon: u64,
    pub cursor: u64,
    pub brush: u64,
    pub menu: u64,
    pub small_icon: u64,
    pub live: usize,
    /// Registered with an ANSI function: its procedure takes ANSI text.
    pub unicode: bool,
    /// A system class (M9 Task 26, D371, D386): user32's own, registered
    /// at process start, with no instance, found for any module.
    pub system: bool,
}
impl Class {
    pub fn read(mem: &dyn GuestMemory, address: u64, pid: u32) -> Result<Self> {
        let b = bytes(mem, address, WndClassExW::SIZE)?;
        let c = WndClassExW::read_from(&b).expect("the structure's bytes");
        // The extra sizes are compared unsigned: a negative one is too big.
        let (class_extra, window_extra) = (c.cls_extra as u32, c.wnd_extra as u32);
        if c.cb_size != WndClassExW::SIZE as u32 || class_extra > 4096 || window_extra > 4096 || c.wnd_proc == 0 {
            return Err(87);
        }
        let name = wide(mem, c.class_name)?;
        if name.is_empty() || name.encode_utf16().count() > 255 {
            return Err(87);
        }
        Ok(Self {
            pid,
            instance: c.instance,
            name,
            proc: c.wnd_proc,
            style: c.style,
            class_extra: vec![0; class_extra as usize],
            window_extra: window_extra as usize,
            icon: c.icon,
            cursor: c.cursor,
            brush: c.background,
            menu: c.menu_name,
            small_icon: c.icon_sm,
            live: 0,
            unicode: true,
            system: false,
        })
    }

    /// A system class named `#n` has the integer atom n (run r3
    /// ctl-classinfo-menu 32768, ctl-classinfo-dialog 32770).
    pub fn int_atom(&self) -> Option<u16> {
        let n: u16 = self.name.strip_prefix('#')?.parse().ok()?;
        (self.system && n != 0 && n < 0xC000).then_some(n)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Creating,
    Live,
    Destroying,
}
#[derive(Clone, Debug)]
pub struct Window {
    pub owner: CallCtx,
    pub class: u16,
    pub proc: u64,
    pub instance: u64,
    pub style: u32,
    pub ex_style: u32,
    pub user_data: u64,
    pub menu: u64,
    pub extra: Vec<u8>,
    pub phase: Phase,
    pub visible: bool,
    /// Its procedure takes Unicode text (`IsWindowUnicode`).
    pub unicode: bool,
    /// The client size (the whole window: minwine draws no frame, D336).
    pub width: i32,
    pub height: i32,
    /// The update region, in client coordinates.
    pub update: Region,
    /// The update region's background still needs WM_ERASEBKGND.
    pub erase: bool,
    /// RDW_INTERNALPAINT: a WM_PAINT is due with no update region.
    pub internal: bool,
    /// RDW_FRAME: BeginPaint sends WM_NCPAINT first.
    pub frame: bool,
    /// A WM_ERASEBKGND sent outside BeginPaint returned 0: BeginPaint sets
    /// fErase without sending another (run r1, nobrush-ps).
    pub unerased: bool,
    /// M9 Task 25 (D339 to D342): the DPI awareness context it was made in
    /// and its geometry in that context's view: the window rectangle, the
    /// client rectangle relative to the window's top-left, its show state
    /// and placement.
    pub geo: Geometry,
    /// The window text (M9 Task 04 follow-up, D344): DefWindowProc's
    /// WM_SETTEXT, WM_GETTEXT and WM_GETTEXTLENGTH, in UTF-16.
    pub text: Vec<u16>,
    /// M9 Task 26 (D366): the parent of a child window (0 for a top-level
    /// window, whose parent is the desktop window), the owner of a
    /// top-level window (0 for none), and the owned window activated last
    /// (`GetLastActivePopup`).
    pub parent: u64,
    pub owner_window: u64,
    pub last_popup: u64,
    /// The children in z-order, topmost first.
    pub children: Vec<u64>,
    /// The window properties (atom, value), newest first (D366).
    pub props: Vec<(u16, u64)>,
    /// Hidden because its owner was minimized (shown again with
    /// SW_PARENTOPENING on the owner's restore, D366).
    pub owner_hidden: bool,
    /// WM_SETICON's big and small icons, and the small icon made from the
    /// big one for ICON_SMALL2 (D369, run r3 icon-wm-*).
    pub icon_big: u64,
    pub icon_small: u64,
    pub icon_made: u64,
    /// The (big, small) icons last given to the compositor for this
    /// toplevel (M9 Task 26, D375); `u64::MAX` after a failure was logged.
    pub native_icon: (u64, u64),
    /// FlashWindowEx is flashing it (D401).
    pub flashing: bool,
    /// The scroll bars (D395): SB_HORZ, SB_VERT and a scroll bar control's
    /// own; none until a window shows one or sets one.
    pub scroll: Option<controls::scroll::Bars>,
    /// The keyboard-cue UI state (UISF_HIDEFOCUS, UISF_HIDEACCEL,
    /// UISF_ACTIVE; D397).
    pub ui_state: u32,
    /// A message-only window (D543): made with `HWND_MESSAGE` as parent. Its
    /// parent is 0 but it is not top-level: never shown, no native window,
    /// not in the z-order.
    pub message_only: bool,
    /// M9 Task 46 (D443): SetLayeredWindowAttributes' colour key, alpha
    /// and LWA_* flags; `None` until it is called, and again once
    /// WS_EX_LAYERED is cleared.
    pub layered: Option<Layered>,
    /// What UpdateLayeredWindow gave the window to show instead of its own
    /// drawing (D1314); `layered` holds its constant alpha.
    pub surface: Option<Surface>,
    /// SetWindowRgn's region in window coordinates, and the region handle
    /// the system owns from then on (deleted when replaced or when the
    /// window goes).
    pub region: Option<(Region, u64)>,
    /// ChangeWindowMessageFilterEx's per-window list: (message, allowed).
    pub msg_filter: Vec<(u32, bool)>,
    /// What a top-level window's SDL window was given of its layering and
    /// region (D443).
    pub native: NativeShape,
    /// The numbers of `RELATION NOTE` (D1314).
    pub notes: [u32; nt_types::window::note::COUNT],
}

/// A top-level window's native shape state (D443).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeShape {
    /// The SDL window was made with an alpha channel (SDL_WINDOW_TRANSPARENT:
    /// created with WS_EX_LAYERED).
    pub transparent: bool,
    /// The opacity last given to the compositor.
    pub alpha: u8,
    /// Its show waits for SetLayeredWindowAttributes (a layered window with
    /// no attributes is not shown, Learn): whether the show activates.
    pub held: Option<bool>,
    /// The compositor refused the opacity (no wp_alpha_modifier_v1): the
    /// buffer carries the alpha where it has a channel.
    pub alpha_refused: bool,
}

impl Default for NativeShape {
    fn default() -> Self {
        NativeShape { transparent: false, alpha: 255, held: None, alpha_refused: false }
    }
}

/// `WS_EX_TRANSPARENT`, `WS_EX_LAYERED`, and SetLayeredWindowAttributes'
/// `LWA_COLORKEY` and `LWA_ALPHA` (M9 Task 46, D443).
pub const WS_EX_TRANSPARENT: u32 = 0x20;
pub const WS_EX_LAYERED: u32 = 0x8_0000;
pub const LWA_COLORKEY: u32 = 1;
pub const LWA_ALPHA: u32 = 2;

/// A layered window's attributes (D443): the colour key (a COLORREF), the
/// constant alpha and which of them apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layered {
    pub key: u32,
    pub alpha: u8,
    pub flags: u32,
}

/// The picture of a window that UpdateLayeredWindow draws (D1314): top-down
/// rows of premultiplied ARGB, from the window's top left on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
    pub argb: std::sync::Arc<Vec<u8>>,
}

impl Surface {
    /// The alpha of window point (x, y); 0 outside the picture.
    pub fn alpha_at(&self, x: i32, y: i32) -> u8 {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else { return 0 };
        if x >= self.width as usize || y >= self.height as usize {
            return 0;
        }
        self.argb.get((y * self.width as usize + x) * 4 + 3).copied().unwrap_or(0)
    }

    /// The picture made of `pixels` (as many 32-bit pixels, top-down): those
    /// of colour `key` (0x00RRGGBB) are transparent, the others opaque, or as
    /// their alpha says with `per_pixel`. With `part` (left, top, right,
    /// bottom) the rest stays as in `old`, or transparent.
    pub fn of(
        (width, height): (u32, u32),
        pixels: &[u8],
        key: Option<u32>,
        per_pixel: bool,
        part: Option<[i32; 4]>,
        old: Option<&Surface>,
    ) -> Surface {
        let (w, h) = (width as usize, height as usize);
        let mut argb = vec![0u8; w * h * 4];
        if let Some(o) = old.filter(|_| part.is_some()) {
            let (ow, row) = (o.width as usize, w.min(o.width as usize) * 4);
            for y in 0..h.min(o.height as usize) {
                argb[y * w * 4..][..row].copy_from_slice(&o.argb[y * ow * 4..][..row]);
            }
        }
        let [l, t, r, b] = part.unwrap_or([0, 0, i32::MAX, i32::MAX]).map(|v| usize::try_from(v).unwrap_or(0));
        for y in t..b.min(h) {
            for x in l..r.min(w) {
                let i = (y * w + x) * 4;
                let Some(&[b, g, r, a]) = pixels.get(i..i + 4).and_then(|p| p.first_chunk::<4>()) else { continue };
                let alpha = if per_pixel { a } else { 255 };
                let shown = key != Some(u32::from_le_bytes([b, g, r, 0]));
                if shown {
                    argb[i..i + 4].copy_from_slice(&[b, g, r, alpha]);
                } else {
                    argb[i..i + 4].fill(0);
                }
            }
        }
        Surface { width, height, argb: std::sync::Arc::new(argb) }
    }
}

impl Window {
    /// A layered window that shows nothing (D443): no attributes yet
    /// (Learn: not visible until SetLayeredWindowAttributes), or LWA_ALPHA
    /// with alpha 0.
    pub fn layered_hidden(&self) -> bool {
        self.ex_style & WS_EX_LAYERED != 0
            && match self.layered {
                None => true,
                Some(l) => l.flags & LWA_ALPHA != 0 && l.alpha == 0,
            }
    }

    /// The mouse passes through all of the window (Learn, "Layered
    /// Windows"): a layered window with WS_EX_TRANSPARENT, or with alpha 0. One
    /// without attributes shows nothing and takes the mouse: WindowFromPoint
    /// finds it (native run r2, D1419).
    pub fn mouse_through(&self) -> bool {
        self.ex_style & WS_EX_LAYERED != 0
            && (self.ex_style & WS_EX_TRANSPARENT != 0 || (self.layered.is_some() && self.layered_hidden()))
    }

    /// Whether window point (x, y) is in the window region (no region: yes).
    pub fn in_region(&self, x: i32, y: i32) -> bool {
        self.region.as_ref().is_none_or(|(r, _)| r.contains(x, y))
    }
}

/// A window's show state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowState {
    #[default]
    Normal,
    Minimized,
    Maximized,
}

/// A window's geometry (D341), in the view of its context.
#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub context: Option<display::dpi::Context>,
    /// The window rectangle (screen coordinates of its view).
    pub rect: display::Rect,
    /// The client rectangle, relative to `rect`'s top-left.
    pub client: display::Rect,
    /// The menu bar's band above the client inside the native rectangle
    /// (M9 Task 26, D366, D370): the SDL window shows it and the client.
    pub bar: i32,
    /// The window's scroll bars in its native rectangle (D395): the
    /// vertical bar's width at the client's right and the horizontal bar's
    /// height below it.
    pub scroll: (i32, i32),
    /// The window draws its whole frame (an SDL popup, D386): its native
    /// rectangle is its window rectangle.
    pub own_frame: bool,
    /// A combo box's dropped list (system class ComboLBox, D396): the combo
    /// box whose top-level window its SDL popup belongs to, made while the
    /// list shows and gone when it hides; and whether it is there now. A
    /// tooltip the same, with its owner (D440). The compositor may dismiss
    /// such a popup by itself: it still counts as there, to be destroyed when
    /// the window hides.
    pub popup_of: u64,
    pub popup_live: bool,
    pub state: ShowState,
    /// The restored rectangle (`rcNormalPosition`).
    pub normal: display::Rect,
    /// `ptMinPosition` and `ptMaxPosition` (-1, -1 until set).
    pub min_pos: (i32, i32),
    pub max_pos: (i32, i32),
    /// WPF_RESTORETOMAXIMIZED: a minimized window restores maximized.
    pub restore_max: bool,
    /// WM_SIZE and WM_MOVE are still due (an overlapped window until its
    /// first WM_WINDOWPOSCHANGED, run r2).
    pub need_size: bool,
    /// Compositor fullscreen (D342).
    pub fullscreen: bool,
    /// The monitor compositor fullscreen was asked on (D824): the one
    /// whose rectangle the window covers, whichever output the compositor
    /// first showed it on; 0 when not fullscreen.
    pub fullscreen_monitor: u64,
    /// The size of the emulated mode compositor fullscreen was asked in
    /// (D1205): the compositor scales that size to the output. `None` in the
    /// output's own mode, or when not fullscreen.
    pub fullscreen_mode: Option<(i32, i32)>,
    /// A Vulkan surface shows the window (D754): its picture fills the
    /// native window, where GDI's frame keeps its aspect (D342, D1205).
    pub surface: bool,
    /// Whether SDL was last asked for decorations (D824): a window with a
    /// caption has them, one without (WS_POPUP) has none; `None` until a
    /// commit sends it.
    pub decorated: Option<bool>,
    /// The compositor has reported an output for the window (D824). Its
    /// first report is where the compositor chose to map it, not a move
    /// by the program or the user: Wayland cannot place a toplevel, and on
    /// Windows the window is where the program put it.
    pub placed: bool,
    /// The monitor the compositor shows it on, and the DPI the window is
    /// at (a per-monitor window's old DPI until its WM_DPICHANGED).
    pub monitor: u64,
    pub monitor_dpi: u32,
    /// The DPI of a WM_DPICHANGED queued and not yet done (0: none).
    pub dpi_queued: u32,
    /// The logical size last asked of the compositor.
    pub asked: (i32, i32),
    /// Sizes and states asked of the compositor and not yet answered: its
    /// answers arrive later, one per configure, and are acknowledgements,
    /// not a user's resize (D341).
    pub requested: Vec<(i32, i32)>,
    /// When the last size was asked, and the size it replaced soon after that
    /// one was asked: a compositor's late answer to the replaced size is no
    /// resize of its own (D1205).
    pub asked_at: Option<u64>,
    pub replaced: Option<((i32, i32), u64)>,
    pub requested_states: Vec<u32>,
    /// SWP_FRAMECHANGED: WM_ERASEBKGND over the client once, leaving no
    /// update region (run r2, spw-trace-framechanged).
    pub erase_once: bool,
    /// Compositor sizes until a shown window counts as placed (D994): its
    /// output reports before then are the compositor's placement.
    pub settling: u32,
    /// SDL runs the commands of a show: the sizes it reports meanwhile may be
    /// its own steps to the size asked, not the compositor's (D1101).
    pub showing: bool,
    /// The last size reported while `showing`.
    pub shown_size: Option<(i32, i32)>,
    /// A SetWindowPos in progress: its source and the rectangles before.
    pub pending: Option<PendingPos>,
    /// SetParent moved the window to another parent: its next
    /// WM_WINDOWPOSCHANGED reports the client moved (M9 Task 26, run r3
    /// own-setparent-child-trace: 0x80d).
    pub reparented: bool,
}

impl Geometry {
    /// The client's offset in the native rectangle (M9 Task 26, D366):
    /// below the menu bar, or inside a frame minwine draws.
    pub fn native_inset(&self) -> (i32, i32) {
        if self.own_frame { (self.client.left, self.client.top) } else { (0, self.bar) }
    }

    /// The native rectangle's size: what the SDL window and frame show.
    pub fn native_size(&self) -> (i32, i32) {
        if self.own_frame {
            (self.rect.width().max(0), self.rect.height().max(0))
        } else {
            (self.client.width().max(0) + self.scroll.0, self.client.height().max(0) + self.bar + self.scroll.1)
        }
    }

    /// The native rectangle in window coordinates.
    pub fn native_rect(&self) -> display::Rect {
        let (w, h) = self.native_size();
        let (ix, iy) = self.native_inset();
        let (x, y) = (self.client.left - ix, self.client.top - iy);
        display::Rect::new(x, y, x + w, y + h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingPos {
    pub from_compositor: bool,
    /// ShowWindow's SetWindowPos (M9 Task 26: no 0x40000000 show bit).
    pub from_show: bool,
    pub old_rect: display::Rect,
    pub old_client: display::Rect,
    pub old_visible: bool,
    /// The new rectangle after WM_WINDOWPOSCHANGING and WM_GETMINMAXINFO.
    pub rect: display::Rect,
    pub flags: u32,
    /// A show state ShowWindow's SetWindowPos enters.
    pub state: Option<ShowState>,
    /// The state before (set when the change is applied).
    pub old_state: ShowState,
}

/// How long after its last request a compositor may still answer the one
/// before, in milliseconds (D1205).
const LATE_ANSWER: u64 = 250;

impl Geometry {
    /// Note a size asked of the compositor.
    pub fn ask_size(&mut self, size: (i32, i32)) {
        self.asked = size;
        // The same request twice has one answer (a window that leaves
        // fullscreen at a new size): the second would wait for ever, and hide
        // the compositor's next size from the program.
        if self.requested.last() == Some(&size) {
            return;
        }
        if self.requested.len() >= 16 {
            self.requested.remove(0);
        }
        self.requested.push(size);
    }

    /// [`ask_size`](Self::ask_size) for a window that may have asked for
    /// another size a moment ago.
    pub fn ask_new_size(&mut self, size: (i32, i32), now: u64) {
        if size != self.asked && self.asked_at.is_some_and(|t| now < t + LATE_ANSWER) {
            self.replaced = Some((self.asked, now));
        }
        self.asked_at = Some(now);
        self.ask_size(size);
    }

    /// Is `size`, which the compositor gave the window, its late answer to a
    /// size the program has replaced? Asked once for each.
    pub fn late_answer(&mut self, size: (i32, i32), now: u64) -> bool {
        self.replaced.take_if(|(s, at)| *s == size && now < *at + LATE_ANSWER).is_some()
    }

    /// Is `size` the answer to a request (then it and older ones are done)?
    pub fn answered_size(&mut self, size: (i32, i32)) -> bool {
        match self.requested.iter().position(|s| *s == size) {
            Some(i) => {
                self.requested.drain(..=i);
                true
            }
            None => false,
        }
    }

    /// The commands of a show go to SDL.
    pub fn begin_show(&mut self) {
        self.showing = true;
        self.shown_size = None;
    }

    /// SDL has answered a show's commands, and with them every size asked so
    /// far. True when the compositor gave the window another size than the one
    /// asked: no later report need name it (D1101).
    pub fn end_show(&mut self) -> bool {
        self.showing = false;
        self.requested.clear();
        self.shown_size.take().is_some_and(|s| s != self.asked)
    }

    pub fn ask_state(&mut self, state: u32) {
        if self.requested_states.len() >= 16 {
            self.requested_states.remove(0);
        }
        self.requested_states.push(state);
    }

    pub fn answered_state(&mut self, state: u32) -> bool {
        match self.requested_states.iter().position(|s| *s == state) {
            Some(i) => {
                self.requested_states.drain(..=i);
                true
            }
            None => false,
        }
    }

    /// The client rectangle in screen coordinates.
    pub fn client_screen(&self) -> display::Rect {
        self.client.offset(self.rect.left, self.rect.top)
    }
}

/// `WS_VISIBLE`, `WS_DISABLED`.
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;

impl Window {
    /// DefWindowProc's WM_GETTEXT (D344, run r1 text-def-gettext*): at most
    /// `count - 1` units and a NUL; nothing for a count of 0.
    pub fn text_for(&self, count: u64) -> Vec<u16> {
        if count == 0 {
            return Vec::new();
        }
        let n = self.text.len().min(usize::try_from(count - 1).unwrap_or(usize::MAX));
        let mut v = self.text[..n].to_vec();
        v.push(0);
        v
    }

    pub fn client(&self) -> Rect {
        Rect::sized(self.width, self.height)
    }

    /// A visible live window with an update region or an internal paint
    /// gets a generated WM_PAINT.
    pub fn needs_paint(&self) -> bool {
        self.phase == Phase::Live && self.visible && (!self.update.is_empty() || self.internal)
    }

    /// InvalidateRect/RedrawWindow's invalidation: `area` (client
    /// coordinates, `None` for the whole client) joins the update region,
    /// clipped to the client. A hidden window keeps nothing (run r1,
    /// update-hidden-invalidated). True if the window became in need of
    /// paint.
    pub fn invalidate(&mut self, area: Option<&Region>, erase: bool) -> bool {
        if !self.visible {
            return false;
        }
        let before = self.needs_paint();
        let add = match area {
            Some(r) => r.intersect_rect(self.client()),
            None => Region::from_rect(self.client()),
        };
        if add.is_empty() {
            return false;
        }
        // An update region past the limit (D1310) becomes its bounds: more is
        // painted again, and nothing is missed.
        self.update =
            self.update.union(&add).unwrap_or_else(|_| Region::from_rect(self.update.bounds().union(&add.bounds())));
        self.erase |= erase;
        !before && self.needs_paint()
    }

    /// ValidateRect/RedrawWindow's validation of an area. One that would
    /// leave an update region past the limit is refused, and the region
    /// stays as it was (D1310).
    pub fn validate(&mut self, area: &Region) -> std::result::Result<(), gdi::region::TooLarge> {
        self.update = self.update.subtract(area)?;
        if self.update.is_empty() {
            self.erase = false;
        }
        Ok(())
    }

    /// Nothing of the window needs painting.
    pub fn validate_all(&mut self) {
        self.update = Region::new();
        self.erase = false;
    }

    /// BeginPaint: the update region (clipped to the client), whether it
    /// needs erasing, whether WM_NCPAINT is due and whether an earlier
    /// erase went unhandled; the window is valid afterwards.
    pub fn begin_paint(&mut self) -> (Region, bool, bool, bool) {
        let update = std::mem::take(&mut self.update).intersect_rect(self.client());
        let erase = std::mem::take(&mut self.erase) && !update.is_empty();
        let frame = std::mem::take(&mut self.frame);
        let unerased = std::mem::take(&mut self.unerased);
        self.internal = false;
        (update, erase, frame, unerased)
    }

    /// A new client size from the compositor: the area gained is invalid
    /// and needs erasing, the whole client for a class with CS_HREDRAW
    /// (width changed) or CS_VREDRAW (height changed) (run r1,
    /// resize-*-update-*). True if the window became in need of paint.
    pub fn resized(&mut self, width: i32, height: i32, class_style: u32) -> bool {
        let old = self.client();
        self.width = width.max(0);
        self.height = height.max(0);
        let whole = (class_style & 2 != 0 && width != old.width()) || (class_style & 1 != 0 && height != old.height());
        self.update = self.update.intersect_rect(self.client());
        if whole {
            return self.invalidate(None, true);
        }
        // Four rectangles at most: this is never refused.
        let gained = Region::from_rect(self.client()).subtract(&Region::from_rect(old)).ok();
        self.invalidate(gained.as_ref(), true)
    }
}
#[derive(Debug)]
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}
#[derive(Debug, Default)]
pub struct Windows {
    classes: Vec<Slot<Class>>,
    windows: Vec<Slot<Window>>,
    /// Procedure handles: what `GetWindowLongPtr`/`GetClassLongPtr` of the
    /// other character set return, `0xFFFF0000 | index` (run r1:
    /// aw-long-w-of-a-high is 0xffff), and what `CallWindowProc` and
    /// `SetWindowLongPtr` resolve: (procedure, Unicode, of a class).
    procs: Vec<(u64, bool, bool)>,
    /// The process's top-level windows in z-order, topmost first (D366):
    /// WS_EX_TOPMOST windows above the others, owned windows above their
    /// owners.
    top: Vec<u64>,
    /// The process's message-only windows, oldest first (D543).
    message: Vec<u64>,
    /// The process's global atom table (D366: property names; D378; D862:
    /// kernel32's global atom functions).
    pub atoms: crate::atoms::Atoms,
    /// The desktop window's properties (any thread may set them, run r3
    /// prop-set-desktop).
    desktop_props: Vec<(u16, u64)>,
    /// LockWindowUpdate's window (M9 Task 26, D401) and whether a DC of it
    /// or its descendants was handed out while it was locked.
    pub locked: u64,
    pub lock_drawn: bool,
    /// How many windows there are, and were at most (GetGuiResources, D1314).
    alive: (usize, usize),
    /// The prefix region (D537, D538): every HWND is allocated in its
    /// window table, so HWNDs are unique in the prefix. `None` without one.
    pub region: Option<std::sync::Arc<crate::family::Family>>,
}

/// The HWND of window slot `i` with `generation` (D538): the slot plus 1 in
/// bits 0 to 15, the generation in bits 16 to 30.
pub fn hwnd_of(i: usize, generation: u32) -> u64 {
    (u64::from(generation & crate::family::WINDOW_GEN_MAX) << 16) | (i as u64 + 1)
}

/// The slot and generation of an HWND argument: only its low 32 bits count,
/// as on Windows (D538). `None` for 0 in the slot bits.
pub fn hwnd_parts(hwnd: u64) -> Option<(usize, u32)> {
    let h = hwnd as u32;
    let slot = h & 0xFFFF;
    (slot != 0).then(|| ((slot - 1) as usize, h >> 16))
}

/// The first procedure handle; handles are `HANDLE_BASE | index`.
pub const HANDLE_BASE: u64 = 0xFFFF_0000;
impl Windows {
    /// Add class `c`. A procedure handle as its procedure, as GetClassInfoA
    /// gives a Unicode class's, is the procedure behind it with its character
    /// set (D1103, as SetWindowLongPtr's, D332).
    pub fn register(&mut self, mut c: Class) -> Result<u16> {
        if let Some((proc, unicode)) = self.resolve_proc(c.proc) {
            (c.proc, c.unicode) = (proc, unicode);
        }
        if self.classes.iter().filter_map(|s| s.value.as_ref()).any(|x| {
            x.pid == c.pid
                && x.system == c.system
                && x.instance == c.instance
                && x.name.to_lowercase() == c.name.to_lowercase()
        }) {
            return Err(1410);
        }
        let i = self.classes.iter().position(|s| s.value.is_none()).unwrap_or(self.classes.len());
        if i == self.classes.len() {
            if i >= MAX_CLASSES {
                return Err(8);
            }
            self.classes.push(Slot { generation: 0, value: None });
        }
        self.classes[i].value = Some(c);
        self.atom_of(i).ok_or(8)
    }

    /// The slot of a class atom (an integer atom names a system class).
    fn class_slot(&self, atom: u16) -> Option<usize> {
        if atom & 0xc000 == 0xc000 {
            return Some(slot_of(atom));
        }
        self.classes.iter().position(|s| s.value.as_ref().is_some_and(|c| atom != 0 && c.int_atom() == Some(atom)))
    }

    /// The atom a class answers: a system `#n` class's integer atom, else
    /// its slot's string atom.
    fn atom_of(&self, i: usize) -> Option<u16> {
        let s = self.classes.get(i)?;
        let c = s.value.as_ref()?;
        Some(c.int_atom().unwrap_or(0xc000 | ((s.generation as u16) << CLASS_BITS) | i as u16))
    }
    pub fn class(&self, atom: u16) -> Result<&Class> {
        if atom & 0xc000 != 0xc000 {
            return self
                .classes
                .iter()
                .filter_map(|s| s.value.as_ref())
                .find(|c| atom != 0 && c.int_atom() == Some(atom))
                .ok_or(1411);
        }
        let s = self.classes.get(slot_of(atom)).ok_or(1411u32)?;
        if s.generation != u32::from((atom & 0x3fff) >> CLASS_BITS) {
            return Err(1411);
        }
        s.value.as_ref().ok_or(1411)
    }
    /// A class by atom or name: the process's own classes of `instance` (0:
    /// any), then its application global classes (CS_GLOBALCLASS, any
    /// instance: Learn, "About Window Classes", D440), then the system
    /// classes, which any instance finds (D386).
    pub fn find(&self, mem: &dyn GuestMemory, selector: u64, instance: u64, pid: u32) -> Result<u16> {
        self.class_of(mem, selector, instance, pid, instance == 0)
    }

    /// [`find`](Self::find) for GetClassInfo, where instance 0 is no
    /// program's: it finds the global and the system classes only (Learn,
    /// GetClassInfoEx's hInstance; D1103).
    pub fn find_info(&self, mem: &dyn GuestMemory, selector: u64, instance: u64, pid: u32) -> Result<u16> {
        self.class_of(mem, selector, instance, pid, false)
    }

    /// `any`: a class of any instance will do.
    fn class_of(&self, mem: &dyn GuestMemory, selector: u64, instance: u64, pid: u32, any: bool) -> Result<u16> {
        let of = |c: &Class| any || (instance != 0 && c.instance == instance);
        if selector <= 0xffff {
            let c = self.class(selector as u16)?;
            let mine = c.pid == pid && (of(c) || c.style & CS_GLOBALCLASS != 0);
            return if c.system || mine { Ok(selector as u16) } else { Err(1411) };
        }
        let name = wide(mem, selector)?.to_lowercase();
        let found = |kind: u8| {
            self.classes.iter().enumerate().find_map(|(i, s)| {
                let c = s.value.as_ref()?;
                let ok = c.name.to_lowercase() == name
                    && match kind {
                        0 => !c.system && c.pid == pid && of(c),
                        1 => !c.system && c.pid == pid && c.style & CS_GLOBALCLASS != 0,
                        _ => c.system,
                    };
                ok.then(|| self.atom_of(i)).flatten()
            })
        };
        found(0).or_else(|| found(1)).or_else(|| found(2)).ok_or(1411)
    }
    pub fn unregister(&mut self, atom: u16, pid: u32) -> Result<()> {
        let c = self.class(atom)?;
        if c.pid != pid || c.system {
            return Err(ACCESS);
        }
        if c.live != 0 {
            return Err(1412);
        }
        let slot = self.class_slot(atom).ok_or(1411u32)?;
        let s = &mut self.classes[slot];
        s.value = None;
        s.generation = (s.generation + 1) & (0x3fff >> CLASS_BITS);
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn reserve(
        &mut self,
        atom: u16,
        ctx: CallCtx,
        style: u32,
        ex_style: u32,
        menu: u64,
        width: i32,
        height: i32,
    ) -> Result<u64> {
        let c = self.class(atom)?;
        if c.pid != ctx.pid {
            return Err(ACCESS);
        }
        let w = Window {
            owner: ctx,
            class: atom,
            proc: c.proc,
            instance: c.instance,
            style,
            ex_style,
            user_data: 0,
            menu,
            extra: vec![0; c.window_extra],
            phase: Phase::Creating,
            visible: false,
            unicode: c.unicode,
            width,
            height,
            update: Region::new(),
            erase: false,
            internal: false,
            frame: false,
            unerased: false,
            geo: Geometry {
                rect: display::Rect::sized(0, 0, width, height),
                client: display::Rect::sized(0, 0, width, height),
                normal: display::Rect::sized(0, 0, width, height),
                min_pos: (-1, -1),
                max_pos: (-1, -1),
                ..Geometry::default()
            },
            text: Vec::new(),
            parent: 0,
            owner_window: 0,
            last_popup: 0,
            children: Vec::new(),
            props: Vec::new(),
            owner_hidden: false,
            icon_big: 0,
            icon_small: 0,
            icon_made: 0,
            native_icon: (0, 0),
            flashing: false,
            scroll: None,
            ui_state: 0,
            message_only: false,
            layered: None,
            surface: None,
            region: None,
            msg_filter: Vec::new(),
            native: NativeShape::default(),
            notes: Default::default(),
        };
        let slot = self.class_slot(atom).ok_or(1411u32)?;
        // The HWND's slot and generation: from the prefix region's window
        // table in a region (D538), else from this process's own slots.
        let (i, generation) = match &self.region {
            Some(f) => {
                let (i, g) = f.alloc_window(ctx.tid).map_err(|_| 8u32)?;
                (i as usize, g)
            }
            None => {
                let mut i = self
                    .windows
                    .iter()
                    .enumerate()
                    .position(|(i, s)| {
                        i != crate::family::DESKTOP_SLOT
                            && s.value.is_none()
                            && s.generation < crate::family::WINDOW_GEN_MAX
                    })
                    .unwrap_or(self.windows.len());
                // The desktop window's slot is never a window's (D538).
                if i == crate::family::DESKTOP_SLOT {
                    i += 1;
                }
                if i >= 0xFFFF {
                    return Err(8);
                }
                (i, self.windows.get(i).map_or(1, |s| s.generation.max(1)))
            }
        };
        while self.windows.len() <= i {
            self.windows.push(Slot { generation: 1, value: None });
        }
        self.classes[slot].value.as_mut().expect("class").live += 1;
        let s = &mut self.windows[i];
        s.generation = generation;
        s.value = Some(w);
        self.alive.0 += 1;
        self.alive.1 = self.alive.1.max(self.alive.0);
        let hwnd = hwnd_of(i, generation);
        // A new top-level window goes to the top of its band (D366, run r3
        // own-top-zorder); it owns nothing yet.
        let at = self.band_start(ex_style & WS_EX_TOPMOST != 0);
        self.top.insert(at, hwnd);
        self.publish(hwnd);
        Ok(hwnd)
    }

    /// Write `hwnd`'s parent, visibility, character set and (top-level) class name and
    /// title to the prefix region's window table, for other processes
    /// (D538). Called whenever one of them changes; nothing without a
    /// region.
    pub fn publish(&self, hwnd: u64) {
        let Some(region) = &self.region else { return };
        let (Some((i, generation)), Ok(w)) = (hwnd_parts(hwnd), self.get(hwnd)) else { return };
        let class: Vec<u16> = self.class(w.class).map(|c| c.name.encode_utf16().collect()).unwrap_or_default();
        let visible = w.visible && w.phase == Phase::Live && !w.message_only;
        let flags = [
            (visible, crate::family::WS_PUB_VISIBLE),
            (w.message_only, crate::family::WS_PUB_MESSAGE),
            (w.unicode, crate::family::WS_PUB_UNICODE),
        ];
        let flags = flags.iter().filter(|f| f.0).fold(0, |a, f| a | f.1);
        region.publish_window_as(i as u32, generation, w.parent, flags, &class, &w.text);
    }

    /// Make new window `hwnd` message-only (D543): out of the z-order, into
    /// the message-only list, and published as one.
    pub fn make_message_only(&mut self, hwnd: u64) -> Result<()> {
        let w = self.get_mut(hwnd)?;
        w.message_only = true;
        w.visible = false;
        w.style &= !0x1000_0000;
        self.top.retain(|h| *h != hwnd);
        self.message.push(hwnd);
        self.publish(hwnd);
        Ok(())
    }

    /// The process's live message-only windows (D543).
    pub fn message_only(&self) -> Vec<u64> {
        self.message.iter().copied().filter(|h| self.alive(*h)).collect()
    }

    /// Other processes' message-only windows (D543).
    pub fn foreign_message_only(&self) -> Vec<crate::family::ForeignWindow> {
        self.region.as_ref().map(|r| r.foreign_message_only()).unwrap_or_default()
    }

    /// Is `hwnd` another process's window (D538)? As [`foreign`](Self::foreign)
    /// without reading its texts (D548).
    pub fn is_foreign(&self, hwnd: u64) -> bool {
        let Some(region) = self.region.as_ref() else { return false };
        if self.index(hwnd).is_ok() {
            return false;
        }
        hwnd_parts(hwnd).is_some_and(|(i, generation)| region.is_foreign_window(i as u32, generation))
    }

    /// Another process's window `hwnd`, from the prefix region (D538):
    /// `None` for this process's windows and for no window.
    pub fn foreign(&self, hwnd: u64) -> Option<crate::family::ForeignWindow> {
        let region = self.region.as_ref()?;
        if self.index(hwnd).is_ok() {
            return None;
        }
        let (i, generation) = hwnd_parts(hwnd)?;
        region.foreign_window(i as u32, generation)
    }

    /// Other processes' top-level windows (D538), for FindWindow and
    /// EnumWindows.
    pub fn foreign_top_level(&self) -> Vec<crate::family::ForeignWindow> {
        self.region.as_ref().map(|r| r.foreign_top_level()).unwrap_or_default()
    }
    fn index(&self, hwnd: u64) -> Result<usize> {
        let (i, generation) = hwnd_parts(hwnd).ok_or(INVALID_WINDOW)?;
        let s = self.windows.get(i).ok_or(INVALID_WINDOW)?;
        if s.generation != generation || s.value.is_none() {
            return Err(INVALID_WINDOW);
        }
        Ok(i)
    }
    pub fn owned_windows(&self, ctx: CallCtx) -> Vec<u64> {
        self.windows
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let w = s.value.as_ref()?;
                (w.owner == ctx && w.phase != Phase::Destroying).then_some(hwnd_of(i, s.generation))
            })
            .collect()
    }
    pub fn get(&self, hwnd: u64) -> Result<&Window> {
        Ok(self.windows[self.index(hwnd)?].value.as_ref().expect("live"))
    }
    pub fn owned(&mut self, hwnd: u64, ctx: CallCtx) -> Result<&mut Window> {
        let i = self.index(hwnd)?;
        let w = self.windows[i].value.as_mut().expect("live");
        if w.owner != ctx {
            return Err(ACCESS);
        }
        Ok(w)
    }
    pub fn release(&mut self, hwnd: u64) -> Result<()> {
        let i = self.index(hwnd)?;
        self.top.retain(|h| *h != hwnd);
        self.message.retain(|h| *h != hwnd);
        let parent = self.windows[i].value.as_ref().map_or(0, |w| w.parent);
        if parent != 0
            && let Ok(p) = self.get_mut(parent)
        {
            p.children.retain(|h| *h != hwnd);
        }
        for s in self.windows.iter_mut() {
            if let Some(w) = s.value.as_mut() {
                if w.owner_window == hwnd {
                    w.owner_window = 0;
                }
                if w.last_popup == hwnd {
                    w.last_popup = 0;
                }
            }
        }
        let w = self.windows[i].value.take().expect("live");
        self.alive.0 -= 1;
        if let Some(slot) = self.class_slot(w.class) {
            self.classes[slot].value.as_mut().expect("retained class").live -= 1;
        }
        let generation = self.windows[i].generation;
        self.windows[i].generation = generation.saturating_add(1);
        if let Some(f) = &self.region {
            f.free_window(i as u32, generation);
        }
        Ok(())
    }
    /// The value a procedure `proc` of character set `unicode` has for a
    /// caller of character set `want`: itself, or a handle that
    /// `CallWindowProc` converts through.
    pub fn proc_value(&mut self, proc: u64, unicode: bool, want: bool, class: bool) -> u64 {
        if proc == 0 || unicode == want {
            return proc;
        }
        let key = (proc, unicode, class);
        let i = match self.procs.iter().position(|&p| p == key) {
            Some(i) => i,
            None if self.procs.len() < 0xFFFF => {
                self.procs.push(key);
                self.procs.len() - 1
            }
            None => return proc,
        };
        HANDLE_BASE | i as u64
    }

    /// The procedure and character set behind a procedure handle.
    pub fn resolve_proc(&self, value: u64) -> Option<(u64, bool)> {
        if value & !0xFFFF != HANDLE_BASE {
            return None;
        }
        self.procs.get((value & 0xFFFF) as usize).map(|&(p, u, _)| (p, u))
    }

    /// The live windows of thread `tid` that are visible and invalid.
    pub fn needs_paint(&self, tid: u32) -> Vec<u64> {
        self.windows
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let w = s.value.as_ref()?;
                (w.owner.tid == tid && w.needs_paint()).then_some(hwnd_of(i, s.generation))
            })
            // A child of a hidden window is not painted (D366).
            .filter(|h| self.visible_tree(*h).unwrap_or(false))
            .collect()
    }

    /// Every live window (top-level, for `HWND_BROADCAST`).
    pub fn all_windows(&self) -> Vec<(u64, CallCtx)> {
        self.windows
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let w = s.value.as_ref()?;
                (w.phase == Phase::Live).then_some((hwnd_of(i, s.generation), w.owner))
            })
            .collect()
    }

    pub fn get_mut(&mut self, hwnd: u64) -> Result<&mut Window> {
        let i = self.index(hwnd)?;
        Ok(self.windows[i].value.as_mut().expect("live"))
    }

    pub fn long(&self, hwnd: u64, index: i32, width: usize) -> Result<u64> {
        let w = self.get(hwnd)?;
        match index {
            -4 => Ok(w.proc),
            -6 => Ok(w.instance),
            // GWLP_HWNDPARENT: the parent of a child, the owner of a
            // top-level window (D366, run r3 own-rel-*).
            -8 => Ok(if w.parent != 0 { w.parent } else { w.owner_window }),
            -12 => Ok(w.menu),
            -16 => Ok(u64::from(w.style)),
            -20 => Ok(u64::from(w.ex_style)),
            -21 => Ok(w.user_data),
            n if n >= 0 => extra(&w.extra, n as usize, width),
            _ => Err(INVALID_INDEX),
        }
    }
    pub fn class_long(&self, hwnd: u64, index: i32, width: usize) -> Result<u64> {
        let w = self.get(hwnd)?;
        let c = self.class(w.class)?;
        match index {
            -8 => Ok(c.menu),
            -10 => Ok(c.brush),
            -12 => Ok(c.cursor),
            -14 => Ok(c.icon),
            -16 => Ok(c.instance),
            -18 => Ok(c.window_extra as u64),
            -20 => Ok(c.class_extra.len() as u64),
            -24 => Ok(c.proc),
            -26 => Ok(u64::from(c.style)),
            -32 => Ok(u64::from(w.class)),
            -34 => Ok(c.small_icon),
            n if n >= 0 => extra(&c.class_extra, n as usize, width),
            _ => Err(INVALID_INDEX),
        }
    }
    /// SetClassLong(Ptr)W's value part (D344, run r1 cl-*): the indices
    /// Windows lets a program set, with the old value. A cursor or icon must
    /// be a cursor or icon object, which minwine does not have yet (Task 26):
    /// any value but 0 is refused, as Windows refuses a handle that is not
    /// one. The procedure (-24) is the caller's (user32's A/W handling).
    /// `image`: the value is a cursor or icon object (D369: the cursor and
    /// icon indices take only those).
    pub fn set_class_long(
        &mut self,
        hwnd: u64,
        pid: u32,
        index: i32,
        value: u64,
        width: usize,
        image: bool,
    ) -> Result<u64> {
        let w = self.get(hwnd)?;
        if w.owner.pid != pid {
            return Err(ACCESS);
        }
        let atom = w.class;
        // Pointer-sized indices take SetClassLongPtr (run r1 cl-setw-*).
        if width == 4 && matches!(index, -8 | -10 | -12 | -14 | -16 | -24 | -34) {
            return Err(INVALID_INDEX);
        }
        let old = self.class_long(hwnd, index, width)?;
        let slot = self.class_slot(atom).ok_or(1411u32)?;
        let s = self.classes.get_mut(slot).ok_or(1411u32)?;
        let c = s.value.as_mut().ok_or(1411u32)?;
        match index {
            -8 => c.menu = value,
            -10 => c.brush = value,
            -12 if value != 0 && !image => return Err(1402),
            -12 => c.cursor = value,
            -14 | -34 if value != 0 && !image => return Err(1414),
            -14 => c.icon = value,
            -34 => c.small_icon = value,
            -16 => c.instance = value,
            // Windows made later get the new size (run r1 cl-wndextra-*).
            -18 if value as u32 > 4096 => return Err(87),
            -18 => c.window_extra = value as u32 as usize,
            -24 => c.proc = value,
            -26 => c.style = value as u32,
            // The class extra size and the atom stay (ERROR_INVALID_PARAMETER).
            -20 | -32 => return Err(87),
            n if n >= 0 => put_extra(&mut c.class_extra, n as usize, value, width)?,
            _ => return Err(INVALID_INDEX),
        }
        Ok(old)
    }

    /// A class's procedure and character set (`GCLP_WNDPROC`, D332): set by
    /// SetClassLongPtrW/A to `proc`; the old ones.
    pub fn set_class_proc(&mut self, hwnd: u64, pid: u32, proc: u64, unicode: bool) -> Result<(u64, bool)> {
        let w = self.get(hwnd)?;
        if w.owner.pid != pid {
            return Err(ACCESS);
        }
        let atom = w.class;
        let slot = self.class_slot(atom).ok_or(1411u32)?;
        let s = self.classes.get_mut(slot).ok_or(1411u32)?;
        let c = s.value.as_mut().ok_or(1411u32)?;
        let old = (c.proc, c.unicode);
        c.proc = proc;
        c.unicode = unicode;
        Ok(old)
    }

    /// EnableWindow's style change (D344): WS_DISABLED cleared (`enable`)
    /// or set; whether the window was disabled before.
    pub fn enable(&mut self, hwnd: u64, enable: bool) -> Result<bool> {
        let w = self.get_mut(hwnd)?;
        let was = w.style & WS_DISABLED != 0;
        if enable {
            w.style &= !WS_DISABLED;
        } else {
            w.style |= WS_DISABLED;
        }
        Ok(was)
    }

    pub fn set_long(&mut self, hwnd: u64, ctx: CallCtx, index: i32, value: u64, width: usize) -> Result<u64> {
        let old = self.long(hwnd, index, width)?;
        let w = self.owned(hwnd, ctx)?;
        match index {
            -4 => w.proc = value,
            -6 => w.instance = value,
            -12 => w.menu = value,
            -16 => w.style = value as u32,
            -20 => {
                // Clearing WS_EX_LAYERED drops the layered attributes: the
                // next layering needs SetLayeredWindowAttributes again (D443).
                if value as u32 & WS_EX_LAYERED == 0 {
                    w.layered = None;
                    w.surface = None;
                }
                w.ex_style = value as u32
            }
            -21 => w.user_data = value,
            n if n >= 0 => put_extra(&mut w.extra, n as usize, value, width)?,
            _ => return Err(INVALID_INDEX),
        }
        Ok(old)
    }
}
/// `WS_EX_TOPMOST`, `WS_CHILD`, `WS_POPUP`, `WS_EX_NOACTIVATE`.
pub const WS_EX_TOPMOST: u32 = 0x8;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_POPUP: u32 = 0x8000_0000;

/// GetWindow's commands (D366).
pub mod gw {
    pub const HWNDFIRST: u32 = 0;
    pub const HWNDLAST: u32 = 1;
    pub const HWNDNEXT: u32 = 2;
    pub const HWNDPREV: u32 = 3;
    pub const OWNER: u32 = 4;
    pub const CHILD: u32 = 5;
    pub const ENABLEDPOPUP: u32 = 6;
}

/// `ERROR_INVALID_GW_COMMAND`.
pub const INVALID_GW_COMMAND: u32 = 1443;

/// M9 Task 26 (D366): the window tree and the top-level z-order.
impl Windows {
    /// Where a band of the top-level z-order starts: the topmost band at
    /// the top, the others below the last topmost window.
    fn band_start(&self, topmost: bool) -> usize {
        if topmost {
            return 0;
        }
        self.top.iter().take_while(|h| self.get(**h).is_ok_and(|w| w.ex_style & WS_EX_TOPMOST != 0)).count()
    }

    /// The top-level windows in z-order, topmost first.
    pub fn zorder(&self) -> &[u64] {
        &self.top
    }

    /// A window that lives (not being destroyed).
    fn alive(&self, hwnd: u64) -> bool {
        self.get(hwnd).is_ok_and(|w| w.phase != Phase::Destroying)
    }

    /// The windows `hwnd` owns directly, in z-order.
    pub fn owned_by(&self, hwnd: u64) -> Vec<u64> {
        self.top.iter().copied().filter(|h| self.get(*h).is_ok_and(|w| w.owner_window == hwnd)).collect()
    }

    /// Bring top-level window `hwnd` to the top of its band, the windows it
    /// owns (and theirs) staying above it in their order (D366, run r3
    /// own-owner-to-top-trace). True if the order changed.
    pub fn bring_to_top(&mut self, hwnd: u64) -> bool {
        let order = self.order_with_top(hwnd);
        let changed = order != self.top;
        self.top = order;
        changed
    }

    /// SetWindowPos's z-order move of `hwnd`: of a child among its siblings
    /// (D1314), of a top-level window (D366):
    /// HWND_TOP (0), HWND_TOPMOST and HWND_NOTOPMOST (the band its
    /// WS_EX_TOPMOST now names) to the top of its band, HWND_BOTTOM (1) to
    /// the bottom, a window to just below that window. True if the order
    /// changed.
    pub fn place(&mut self, hwnd: u64, after: u64) -> bool {
        if let Some((parent, from, to)) = self.child_move(hwnd, after) {
            let Ok(p) = self.get_mut(parent) else { return false };
            if from < to {
                p.children[from..=to].rotate_left(1);
            } else if to < from {
                p.children[to..=from].rotate_right(1);
            }
            return from != to;
        }
        let order = self.order_with(hwnd, after);
        let changed = order != self.top;
        self.top = order;
        changed
    }

    /// Would [`Windows::place`] change the order?
    pub fn would_place(&self, hwnd: u64, after: u64) -> bool {
        match self.child_move(hwnd, after) {
            Some((_, from, to)) => from != to,
            None => self.order_with(hwnd, after) != self.top,
        }
    }

    /// Child `hwnd`'s parent, its place among that one's children and the place
    /// [`Windows::place`] gives it; `None` for a top-level window. A window that
    /// is no sibling places nothing.
    fn child_move(&self, hwnd: u64, after: u64) -> Option<(u64, usize, usize)> {
        let parent = self.get(hwnd).ok()?.parent;
        let children = &self.get(parent).ok()?.children;
        let place = |h: u64| children.iter().position(|c| *c == h);
        let Some(from) = place(hwnd) else { return Some((parent, 0, 0)) };
        let to = match after {
            0 | 0xFFFF_FFFF_FFFF_FFFF | 0xFFFF_FFFF_FFFF_FFFE => 0,
            1 => children.len() - 1,
            a if a == hwnd => from,
            // Just below it, which is a place higher once `hwnd` has left.
            a => place(a).map_or(from, |i| if i < from { i + 1 } else { i }),
        };
        Some((parent, from, to))
    }

    /// The place of child `hwnd` among its siblings, 0 the top.
    pub fn child_place(&self, hwnd: u64) -> Option<usize> {
        let parent = self.get(hwnd).ok()?.parent;
        self.get(parent).ok()?.children.iter().position(|h| *h == hwnd)
    }

    fn order_with(&self, hwnd: u64, after: u64) -> Vec<u64> {
        if !self.top.contains(&hwnd) {
            return self.top.clone();
        }
        match after {
            0 | 0xFFFF_FFFF_FFFF_FFFF | 0xFFFF_FFFF_FFFF_FFFE => self.order_with_top(hwnd),
            1 => {
                let mut v: Vec<u64> = self.top.iter().copied().filter(|h| *h != hwnd).collect();
                v.push(hwnd);
                v
            }
            a if a != hwnd && self.top.contains(&a) => {
                let mut v: Vec<u64> = self.top.iter().copied().filter(|h| *h != hwnd).collect();
                let i = v.iter().position(|h| *h == a).map_or(v.len(), |i| i + 1);
                v.insert(i, hwnd);
                v
            }
            _ => self.top.clone(),
        }
    }

    fn order_with_top(&self, hwnd: u64) -> Vec<u64> {
        if !self.top.contains(&hwnd) {
            return self.top.clone();
        }
        let before = self.top.clone();
        let mut group = vec![hwnd];
        let mut i = 0;
        while i < group.len() {
            let owner = group[i];
            for h in self.owned_by(owner) {
                if !group.contains(&h) {
                    group.push(h);
                }
            }
            i += 1;
        }
        let moving: Vec<u64> = before.iter().copied().filter(|h| group.contains(h)).collect();
        let mut order: Vec<u64> = before.iter().copied().filter(|h| !group.contains(h)).collect();
        let topmost = self.get(hwnd).is_ok_and(|w| w.ex_style & WS_EX_TOPMOST != 0);
        let at = if topmost {
            0
        } else {
            order.iter().take_while(|h| self.get(**h).is_ok_and(|w| w.ex_style & WS_EX_TOPMOST != 0)).count()
        };
        // The owned windows keep their order above `hwnd`.
        let mut ordered: Vec<u64> = moving.iter().copied().filter(|h| *h != hwnd).collect();
        ordered.push(hwnd);
        for (k, h) in ordered.into_iter().enumerate() {
            order.insert(at + k, h);
        }
        order
    }

    /// The top-level ancestor (`GA_ROOT`): the window itself for a
    /// top-level window.
    pub fn root(&self, hwnd: u64) -> Result<u64> {
        let mut h = hwnd;
        for _ in 0..1024 {
            let w = self.get(h)?;
            if w.parent == 0 {
                return Ok(h);
            }
            h = w.parent;
        }
        Ok(h)
    }

    /// GetParent (D366, run r3 own-rel-*): the parent of a child, the
    /// owner of a WS_POPUP window, else 0.
    pub fn parent_of(&self, hwnd: u64) -> Result<u64> {
        let w = self.get(hwnd)?;
        Ok(if w.style & WS_CHILD != 0 && w.parent != 0 {
            w.parent
        } else if w.style & WS_POPUP != 0 {
            w.owner_window
        } else {
            0
        })
    }

    /// GetAncestor's GA_ROOTOWNER: from the root, GetParent while it
    /// answers (run r3: an owned overlapped window is its own root owner).
    pub fn root_owner(&self, hwnd: u64) -> Result<u64> {
        let mut h = self.root(hwnd)?;
        for _ in 0..1024 {
            match self.parent_of(h)? {
                0 => return Ok(h),
                p => h = self.root(p)?,
            }
        }
        Ok(h)
    }

    /// The siblings of `hwnd` in z-order, itself included.
    pub fn siblings(&self, hwnd: u64) -> Result<Vec<u64>> {
        let w = self.get(hwnd)?;
        Ok(if w.parent == 0 { self.top.clone() } else { self.get(w.parent)?.children.clone() })
    }

    /// GetWindow (D366, run r3 own-*).
    pub fn get_window(&self, hwnd: u64, cmd: u32) -> Result<u64> {
        if cmd > gw::ENABLEDPOPUP {
            self.get(hwnd)?;
            return Err(INVALID_GW_COMMAND);
        }
        let w = self.get(hwnd)?;
        let sib = || self.siblings(hwnd);
        Ok(match cmd {
            gw::HWNDFIRST => sib()?.first().copied().unwrap_or(0),
            gw::HWNDLAST => sib()?.last().copied().unwrap_or(0),
            gw::HWNDNEXT | gw::HWNDPREV => {
                let s = sib()?;
                let i = s.iter().position(|h| *h == hwnd).unwrap_or(0);
                if cmd == gw::HWNDNEXT {
                    s.get(i + 1).copied().unwrap_or(0)
                } else if i > 0 {
                    s[i - 1]
                } else {
                    0
                }
            }
            gw::OWNER => {
                if w.parent == 0 {
                    w.owner_window
                } else {
                    0
                }
            }
            gw::CHILD => w.children.first().copied().unwrap_or(0),
            _ => self
                .owned_by(hwnd)
                .into_iter()
                .find(|h| self.get(*h).is_ok_and(|o| o.visible && o.style & WS_DISABLED == 0))
                .unwrap_or(0),
        })
    }

    /// The top-level windows of thread `tid` in z-order (EnumThreadWindows).
    pub fn thread_top_level(&self, tid: u32) -> Vec<u64> {
        self.top.iter().copied().filter(|h| self.get(*h).is_ok_and(|w| w.owner.tid == tid)).collect()
    }

    /// The live top-level windows of `pid` in z-order (EnumWindows).
    pub fn top_level(&self) -> Vec<u64> {
        self.top.iter().copied().filter(|h| self.alive(*h)).collect()
    }

    /// IsChild: `hwnd` descends from `parent` through WS_CHILD links.
    pub fn is_child(&self, parent: u64, hwnd: u64) -> bool {
        let mut h = hwnd;
        for _ in 0..1024 {
            let Ok(w) = self.get(h) else { return false };
            if w.style & WS_CHILD == 0 || w.parent == 0 {
                return false;
            }
            if w.parent == parent {
                return true;
            }
            h = w.parent;
        }
        false
    }

    /// IsWindowVisible: WS_VISIBLE on the window and every ancestor.
    pub fn visible_tree(&self, hwnd: u64) -> Result<bool> {
        let mut h = hwnd;
        for _ in 0..1024 {
            let w = self.get(h)?;
            if w.style & WS_VISIBLE == 0 {
                return Ok(false);
            }
            if w.parent == 0 {
                return Ok(true);
            }
            h = w.parent;
        }
        Ok(true)
    }

    /// GetLastActivePopup: the owned window activated last, if it is still
    /// a visible window owned by `hwnd`'s root owner, else the window.
    pub fn last_active_popup(&self, hwnd: u64) -> Result<u64> {
        let owner = self.root(hwnd)?;
        let p = self.get(owner)?.last_popup;
        Ok(if p != 0 && self.get(p).is_ok_and(|w| w.visible && w.owner_window == owner) { p } else { owner })
    }

    /// Set the owner of a new top-level window (D366): an owner that is a
    /// child is replaced by its root.
    pub fn set_owner(&mut self, hwnd: u64, owner: u64) -> Result<()> {
        let owner = if owner == 0 { 0 } else { self.root(owner)? };
        self.get_mut(hwnd)?.owner_window = owner;
        // A new owned window goes just above its owner, below the windows
        // it owned before (run r3 own-top-zorder: created P then P2, P P2 A).
        if owner != 0 && self.top.contains(&hwnd) && self.top.contains(&owner) {
            self.top.retain(|h| *h != hwnd);
            let at = self.top.iter().position(|h| *h == owner).unwrap_or(0);
            self.top.insert(at, hwnd);
        }
        Ok(())
    }
}

/// `WS_CLIPSIBLINGS`, `WS_CLIPCHILDREN`.
pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;

/// Where a window's DCs draw (D366): the top-level frame, the client's
/// origin in it, and the area a DC may touch in client coordinates (`None`:
/// the whole frame from the origin on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub root: u64,
    pub origin: (i32, i32),
    pub vis: Option<Region>,
}

/// What a DC of a window leaves out (GetDCEx's DCX_* choices, D443):
/// `window` is a window DC, `children` and `siblings` clip them, `parent`
/// draws in the parent's visible region (DCX_PARENTCLIP).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clip {
    pub window: bool,
    pub children: bool,
    pub siblings: bool,
    pub parent: bool,
}

impl Clip {
    /// The clipping a window's styles give its DCs (GetDC, GetWindowDC,
    /// BeginPaint): WS_CLIPCHILDREN and WS_CLIPSIBLINGS.
    pub fn of_style(style: u32, window: bool) -> Clip {
        Clip { window, children: style & WS_CLIPCHILDREN != 0, siblings: style & WS_CLIPSIBLINGS != 0, parent: false }
    }
}

fn grect(r: display::Rect) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

/// M9 Task 26 (D366): child windows.
impl Windows {
    /// Make `hwnd` a child of `parent`, at the bottom of its siblings (run
    /// r3 own-children-zorder: created C1 then C2, C1 is first).
    pub fn link_child(&mut self, parent: u64, hwnd: u64) -> Result<()> {
        self.get(parent)?;
        self.top.retain(|h| *h != hwnd);
        let old = self.get(hwnd)?.parent;
        if old != 0
            && let Ok(p) = self.get_mut(old)
        {
            p.children.retain(|h| *h != hwnd);
        }
        self.get_mut(hwnd)?.parent = parent;
        self.get_mut(parent)?.children.push(hwnd);
        self.publish(hwnd);
        Ok(())
    }

    /// `hwnd` becomes a top-level window (SetParent to the desktop): the top
    /// of its band.
    pub fn unlink_child(&mut self, hwnd: u64) -> Result<()> {
        let old = self.get(hwnd)?.parent;
        if old != 0
            && let Ok(p) = self.get_mut(old)
        {
            p.children.retain(|h| *h != hwnd);
        }
        self.get_mut(hwnd)?.parent = 0;
        self.publish(hwnd);
        if !self.top.contains(&hwnd) {
            let topmost = self.get(hwnd)?.ex_style & WS_EX_TOPMOST != 0;
            let at = self.band_start(topmost);
            self.top.insert(at, hwnd);
        }
        Ok(())
    }

    /// The window and its descendants in pre-order (WM_DESTROY's order,
    /// D366); post-order is its reverse for WM_NCDESTROY.
    pub fn subtree(&self, hwnd: u64) -> Vec<u64> {
        let mut pre = Vec::new();
        self.pre_order(hwnd, &mut pre);
        pre
    }

    fn pre_order(&self, hwnd: u64, out: &mut Vec<u64>) {
        out.push(hwnd);
        if let Ok(w) = self.get(hwnd) {
            for &k in &w.children.clone() {
                if out.len() < 65536 {
                    self.pre_order(k, out);
                }
            }
        }
    }

    /// The client's top-left of `hwnd` in its top-level window's frame
    /// (the native rectangle: the client, below the menu bar's band,
    /// D366), and that top-level window.
    pub fn client_in_root(&self, hwnd: u64) -> Result<(u64, i32, i32)> {
        let w = self.get(hwnd)?;
        if w.parent == 0 {
            let (ix, iy) = w.geo.native_inset();
            return Ok((hwnd, ix, iy));
        }
        let (root, px, py) = self.client_in_root(w.parent)?;
        Ok((root, px + w.geo.rect.left + w.geo.client.left, py + w.geo.rect.top + w.geo.client.top))
    }

    /// The window rectangle of `hwnd` in its top-level window's frame.
    pub fn rect_in_root(&self, hwnd: u64) -> Result<(u64, display::Rect)> {
        let w = self.get(hwnd)?;
        if w.parent == 0 {
            let c = w.geo.client;
            let r = w.geo.rect;
            let (ix, iy) = w.geo.native_inset();
            return Ok((hwnd, r.offset(-r.left - c.left + ix, -r.top - c.top + iy)));
        }
        let (root, px, py) = self.client_in_root(w.parent)?;
        Ok((root, w.geo.rect.offset(px, py)))
    }

    /// The screen rectangle of `hwnd` in its top-level window's view: a
    /// child's is its parent's client origin plus its own rectangle.
    pub fn screen_rect(&self, hwnd: u64) -> Result<display::Rect> {
        let w = self.get(hwnd)?;
        if w.parent == 0 {
            return Ok(w.geo.rect);
        }
        let p = self.screen_client(w.parent)?;
        Ok(w.geo.rect.offset(p.left, p.top))
    }

    /// The screen rectangle of `hwnd`'s client in its top-level window's view.
    pub fn screen_client(&self, hwnd: u64) -> Result<display::Rect> {
        let r = self.screen_rect(hwnd)?;
        Ok(self.get(hwnd)?.geo.client.offset(r.left, r.top))
    }

    /// Where `hwnd`'s client DCs draw (D366): its visible region is its
    /// client within every ancestor's client, less the visible siblings
    /// above it (and above each ancestor) that WS_CLIPSIBLINGS names, less
    /// its visible children under WS_CLIPCHILDREN.
    pub fn dc_place(&self, hwnd: u64) -> Result<Place> {
        let w = self.get(hwnd)?;
        let clip = Clip::of_style(w.style, false);
        if w.parent == 0
            && !(clip.children && w.children.iter().any(|k| self.shown(*k)))
            && w.geo.native_inset() == (0, 0)
            && !w.geo.own_frame
            && w.region.is_none()
        {
            let (root, ox, oy) = self.client_in_root(hwnd)?;
            return Ok(Place { root, origin: (ox, oy), vis: None });
        }
        self.place_ex(hwnd, clip)
    }

    /// Where a child's window DC (GetWindowDC) draws (D395): its whole
    /// window rectangle, within its ancestors' clients, less the siblings
    /// and children a DC of it leaves out; the origin is the window's
    /// top-left.
    pub fn window_dc_place(&self, hwnd: u64) -> Result<Place> {
        let w = self.get(hwnd)?;
        self.place_ex(hwnd, Clip::of_style(w.style, true))
    }

    /// Where a DC of `hwnd` draws under GetDCEx's clipping choices (M9
    /// Task 46, D443): its client (or with `clip.window` its window
    /// rectangle) within its ancestors' clients and window regions and its
    /// own region, less the siblings above it (`clip.siblings`) and its
    /// children (`clip.children`) where they show; with `clip.parent` the
    /// parent's visible region instead of its own rectangle. The origin is
    /// the client's (or the window's) top-left. Siblings and children cover
    /// what their window regions hold, and a layered window that shows
    /// nothing covers nothing and draws nothing (D443).
    pub fn place_ex(&self, hwnd: u64, clip: Clip) -> Result<Place> {
        let w = self.get(hwnd)?;
        let (root, r) = self.rect_in_root(hwnd)?;
        let (_, cx, cy) = self.client_in_root(hwnd)?;
        let origin = if clip.window { (r.left, r.top) } else { (cx, cy) };
        let parent_clip = clip.parent && w.parent != 0;
        let vis = if parent_clip {
            // The parent's visible region (its client within its own
            // ancestors), its own WS_CLIPCHILDREN ignored (Learn, GetDCEx).
            let p = self.get(w.parent)?;
            let (_, px, py) = self.client_in_root(w.parent)?;
            let pc = p.geo.client;
            let pvis = Region::from_rect(Rect::new(px, py, px + pc.width(), py + pc.height()));
            let pclip = Clip { siblings: p.style & WS_CLIPSIBLINGS != 0, ..Clip::default() };
            self.clipped(w.parent, pvis, pclip, true)?
        } else if clip.window {
            Region::from_rect(grect(r))
        } else {
            let size = w.geo.client;
            Region::from_rect(Rect::new(cx, cy, cx + size.width(), cy + size.height()))
        };
        // A child shows only within its top-level window's client: what its
        // visible region is made on.
        let vis = if w.parent != 0 {
            let (_, x, y) = self.client_in_root(root)?;
            let c = self.get(root)?.geo.client;
            vis.intersect_rect(Rect::new(x, y, x + c.width(), y + c.height()))
        } else {
            vis
        };
        let vis = if parent_clip {
            // Its siblings and children still go when the flags ask.
            self.clipped_own(hwnd, vis, clip)?
        } else {
            self.clipped(hwnd, vis, clip, true)?
        };
        Ok(Place { root, origin, vis: Some(vis.offset(-origin.0, -origin.1)) })
    }

    /// The part of the root frame window `hwnd` covers for the windows
    /// beneath it: its window rectangle within its window region; nothing
    /// for a layered window that shows nothing (D443).
    fn covered(&self, hwnd: u64) -> Result<Region> {
        let w = self.get(hwnd)?;
        if w.layered_hidden() {
            return Ok(Region::new());
        }
        let (_, r) = self.rect_in_root(hwnd)?;
        Ok(match &w.region {
            Some((rgn, _)) => rgn.offset(r.left, r.top).intersect_rect(grect(r)),
            None => Region::from_rect(grect(r)),
        })
    }

    /// `vis` (root client coordinates) within every ancestor's client and
    /// window region, less the visible siblings above that WS_CLIPSIBLINGS
    /// names (`clip.siblings` for `hwnd` itself), less the visible children
    /// under `clip.children`; with `own`, within `hwnd`'s own window
    /// region, and nothing for a layered child that shows nothing (D443).
    /// As for drawing (D1310), it may have as many rectangles as its bounds
    /// have pixels; only for a window larger than any surface can it be
    /// ERROR_NOT_ENOUGH_MEMORY.
    fn clipped(&self, hwnd: u64, vis: Region, clip: Clip, own: bool) -> Result<Region> {
        let w = self.get(hwnd)?;
        let area = vis.bounds();
        let mut vis = vis;
        if own {
            if w.parent != 0 && w.layered_hidden() {
                return Ok(Region::new());
            }
            if let Some((rgn, _)) = &w.region {
                let (_, r) = self.rect_in_root(hwnd)?;
                vis = vis.intersect_on(&rgn.offset(r.left, r.top), &area)?;
            }
        }
        let mut node = hwnd;
        for _ in 0..1024 {
            let n = self.get(node)?;
            if n.parent == 0 {
                break;
            }
            let p = self.get(n.parent)?;
            let (_, px, py) = self.client_in_root(n.parent)?;
            let pc = p.geo.client;
            vis = vis.intersect_rect(Rect::new(px, py, px + pc.width(), py + pc.height()));
            if let Some((rgn, _)) = &p.region {
                let (_, r) = self.rect_in_root(n.parent)?;
                vis = vis.intersect_on(&rgn.offset(r.left, r.top), &area)?;
            }
            if p.parent != 0 && p.layered_hidden() {
                return Ok(Region::new());
            }
            let siblings = if node == hwnd { clip.siblings } else { n.style & WS_CLIPSIBLINGS != 0 };
            if siblings {
                for &sib in p.children.iter().take_while(|k| **k != node) {
                    if self.shown(sib) {
                        vis = vis.subtract_on(&self.covered(sib)?, &area)?;
                    }
                }
            }
            node = n.parent;
        }
        if clip.children { self.without_children(hwnd, vis, &area) } else { Ok(vis) }
    }

    /// `vis` less the visible children of `hwnd`, which show in its client area
    /// only: one under a scroll bar leaves the bar (D1314).
    fn without_children(&self, hwnd: u64, vis: Region, area: &Rect) -> Result<Region> {
        let w = self.get(hwnd)?;
        let (_, x, y) = self.client_in_root(hwnd)?;
        let client = Rect::new(x, y, x + w.geo.client.width(), y + w.geo.client.height());
        let mut vis = vis;
        for &k in &w.children {
            if self.shown(k) {
                vis = vis.subtract_on(&self.covered(k)?.intersect_rect(client), area)?;
            }
        }
        Ok(vis)
    }

    /// `vis` less `hwnd`'s siblings above it and its children as `clip`
    /// asks (DCX_PARENTCLIP's area, already the parent's visible region).
    fn clipped_own(&self, hwnd: u64, vis: Region, clip: Clip) -> Result<Region> {
        let w = self.get(hwnd)?;
        let area = vis.bounds();
        let mut vis = vis;
        if w.layered_hidden() {
            return Ok(Region::new());
        }
        if clip.siblings && w.parent != 0 {
            for &sib in self.get(w.parent)?.children.iter().take_while(|k| **k != hwnd) {
                if self.shown(sib) {
                    vis = vis.subtract_on(&self.covered(sib)?, &area)?;
                }
            }
        }
        if clip.children { self.without_children(hwnd, vis, &area) } else { Ok(vis) }
    }

    /// Whether window `hwnd` takes the mouse at screen point (x, y) of its
    /// view (D443): see [`Self::takes_point`].
    pub fn hit_shape(&self, hwnd: u64, x: i32, y: i32, keyed: &dyn Fn(u64, i32, i32, u32) -> bool) -> Result<bool> {
        let r = self.screen_rect(hwnd)?;
        self.takes_point(hwnd, x - r.left, y - r.top, keyed)
    }

    /// Whether window `hwnd` takes the mouse at (x, y) of its window
    /// rectangle (D443): inside the rectangle and its window region, not a
    /// layered window the mouse passes through, and not a colour-keyed
    /// pixel (`keyed` answers whether the pixel at (x, y) of top-level
    /// frame `root` is colour key `key`). Learn, "Layered Windows": the
    /// colour-keyed and alpha-0 areas "let the mouse messages through".
    pub fn takes_point(&self, hwnd: u64, x: i32, y: i32, keyed: &dyn Fn(u64, i32, i32, u32) -> bool) -> Result<bool> {
        let w = self.get(hwnd)?;
        if x < 0 || y < 0 || x >= w.geo.rect.width() || y >= w.geo.rect.height() {
            return Ok(false);
        }
        if !w.in_region(x, y) || w.mouse_through() {
            return Ok(false);
        }
        if let Some(l) = w.layered.filter(|l| l.flags & LWA_COLORKEY != 0 && w.ex_style & WS_EX_LAYERED != 0) {
            let c = w.geo.client;
            let (root, ox, oy) = self.client_in_root(hwnd)?;
            let (cx, cy) = (x - c.left, y - c.top);
            if cx >= 0 && cy >= 0 && cx < c.width() && cy < c.height() && keyed(root, ox + cx, oy + cy, l.key) {
                return Ok(false);
            }
        }
        // UpdateLayeredWindow's transparent pixels let the mouse through
        // (Learn, "Layered Windows").
        let picture = w.surface.as_ref().filter(|_| w.ex_style & WS_EX_LAYERED != 0);
        Ok(picture.is_none_or(|s| s.alpha_at(x, y) != 0))
    }

    /// The part of its parent's client that child `hwnd` covers (D443),
    /// in the parent's client coordinates.
    pub fn covered_in_parent(&self, hwnd: u64) -> Option<(u64, Region)> {
        let w = self.get(hwnd).ok()?;
        if w.parent == 0 || !self.shown(hwnd) {
            return None;
        }
        let (_, px, py) = self.client_in_root(w.parent).ok()?;
        Some((w.parent, self.covered(hwnd).ok()?.offset(-px, -py)))
    }

    fn shown(&self, hwnd: u64) -> bool {
        self.get(hwnd).is_ok_and(|w| w.visible && w.phase != Phase::Destroying)
    }

    /// The area of child `hwnd`'s window rectangle in its parent's client
    /// coordinates (what showing, hiding or moving it covers or uncovers).
    pub fn area_in_parent(&self, hwnd: u64) -> Option<(u64, Rect)> {
        let w = self.get(hwnd).ok()?;
        (w.parent != 0).then(|| (w.parent, grect(w.geo.rect)))
    }

    /// The visible children of `hwnd` with `area` (client coordinates of
    /// `hwnd`) in each child's client coordinates, for an invalidation that
    /// includes children (D366: RDW_ALLCHILDREN, or no WS_CLIPCHILDREN).
    pub fn children_areas(&self, hwnd: u64, area: Option<&Region>) -> Vec<(u64, Region)> {
        let Ok(w) = self.get(hwnd) else { return Vec::new() };
        let mut out = Vec::new();
        for &k in &w.children {
            let Ok(c) = self.get(k) else { continue };
            if !c.visible {
                continue;
            }
            let (dx, dy) = (c.geo.rect.left + c.geo.client.left, c.geo.rect.top + c.geo.client.top);
            let mine = Rect::new(0, 0, c.geo.client.width(), c.geo.client.height());
            let a = match area {
                Some(r) => r.offset(-dx, -dy).intersect_rect(mine),
                None => Region::from_rect(mine),
            };
            if !a.is_empty() {
                out.push((k, a));
            }
        }
        out
    }
}

/// `ERROR_FILE_NOT_FOUND`, `ERROR_INVALID_NAME`.
pub const FILE_NOT_FOUND: u32 = 2;
pub const INVALID_NAME: u32 = 123;

/// A property's name: a string or an atom (`MAKEINTATOM`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropName {
    Atom(u16),
    Text(Vec<u16>),
}

/// M9 Task 26 (D366): the atom table and window properties. The table is
/// the process's global atom table (D378, D862).
impl Windows {
    /// The atom of string `t`, if it is one (case-insensitive; `#n` is the
    /// integer atom n, D862).
    pub fn find_atom(&self, t: &[u16]) -> Option<u16> {
        self.atoms.find(crate::atoms::Arg::Text(t)).ok()
    }

    /// The atom of string `t`, added when new and never removed (D378); at
    /// most 255 characters.
    pub fn add_atom(&mut self, t: &[u16]) -> Result<u16> {
        self.atoms.add_pinned(crate::atoms::Arg::Text(t))
    }

    /// The name of string atom `a`.
    pub fn atom_name(&self, a: u16) -> Option<&[u16]> {
        self.atoms.name(a)
    }

    /// The property list of `hwnd` (`desktop` names the desktop window).
    fn props_mut(&mut self, hwnd: u64, desktop: u64) -> Result<&mut Vec<(u16, u64)>> {
        if hwnd == desktop {
            return Ok(&mut self.desktop_props);
        }
        let w = self.get_mut(hwnd)?;
        Ok(&mut w.props)
    }

    /// The properties of `hwnd`, newest first.
    pub fn props(&self, hwnd: u64, desktop: u64) -> Result<Vec<(u16, u64)>> {
        if hwnd == desktop {
            return Ok(self.desktop_props.clone());
        }
        Ok(self.get(hwnd)?.props.clone())
    }

    /// The atom a name has for GetProp and RemoveProp: `Ok(None)` when the
    /// string is no atom (run r3 prop-get-missing: ERROR_FILE_NOT_FOUND,
    /// the caller's choice to report).
    fn lookup(&self, name: &PropName) -> Result<Option<u16>> {
        match name {
            PropName::Atom(a) => Ok(Some(*a)),
            PropName::Text(t) if t.is_empty() => Err(INVALID_NAME),
            PropName::Text(t) => Ok(self.find_atom(t)),
        }
    }

    /// GetProp (D366, run r3 prop-*): the value, 0 when the window has no
    /// such property; a string that is no atom is ERROR_FILE_NOT_FOUND.
    pub fn get_prop(&self, hwnd: u64, desktop: u64, name: &PropName) -> Result<u64> {
        let list = self.props(hwnd, desktop)?;
        let Some(a) = self.lookup(name)? else { return Err(FILE_NOT_FOUND) };
        Ok(list.iter().find(|(x, _)| *x == a).map_or(0, |(_, v)| *v))
    }

    /// SetProp: the value replaces an earlier one; 0 is a value.
    pub fn set_prop(&mut self, hwnd: u64, desktop: u64, name: &PropName, value: u64) -> Result<()> {
        if hwnd != desktop {
            self.get(hwnd)?;
        }
        let a = match name {
            PropName::Atom(0) => return Err(87),
            PropName::Atom(a) => *a,
            PropName::Text(t) if t.is_empty() => return Err(INVALID_NAME),
            PropName::Text(t) => self.add_atom(t)?,
        };
        let list = self.props_mut(hwnd, desktop)?;
        match list.iter_mut().find(|(x, _)| *x == a) {
            Some(e) => e.1 = value,
            None => list.insert(0, (a, value)),
        }
        Ok(())
    }

    /// RemoveProp: the value removed, 0 when there was none. The name's
    /// atom stays (run r3 prop-get-after-remove: no error after).
    pub fn remove_prop(&mut self, hwnd: u64, desktop: u64, name: &PropName) -> Result<u64> {
        if hwnd != desktop {
            self.get(hwnd)?;
        }
        let Some(a) = self.lookup(name)? else { return Err(FILE_NOT_FOUND) };
        let list = self.props_mut(hwnd, desktop)?;
        Ok(match list.iter().position(|(x, _)| *x == a) {
            Some(i) => list.remove(i).1,
            None => 0,
        })
    }
}

fn extra(b: &[u8], n: usize, width: usize) -> Result<u64> {
    let s = b.get(n..n.checked_add(width).ok_or(INVALID_INDEX)?).ok_or(INVALID_INDEX)?;
    let mut out = [0; 8];
    out[..width].copy_from_slice(s);
    Ok(u64::from_le_bytes(out))
}
fn put_extra(b: &mut [u8], n: usize, value: u64, width: usize) -> Result<()> {
    let s = b.get_mut(n..n.checked_add(width).ok_or(INVALID_INDEX)?).ok_or(INVALID_INDEX)?;
    s.copy_from_slice(&value.to_le_bytes()[..width]);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use guest_mem::VecMemory;
    fn class() -> Class {
        Class {
            pid: 1,
            instance: 1,
            name: "test".into(),
            proc: 0x1000,
            style: 0,
            class_extra: vec![0; 8],
            window_extra: 8,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        }
    }
    const CTX: CallCtx = CallCtx { pid: 1, tid: 2 };
    /// GetClassInfo's instance 0 finds global and system classes, not a
    /// program's own, by name and by atom; CreateWindowEx's finds any (D1103).
    #[test]
    fn class_information_without_an_instance_is_not_a_programs_own() {
        let mem = VecMemory::new();
        mem.map(0x10000, 0x1000);
        for (at, name) in [(0x10000, "own"), (0x10100, "shared"), (0x10200, "edit"), (0x10300, "none")] {
            let bytes: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            mem.write(at, &bytes).unwrap();
        }
        let mut w = Windows::default();
        let own = w.register(Class { name: "Own".into(), ..class() }).unwrap();
        let shared = w.register(Class { name: "Shared".into(), style: CS_GLOBALCLASS, ..class() }).unwrap();
        let edit = w.register(Class { name: "Edit".into(), instance: 0, system: true, ..class() }).unwrap();
        for by_atom in [false, true] {
            let name = |at: u64, atom: u16| if by_atom { u64::from(atom) } else { at };
            for (instance, found) in [(0, Err(1411)), (1, Ok(own)), (2, Err(1411))] {
                assert_eq!(w.find_info(&mem, name(0x10000, own), instance, 1), found, "{instance}");
                assert_eq!(w.find_info(&mem, name(0x10100, shared), instance, 1), Ok(shared));
                assert_eq!(w.find_info(&mem, name(0x10200, edit), instance, 1), Ok(edit));
            }
            assert_eq!(w.find(&mem, name(0x10000, own), 0, 1), Ok(own));
            assert_eq!(w.find(&mem, name(0x10000, own), 2, 1), Err(1411));
        }
        assert_eq!(w.find_info(&mem, 0x10300, 1, 1), Err(1411));
        assert_eq!(w.find_info(&mem, 0, 1, 1), Err(1411));
    }
    /// A class registered with the handle another one's information gives has
    /// the procedure behind it, whose character set it takes; any other value
    /// is a procedure (D1103).
    #[test]
    fn a_class_registered_with_a_procedure_handle_has_its_procedure() {
        let mut w = Windows::default();
        let handle = w.proc_value(0x4000, true, false, true);
        assert_eq!(handle & !0xFFFF, HANDLE_BASE);
        let atom = w.register(Class { proc: handle, unicode: false, ..class() }).unwrap();
        let c = w.class(atom).unwrap();
        assert_eq!((c.proc, c.unicode), (0x4000, true));
        let plain = Class { proc: HANDLE_BASE | 0x77, unicode: false, name: "other".into(), ..class() };
        let atom = w.register(plain).unwrap();
        let c = w.class(atom).unwrap();
        assert_eq!((c.proc, c.unicode), (HANDLE_BASE | 0x77, false));
    }
    /// Hundreds of classes have an atom of their own (D1226); one that went is
    /// not found by its old atom, and its slot is used again without end.
    #[test]
    fn a_program_registers_hundreds_of_classes() {
        let mut s = Windows::default();
        let named = |n: usize| Class { name: format!("class {n}"), ..class() };
        let atoms: Vec<u16> = (0..1000).map(|n| s.register(named(n)).unwrap()).collect();
        for (n, &a) in atoms.iter().enumerate() {
            assert!(a >= 0xc000);
            assert_eq!(s.class(a).unwrap().name, format!("class {n}"));
        }
        let mut last = atoms[7];
        for _ in 0..1000 {
            s.unregister(last, 1).unwrap();
            assert_eq!(s.class(last).err(), Some(1411));
            let next = s.register(named(7)).unwrap();
            assert_ne!(next, last);
            last = next;
        }
        assert_eq!(s.register(named(8)), Err(1410));
        for n in 1000..MAX_CLASSES {
            s.register(named(n)).unwrap();
        }
        assert_eq!(s.register(named(MAX_CLASSES)), Err(8));
    }

    #[test]
    fn hwnds_are_32_bit_and_read_from_their_low_half() {
        assert_eq!(hwnd_of(0, 1), 0x0001_0001);
        assert_eq!(hwnd_of(0x2A, 0x7FFF), 0x7FFF_002B);
        assert_eq!(hwnd_parts(0x0001_0001), Some((0, 1)));
        // Upper bits are ignored: a sign-extended or garbage-topped copy is
        // the same window (D538).
        assert_eq!(hwnd_parts(0xFFFF_FFFF_0003_0005), Some((4, 3)));
        assert_eq!(hwnd_parts(0x4d57_0000_0003_0005), Some((4, 3)));
        assert_eq!(hwnd_parts(0x0003_0000), None, "slot bits 0: no window");
        assert_eq!(hwnd_parts(0), None);
    }

    #[test]
    fn two_processes_of_one_region_get_distinct_hwnds() {
        let region = std::sync::Arc::new(crate::family::Family::create(8, 16).unwrap());
        let mut a = Windows { region: Some(region.clone()), ..Windows::default() };
        let mut b = Windows { region: Some(region.clone()), ..Windows::default() };
        let ca = a.register(class()).unwrap();
        let cb = b.register(class()).unwrap();
        let ha = a.reserve(ca, CallCtx { pid: 1, tid: 2 }, 0, 0, 0, 10, 10).unwrap();
        let hb = b.reserve(cb, CallCtx { pid: 1, tid: 2 }, 0, 0, 0, 10, 10).unwrap();
        assert_ne!(ha, hb, "unique in the prefix");
        assert!(ha >> 32 == 0 && hb >> 32 == 0);
        assert!(a.get(ha).is_ok() && a.get(hb).is_err(), "each process's state holds only its own");
        assert_eq!(region.windows_in_use(), 2);
        a.release(ha).unwrap();
        assert_eq!(region.windows_in_use(), 1, "released in the table too");
    }

    #[test]
    fn no_window_gets_the_desktop_windows_hwnd() {
        let mut s = Windows::default();
        let c = s.register(class()).unwrap();
        for _ in 0..20 {
            let h = s.reserve(c, CTX, 0, 0, 0, 10, 10).unwrap();
            assert_ne!(h, 0x0001_0010, "the desktop window's value (D538)");
        }
    }

    #[test]
    fn another_processes_window_is_seen_through_the_region() {
        let region = std::sync::Arc::new(crate::family::Family::create(8, 16).unwrap());
        let i = region.reserve_member(40).unwrap();
        let other =
            std::sync::Arc::new(crate::family::Family::attach(region.fd().try_clone_to_owned().unwrap(), i).unwrap());
        region.release_reservation(i);
        let mut a = Windows { region: Some(region.clone()), ..Windows::default() };
        let b = Windows { region: Some(other), ..Windows::default() };
        let ca = a.register(class()).unwrap();
        let ha = a.reserve(ca, CTX, 0, 0, 0, 10, 10).unwrap();
        a.get_mut(ha).unwrap().text = "Launcher".encode_utf16().collect();
        a.publish(ha);
        assert!(a.foreign(ha).is_none(), "its own window is not foreign");
        let f = b.foreign(ha).expect("seen from the other process");
        assert_eq!(f.class, "test".encode_utf16().collect::<Vec<u16>>());
        assert_eq!(f.title, "Launcher".encode_utf16().collect::<Vec<u16>>());
        assert!(!f.visible, "not yet live");
        assert_eq!(b.foreign_top_level().len(), 1);
        a.release(ha).unwrap();
        assert!(b.foreign(ha).is_none());
    }

    /// D386: system classes (r3 ctl-classinfo-menu 32768).
    #[test]
    fn system_classes() {
        let mut s = Windows::default();
        let m = VecMemory::new();
        m.map(0x10000, 0x1000);
        let put = |at: u64, t: &str| {
            let b: Vec<u8> = t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            m.write(at, &b).unwrap();
        };
        put(0x10000, "#32768");
        put(0x10100, "Mine");
        let menu = Class { name: "#32768".into(), instance: 0, system: true, ..class() };
        assert_eq!(s.register(menu.clone()), Ok(32768));
        assert_eq!(s.register(menu), Err(1410));
        // Found by name or atom from any module; it keeps no instance.
        assert_eq!(s.find(&m, 0x10000, 0x40_0000, 1), Ok(32768));
        assert_eq!(s.find(&m, 32768, 0x40_0000, 1), Ok(32768));
        assert_eq!(s.class(32768).unwrap().instance, 0);
        assert_eq!(s.class(32769).map(|_| ()), Err(1411));
        // A program's class of the same name comes first; a system class
        // cannot be unregistered.
        let own = s.register(Class { name: "#32768".into(), ..class() }).unwrap();
        assert!(own >= 0xc000);
        assert_eq!(s.find(&m, 0x10000, 1, 1), Ok(own));
        assert_eq!(s.unregister(32768, 1), Err(ACCESS));
        // A window of it counts against it.
        let w = s.reserve(32768, CTX, 0x9480_0000, 0x189, 0, 10, 10).unwrap();
        assert_eq!(s.class(s.get(w).unwrap().class).unwrap().live, 1);
        s.release(w).unwrap();
        assert_eq!(s.class(32768).unwrap().live, 0);
        assert_eq!(s.find(&m, 0x10100, 1, 1), Err(1411));
    }

    /// D440: an application global class (CS_GLOBALCLASS) is found for any
    /// instance of its process, after the instance's own classes and before
    /// the system classes (Learn, "About Window Classes").
    #[test]
    fn application_global_classes() {
        let mut s = Windows::default();
        let m = VecMemory::new();
        m.map(0x10000, 0x1000);
        let b: Vec<u8> = "Tabs".encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        m.write(0x10000, &b).unwrap();
        let global = s.register(Class { name: "Tabs".into(), instance: 7, style: CS_GLOBALCLASS, ..class() }).unwrap();
        // Another module's instance finds it, by name and by atom.
        assert_eq!(s.find(&m, 0x10000, 0x40_0000, 1), Ok(global));
        assert_eq!(s.find(&m, u64::from(global), 0x40_0000, 1), Ok(global));
        // Another process does not.
        assert_eq!(s.find(&m, 0x10000, 0x40_0000, 2), Err(1411));
        // A local class of the instance comes first.
        let local = s.register(Class { name: "Tabs".into(), instance: 0x40_0000, ..class() }).unwrap();
        assert_eq!(s.find(&m, 0x10000, 0x40_0000, 1), Ok(local));
        assert_eq!(s.find(&m, 0x10000, 9, 1), Ok(global));
        // A class without the style stays its module's.
        s.unregister(global, 1).unwrap();
        let plain = s.register(Class { name: "Tabs".into(), instance: 7, ..class() }).unwrap();
        assert_eq!(s.find(&m, 0x10000, 9, 1), Err(1411));
        assert_eq!(s.find(&m, 0x10000, 7, 1), Ok(plain));
    }

    #[test]
    fn class_hwnd_reuse_lifetime_wrong_type_and_owner() {
        let mut s = Windows::default();
        let a = s.register(class()).unwrap();
        assert_eq!(s.register(class()), Err(1410));
        let h = s.reserve(a, CTX, 0, 0, 0, 16, 12).unwrap();
        assert_eq!(s.unregister(a, 1), Err(1412));
        assert!(matches!(s.owned(h, CallCtx { pid: 1, tid: 3 }), Err(ACCESS)));
        assert!(s.get(4).is_err());
        s.set_long(h, CTX, -21, u64::MAX, 8).unwrap();
        assert_eq!(s.long(h, -21, 8), Ok(u64::MAX));
        s.release(h).unwrap();
        assert!(s.get(h).is_err());
        let h2 = s.reserve(a, CTX, 0, 0, 0, 16, 12).unwrap();
        assert_ne!(h, h2);
        s.release(h2).unwrap();
        s.unregister(a, 1).unwrap();
        let a2 = s.register(class()).unwrap();
        assert_ne!(a, a2);
        assert!(s.class(a).is_err());
    }
    /// D344 (Task 04 follow-up run r2 cl-*): what SetClassLongPtr may set,
    /// its errors, the old values, and WS_DISABLED and the text.
    #[test]
    fn class_longs_enable_and_text_follow_run_r2() {
        let mut s = Windows::default();
        let mut c = class();
        c.class_extra = vec![0; 16];
        let a = s.register(c).unwrap();
        let h = s.reserve(a, CTX, 0, 0, 0, 16, 12).unwrap();
        assert_eq!(s.set_class_long(h, 1, -10, 6, 8, false), Ok(0));
        assert_eq!(s.set_class_long(h, 1, -10, 16, 8, false), Ok(6));
        assert_eq!(s.set_class_long(h, 1, -26, 3, 8, false), Ok(0));
        assert_eq!(s.class_long(h, -26, 8), Ok(3));
        assert_eq!(s.set_class_long(h, 1, -12, 0x1234, 8, false), Err(1402));
        assert_eq!(s.set_class_long(h, 1, -14, 0x2345, 8, false), Err(1414));
        assert_eq!(s.set_class_long(h, 1, -34, 0x3456, 8, false), Err(1414));
        assert_eq!(s.set_class_long(h, 1, -14, 0, 8, false), Ok(0));
        assert_eq!(s.set_class_long(h, 1, -20, 64, 8, false), Err(87));
        assert_eq!(s.set_class_long(h, 1, -32, 0x1234, 8, false), Err(87));
        assert_eq!(s.set_class_long(h, 1, -100, 1, 8, false), Err(INVALID_INDEX));
        assert_eq!(s.set_class_long(h, 1, -2, 1, 8, false), Err(INVALID_INDEX));
        assert_eq!(s.set_class_long(h, 1, -10, 1, 4, false), Err(INVALID_INDEX));
        assert_eq!(s.set_class_long(h, 1, -18, 32, 4, false), Ok(8));
        assert_eq!(s.set_class_long(h, 1, -18, 5000, 8, false), Err(87));
        // Extra bytes: in bounds only.
        assert_eq!(s.set_class_long(h, 1, 0, 0x1122_3344_5566_7788, 8, false), Ok(0));
        assert_eq!(s.set_class_long(h, 1, 8, 0x99, 8, false), Ok(0));
        assert_eq!(s.set_class_long(h, 1, 9, 0x99, 8, false), Err(INVALID_INDEX));
        assert_eq!(s.set_class_long(h, 1, 12, 0x77, 4, false), Ok(0));
        assert_eq!(s.set_class_long(h, 1, 13, 0x77, 4, false), Err(INVALID_INDEX));
        assert_eq!(s.class_long(h, 4, 8), Ok(0x99_1122_3344));
        // Another process's window, a bad one.
        assert_eq!(s.set_class_long(h, 2, -26, 0, 8, false), Err(ACCESS));
        assert_eq!(s.set_class_long(4, 1, -26, 0, 8, false), Err(INVALID_WINDOW));
        // Windows made later get the new extra size.
        let h2 = s.reserve(a, CTX, 0, 0, 0, 16, 12).unwrap();
        assert_eq!(s.get(h2).unwrap().extra.len(), 32);
        assert_eq!(s.get(h).unwrap().extra.len(), 8);
        // The class procedure and its character set.
        assert_eq!(s.set_class_proc(h, 1, 0x2000, false), Ok((0x1000, true)));
        assert!(!s.class(a).unwrap().unicode);
        // EnableWindow's style.
        assert_eq!(s.enable(h, false), Ok(false));
        assert_eq!(s.get(h).unwrap().style & WS_DISABLED, WS_DISABLED);
        assert_eq!(s.enable(h, false), Ok(true));
        assert_eq!(s.enable(h, true), Ok(true));
        assert_eq!(s.enable(4, true), Err(INVALID_WINDOW));
        // DefWindowProc's WM_GETTEXT: count - 1 units and a NUL.
        s.get_mut(h).unwrap().text = "Hello".encode_utf16().collect();
        let w = s.get(h).unwrap();
        assert_eq!(w.text_for(0), Vec::<u16>::new());
        assert_eq!(w.text_for(1), vec![0]);
        assert_eq!(w.text_for(3), vec![b'H' as u16, b'e' as u16, 0]);
        assert_eq!(w.text_for(u64::MAX).len(), 6);
    }
    /// D1314: SetWindowPos moves a child among its siblings only.
    #[test]
    fn a_child_has_a_place_among_its_siblings() {
        let mut s = Windows::default();
        let a = s.register(class()).unwrap();
        let top = s.reserve(a, CTX, 0, 0, 0, 200, 100).unwrap();
        let other = s.reserve(a, CTX, 0, 0, 0, 200, 100).unwrap();
        let k: Vec<u64> = (0..3).map(|i| s.reserve(a, CTX, WS_CHILD, 0, i, 50, 40).unwrap()).collect();
        k.iter().for_each(|c| s.link_child(top, *c).unwrap());
        let order = |s: &Windows| s.get(top).unwrap().children.clone();
        assert!(!s.would_place(k[0], 0), "on top already");
        assert!(s.would_place(k[2], 0) && s.place(k[2], 0));
        assert_eq!(order(&s), [k[2], k[0], k[1]]);
        assert!(s.place(k[2], 1), "HWND_BOTTOM");
        assert_eq!(order(&s), [k[0], k[1], k[2]]);
        assert!(s.place(k[0], k[1]), "behind a sibling");
        assert_eq!(order(&s), [k[1], k[0], k[2]]);
        assert!(!s.place(k[0], other) && !s.place(k[0], k[0]) && !s.place(k[0], 0x1234), "behind no sibling");
        assert_eq!(order(&s), [k[1], k[0], k[2]]);
        assert!(s.place(k[2], k[1]), "up, behind a sibling");
        assert_eq!(order(&s), [k[1], k[2], k[0]]);
        assert!(!s.place(k[2], k[1]) && !s.would_place(k[0], 1), "there already");
        assert_eq!([k[1], k[2], k[0], top].map(|h| s.child_place(h)), [Some(0), Some(1), Some(2), None]);
        assert_eq!(s.zorder(), [other, top], "the top-level order stays");
    }

    /// D366: the child tree, coordinates and where a child's DCs draw.
    #[test]
    fn children_draw_in_their_top_level_frame() {
        let mut s = Windows::default();
        let a = s.register(class()).unwrap();
        let top = s.reserve(a, CTX, 0, 0, 0, 200, 100).unwrap();
        let c1 = s.reserve(a, CTX, WS_CHILD | WS_CLIPSIBLINGS, 0, 101, 50, 40).unwrap();
        let c2 = s.reserve(a, CTX, WS_CHILD | WS_CLIPSIBLINGS, 0, 102, 50, 40).unwrap();
        let g = s.reserve(a, CTX, WS_CHILD, 0, 201, 10, 10).unwrap();
        s.link_child(top, c1).unwrap();
        s.link_child(top, c2).unwrap();
        s.link_child(c1, g).unwrap();
        assert_eq!(s.zorder(), &[top], "children leave the top-level list");
        assert_eq!(s.get(top).unwrap().children, vec![c1, c2], "a new child at the bottom");
        assert_eq!(s.subtree(top), vec![top, c1, g, c2], "pre-order");
        let r = |x, y, w, h| display::Rect::sized(x, y, w, h);
        let geo = |s: &mut Windows, h: u64, rect: display::Rect, client: display::Rect| {
            let w = s.get_mut(h).unwrap();
            w.geo.rect = rect;
            w.geo.client = client;
            w.visible = true;
            w.style |= WS_VISIBLE;
        };
        geo(&mut s, top, r(100, 100, 216, 139), r(8, 31, 200, 100));
        geo(&mut s, c1, r(10, 10, 50, 40), r(0, 0, 50, 40));
        geo(&mut s, c2, r(40, 20, 50, 40), r(1, 1, 48, 38));
        geo(&mut s, g, r(5, 5, 10, 10), r(0, 0, 10, 10));
        assert_eq!(s.client_in_root(g), Ok((top, 15, 15)));
        assert_eq!(s.screen_rect(g).unwrap(), r(123, 146, 10, 10));
        assert_eq!(s.screen_client(c2).unwrap(), r(149, 152, 48, 38));
        assert!(s.is_child(top, g) && !s.is_child(c1, c2) && !s.is_child(top, top));
        assert_eq!(s.root(g), Ok(top));
        // C2 is below C1 and clips its siblings: C1's area is cut out.
        let p = s.dc_place(c2).unwrap();
        assert_eq!((p.root, p.origin), (top, (41, 21)));
        let vis = p.vis.unwrap();
        assert!(!vis.contains(0, 0), "under C1");
        assert!(vis.contains(30, 30));
        // The top-level window without WS_CLIPCHILDREN draws everywhere.
        assert_eq!(s.dc_place(top).unwrap().vis, None);
        s.get_mut(top).unwrap().style |= WS_CLIPCHILDREN;
        let pv = s.dc_place(top).unwrap().vis.unwrap();
        assert!(!pv.contains(12, 12) && pv.contains(150, 90));
        // A child's window DC reaches its frame: C2's window rectangle, its
        // top-left the origin, still clipped by C1 (D395).
        let wp = s.window_dc_place(c2).unwrap();
        assert_eq!((wp.root, wp.origin), (top, (40, 20)));
        let wv = wp.vis.unwrap();
        assert!(wv.contains(49, 39) && !wv.contains(0, 0), "the frame's corner, not under C1");
        assert!(!wv.contains(50, 40));
        // Invalidating the parent reaches the visible children, clipped.
        let kids = s.children_areas(top, None);
        assert_eq!(kids.len(), 2);
        // Released with the parent's list updated; reparenting to the desktop.
        s.unlink_child(c1).unwrap();
        assert_eq!(s.zorder()[0], c1);
        assert_eq!(s.get(top).unwrap().children, vec![c2]);
        s.release(c2).unwrap();
        assert!(s.get(top).unwrap().children.is_empty());
    }

    /// D443: GetDCEx's clipping choices, window regions, layered children
    /// and the hit test through them.
    #[test]
    fn regions_and_layering_clip_and_hit_test() {
        let mut s = Windows::default();
        let a = s.register(class()).unwrap();
        let top = s.reserve(a, CTX, WS_CLIPCHILDREN, 0, 0, 200, 100).unwrap();
        let c1 = s.reserve(a, CTX, WS_CHILD, 0, 101, 50, 40).unwrap();
        let c2 = s.reserve(a, CTX, WS_CHILD, 0, 102, 50, 40).unwrap();
        s.link_child(top, c1).unwrap();
        s.link_child(top, c2).unwrap();
        let r = |x, y, w, h| display::Rect::sized(x, y, w, h);
        let geo = |s: &mut Windows, h: u64, rect: display::Rect, client: display::Rect| {
            let w = s.get_mut(h).unwrap();
            w.geo.rect = rect;
            w.geo.client = client;
            w.visible = true;
        };
        geo(&mut s, top, r(0, 0, 200, 100), r(0, 0, 200, 100));
        geo(&mut s, c1, r(10, 10, 50, 40), r(0, 0, 50, 40));
        geo(&mut s, c2, r(40, 20, 50, 40), r(0, 0, 50, 40));
        // DCX_CLIPSIBLINGS for C2 alone; DCX_PARENTCLIP reaches the parent.
        let plain = Clip::default();
        assert!(s.place_ex(c2, plain).unwrap().vis.unwrap().contains(5, 5), "over C1");
        let sib = Clip { siblings: true, ..plain };
        assert!(!s.place_ex(c2, sib).unwrap().vis.unwrap().contains(5, 5), "not under C1");
        let pc = s.place_ex(c2, Clip { parent: true, ..plain }).unwrap();
        assert_eq!(pc.origin, (40, 20));
        assert!(pc.vis.unwrap().contains(-30, -15), "the parent's area");
        // C1's region (window coordinates) clips its DC, and only it covers
        // the parent's WS_CLIPCHILDREN DC and takes the mouse.
        s.get_mut(c1).unwrap().region = Some((Region::from_rect(Rect::new(0, 0, 20, 20)), 7));
        let v = s.dc_place(c1).unwrap().vis.unwrap();
        assert!(v.contains(5, 5) && !v.contains(30, 30));
        let pv = s.dc_place(top).unwrap().vis.unwrap();
        assert!(!pv.contains(15, 15) && pv.contains(45, 15) && !pv.contains(45, 25), "C1's region, then C2");
        let never = |_: u64, _: i32, _: i32, _: u32| false;
        assert_eq!(s.takes_point(c1, 5, 5, &never), Ok(true));
        assert_eq!(s.takes_point(c1, 30, 30, &never), Ok(false));
        assert_eq!(s.covered_in_parent(c1).map(|(p, r)| (p, r.bounds())), Some((top, Rect::new(10, 10, 30, 30))));
        // A layered child: nothing until its attributes, nothing at alpha 0;
        // a colour key lets the mouse through its keyed pixels.
        s.get_mut(c2).unwrap().ex_style |= WS_EX_LAYERED;
        assert!(s.dc_place(c2).unwrap().vis.unwrap().is_empty());
        assert!(s.dc_place(top).unwrap().vis.unwrap().contains(45, 45), "C2 covers nothing");
        assert_eq!(s.takes_point(c2, 5, 5, &never), Ok(true), "it takes the mouse all the same (D1419)");
        s.get_mut(c2).unwrap().layered = Some(Layered { key: 0x030201, alpha: 255, flags: LWA_COLORKEY });
        assert!(!s.dc_place(c2).unwrap().vis.unwrap().is_empty());
        let keyed = |root: u64, x: i32, y: i32, key: u32| root == top && x < 50 && y >= 0 && key == 0x030201;
        assert_eq!(s.takes_point(c2, 5, 5, &keyed), Ok(false), "frame x 45 is keyed");
        assert_eq!(s.takes_point(c2, 15, 5, &keyed), Ok(true), "frame x 55 is not");
        s.get_mut(c2).unwrap().layered = Some(Layered { key: 0, alpha: 0, flags: LWA_ALPHA });
        assert!(s.get(c2).unwrap().mouse_through());
        // Clearing WS_EX_LAYERED drops the attributes.
        let ex = s.get(c2).unwrap().ex_style & !WS_EX_LAYERED;
        s.set_long(c2, CTX, -20, u64::from(ex), 4).unwrap();
        assert_eq!(s.get(c2).unwrap().layered, None);
        // UpdateLayeredWindow's picture (D1314): its transparent pixels, and
        // what is outside it, let the mouse through.
        let w = s.get_mut(c2).unwrap();
        w.ex_style |= WS_EX_LAYERED;
        w.layered = Some(Layered { key: 0, alpha: 255, flags: LWA_ALPHA });
        let pixels = [[0, 0, 9, 9], [0, 0, 0, 0]].concat();
        w.surface = Some(Surface::of((2, 1), &pixels, None, true, None, None));
        assert_eq!(
            [(0, 0), (1, 0), (0, 1)].map(|(x, y)| s.takes_point(c2, x, y, &never)),
            [Ok(true), Ok(false), Ok(false)]
        );
        s.set_long(c2, CTX, -20, u64::from(ex), 4).unwrap();
        assert_eq!(s.get(c2).unwrap().surface, None);
    }

    /// D1314: UpdateLayeredWindow's colour key, alpha channel and rectangle.
    #[test]
    fn a_layered_windows_picture_is_composed() {
        let px = [[1, 2, 3, 0], [200, 200, 200, 100]].concat();
        let opaque = Surface::of((2, 1), &px, None, false, None, None);
        assert_eq!(opaque.argb[..], [1, 2, 3, 255, 200, 200, 200, 255]);
        let keyed = Surface::of((2, 1), &px, Some(0x03_0201), false, None, None);
        assert_eq!(keyed.argb[..], [0, 0, 0, 0, 200, 200, 200, 255]);
        // The program premultiplied the colours: they stay as they are.
        let alpha = Surface::of((2, 1), &px, None, true, None, None);
        assert_eq!(alpha.argb[..], px[..]);
        // Only the rectangle is new; what the old one lacks is transparent.
        let part = Surface::of((3, 1), &[7; 12], None, false, Some([-5, -5, 1, 9]), Some(&keyed));
        assert_eq!(part.argb[..], [7, 7, 7, 255, 200, 200, 200, 255, 0, 0, 0, 0]);
        // Fewer pixels than the size asks for: the rest is transparent.
        assert_eq!(Surface::of((2, 1), &px[..4], None, false, None, None).argb[4..], [0; 4]);
        assert_eq!([(-1, 0), (0, -1), (3, 0), (0, 1)].map(|(x, y)| part.alpha_at(x, y)), [0; 4]);
    }

    /// D366, run r3 prop-*: names, atoms, replacement, errors.
    #[test]
    fn properties_follow_run_r3() {
        let mut s = Windows::default();
        let a = s.register(class()).unwrap();
        let h = s.reserve(a, CTX, 0, 0, 0, 16, 12).unwrap();
        let t = |x: &str| PropName::Text(x.encode_utf16().collect());
        const D: u64 = 0x1_0010;
        assert_eq!(s.get_prop(h, D, &t("Name")), Err(FILE_NOT_FOUND));
        s.set_prop(h, D, &t("Name"), 0x1234).unwrap();
        assert_eq!(s.get_prop(h, D, &t("nAME")), Ok(0x1234));
        s.set_prop(h, D, &t("NAME"), 0x5678).unwrap();
        let atom = s.find_atom(&"name".encode_utf16().collect::<Vec<_>>()).unwrap();
        assert!(atom >= 0xC000);
        assert_eq!(s.get_prop(h, D, &PropName::Atom(atom)), Ok(0x5678));
        s.set_prop(h, D, &PropName::Atom(9), 9).unwrap();
        assert_eq!(s.get_prop(h, D, &PropName::Atom(9)), Ok(9));
        s.set_prop(h, D, &t("Zero"), 0).unwrap();
        assert_eq!(s.get_prop(h, D, &t("Zero")), Ok(0));
        assert_eq!(s.get_prop(h, D, &t("")), Err(INVALID_NAME));
        assert_eq!(s.set_prop(h, D, &t(""), 3), Err(INVALID_NAME));
        assert_eq!(s.set_prop(h, D, &PropName::Atom(0), 3), Err(87));
        assert_eq!(s.props(h, D).unwrap().len(), 3);
        assert_eq!(s.remove_prop(h, D, &t("name")), Ok(0x5678));
        assert_eq!(s.remove_prop(h, D, &t("Name")), Ok(0));
        assert_eq!(s.get_prop(h, D, &t("Name")), Ok(0));
        assert_eq!(s.set_prop(4, D, &t("Name"), 1), Err(INVALID_WINDOW));
        assert_eq!(s.get_prop(4, D, &t("Name")), Err(INVALID_WINDOW));
        s.set_prop(D, D, &t("M9FoDesk"), 1).unwrap();
        assert_eq!(s.remove_prop(D, D, &t("M9FoDesk")), Ok(1));
        let long: Vec<u16> = std::iter::repeat_n(b'x' as u16, 256).collect();
        assert_eq!(s.set_prop(h, D, &PropName::Text(long), 1), Err(87));
        s.release(h).unwrap();
        assert_eq!(s.get_prop(h, D, &t("Zero")), Err(INVALID_WINDOW));
    }
    #[test]
    fn text_pointers_and_lengths() {
        let m = VecMemory::new();
        m.map(0x1000, 0x1000);
        assert_eq!(wide_units(&m, 0), Ok(Vec::new()));
        m.write(0x1ffc, &[b'a', 0, b'b', 0]).unwrap();
        // Past the mapping: ERROR_NOACCESS.
        assert_eq!(wide_units(&m, 0x1ffc), Err(BAD_POINTER));
        m.write(0x1000, &[b'a', 0, 0, 0]).unwrap();
        assert_eq!(wide_units(&m, 0x1000), Ok(vec![b'a' as u16]));
        assert_eq!(wide_units(&m, u64::MAX - 1), Err(BAD_POINTER));
    }
    #[test]
    fn bad_pointers_and_failed_create_rollback() {
        let m = VecMemory::new();
        m.map(0x1000, 0x1000);
        assert!(Class::read(&m, 0, 1).is_err());
        assert!(Class::read(&m, 0x1ff0, 1).is_err());
        assert!(wide(&m, u64::MAX).is_err());
        let mut s = Windows::default();
        let a = s.register(class()).unwrap();
        let h = s.reserve(a, CTX, 0, 0, 0, 16, 12).unwrap();
        s.release(h).unwrap();
        assert!(s.get(h).is_err());
        assert_eq!(s.unregister(a, 1), Ok(()));
    }
}

#[derive(Debug, Default)]
pub struct Desktop {
    pub windows: Windows,
    pub queues: crate::messages::Queues,
    /// Activation, focus and capture (M9 Task 26, D367).
    pub input: crate::focus::Input,
    /// The keyboard: the compositor's layout and the key path (M9 Task 27,
    /// D406, D407).
    pub keys: crate::keys::Keyboard,
    /// Cursors and icons (M9 Task 26, D369).
    pub cursors: crate::cursors::Cursors,
    /// The clipboard (M9 Task 26, D368).
    pub clipboard: crate::clipboard::Clipboard,
    /// Menus (M9 Task 26, D370).
    pub menus: crate::menus::Menus,
    /// Accelerator tables (M9 Task 27, D409, D416).
    pub accels: crate::accels::Accels,
    /// Input contexts (M9 Task 27, D410, D417).
    pub imm: crate::imm::Imm,
    /// The mouse (M9 Task 28, D429).
    pub mouse: crate::mouse::Mouse,
    /// Raw input's devices and registrations (M9 Task 28, D431).
    pub raw: crate::rawinput::RawInput,
    /// DirectInput's devices (M9 Task 30, D463).
    pub dinput: crate::dinput::DirectInput,
    /// SetThreadExecutionState's states (D436).
    pub power: crate::power::Power,
    /// The process's local atom table (`AddAtom`, D862); the global one is
    /// [`Windows::atoms`].
    pub local_atoms: crate::atoms::Atoms,
    /// Window hooks and the input held for low-level hooks (D442).
    pub hooks: crate::hooks::Hooks,
    /// RegisterHotKey's registrations (D798).
    pub hotkeys: crate::hotkeys::HotKeys,
    /// Monitors, DPI awareness and display modes (M9 Task 25).
    pub display: DisplayState,
}

impl Desktop {
    /// The process's USER objects, now and at most so far (GetGuiResources,
    /// D1314): windows, menus, cursors and icons. The most is the sum of what
    /// each kind had at most.
    pub fn tally(&self) -> (usize, usize) {
        let all = [self.windows.alive, self.menus.tally(), self.cursors.tally()];
        all.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    }

    /// The process runs 32-bit code: its handles fit 32 bits (D1134).
    pub fn set_wow64(&mut self) {
        self.menus.set_wow64();
        self.cursors.set_wow64();
        self.accels.set_wow64();
        self.imm.set_wow64();
    }
}

/// The process's display state (D339, D340, D342).
#[derive(Debug, Default)]
pub struct DisplayState {
    pub topology: display::topology::Topology,
    /// Read from the compositor (or, without one, the stand-in monitor).
    pub known: bool,
    pub process: display::dpi::Process,
    /// SetThreadDpiAwarenessContext overrides.
    pub threads: std::collections::HashMap<u32, display::dpi::Context>,
    /// SetThreadDpiHostingBehavior's values (D1314).
    pub hosting: std::collections::HashMap<u32, u32>,
    /// The next CW_USEDEFAULT cascade step.
    pub cascade: u32,
}

impl DisplayState {
    /// Thread `tid`'s context.
    pub fn thread(&self, tid: u32) -> display::dpi::Context {
        self.threads.get(&tid).copied().unwrap_or_else(|| self.process.context())
    }

    /// The coordinate view of a context (D340).
    pub fn view(&self, c: display::dpi::Context) -> display::topology::View {
        if c.awareness.per_monitor() {
            display::topology::View::Physical
        } else {
            display::topology::View::Dpi(c.dpi.max(1))
        }
    }

    /// Thread `tid`'s view.
    pub fn thread_view(&self, tid: u32) -> display::topology::View {
        self.view(self.thread(tid))
    }
}

impl crate::messages::PaintSource for Windows {
    fn needs_paint(&self, tid: u32) -> Vec<u64> {
        Windows::needs_paint(self, tid)
    }
}

#[cfg(test)]
mod paint_tests {
    use super::*;
    use gdi::region::{COMPLEXREGION, SIMPLEREGION};

    fn window_class() -> Class {
        Class {
            pid: 1,
            instance: 1,
            name: "p".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        }
    }

    fn window() -> Window {
        let mut s = Windows::default();
        let a = s.register(window_class()).unwrap();
        let h = s.reserve(a, CallCtx { pid: 1, tid: 2 }, 0, 0, 0, 16, 12).unwrap();
        let mut w = s.get(h).unwrap().clone();
        w.phase = Phase::Live;
        w
    }

    #[test]
    fn a_size_asked_twice_is_answered_once() {
        let mut g = Geometry::default();
        g.ask_size((1920, 1061));
        g.ask_size((1920, 1061));
        assert!(g.answered_size((1920, 1061)));
        assert!(g.requested.is_empty());
        g.ask_size((1, 1));
        g.ask_size((2, 2));
        g.ask_size((1, 1));
        assert_eq!(g.requested.len(), 3);
    }

    #[test]
    fn a_late_answer_to_a_replaced_size_is_told_once() {
        let mut g = Geometry::default();
        g.ask_new_size((1366, 768), 1000);
        g.ask_new_size((320, 240), 1001);
        assert!(!g.late_answer((800, 600), 1010), "a size nobody asked");
        assert!(!g.late_answer((320, 240), 1010), "the size asked");
        assert!(g.late_answer((1366, 768), 1010));
        assert!(!g.late_answer((1366, 768), 1011), "the user's from then on");
        // Sizes asked at leisure have no late answer, nor does one stay late.
        g.ask_new_size((640, 480), 5000);
        assert!(!g.late_answer((320, 240), 5001));
        g.ask_new_size((641, 480), 5010);
        assert!(!g.late_answer((640, 480), 6000));
    }

    #[test]
    fn update_regions_follow_run_r1() {
        let mut w = window();
        // Hidden: nothing is kept (update-hidden-invalidated).
        assert!(!w.invalidate(Some(&Region::from_rect(Rect::new(2, 2, 6, 6))), true));
        assert!(w.update.is_empty());
        w.visible = true;
        assert!(w.invalidate(Some(&Region::from_rect(Rect::new(2, 3, 6, 7))), true));
        w.invalidate(Some(&Region::from_rect(Rect::new(10, 8, 14, 11))), false);
        assert_eq!((w.update.bounds(), w.update.kind()), (Rect::new(2, 3, 14, 11), COMPLEXREGION));
        w.validate(&Region::from_rect(Rect::new(2, 3, 6, 7))).unwrap();
        assert_eq!((w.update.bounds(), w.update.kind()), (Rect::new(10, 8, 14, 11), SIMPLEREGION));
        // Clipped to the client (update-clipped), outside adds nothing.
        w.invalidate(Some(&Region::from_rect(Rect::new(-5, -5, 3, 3))), false);
        assert_eq!(w.update.bounds(), Rect::new(0, 0, 14, 11));
        w.validate_all();
        assert!(!w.invalidate(Some(&Region::from_rect(Rect::new(20, 20, 30, 30))), false));
        assert!(!w.needs_paint());
        // BeginPaint takes the region and the erase.
        w.invalidate(Some(&Region::from_rect(Rect::new(4, 2, 8, 6))), true);
        let (u, erase, frame, unerased) = w.begin_paint();
        assert_eq!((u.bounds(), erase, frame, unerased), (Rect::new(4, 2, 8, 6), true, false, false));
        assert!(!w.needs_paint());
        w.internal = true;
        assert!(w.needs_paint());
    }

    /// `n` columns (or rows) two apart, one pixel thick.
    fn lines(n: i32, columns: bool) -> Region {
        let line = |i: i32| if columns { Rect::new(i, 0, i + 1, 2 * n) } else { Rect::new(0, i, 2 * n, i + 1) };
        let r: Vec<i32> = (0..n).map(|i| 2 * i).collect();
        Region::union_of(&r, &|&i| Region::from_rect(line(i))).unwrap()
    }

    /// D1310: an update region past the limit becomes its bounds, so all of
    /// it is painted again; a validation past it is refused.
    #[test]
    fn an_update_region_past_the_limit_grows() {
        let mut w = window();
        w.visible = true;
        w.resized(3000, 3000, 0);
        w.validate_all();
        let (cols, rows) = (lines(1100, true), lines(1100, false));
        assert!(w.invalidate(Some(&cols), false));
        assert_eq!(w.validate(&rows), Err(gdi::region::TooLarge));
        assert_eq!(w.update, cols, "as it was");
        w.invalidate(Some(&rows), true);
        assert_eq!(w.update, Region::from_rect(Rect::new(0, 0, 2200, 2200)));
        assert!(w.erase);
    }

    /// D1310: a visible region has as many parts as the window's pixels make;
    /// one of a window larger than a surface can be is refused past the limit
    /// of the regions programs make, and no DC is placed.
    #[test]
    fn window_regions_make_a_dc_as_far_as_a_surface_goes() {
        let mut s = Windows::default();
        let a = s.register(window_class()).unwrap();
        let ctx = CallCtx { pid: 1, tid: 2 };
        let top = s.reserve(a, ctx, WS_CLIPCHILDREN, 0, 0, 3000, 3000).unwrap();
        let child = s.reserve(a, ctx, WS_CHILD, 0, 101, 3000, 3000).unwrap();
        s.link_child(top, child).unwrap();
        for h in [top, child] {
            let w = s.get_mut(h).unwrap();
            w.geo.rect = display::Rect::sized(0, 0, 3000, 3000);
            w.geo.client = w.geo.rect;
            w.visible = true;
        }
        s.get_mut(child).unwrap().region = Some((lines(1100, false), 7));
        assert!(s.dc_place(top).is_ok() && s.dc_place(child).is_ok());
        s.get_mut(top).unwrap().region = Some((lines(1100, true), 8));
        for h in [top, child] {
            let vis = s.dc_place(h).unwrap().vis.unwrap();
            assert!(vis.contains(2, 1) == (h == top) && vis.contains(2, 2) == (h == child));
            assert_eq!(vis.rects().len(), 1100 * 1100);
        }
        for h in [top, child] {
            let w = s.get_mut(h).unwrap();
            w.geo.rect = display::Rect::sized(0, 0, 1 << 20, 1 << 20);
            w.geo.client = w.geo.rect;
        }
        assert_eq!(s.dc_place(top).err(), Some(8));
        assert_eq!(s.dc_place(child).err(), Some(8));
    }

    #[test]
    fn growing_invalidates_the_gain_and_redraw_classes_everything() {
        let mut w = window();
        w.visible = true;
        assert!(w.resized(22, 16, 0));
        assert_eq!((w.update.bounds(), w.update.kind()), (Rect::new(0, 0, 22, 16), COMPLEXREGION));
        w.validate_all();
        assert!(!w.resized(12, 10, 0));
        assert!(w.update.is_empty());
        assert!(w.resized(16, 12, 3));
        assert_eq!((w.update.bounds(), w.update.kind()), (Rect::new(0, 0, 16, 12), SIMPLEREGION));
        w.validate_all();
        assert!(w.resized(16, 6, 3));
        assert_eq!(w.update.bounds(), Rect::new(0, 0, 16, 6));
    }
}
