//! Private user32 bridge (D233). Fixed 12 scalar slots; never native pointers.
//! Since M9 Task 23 window procedures are called by user32 itself: the
//! bridge hands it sent work, callbacks and procedures to call.
pub const REGISTER: u32 = 1;
pub const UNREGISTER: u32 = 2;
/// `[CREATESTRUCTW*]`: reserve the window and its native surface; user32
/// then sends WM_NCCREATE and WM_CREATE and ends with [`CREATE_DONE`].
pub const CREATE: u32 = 3;
/// `[hwnd]`: the window is being destroyed, with its descendants (user32
/// sends WM_DESTROY and WM_NCDESTROY, then [`DESTROY_DONE`]).
pub const DESTROY: u32 = 4;
pub const SHOW: u32 = 5;
/// `[hwnd, message, wparam, lparam, copied]`: `copied` is 1 for the LB_DIR or
/// CB_DIR of DDL_POSTMSGS, whose path is a copy of user32's own; without it
/// they are refused like every message with a pointer (D1315).
pub const POST: u32 = 6;
pub const QUIT: u32 = 7;
/// `[MSG*, hwnd, min, max, flags, record*]`: one PeekMessage step.
pub const PEEK: u32 = 8;
/// As [`PEEK`], blocking until there is something.
pub const GET: u32 = 9;
/// `[hwnd, message, wparam, lparam, record*]`: the procedure to dispatch to.
pub const DISPATCH: u32 = 10;
/// `[hwnd, message, wparam, lparam]`: DefWindowProc's host part.
pub const DEFAULT: u32 = 11;
pub const LONG: u32 = 12;
pub const CLASS_LONG: u32 = 13;
pub const TRANSLATE: u32 = 14;
/// `[hwnd, ok]`: creation ended (ok 0 rolls it back).
pub const CREATE_DONE: u32 = 15;
/// `[hwnd]`: the window's notifications were sent; release it.
pub const DESTROY_DONE: u32 = 16;
/// `[hwnd, record*]`: the procedure of a window of this thread.
pub const PROC: u32 = 17;
/// `[hwnd, message, wparam, lparam, flags, timeout, proc, data, record*]`.
pub const SEND: u32 = 18;
/// `[id, record*]`: wait for a send's reply, serving sent work meanwhile.
pub const SEND_WAIT: u32 = 19;
/// `[id, result]`: sent work's window procedure returned.
pub const RECEIVED: u32 = 20;
/// `[result]`: ReplyMessage.
pub const REPLY: u32 = 21;
pub const IN_SEND: u32 = 22;
/// `[count, handles*, timeout, mask, flags]`: MsgWaitForMultipleObjectsEx;
/// the value is an NTSTATUS.
pub const MSGWAIT: u32 = 23;
pub const QUEUE_STATUS: u32 = 24;
pub const INPUT_STATE: u32 = 25;
pub const SET_TIMER: u32 = 26;
pub const KILL_TIMER: u32 = 27;
pub const POST_THREAD: u32 = 28;
/// `[which]`: 0 GetMessageTime, 1 GetMessagePos, 2 GetMessageExtraInfo;
/// `[3, value]`: SetMessageExtraInfo, the previous value (D1314).
/// `[4, convert]`: IsGUIThread: does the caller have a message queue? With
/// `convert` it gets one. `[5, thread]`: 1 when a thread of this process with
/// a queue has not looked for messages for five seconds. `[6]`: the last
/// message's source, INPUT_MESSAGE_DEVICE_TYPE and, from bit 32,
/// INPUT_MESSAGE_ORIGIN_ID. `[7, thread]`: the window whose answer the
/// thread's SendMessage waits for, or 0. `[8, hwnd, setting]`: the thread of
/// window `hwnd`, one of this process, gets [`private::POWER`].
pub const MESSAGE_INFO: u32 = 29;
pub const IS_UNICODE: u32 = 30;
/// `[value, record*]`: the procedure behind a procedure handle.
pub const CALL_PROC: u32 = 31;
/// `[hwnd, id, proc]`: does that timer exist?
pub const TIMER_PROC: u32 = 32;
/// `[]`: give the calling thread its message queue.
pub const QUEUE: u32 = 33;

// M9 Task 24 (D335 to D338): painting (user32) and GDI (gdi32). Handles of
// GDI objects are the host table's; DIB section bits are guest memory
// gdi32 allocates and frees.

/// `[hwnd, RECT*]`: GetClientRect.
pub const CLIENT_RECT: u32 = 34;
/// `[hwnd, DCX_* flags, hrgnClip, use_style]`: GetDCEx (M9 Task 46,
/// D443); GetDC and GetWindowDC pass `use_style` 1 (the clipping follows the
/// window's styles and CS_PARENTDC) with flags 0 or DCX_WINDOW (1). hwnd 0
/// is the screen. The host owns hrgnClip under DCX_INTERSECTRGN or
/// DCX_EXCLUDERGN and deletes it at ReleaseDC.
pub const GET_DC: u32 = 35;
/// `[hwnd, hdc]`: ReleaseDC.
pub const RELEASE_DC: u32 = 36;
/// `[hwnd, PAINTSTRUCT*, record*]`: BeginPaint's host part; the record's
/// HWND slot is 1 when WM_NCPAINT is due, MESSAGE 1 when the background
/// needs WM_ERASEBKGND (user32 sends both, then sets fErase), EXTRA 1 when
/// an earlier WM_ERASEBKGND was not handled (fErase without a message).
pub const BEGIN_PAINT: u32 = 37;
/// `[hwnd, PAINTSTRUCT*]`: EndPaint.
pub const END_PAINT: u32 = 38;
/// `[hwnd, RECT* or 0, HRGN or 0, RDW_* flags]`: InvalidateRect,
/// InvalidateRgn, ValidateRect, ValidateRgn and RedrawWindow's region part
/// (an HRGN that is no region is ERROR_INVALID_HANDLE, D443).
pub const INVALIDATE: u32 = 39;
/// `[hwnd, RECT* or 0]`: GetUpdateRect (the erase is [`ERASE_NOW`]).
pub const UPDATE_RECT: u32 = 40;
/// `[hwnd, HRGN]`: GetUpdateRgn.
pub const UPDATE_RGN: u32 = 41;
/// `[hwnd, record*]`: a pending WM_NCPAINT and erase now: the record's
/// HWND slot is 1 for WM_NCPAINT, PROC a DC on the update region for
/// WM_ERASEBKGND (0 for none), which user32 releases.
pub const ERASE_NOW: u32 = 42;
/// `[hwnd]`: does UpdateWindow have a WM_PAINT to send?
pub const PAINT_PENDING: u32 = 43;
/// `[index]`: GetStockObject.
/// With `[index, 2, color]` COLOR_* `index` is `color` from now on
/// (SetSysColors); `[what, 3]` counts the process's objects for
/// GetGuiResources: 0 GDI ones, 1 USER ones, 2 and 4 the most of each so far
/// (D1314).
pub const GDI_STOCK: u32 = 44;
/// `[hdc]`: CreateCompatibleDC.
pub const GDI_CREATE_DC: u32 = 45;
/// `[hdc, free*]`: DeleteDC; `free` gets DIB bits to free (base, size).
pub const GDI_DELETE_DC: u32 = 46;
/// `[w, h, planes, bpp, bits*]`: CreateBitmap.
pub const GDI_CREATE_BITMAP: u32 = 47;
/// `[hdc, w, h]`: CreateCompatibleBitmap.
pub const GDI_COMPAT_BITMAP: u32 = 48;
/// `[hdc, BITMAPINFO*, usage, out*]`: a DIB section's size in out[0];
/// out[1] bit 0: leave `*ppvBits` alone on failure; bit 1: set
/// ERROR_INVALID_PARAMETER on success.
pub const GDI_DIB_PREPARE: u32 = 49;
/// `[hdc, BITMAPINFO*, usage, bits, hSection, offset]`: the section over
/// bits gdi32 allocated or mapped from `hSection` at `offset` (D744 §9).
pub const GDI_DIB_CREATE: u32 = 50;
/// `[hdc, object, free*]`: SelectObject.
pub const GDI_SELECT: u32 = 51;
/// `[object, free*]`: DeleteObject.
pub const GDI_DELETE: u32 = 52;
/// `[object, cb, buffer*, ansi]`: GetObjectW/A.
pub const GDI_OBJECT: u32 = 53;
/// `[hdc, index]`: GetDeviceCaps.
pub const GDI_CAPS: u32 = 54;
/// `[COLORREF]`: CreateSolidBrush.
pub const GDI_BRUSH: u32 = 55;
/// `[left, top, right, bottom]`: CreateRectRgn.
pub const GDI_RECT_RGN: u32 = 56;
/// `[hdc, x, y, w, h, rop]`: PatBlt.
pub const GDI_PATBLT: u32 = 57;
/// `[hdc, RECT*, brush]`: user32's FillRect.
pub const GDI_FILL_RECT: u32 = 58;
/// `[dst, x, y, w, h, src, sx, sy, sw, sh, rop, stretch]`: BitBlt and StretchBlt.
pub const GDI_BLT: u32 = 59;
/// `[hdc, x, y, w, h, xs, ys, start, lines, bits*, BITMAPINFO*, usage]`.
pub const GDI_SET_DIBITS: u32 = 60;
/// `[args*]`: StretchDIBits' thirteen arguments in a guest array.
pub const GDI_STRETCH_DIBITS: u32 = 61;
/// `[hdc, hbm, start, lines, bits*, BITMAPINFO*, usage]`: GetDIBits.
pub const GDI_GET_DIBITS: u32 = 62;
/// `[hwnd, hdc, erased]`: [`ERASE_NOW`]'s WM_ERASEBKGND returned; release
/// the DC, and remember a background nobody erased (BeginPaint's fErase).
pub const ERASE_DONE: u32 = 63;

// M9 Task 25 (D339 to D343): DPI awareness, metrics, monitors, display
// modes and window geometry. Coordinates are in the calling thread's DPI
// view; the host converts.

/// `[selector, a, b]`: the DPI functions ([`dpi`] selectors).
pub const DPI: u32 = 64;
/// `[index, dpi, for_dpi]`: GetSystemMetrics (`for_dpi` 0) or
/// GetSystemMetricsForDpi; the value is the metric as an i32.
pub const METRICS: u32 = 65;
/// `[record*, style, menu, ex_style, dpi, for_dpi]`: AdjustWindowRect(Ex)(ForDpi):
/// the frame's thickness into a [`FrameSides`]; user32 grows the RECT
/// itself.
pub const ADJUST: u32 = 66;
/// `[action, uiparam, pv, winini, dpi, for_dpi, ansi]`: SystemParametersInfo's subset.
pub const SPI: u32 = 67;
/// `[out*, capacity, clip RECT* or 0]`: the monitors, a [`MonitorEntry`]
/// each; the value is how many there are.
pub const MONITORS: u32 = 68;
/// `[hmonitor, MONITORINFO(EX)*, ansi, cbSize]`: GetMonitorInfoW/A (user32
/// reads cbSize, so a NULL pointer faults in the guest, run r2).
pub const MONITOR_INFO: u32 = 69;
/// `[kind, a, b, flags]`: MonitorFromPoint (kind 0: a x, b y),
/// MonitorFromRect (1: a RECT* or 0) or MonitorFromWindow (2: a hwnd).
pub const MONITOR_FROM: u32 = 70;
/// `[hmonitor, type, x*, y*]`: GetDpiForMonitor (types 0 to 2) and the
/// scale factors (type 100: GetScaleFactorForMonitor into x*; 101:
/// GetScaleFactorForDevice, hmonitor being the device type); the value is
/// an HRESULT or the factor.
pub const MONITOR_DPI: u32 = 71;
/// The LUID of minwine's one display adapter (D764), `LowPart` in the low
/// half: what `QueryDisplayConfig` and `D3DKMTOpenAdapterFromLuid` share.
/// Allocated LUIDs (`NtAllocateLocallyUniqueId`) carry a process id in
/// `HighPart`, so they never equal it.
pub const ADAPTER_LUID: u64 = 0x0000_0000_0000_1000;
/// How many adapter LUIDs there are from [`ADAPTER_LUID`] on (D825): the
/// display adapter's, then one per other graphics card the host has, as
/// minwine's `vulkan-1.dll` reports them for the cards' devices.
pub const ADAPTER_LUIDS: u64 = 16;
/// Is `luid` one of minwine's adapter LUIDs?
pub const fn is_adapter_luid(luid: u64) -> bool {
    luid >= ADAPTER_LUID && luid < ADAPTER_LUID + ADAPTER_LUIDS
}

/// `[device name* or 0, index, DISPLAY_DEVICE*, flags, ansi]`.
pub const DISPLAY_DEVICE: u32 = 72;
/// `[device name* or 0, mode, DEVMODE*, flags, ex, ansi]`: EnumDisplaySettings(Ex).
pub const DISPLAY_SETTINGS: u32 = 73;
/// `[device name* or 0, DEVMODE* or 0, hwnd, flags, lparam, ansi]`:
/// ChangeDisplaySettings(Ex); the value is the DISP_CHANGE code.
pub const CHANGE_DISPLAY: u32 = 74;
/// `[hwnd, RECT*]`: GetWindowRect.
pub const WINDOW_RECT: u32 = 75;
/// `[from, to, POINT*, count]`: MapWindowPoints (the value is its result).
pub const MAP_POINTS: u32 = 76;
/// `[hwnd, after, x, y, cx, cy, flags, WINDOWPOS*, source]`: SetWindowPos
/// begins; WINDOWPOS is filled; the value is [`pos`] bits.
pub const POS_BEGIN: u32 = 77;
/// `[hwnd, MINMAXINFO*]`: the default MINMAXINFO; the value is 1 when
/// WM_GETMINMAXINFO is sent for this window.
pub const POS_MINMAX: u32 = 78;
/// `[WINDOWPOS*, MINMAXINFO* or 0, NCCALCSIZE_PARAMS*]`: the new rectangle
/// after WM_WINDOWPOSCHANGING; the value is [`pos`] bits.
pub const POS_CALC: u32 = 79;
/// `[WINDOWPOS*, NCCALCSIZE_PARAMS*]`: apply; WINDOWPOS's flags become
/// WM_WINDOWPOSCHANGED's; the value is [`pos`] bits.
pub const POS_COMMIT: u32 = 80;
/// `[hwnd, WINDOWPOS*, record*]`: DefWindowProc's WM_WINDOWPOSCHANGED:
/// WM_MOVE's and WM_SIZE's parameters into a [`MoveSize`]; the value is
/// [`pos`] bits (MOVE, SIZE).
pub const POS_DEFAULT: u32 = 81;
/// `[hwnd, RECT*]`: DefWindowProc's WM_NCCALCSIZE: the window rectangle
/// becomes the client rectangle.
pub const NCCALC_DEFAULT: u32 = 82;
/// `[hwnd, command, record*, source]`: ShowWindow's plan: the value is the
/// previous visibility (24 or 0, run r2); the record is a [`ShowPlan`].
pub const SHOW_PLAN: u32 = 83;
/// `[hwnd, WINDOWPLACEMENT*, set]`: Get/SetWindowPlacement's host part.
pub const PLACEMENT: u32 = 84;
/// `[hwnd, step, ptr]`: creation geometry: step 0 the window rectangle
/// after WM_GETMINMAXINFO, into the RECT the [`CreateGeometry`] at ptr
/// names; step 1 the client
/// from WM_NCCALCSIZE (RECT*); step 2 WM_SIZE/WM_MOVE due now (a
/// [`MoveSize`], as [`POS_DEFAULT`]).
pub const CREATE_GEOMETRY: u32 = 85;
/// `[hwnd, command]`: ShowWindowAsync.
pub const SHOW_ASYNC: u32 = 86;
/// `[]`: GetDesktopWindow.
pub const DESKTOP: u32 = 87;
/// `[hwnd, which]`: IsIconic (0), IsZoomed (1).
pub const WINDOW_STATE: u32 = 88;
/// `[hwnd, RECT*, record*]`: the DPI change sent to a window: a
/// [`DpiChange`] (WM_GETDPISCALEDSIZE first for per-monitor v2); RECT the
/// suggested window rectangle.
pub const DPI_CHANGE: u32 = 89;

// M9 Task 04 follow-up (D344): window state, window text and parents.

/// `[hwnd, which]`: a window's state ([`query`] selectors); the value is
/// the answer, with the Win32 error of a bad window.
pub const QUERY: u32 = 90;
/// `[hwnd, enable]`: EnableWindow's style change, made only when the state
/// changes; the value is 1 if the window was disabled before.
pub const ENABLE: u32 = 91;
/// `[hwnd, selector, ptr, count]`: the window's text ([`text`] selectors).
pub const TEXT: u32 = 92;
/// `[hwnd, parent, out*]`: SetParent; the value is the previous parent
/// (the desktop window for a top-level window); `out` (if not 0) gets the
/// window's x and y in its new parent's client (two i32).
pub const SET_PARENT: u32 = 93;

// M9 Task 26 (D366, D367): activation, focus, capture and window relations.

/// `[selector, a, b, c]`: activation, focus and capture ([`focus`]
/// selectors). A change is a plan of messages user32 sends one at a time
/// ([`focus::NEXT`]); the selectors that make one write its id (0: nothing
/// to send) to the `plan*` they take.
pub const FOCUS: u32 = 94;
/// `[hwnd, selector, a, b, c]`: the window tree ([`relation`] selectors).
pub const RELATION: u32 = 95;
/// `[hwnd, selector, name, a, b]`: window properties ([`prop`] selectors);
/// `name` is a NUL-terminated UTF-16 string or an atom (at most 0xFFFF).
pub const PROP: u32 = 96;
/// `[selector, a, b, c, d]`: class names and lookups ([`class`] selectors).
pub const CLASS: u32 = 97;
/// `[selector, a, b, c, d, e, f]`: cursors, icons and the caret
/// ([`cursor`] selectors, D369).
pub const CURSOR: u32 = 98;
/// `[selector, a, b, c]`: the clipboard ([`clipboard`] selectors, D368).
pub const CLIPBOARD: u32 = 99;
/// `[selector, a, b, c, d, e]`: menus ([`menu`] selectors, D370).
pub const MENU: u32 = 100;
/// `[selector, hdc, ...]`: fonts and text output ([`gdi_text`] selectors, D385).
pub const GDI_TEXT: u32 = 101;
/// `[selector, hwnd, bar, ...]`: scroll bars ([`scroll`] selectors, D395).
pub const SCROLL: u32 = 102;
/// `[hwnd, set, value]`: the window's keyboard-cue UI state (UISF_* bits,
/// D397); the old state; `set` 1 replaces it.
pub const UI_STATE: u32 = 103;
/// `[selector, a, b, ...]`: key state and keyboard layouts ([`keyboard`]
/// selectors, M9 Task 27, D406, D407).
pub const KEYBOARD: u32 = 104;
/// `[selector, a, b, c]`: accelerator tables ([`accel`] selectors, M9
/// Task 27, D409, D416).
pub const ACCEL: u32 = 105;
/// `[selector, a, b, c, d]`: input contexts ([`imm`] selectors, M9 Task
/// 27, D410, D417).
pub const IMM: u32 = 106;
/// `[selector, a, b, c, d]`: the mouse, the cursor and raw input ([`mouse`]
/// selectors, M9 Task 28, D429 to D432; the private `input-device-bridge`).
pub const MOUSE: u32 = 107;
/// `[selector, a]`: the execution state and the power status ([`power`]
/// selectors, D436). kernelbase's, not user32's: it gives the thread no
/// message queue.
pub const POWER: u32 = 108;
/// `[selector, ...]`: a DC's state, mapping and clipping, regions, pens,
/// brushes, lines and shapes, pixels, colour tables, alpha blending,
/// palettes and the display DC ([`gdi_dc`] selectors, D438).
pub const GDI_DC: u32 = 109;
/// `[selector, ...]`: window hooks ([`hook`] selectors, M9 Task 46, D442).
pub const HOOK: u32 = 110;
/// `[selector, hwnd, ...]`: layered windows, window regions and message
/// filters ([`shape`] selectors, M9 Task 46, D443).
pub const SHAPE: u32 = 111;
/// `[selector, ...]`: XInput's pads ([`gamepad`] selectors, M9 Task 29,
/// D453, D454). xinput1_4's, not user32's: it gives the thread no message
/// queue.
pub const GAMEPAD: u32 = 112;
/// `[selector, ...]`: DirectInput's devices ([`dinput`] selectors, M9
/// Task 30, D460 to D463). dinput8's and dinput's, not user32's: it gives
/// the thread no message queue.
pub const DINPUT: u32 = 113;
/// `[selector, ...]`: the SDL audio service ([`audio`] selectors, M9
/// Task 31, D469, D475; the private `audio-service-bridge`). The audio
/// DLLs', not user32's: it gives the thread no message queue.
pub const AUDIO: u32 = 114;
/// `[selector, ...]`: XAudio2's engines and voices over FAudio
/// ([`xaudio2`] selectors, M9 Task 34, D550, D554; the private
/// `xaudio2-service-bridge`). `xaudio2_9.dll`'s; no message queue.
pub const XAUDIO2: u32 = 115;
/// `[selector, ...]`: the host's network state ([`network`] selectors, M9
/// Task 46, D737). sensapi's, not user32's: it gives the thread no
/// message queue.
pub const NETWORK: u32 = 116;
/// `[selector, ...]`: Uniscribe's itemization, shaping, placement and
/// breaking ([`uniscribe`] selectors, M9 Task 46, D752). usp10's, not
/// user32's: it gives the thread no message queue.
pub const UNISCRIBE: u32 = 117;
/// `[index, out*]`: the `index`th monitor device (0-based, in display
/// device order) as a [`monitor_device`] record (D825): what Windows' Plug
/// and Play tree and the CCD target name hold for it. The value is 1, or 0
/// past the last monitor. user32's and setupapi's; it gives the thread no
/// message queue.
pub const MONITOR_DEVICE: u32 = 118;
/// `[index, out*]`: the `index`th display adapter (0-based, in adapter
/// LUID order: [`ADAPTER_LUID`] first, D825) as an [`AdapterRecord`]
/// (D849): the host card behind each adapter LUID. The value is 1, or 0
/// past the last. gdi32's D3DKMT functions'; it gives the thread no
/// message queue.
pub const ADAPTER: u32 = 119;
/// `[selector, table, ...]`: the process's atom tables ([`atom`] selectors,
/// M11, D862). kernel32's, not user32's: it gives the thread no message
/// queue.
pub const ATOM: u32 = 120;
/// `[hdc, what]` of gdi32's SwapBuffers (M10, D1089), `what` one of
/// [`swap::WAIT`], [`swap::PRESENTED`] and [`swap::OFF`], the value 1 or 0; or
/// [`swap::KIND`]. It gives the thread no message queue.
pub const PACE_SWAP: u32 = 121;
pub const LAST: u32 = PACE_SWAP;

pub mod swap;

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// [`ADAPTER`]'s record (D849): the host card behind an adapter LUID.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AdapterRecord {
        /// The adapter's LUID (`LowPart` in the low half).
        pub luid: u64 = 0,
        /// The card's PCI bus, device and function.
        pub bus: u32 = 8,
        pub slot: u32 = 12,
        pub function: u32 = 16,
        /// Its PCI vendor and device ids.
        pub vendor: u16 = 20,
        pub device: u16 = 22,
        /// Its PCI class code (`0x030000`).
        pub class: u32 = 24,
        /// [`ADAPTER_BOOT_VGA`].
        pub flags: u32 = 28,
        /// The monitors minwine shows on it: all of them for the display
        /// adapter, 0 for the others.
        pub sources: u32 = 32,
        /// An AMD card's GPU family and external revision, as the host's
        /// amdgpu driver reports them (`AMDGPU_INFO_DEV_INFO`, D1021); 0
        /// when not known.
        pub amd_family: u32 = 36,
        pub amd_revision: u32 = 40,
        pub _pad: u32 = 44,
    }
}

/// [`AdapterRecord::flags`]: the firmware's boot display card (sysfs
/// `boot_vga`).
pub const ADAPTER_BOOT_VGA: u32 = 1;

/// [`MONITOR_DEVICE`]'s record (D825): little-endian, at these offsets.
pub mod monitor_device {
    /// `n` of `\\.\DISPLAYn`, u32.
    pub const NUMBER: usize = 0;
    /// `DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY`, u32.
    pub const TECHNOLOGY: usize = 4;
    /// `DISPLAYCONFIG_TARGET_DEVICE_NAME_FLAGS`, u32: [`FRIENDLY_NAME_FROM_EDID`]
    /// and [`EDID_IDS_VALID`].
    pub const FLAGS: usize = 8;
    /// `edidManufactureId`, u16.
    pub const MANUFACTURER: usize = 12;
    /// `edidProductCodeId`, u16.
    pub const PRODUCT: usize = 14;
    /// `connectorInstance`, u32.
    pub const CONNECTOR_INSTANCE: usize = 16;
    /// The monitor's friendly name, 64 UTF-16 units, NUL-padded.
    pub const NAME: usize = 20;
    /// The device instance id (`DISPLAY\ABC1234\4&...&0&UID4352`), 128
    /// UTF-16 units, NUL-padded.
    pub const INSTANCE: usize = 148;
    pub const SIZE: usize = 404;
    pub const FRIENDLY_NAME_FROM_EDID: u32 = 1;
    pub const EDID_IDS_VALID: u32 = 4;
    /// `GUID_DEVINTERFACE_MONITOR`, as the device path's last part.
    pub const INTERFACE_GUID: &str = "{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
}

/// A RELATION CHILD_FROM_POINT flag of user32's own, above the u32 CWP_*
/// flags: the mouse hit test, which window regions and layered windows'
/// transparency take part in (D443).
pub const CWP_HITTEST: u64 = 1 << 32;

/// [`SHAPE`] selectors (D443).
pub mod shape {
    /// `[hwnd, crKey, bAlpha, dwFlags]`: SetLayeredWindowAttributes.
    pub const LAYERED_SET: u64 = 0;
    /// `[hwnd, out*]`: GetLayeredWindowAttributes: the key, alpha and flags
    /// as three u32 into `out`.
    pub const LAYERED_GET: u64 = 1;
    /// `[hwnd, hrgn, redraw]`: SetWindowRgn's host part: the region becomes
    /// the system's, and with `redraw` a visible window and the part of its
    /// parent it uncovers are invalidated (the WM_WINDOWPOSCHANGING and
    /// WM_WINDOWPOSCHANGED are user32's).
    pub const RGN_SET: u64 = 2;
    /// `[hwnd, hrgn]`: GetWindowRgn: the region type, the window region
    /// copied into `hrgn`.
    pub const RGN_GET: u64 = 3;
    /// `[hwnd, RECT*]`: GetWindowRgnBox: the region type and its bounds.
    pub const RGN_BOX: u64 = 4;
    /// `[hwnd, x, y]`: whether window `hwnd` takes the mouse at screen point
    /// (x, y): its window region, a layered window's transparency.
    pub const HIT: u64 = 5;
    /// `[hwnd, message, action, CHANGEFILTERSTRUCT* or 0]`:
    /// ChangeWindowMessageFilterEx.
    pub const MSG_FILTER: u64 = 6;
    /// `[hwnd, bitmap, key, alpha, flags, left | top << 32, right | bottom <<
    /// 32]`: UpdateLayeredWindow's host part (D1314): the window shows this
    /// 32-bit bitmap from its top left on, with a constant alpha; with
    /// [`UPDATE_PART`] only the rectangle is new. A `bitmap` of 0 keeps the
    /// one it has.
    pub const UPDATE: u64 = 7;
    /// `flags`: pixels of the colour `key` (a COLORREF) are transparent.
    pub const UPDATE_KEY: u64 = 1;
    /// The bitmap's alpha channel counts, its colours premultiplied.
    pub const UPDATE_ALPHA: u64 = 2;
    /// Only the rectangle is taken from the bitmap.
    pub const UPDATE_PART: u64 = 4;
    /// Change nothing: may this window be updated?
    pub const UPDATE_CHECK: u64 = 8;
    /// `alpha` is new (else it stays as it is).
    pub const UPDATE_CONSTANT: u64 = 16;
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// [`shape::LAYERED_GET`]'s answer (D706). Written whole by runtime
    /// `shape.rs`; read by user32 `shape.rs` `GetLayeredWindowAttributes`.
    /// Before: 12 bytes at 0, 4, 8, a `[u32; 3]` in user32.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LayeredAttributes {
        /// The colour key.
        pub key: u32 = 0,
        /// The alpha byte, zero-extended.
        pub alpha: u32 = 4,
        /// `LWA_*`.
        pub flags: u32 = 8,
    }
}

/// [`HOOK`] selectors (D442). A chain record is eight slots: the hook
/// procedure, its HHOOK, the installing thread, its install sequence, 1 for
/// a global hook, its type, 1 when the host pushed a call frame for the
/// calling thread (the procedure is to be called here), 0 when it is a
/// low-level hook of another thread (forward it), and the character sets
/// ([`TEXT_ANSI`](hook::TEXT_ANSI), [`TEXT_FROM_ANSI`](hook::TEXT_FROM_ANSI),
/// D1085).
pub mod hook {
    /// `[id, proc, hmod, thread, ansi]`: SetWindowsHookExW, or
    /// SetWindowsHookExA with `ansi` 1 (D1085); the HHOOK or 0 with the
    /// error.
    pub const INSTALL: u64 = 0;
    /// `[hhook]`: UnhookWindowsHookEx; 1 with the hook's type in the high
    /// half, or 0 with ERROR_INVALID_HOOK_HANDLE (1404).
    pub const REMOVE: u64 = 1;
    /// `[id, record*]`: the first hook of type `id` for the calling thread
    /// (its thread hooks, then the global ones, newest first); 1 with the
    /// record, 0 when there is none.
    pub const BEGIN: u64 = 2;
    /// `[record*]`: CallNextHookEx: the hook after the calling thread's
    /// innermost call frame; 1 with the record, 0 when there is none (or no
    /// frame).
    pub const NEXT: u64 = 3;
    /// `[]`: the innermost call frame of the calling thread ends.
    pub const END: u64 = 4;
    /// `[id, sequence, global, record*]`: the hook of type `id` with that
    /// install sequence, or the first one after it (a forwarded low-level
    /// call); as [`BEGIN`].
    pub const BEGIN_AT: u64 = 5;
    /// `[event, out*]`: the held low-level input event `event`'s structure
    /// (KBDLLHOOKSTRUCT, 24 bytes, or MSLLHOOKSTRUCT, 32 bytes) into `out`;
    /// the value is the hook type in the high half and the message in the
    /// low half, 0 when the event is gone.
    pub const LL_EVENT: u64 = 6;
    /// `[MSG*]`: remove the first input message equal to the MSG from the
    /// calling thread's input list (a WH_KEYBOARD or WH_MOUSE hook blocked
    /// a message PeekMessage left in the queue).
    pub const SKIP: u64 = 7;
    /// `[thread, block*, record*]`: a low-level hook call forwarded to the
    /// installing thread: a sync send of [`super::private::HOOK_FORWARD`]
    /// whose wParam is the block (six slots: id, sequence, global, code,
    /// wParam, lParam) in the sender's memory; the record is a send's
    /// (PENDING, its id and deadline: LowLevelHooksTimeout) for SEND_WAIT.
    pub const FORWARD: u64 = 8;

    /// A record's `text` bit: SetWindowsHookExA installed this hook, so its
    /// procedure takes ANSI text (D1085).
    pub const TEXT_ANSI: u64 = 1;
    /// A record's `text` bit, from [`NEXT`]: the hook whose procedure calls
    /// CallNextHookEx is an ANSI one, so the text it passes on is ANSI. 0
    /// from [`BEGIN`] and [`BEGIN_AT`]: user32 knows the event's own.
    pub const TEXT_FROM_ANSI: u64 = 2;
}

/// [`GDI_DC`] selectors (D438). Coordinates are logical unless named
/// device; a RECT or POINT is read or written as Windows lays it out.
/// [`STATE`], [`GET_CLIP`], [`PIXEL`] and [`REALIZE`] set [`OK`] in their
/// value, so a value of 0 is a failure.
pub mod gdi_dc {
    /// Bit 32 of a successful value of the selectors whose answer may be 0.
    pub const OK: u64 = 1 << 32;
    /// `[hdc, which, set, value]`: SetROP2 (0), SetStretchBltMode (1),
    /// SetPolyFillMode (2), SetGraphicsMode (3), SetLayout (4),
    /// SetDCBrushColor (5), the DC pen colour (6), SetMapMode (7); `set` 1
    /// changes it. The value is the previous one.
    pub const STATE: u64 = 0;
    /// `[hdc, which, x, y, out*]`: SetViewportOrgEx (0), SetWindowOrgEx (1),
    /// OffsetWindowOrgEx (2), SetBrushOrgEx (3), MoveToEx (4),
    /// OffsetViewportOrgEx (5, D1200); the previous point into the POINT at
    /// `out` unless NULL.
    pub const POINT: u64 = 1;
    /// `[hdc, points*, count]`: DPtoLP, in place.
    pub const DP_TO_LP: u64 = 2;
    /// `[hdc, xform*]`: SetWorldTransform.
    pub const WORLD: u64 = 3;
    /// `[hdc]`: SaveDC.
    pub const SAVE: u64 = 4;
    /// `[hdc, level, free*]`: RestoreDC; DIB bits to free as GDI_SELECT's.
    pub const RESTORE: u64 = 5;
    /// `[dst, src1, src2, mode]`: CombineRgn.
    pub const COMBINE: u64 = 6;
    /// `[l, t, r, b, w, h]`: CreateRoundRectRgn.
    pub const ROUND_RGN: u64 = 7;
    /// `[hdc, hrgn, mode]`: ExtSelectClipRgn (SelectClipRgn is RGN_COPY).
    pub const SELECT_CLIP: u64 = 8;
    /// `[hdc, l, t, r, b, exclude]`: IntersectClipRect (0) or
    /// ExcludeClipRect (1).
    pub const CLIP_RECT: u64 = 9;
    /// `[hdc, rect*]`: GetClipBox.
    pub const CLIP_BOX: u64 = 10;
    /// `[hdc, hrgn]`: GetClipRgn (1 or 0).
    pub const GET_CLIP: u64 = 11;
    /// `[hdc, l, t, r, b]`: RectVisible.
    pub const RECT_VISIBLE: u64 = 12;
    /// `[style, width, color]`: CreatePen.
    pub const PEN: u64 = 13;
    /// `[style, width, brush style, brush color, brush hatch, count,
    /// styles*]`: ExtCreatePen.
    pub const EXT_PEN: u64 = 14;
    /// `[style, color]`: CreateHatchBrush.
    pub const HATCH: u64 = 15;
    /// `[hbitmap]`: CreatePatternBrush.
    pub const PATTERN: u64 = 16;
    /// `[hdc, x, y]`: LineTo.
    pub const LINE_TO: u64 = 17;
    /// `[hdc, points*, count, polygon]`: Polyline (0) or Polygon (1).
    pub const POLY: u64 = 18;
    /// `[hdc, shape, l, t, r, b, w, h]`: Rectangle (0), RoundRect (1) or
    /// Ellipse (2).
    pub const SHAPE: u64 = 19;
    /// `[hdc, x, y, set, color]`: GetPixel (0) or SetPixel (1); the
    /// COLORREF.
    pub const PIXEL: u64 = 20;
    /// `[hdc, hbitmap, start, lines, bits*, info*, usage]`: SetDIBits.
    pub const SET_DIBITS: u64 = 21;
    /// `[hdc, start, count, quads*, set]`: GetDIBColorTable (0) or
    /// SetDIBColorTable (1); the entries.
    pub const COLOR_TABLE: u64 = 22;
    /// `[dst, x, y, w, h, src, sx, sy, sw, sh, blend]`: GdiAlphaBlend.
    pub const ALPHA: u64 = 23;
    /// `[logpalette*]`: CreatePalette.
    pub const PALETTE: u64 = 24;
    /// `[hdc, hpal]`: SelectPalette; the previous palette.
    pub const SELECT_PALETTE: u64 = 25;
    /// `[hdc]`: RealizePalette.
    pub const REALIZE: u64 = 26;
    /// `[driver*, device*, info]`: CreateDCW (0) or CreateICW (1) of the
    /// display.
    pub const DISPLAY_DC: u64 = 27;
    /// `[hdc, ramp*, set]`: GetDeviceGammaRamp (0) or SetDeviceGammaRamp
    /// (1).
    pub const GAMMA: u64 = 28;
    /// `[hdc, size*, name*]`: GetICMProfileW.
    pub const ICM: u64 = 29;
    /// `[dst, x, y, w, h, src, sx, sy, sw, sh, transparent]`:
    /// GdiTransparentBlt (D737).
    pub const TRANSPARENT: u64 = 30;
    /// `[hdc, vertices*, vertex count, mesh*, mesh count, mode]`:
    /// GdiGradientFill (D737): TRIVERTEX, then GRADIENT_RECT or
    /// GRADIENT_TRIANGLE elements.
    pub const GRADIENT: u64 = 31;
    /// `[target*, argb, x, y, width, height]`: gdiplus.dll's
    /// GdipFillRectangleI (D744); [`GpTarget`](super::GpTarget) at
    /// `target`, the rectangle as `f32` bits in world units.
    pub const GP_FILL: u64 = 32;
    /// `[target*, argb, width, x1, y1, x2, y2, world]`: gdiplus.dll's
    /// GdipDrawLineI (D744, D746): the points in world units and the pen's
    /// width, as `f32` bits; the width is in world units when `world` is
    /// 1 (a pen of unit World), in device pixels otherwise.
    pub const GP_LINE: u64 = 33;
    /// `[target*, string*]`: gdiplus.dll's GdipDrawString (D744), with a
    /// [`GpString`](super::GpString) at `string`.
    pub const GP_STRING: u64 = 34;
    /// `[bits*, stride, width, height, format, out*, capacity]`: a bitmap
    /// encoded as PNG (D744): the encoded size; the bytes are written to
    /// `out` when `capacity` holds them. `stride` is signed.
    pub const GP_PNG: u64 = 35;
    /// `[target*, argb, x, y, width, height]`: gdiplus.dll's
    /// GdipFillEllipseI (D746): the bounding rectangle as `f32` bits in
    /// world units.
    pub const GP_ELLIPSE: u64 = 36;
    /// `[target*, argb, pen width, x, y, width, height, world]`:
    /// gdiplus.dll's GdipDrawRectangleI (D746): the rectangle in world
    /// units and the pen's width as [`GP_LINE`]'s, as `f32` bits.
    pub const GP_FRAME: u64 = 37;
    /// `[hdc, which, out*]`: GetViewportOrgEx (0), GetWindowOrgEx (1),
    /// GetBrushOrgEx (3), GetCurrentPositionEx (4) as [`POINT`]'s, and
    /// GetDCOrgEx (5) (D1139).
    pub const GET_POINT: u64 = 38;
    /// `[hrgn, rect*]`: GetRgnBox; the region's type (D1139).
    pub const RGN_BOX: u64 = 39;
    /// `[hpal, start, count, entries*]`: GetPaletteEntries; without a
    /// buffer the number of entries (D1139).
    pub const PALETTE_ENTRIES: u64 = 40;
    /// `[]`: CreateHalftonePalette (D1139).
    pub const HALFTONE: u64 = 41;
    /// `[hbitmap, count, bits*]`: GetBitmapBits; without a buffer the size
    /// (D1139).
    pub const BITMAP_BITS: u64 = 42;
    /// `[hdc, op, hrgn, hbrush, w, h]`: FillRgn (0), FrameRgn (1), PaintRgn
    /// (2) or InvertRgn (3) (D1139).
    pub const RGN_PAINT: u64 = 43;
    /// `[hdc, close, l, t, r, b, x1, y1, x2, y2]`: Arc (0), Chord (1) or Pie
    /// (2) (D1139).
    pub const ARC: u64 = 44;
    /// `[hdc, x, y, color, type]`: ExtFloodFill (D1139).
    pub const FLOOD: u64 = 45;
    /// `[dst, w | h << 32, x, y, src, sx, sy, hbitmap, mx, my, rop4]`:
    /// MaskBlt (D1139).
    pub const MASK_BLT: u64 = 46;
    /// `[hdc, window, how, x, y, dx, dy, out*]`: the viewport's (0) or the
    /// window's (1) extent read (0), set to `x`, `y` (1) or scaled by `x` /
    /// `dx`, `y` / `dy` (2); the previous one into the SIZE at `out` unless
    /// NULL (D1200).
    pub const EXTENT: u64 = 47;
    /// `[hdc, OBJ_*]`: GetCurrentObject (D1200).
    pub const CURRENT_OBJECT: u64 = 48;
    /// `[hdc, x, y]`: PtVisible; sets [`OK`] (D1200).
    pub const PT_VISIBLE: u64 = 49;
    /// `[handle]`: GetObjectType (D1200).
    pub const OBJECT_TYPE: u64 = 50;
}

crate::abi_struct! {
    #[layout(size = 80, no_padding, plain)]
    /// What a GDI+ graphics draws into, and how (D744): a DC (`hdc`
    /// nonzero) or a bitmap's memory (`bits` the address of row 0,
    /// `stride` signed, `format` a GDI+ PixelFormat), with the graphics'
    /// smoothing mode, compositing mode, text rendering hint, page scale
    /// (device pixels per page unit) and world transform (D746: `m11` to
    /// `dy`, GDI+'s Matrix elements, world to page). Written by
    /// gdiplus.dll `lib.rs`; read once by runtime `gdiplus.rs`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct GpTarget {
        pub hdc: u64 = 0,
        pub bits: u64 = 8,
        pub stride: i64 = 16,
        pub width: u32 = 24,
        pub height: u32 = 28,
        pub format: u32 = 32,
        pub smoothing: u32 = 36,
        pub compositing: u32 = 40,
        pub text_hint: u32 = 44,
        pub scale: f32 = 48,
        pub m11: f32 = 52,
        pub m12: f32 = 56,
        pub m21: f32 = 60,
        pub m22: f32 = 64,
        pub dx: f32 = 68,
        pub dy: f32 = 72,
        pub _pad0: u32 = 76,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// [`gdi_dc::GP_STRING`]'s string and layout (D744): `length` UTF-16
    /// units at `text`, the LOGFONTW at `logfont`, the layout rectangle in
    /// world units, the StringFormat's flags, alignment, line alignment
    /// and trimming, and the brush's ARGB colour. Written by gdiplus.dll
    /// `draw.rs`; read once by runtime `gdiplus.rs`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct GpString {
        pub text: u64 = 0,
        pub length: u64 = 8,
        pub logfont: u64 = 16,
        pub x: f32 = 24,
        pub y: f32 = 28,
        pub width: f32 = 32,
        pub height: f32 = 36,
        pub flags: u32 = 40,
        pub align: u32 = 44,
        pub line_align: u32 = 48,
        pub trimming: u32 = 52,
        pub argb: u32 = 56,
        pub _pad0: u32 = 60,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// DIB bits the host no longer needs (D706): what gdi32 committed for a
    /// DIB section, `(0, 0)` for none. Written whole by runtime `paint.rs`
    /// `write_free` ([`GDI_DELETE_DC`], [`GDI_SELECT`], [`GDI_DELETE`]) and
    /// `gdi_dc.rs` `write_free_bits` ([`gdi_dc::RESTORE`]), nothing for a
    /// NULL address; read by gdi32 `lib.rs` `free_bits` and `dc.rs`
    /// `RestoreDC`. Before: a `[u64; 2]` on each side.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FreeBits {
        pub base: u64 = 0,
        pub len: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`GDI_DIB_PREPARE`]'s answer (D706). A success writes it whole; a
    /// refusal writes `flags` alone. Read by gdi32 `lib.rs`
    /// `CreateDIBSection`. Before: a `[u64; 2]` on each side, `+ 8` on a
    /// refusal.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DibPrepare {
        /// The bits' size in bytes.
        pub size: u64 = 0,
        /// Bit 0: leave `*ppvBits` alone (a refusal); bit 1: a success sets
        /// ERROR_INVALID_PARAMETER (a V4 or V5 header).
        pub flags: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
    /// [`GDI_STRETCH_DIBITS`]'s arguments (D706), the signed ones
    /// sign-extended. Written by gdi32 `lib.rs` `StretchDIBits`; read once
    /// by runtime `paint.rs`, and by gdi32 `record.rs` and `convert.rs` when
    /// it is recorded. Before: a `[u64; 13]` on each side.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StretchDibits {
        pub hdc: u64 = 0,
        pub x: u64 = 8,
        pub y: u64 = 16,
        pub width: u64 = 24,
        pub height: u64 = 32,
        pub src_x: u64 = 40,
        pub src_y: u64 = 48,
        pub src_width: u64 = 56,
        pub src_height: u64 = 64,
        pub bits: u64 = 72,
        pub info: u64 = 80,
        pub usage: u64 = 88,
        pub rop: u64 = 96,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// What [`gdi_ext::BRUSH_PATTERN`] writes before the pixels (P11, D1312):
    /// `mono` 1 for pixels of 0 and 1 (the DC's text and background
    /// colours), `indices` 1 for palette indices; RGB values otherwise.
    /// Written by runtime `gdi_ext.rs`; read by gdi32 `picture.rs`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PatternHead {
        pub width: u32 = 0,
        pub height: u32 = 4,
        pub mono: u32 = 8,
        pub indices: u32 = 12,
    }
}

/// [`GAMEPAD`] selectors (M9 Task 29, D453, D454). `index` is the XInput
/// user index (a DWORD), pointers are the caller's. The value is the
/// DWORD the XInput function returns, with [`gamepad::LAST_ERROR_ZERO`]
/// added when the caller must set the last error to 0 (D453: a 1167 or
/// 4306 answer that queried a slot); the bridge's Win32 error stays 0
/// (the last error left alone), except ERROR_NOACCESS (998) for a guest
/// buffer the runtime could not read or write and ERROR_INVALID_PARAMETER
/// (87) for an unknown selector.
pub mod gamepad {
    /// `[index, out*]`: XInputGetState's 16-byte XINPUT_STATE, without the
    /// Guide button.
    pub const STATE: u64 = 0;
    /// `[index, out*]`: ordinal 100 (XInputGetStateEx): the same 16 bytes,
    /// with the Guide button (0x0400).
    pub const STATE_EX: u64 = 1;
    /// `[index, vibration*]`: XInputSetState; the 4-byte XINPUT_VIBRATION
    /// is read only for a connected slot.
    pub const SET_STATE: u64 = 2;
    /// `[index, flags, out*]`: XInputGetCapabilities' 20-byte
    /// XINPUT_CAPABILITIES.
    pub const CAPS: u64 = 3;
    /// `[index, flags, out*]`: ordinal 108 (XInputGetCapabilitiesEx) after
    /// its first argument was checked: the 32-byte XINPUT_CAPABILITIES_EX.
    pub const CAPS_EX: u64 = 4;
    /// `[index, device type, out*]`: XInputGetBatteryInformation's 2-byte
    /// XINPUT_BATTERY_INFORMATION.
    pub const BATTERY: u64 = 5;
    /// `[index, out*]`: XInputGetKeystroke's 8-byte XINPUT_KEYSTROKE;
    /// `index` may be XUSER_INDEX_ANY (255).
    pub const KEYSTROKE: u64 = 6;
    /// `[index, render*, render count*, capture*, capture count*]`:
    /// XInputGetAudioDeviceIds (counts in WCHARs, u32).
    pub const AUDIO: u64 = 7;
    /// `[enable]`: XInputEnable; with a test script (D454), a nonzero
    /// argument also applies its next step.
    pub const ENABLE: u64 = 8;
    /// Added to the value: the caller sets the last error to 0.
    pub const LAST_ERROR_ZERO: u64 = 1 << 32;
}

/// [`DINPUT`] selectors (M9 Task 30, D460 to D463; `docs/abi.md` "M9
/// DirectInput"). `id` is a device id from [`dinput::CREATE`]. The value's
/// low 32 bits are the HRESULT the method returns; some selectors put a
/// count or an id in the high 32 bits. Structures are Windows' x64
/// layouts. Inputs are read where the arguments point (the caller's or a
/// copy the DLL made); outputs are written to the DLL's own buffer, which
/// the DLL copies to the caller only when the HRESULT says the method
/// wrote (D457's design). The bridge's Win32 error is 0, except
/// ERROR_INVALID_HANDLE (6) for an unknown or stale device id,
/// ERROR_INVALID_PARAMETER (87) for an unknown selector and ERROR_NOACCESS
/// (998) for guest memory the runtime could not read or write.
pub mod dinput {
    /// `[type, flags, legacy, wide, out*, first, capacity]`: EnumDevices'
    /// list. Writes the devices from index `first`, at most `capacity`,
    /// each a full DIDEVICEINSTANCEW (1100 bytes, `wide` 1) or
    /// DIDEVICEINSTANCEA (580); the high half is the number of devices
    /// listed in all. `legacy` 1: the filter and the types are DirectInput
    /// 7's and earlier.
    pub const ENUM: u64 = 0;
    /// `[guid*]`: GetDeviceStatus.
    pub const STATUS: u64 = 1;
    /// `[class guid*, name*, out*]`: FindDevice; `name` is UTF-16, `out`
    /// receives the instance GUID (16 bytes).
    pub const FIND: u64 = 2;
    /// `[guid*, legacy, id]`: CreateDevice (`id` 0), or a device's
    /// Initialize (`id` the device to re-initialize). The high half is the
    /// device id.
    pub const CREATE: u64 = 3;
    /// `[id]`: the device's last Release: it is unacquired and freed.
    pub const CLOSE: u64 = 4;
    /// `[id, wide, size, out*]`: GetDeviceInfo, `size` the caller's
    /// dwSize; writes `size` bytes.
    pub const INFO: u64 = 5;
    /// `[id, size, out*]`: GetCapabilities; writes `size` bytes.
    pub const CAPS: u64 = 6;
    /// `[id, filter, wide, out*, first, capacity]`: EnumObjects' list, as
    /// [`ENUM`]'s: full DIDEVICEOBJECTINSTANCEW (576 bytes) or ...A (316).
    pub const OBJECTS: u64 = 7;
    /// `[id, obj, how, wide, size, out*]`: GetObjectInfo, `size` the
    /// caller's dwSize; writes `size` bytes.
    pub const OBJECT_INFO: u64 = 8;
    /// `[id, DIDATAFORMAT*]`: SetDataFormat (0 for NULL).
    pub const SET_FORMAT: u64 = 9;
    /// `[id, hwnd, flags]`: SetCooperativeLevel.
    pub const SET_COOP: u64 = 10;
    /// `[id, property, header*, out*]`: GetProperty; `property` is the
    /// REFGUID's value (a MAKEDIPROP number, or a GUID's address). Writes
    /// the header's dwSize bytes: the header, then the value.
    pub const GET_PROP: u64 = 11;
    /// `[id, property, header*]`: SetProperty; the value follows the header.
    pub const SET_PROP: u64 = 12;
    /// `[id]`: Acquire.
    pub const ACQUIRE: u64 = 13;
    /// `[id]`: Unacquire.
    pub const UNACQUIRE: u64 = 14;
    /// `[id]`: Poll.
    pub const POLL: u64 = 15;
    /// `[id, size, out*]`: GetDeviceState; writes `size` bytes.
    pub const STATE: u64 = 16;
    /// `[id, record size, out*, count, flags]`: GetDeviceData, `count` the
    /// caller's `*pdwInOut`, `out` 0 for a NULL buffer. Writes the records;
    /// the high half is the count to store back.
    pub const DATA: u64 = 17;
    /// `[id, event handle]`: SetEventNotification.
    pub const NOTIFY: u64 = 18;
    /// `[id]`: SendDeviceData's answer (its count is set to 0 when the
    /// answer is E_NOTIMPL).
    pub const SEND: u64 = 19;

    /// The size [`DATA`] takes and writes for a DIDEVICEOBJECTDATA: x64's,
    /// for a 32-bit DLL too, which drops the high half of each `uAppData`
    /// (the thunk area could not hold every record).
    pub const RECORD: u32 = 24;

    /// The most records one device keeps, whatever DIPROP_BUFFERSIZE asks
    /// (minwine's bound on memory): [`DATA`]'s count never exceeds it, so a
    /// DLL's buffer for this many records takes any answer.
    pub const MAX_RECORDS: u32 = 0x1_0000;
}

pub mod xaudio2 {
    //! [`XAUDIO2`](super::XAUDIO2) selectors (M9 Task 34, D550, D554;
    //! `docs/abi.md`, "M9 XAudio2"). Every
    //! answer is an HRESULT in the low 32 bits and a value in the high 32
    //! (an id, a count or an f32's bits). Engine and voice ids are the
    //! runtime's slot and generation (never a host pointer); program
    //! pointers (callback objects, buffer contexts, the facade's engine
    //! object) are carried as opaque values and never dereferenced by the
    //! host.

    /// `[flags, processor, engine object]`: FAudioCreate; high half the
    /// engine id. The engine object is what the engine callbacks' thunk
    /// gets back.
    pub const ENGINE_CREATE: u64 = 0;
    /// `[engine]`: FAudio_Release, from a thread that runs no pass.
    pub const ENGINE_RELEASE: u64 = 1;
    /// `[engine]`.
    pub const ENGINE_START: u64 = 2;
    /// `[engine]`.
    pub const ENGINE_STOP: u64 = 3;
    /// `[engine, thunk, module]`: on the engine's thread, register its
    /// callback context (D232) for the facade's thunk.
    pub const THREAD_REGISTER: u64 = 4;
    /// `[engine, out*, quanta]`: on the engine's thread, run `quanta`
    /// engine passes into `out` (32-bit float, the mastering voice's
    /// channels interleaved, one quantum after the other).
    pub const PASS: u64 = 5;
    /// `[engine, channels, rate, details flags, out*]`: the mastering voice
    /// at the client's channels and rate; high half its voice id; `out`
    /// gets the voice id and the quantum in frames (two u32).
    pub const MASTER_CREATE: u64 = 6;
    /// `[engine, format*, format bytes, flags, max ratio (f32 bits),
    /// callback object, sends*, send count, chain*, chain count]`: high
    /// half the voice id. The sends are `send count` pairs of u64 `[voice
    /// id, send flags]`; a count of [`SENDS_DEFAULT`] is a NULL list (the
    /// mastering voice). The chain is [`CHAIN`]'s.
    pub const SOURCE_CREATE: u64 = 7;
    /// `[voice]`: from inside a callback on the engine's thread, deferred
    /// to the end of the pass (D550 item 7). `XAUDIO2_E_INVALID_CALL` when
    /// the voice stays (another voice sends to it, D558 item 3).
    pub const VOICE_DESTROY: u64 = 8;
    /// `[voice, out*]`: the 16-byte XAUDIO2_VOICE_DETAILS.
    pub const VOICE_DETAILS: u64 = 9;
    /// `[voice, flags, operation set]`.
    pub const SOURCE_START: u64 = 10;
    /// `[voice, flags, operation set]`.
    pub const SOURCE_STOP: u64 = 11;
    /// `[voice, buffer*, wma*]`: the 44-byte XAUDIO2_BUFFER, its data read
    /// in place (D551).
    pub const SUBMIT: u64 = 12;
    /// `[voice]`.
    pub const FLUSH: u64 = 13;
    /// `[voice, out*, flags]`: the 20-byte XAUDIO2_VOICE_STATE; with
    /// `XAUDIO2_VOICE_NOSAMPLESPLAYED` SamplesPlayed is not written.
    pub const STATE: u64 = 14;
    /// `[voice, volume (f32 bits), operation set]`.
    pub const VOLUME: u64 = 15;
    /// `[voice, ratio (f32 bits), operation set]`.
    pub const FREQ_RATIO: u64 = 16;
    /// `[voice]`: high half the applied ratio's f32 bits.
    pub const FREQ_RATIO_GET: u64 = 17;
    /// `[voice, operation set]`.
    pub const EXIT_LOOP: u64 = 18;
    /// `[voice]`.
    pub const DISCONTINUITY: u64 = 19;
    /// `[engine, operation set]`.
    pub const COMMIT: u64 = 20;
    /// `[engine, on]`: whether the facade has engine callbacks to call.
    pub const ENGINE_EVENTS: u64 = 21;
    /// `[engine, channels, rate, flags, stage, sends*, send count, chain*,
    /// chain count]`: high half the voice id (D558 item 1); the sends as
    /// SOURCE_CREATE's, the chain as [`CHAIN`]'s.
    pub const SUBMIX_CREATE: u64 = 22;
    /// `[voice, sends*, send count]`: SetOutputVoices (D558 item 2).
    pub const OUTPUT_VOICES: u64 = 23;
    /// `[voice, count, levels*, operation set]`: SetChannelVolumes.
    pub const CHANNEL_VOLUMES: u64 = 24;
    /// `[voice, count, out*]`: GetChannelVolumes (nothing written for a
    /// wrong count).
    pub const CHANNEL_VOLUMES_GET: u64 = 25;
    /// `[voice, destination voice id (0: NULL), source channels,
    /// destination channels, levels*, operation set]`: SetOutputMatrix.
    pub const OUTPUT_MATRIX: u64 = 26;
    /// `[voice, destination voice id (0: NULL), source channels,
    /// destination channels, out*]`: GetOutputMatrix.
    pub const OUTPUT_MATRIX_GET: u64 = 27;
    /// `[voice, parameters*, operation set]`: SetFilterParameters (the
    /// 12-byte XAUDIO2_FILTER_PARAMETERS).
    pub const FILTER: u64 = 28;
    /// `[voice, out*]`: GetFilterParameters.
    pub const FILTER_GET: u64 = 29;
    /// `[voice, destination voice id (0: NULL), parameters*, operation
    /// set]`: SetOutputFilterParameters.
    pub const OUTPUT_FILTER: u64 = 30;
    /// `[voice, destination voice id (0: NULL), out*]`:
    /// GetOutputFilterParameters.
    pub const OUTPUT_FILTER_GET: u64 = 31;
    /// `[voice, rate]`: SetSourceSampleRate.
    pub const SOURCE_RATE: u64 = 32;
    /// `[engine, out*]`: the 64-byte XAUDIO2_PERFORMANCE_DATA as the
    /// runtime knows it (D558 item 8; the facade writes the latency and
    /// the glitches).
    pub const PERF: u64 = 33;
    /// `[kind, init*, init bytes]`: one of the DLL's effects
    /// (`xaudio2::effect::Kind::code`, D560 item 1); high half the effect
    /// id. CreateFX's initial parameters are used when their size is the
    /// effect's parameter size.
    pub const EFFECT_CREATE: u64 = 34;
    /// `[effect]`: the program's last reference went; the effect lives on
    /// while a chain holds it.
    pub const EFFECT_RELEASE: u64 = 35;
    /// `[effect]`: high half the number of chains that hold it (0 or 1).
    pub const EFFECT_USES: u64 = 36;
    /// `[effect, out*, bytes]`: IXAPOParameters::GetParameters.
    pub const EFFECT_PARAMS_GET: u64 = 37;
    /// `[effect, params*, bytes]`: IXAPOParameters::SetParameters.
    pub const EFFECT_PARAMS_SET: u64 = 38;
    /// `[voice, chain*, count]`: SetEffectChain; the chain is `count`
    /// triples of u64 `[effect id, initial state, output channels]` (count
    /// 0: no chain).
    pub const CHAIN: u64 = 39;
    /// `[voice, index, enable, operation set]`: EnableEffect (1) or
    /// DisableEffect (0).
    pub const EFFECT_ENABLE: u64 = 40;
    /// `[voice, index]`: high half GetEffectState's BOOL.
    pub const EFFECT_STATE: u64 = 41;
    /// `[voice, index, params*, bytes, operation set]`:
    /// SetEffectParameters.
    pub const EFFECT_SET: u64 = 42;
    /// `[voice, index, out*, bytes]`: GetEffectParameters.
    pub const EFFECT_GET: u64 = 43;
    /// `[mask, speed (f32 bits), out*]`: X3DAudioInitialize's 20-byte
    /// handle into `out`.
    pub const X3D_INIT: u64 = 44;
    /// `[handle*, listener*, emitter*, flags, dsp*]`: X3DAudioCalculate;
    /// S_FALSE when the structures are out of bounds (nothing written).
    pub const X3D_CALC: u64 = 45;
    /// `[voice, index]`: high half the kind of that effect of the voice's
    /// chain (`xaudio2::effect::Kind::code`). A 32-bit program's volume
    /// meter levels hold 4-byte pointers, which `xaudio2_9.dll` widens
    /// before [`EFFECT_GET`] (D1185).
    pub const EFFECT_KIND: u64 = 46;

    /// The send count that stands for a NULL send list (the mastering
    /// voice).
    pub const SENDS_DEFAULT: u64 = u64::MAX;

    /// The thunk's first argument for an engine callback: this plus the
    /// IXAudio2EngineCallback slot. A voice callback's is its
    /// IXAudio2VoiceCallback slot.
    pub const ENGINE_KIND: u64 = 0x100;

    // The bridge records (D715): one definition, written and read by
    // xaudio2_9 (`voice.rs`, `engine.rs`) and the runtime (`xaudio2.rs`,
    // `xaudio2/fx.rs`). Each size and offset is a literal from `docs/abi.md`
    // ("M9 XAudio2"), the offsets both sides wrote and read by hand before.
    // None has a hole: each is written whole.

    crate::abi_struct! {
        #[layout(size = 16, no_padding, plain)]
        /// One entry of a send list ([`SOURCE_CREATE`], [`SUBMIX_CREATE`],
        /// [`OUTPUT_VOICES`]). Before: xaudio2_9 `send_ids`' `[u64; 2]`;
        /// the runtime's `read_sends` (`w(0)`, `w(8)` of each 16 bytes).
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct SendEntry {
            /// The target's voice id.
            pub voice: u64 = 0,
            /// The send's `XAUDIO2_SEND_*` flags.
            pub flags: u64 = 8,
        }
    }

    crate::abi_struct! {
        #[layout(size = 24, no_padding, plain)]
        /// One effect of an effect chain ([`CHAIN`], and the chains of
        /// [`SOURCE_CREATE`] and [`SUBMIX_CREATE`]). Before: xaudio2_9
        /// `chain_ids`' `[u64; 3]`; the runtime's `read_chain` (`24 * i`,
        /// `+ 8`, `+ 16`).
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct ChainEntry {
            /// The effect id.
            pub effect: u64 = 0,
            /// The descriptor's `InitialState` (a BOOL).
            pub initial_state: u64 = 8,
            /// The descriptor's `OutputChannels`.
            pub output_channels: u64 = 16,
        }
    }

    crate::abi_struct! {
        #[layout(size = 8, no_padding, plain)]
        /// What [`MASTER_CREATE`] writes to its `out*`. Before: the runtime's
        /// `master_create` (`out[..4]`, `out[4..]`); xaudio2_9
        /// `cmd_master_create`'s `[u32; 2]`.
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct MasterAnswer {
            /// The mastering voice's id (the answer's high half too).
            pub voice: u32 = 0,
            /// The engine's quantum, in frames.
            pub quantum: u32 = 4,
        }
    }
}

/// [`AUDIO`] selectors (M9 Task 31, D469, D475; `docs/abi.md` "M9 audio
/// service"). The value's low 32 bits are the NTSTATUS; some selectors put
/// a count or a flag in the high 32 bits. The bridge's Win32 error is
/// always 0. `id` is a stream id from [`audio::OPEN`]; `direction` is 0
/// for playback (eRender) and 1 for capture (eCapture). Records are
/// little-endian, at the offsets below; every guest range is reached
/// through the guarded copy (`STATUS_ACCESS_VIOLATION` when it fails).
pub mod audio {
    /// `[]`: start the audio part (idempotent); `STATUS_DEVICE_NOT_CONNECTED`
    /// when it could not start.
    pub const START: u64 = 0;
    /// `[out*, first, count]`: the endpoint table: an [`ENDPOINTS_HEADER`]
    /// header, then the records from index `first`, at most `count` (and
    /// at most [`MAX_RECORDS`]), [`ENDPOINT_SIZE`] bytes each. High half:
    /// the records written.
    pub const ENDPOINTS: u64 = 1;
    /// `[out*, count]`: drain at most `count` (at most [`MAX_RECORDS`])
    /// endpoint notifications, [`NOTIFICATION_SIZE`] bytes each. High half:
    /// the records written, with [`LOST`] when some were dropped.
    pub const NOTIFICATIONS: u64 = 2;
    /// `[event handle]`: the event signalled when a notification is
    /// queued; 0 clears it.
    pub const NOTIFY: u64 = 3;
    /// `[direction, guid*, tag, bits, valid bits, channels, rate, mask]`:
    /// is the format accepted on the endpoint (`guid*` 0: the default)?
    /// `STATUS_NOT_SUPPORTED` with a `REASON_*` in the high half if not.
    pub const FORMAT: u64 = 4;
    /// `[direction, guid*, tag, bits, valid bits, channels, rate, mask,
    /// capacity, event handle, out*]`: open a stream; `out` receives the
    /// [`OPEN_SIZE`]-byte record.
    pub const OPEN: u64 = 5;
    /// `[id]`.
    pub const CLOSE: u64 = 6;
    /// `[id]`: high half 1 when it was stopped.
    pub const START_STREAM: u64 = 7;
    /// `[id]`: high half 1 when it was running.
    pub const STOP_STREAM: u64 = 8;
    /// `[id]`: only when stopped.
    pub const RESET: u64 = 9;
    /// `[id, data*, frames, flags]`: queue `frames` whole or refuse them
    /// (`STATUS_BUFFER_TOO_SMALL`, the padding in the high half).
    pub const WRITE: u64 = 10;
    /// `[id, out*, max frames]`: high half: the frames read, with
    /// [`DISCONTINUITY`].
    pub const READ: u64 = 11;
    /// `[id, out*]`: the [`STATUS_SIZE`]-byte record.
    pub const STATUS: u64 = 12;
    /// `[id, gain, factors*, count]`: `gain` an f32's bits; `count` f32
    /// factors, one per channel, or 0 for none.
    pub const GAIN: u64 = 13;
    /// `[id, event handle]`: the event stream `id`'s relay signals from now
    /// on, replacing OPEN's or an earlier EVENT's; 0 clears it (D478). A
    /// stale id is refused before the handle is looked at; allowed in every
    /// stream state.
    pub const EVENT: u64 = 14;

    /// FORMAT's and OPEN's `tag`: `WAVE_FORMAT_PCM`.
    pub const TAG_PCM: u64 = 1;
    /// FORMAT's and OPEN's `tag`: `WAVE_FORMAT_IEEE_FLOAT`.
    pub const TAG_FLOAT: u64 = 3;
    /// FORMAT's and OPEN's `mask` for a format without one (a plain
    /// WAVEFORMATEX); otherwise the u32 `dwChannelMask`.
    pub const NO_MASK: u64 = 1 << 32;
    /// WRITE's flag: put silence, read nothing (`AUDCLNT_BUFFERFLAGS_SILENT`).
    pub const SILENT: u64 = 1;
    /// In READ's answer: data was discarded before these frames.
    pub const DISCONTINUITY: u64 = 1 << 63;
    /// In NOTIFICATIONS' answer: notifications were dropped; re-list.
    pub const LOST: u64 = 1 << 63;
    /// The count in READ's and NOTIFICATIONS' high half (bits 32 to 62).
    pub const COUNT_MASK: u64 = 0x7FFF_FFFF << 32;

    /// FORMAT's reasons: not one of the accepted encodings.
    pub const REASON_ENCODING: u32 = 1;
    pub const REASON_CHANNELS: u32 = 2;
    pub const REASON_RATE: u32 = 3;
    /// The mask names fewer speakers than there are channels.
    pub const REASON_MASK_TOO_FEW: u32 = 4;
    /// A speaker SDL's layout for the channel count lacks.
    pub const REASON_SPEAKER: u32 = 5;
    /// Two of the mask's speakers take one place in SDL's layout.
    pub const REASON_SAME_PLACE: u32 = 6;

    /// The most records ENDPOINTS and NOTIFICATIONS copy in one call.
    pub const MAX_RECORDS: usize = 64;
    /// The most factors GAIN takes (SDL's layouts end at 7.1).
    pub const MAX_FACTORS: usize = 8;

    /// [`EndpointsHeader`]'s size.
    pub const ENDPOINTS_HEADER: usize = size_of::<EndpointsHeader>();
    /// [`EndpointRecord`]'s size and its name's offset.
    pub const ENDPOINT_SIZE: usize = size_of::<EndpointRecord>();
    pub const ENDPOINT_NAME: usize = offset_of!(EndpointRecord, name);
    /// The name's units in a record, its NUL included.
    pub const NAME_UNITS: usize = 256;
    /// [`NotificationRecord`]'s size.
    pub const NOTIFICATION_SIZE: usize = size_of::<NotificationRecord>();
    /// [`NotificationRecord::kind`].
    pub const KIND_ADDED: u32 = 1;
    pub const KIND_REMOVED: u32 = 2;
    pub const KIND_DEFAULT_CHANGED: u32 = 3;
    pub const KIND_FORMAT_CHANGED: u32 = 4;
    /// [`OpenRecord`]'s size.
    pub const OPEN_SIZE: usize = size_of::<OpenRecord>();
    /// [`StatusRecord`]'s size.
    pub const STATUS_SIZE: usize = size_of::<StatusRecord>();
    /// [`StatusRecord::flags`]: [`StatusRecord::format`] is known.
    pub const STATUS_FORMAT_KNOWN: u32 = 1;

    use core::mem::offset_of;

    use crate::abi::Guid;

    // The records (D709): one definition, written by the runtime's
    // `audio.rs` and parsed by wasapi's `table.rs` and `stream.rs` for
    // mmdevapi. Each size and offset is a literal from `docs/abi.md` ("M9
    // audio service", Records), the offsets both sides wrote and read by
    // hand before. None has a hole: each is written whole.

    crate::abi_struct! {
        #[layout(size = 16, no_padding, plain)]
        /// ENDPOINTS' header (D475 item 5). Before: runtime `endpoints`'
        /// `put64(0)`, `put32(8)`, `put32(12)`; wasapi `table::header`.
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct EndpointsHeader {
            /// The table's generation.
            pub generation: u64 = 0,
            /// The endpoints in the table.
            pub total: u32 = 8,
            /// The records after this header.
            pub written: u32 = 12,
        }
    }

    crate::abi_struct! {
        #[layout(size = 16, no_padding, plain)]
        /// SDL's choice of format for a device (D467), inside
        /// [`EndpointRecord`], [`NotificationRecord`] and [`StatusRecord`].
        /// Before: runtime `put_format`; wasapi `table::device_format`
        /// (channels 4, rate 8, buffer frames 12 from the record's 32).
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct DeviceFormat {
            /// `SDL_AudioFormat`.
            pub sdl_format: u32 = 0,
            pub channels: u32 = 4,
            pub rate: u32 = 8,
            /// SDL's device buffer, in the device's frames.
            pub buffer_frames: u32 = 12,
        }
    }

    crate::abi_struct! {
        #[layout(size = 560, no_padding, plain)]
        /// An endpoint record (D475 item 5). Before: runtime
        /// `endpoint_record`; wasapi `table::endpoint` (16 to 28) and
        /// `table::device_format`; mmdevapi `Table::name` (48).
        #[repr(C)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct EndpointRecord {
            /// The endpoint's stable GUID (D467).
            pub guid: Guid = 0,
            /// 0 playback, 1 capture.
            pub direction: u32 = 16,
            /// 0 active, 1 absent (kept so a GUID keeps resolving).
            pub state: u32 = 20,
            /// 1 for the direction's default.
            pub default: u32 = 24,
            /// The name's full length in UTF-16 units.
            pub name_len: u32 = 28,
            pub format: DeviceFormat = 32,
            /// [`NAME_UNITS`] UTF-16 units, NUL-terminated; a longer name is
            /// cut at 255 units, never inside a surrogate pair.
            pub name: [u16; NAME_UNITS] = 48,
        }
    }

    crate::abi_struct! {
        #[layout(size = 48, no_padding, plain)]
        /// A notification record (D475 item 6). Before: runtime
        /// `notification_record`; wasapi `table::note` (`channels` at 36
        /// for a format change).
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct NotificationRecord {
            /// The table's generation the change made.
            pub generation: u64 = 0,
            pub direction: u32 = 8,
            /// `KIND_*`.
            pub kind: u32 = 12,
            /// The endpoint, or all zero for "no default".
            pub guid: Guid = 16,
            /// SDL's new format for a [`KIND_FORMAT_CHANGED`]; else zero.
            pub format: DeviceFormat = 32,
        }
    }

    crate::abi_struct! {
        #[layout(size = 24, no_padding, plain)]
        /// OPEN's record. Before: runtime `open_record`; wasapi
        /// `stream::opened` (id 0, capacity 8).
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct OpenRecord {
            /// The stream id; 0 when the capacity was refused.
            pub id: u64 = 0,
            /// The capacity granted, or asked for when refused.
            pub capacity: u32 = 8,
            /// The minimum and maximum capacity, written only with
            /// `STATUS_INVALID_BUFFER_SIZE` (else 0).
            pub min: u32 = 12,
            pub max: u32 = 16,
            /// Always 0.
            pub _reserved: u32 = 20,
        }
    }

    crate::abi_struct! {
        #[layout(size = 136, no_padding, plain)]
        /// STATUS's record, in the stream's own frames. Before: runtime
        /// `status_record`; wasapi `stream::status` (4 to 48, 60, 72, 88).
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct StatusRecord {
            pub direction: u32 = 0,
            /// 0 stopped, 1 running, 2 invalidated.
            pub state: u32 = 4,
            /// 0, then one more per RESET.
            pub epoch: u64 = 8,
            pub capacity: u32 = 16,
            /// Playback: written and not yet taken by SDL; capture: ready
            /// to read.
            pub padding: u32 = 20,
            /// Playback: frames written.
            pub written: u64 = 24,
            /// Playback: frames SDL took (the position).
            pub consumed: u64 = 32,
            /// Capture: frames handed to the guest.
            pub delivered: u64 = 40,
            /// Capture: frames SDL captured, discarded ones included.
            pub captured: u64 = 48,
            /// SDL's device buffer frames (no latency).
            pub device_buffer_frames: u32 = 56,
            /// [`STATUS_FORMAT_KNOWN`].
            pub flags: u32 = 60,
            pub format: DeviceFormat = 64,
            /// The latest callback's time, performance-counter units (0
            /// before the first).
            pub last_callback: u64 = 80,
            /// This query's time, performance-counter units.
            pub query_time: u64 = 88,
            /// Exact.
            pub underflows: u64 = 96,
            /// An upper bound.
            pub silent_frames: u64 = 104,
            pub overflows: u64 = 112,
            pub discontinuities: u64 = 120,
            pub reroutes: u64 = 128,
        }
    }

    impl EndpointRecord {
        /// A record of zeros.
        pub const ZERO: EndpointRecord = EndpointRecord {
            guid: Guid { data1: 0, data2: 0, data3: 0, data4: [0; 8] },
            direction: 0,
            state: 0,
            default: 0,
            name_len: 0,
            format: DeviceFormat { sdl_format: 0, channels: 0, rate: 0, buffer_frames: 0 },
            name: [0; NAME_UNITS],
        };
    }
}

/// [`POWER`] selectors (D436).
pub mod power {
    /// `[flags]`: SetThreadExecutionState for the calling thread: the
    /// previous state, or ERROR_INVALID_PARAMETER (87).
    pub const EXECUTION_STATE: u64 = 0;
    /// `[out*]`: GetSystemPowerStatus's 12-byte SYSTEM_POWER_STATUS into
    /// kernelbase's buffer; a bad buffer is ERROR_NOACCESS (998).
    pub const STATUS: u64 = 1;
}

/// [`NETWORK`] selectors (D737).
pub mod network {
    /// `[]`: IsNetworkAlive's `NETWORK_ALIVE_*` flags from the host's
    /// interfaces, 0 for no connection; ERROR_NOT_SUPPORTED (50) when the
    /// host's interfaces cannot be listed.
    pub const ALIVE: u64 = 0;
}

/// [`UNISCRIBE`] selectors (D752 §11). The value is the HRESULT the
/// function returns; the error is ERROR_NOACCESS (998) only when a guest
/// buffer cannot be read or written. A pointer argument of 0 is NULL.
/// Structures are `nt_types::abi`'s `usp10` ones.
pub mod uniscribe {
    /// `[hdc, logfont out*]`: the LOGFONTW (92 bytes) of the DC's current
    /// font, for a new script cache; E_INVALIDARG for a handle that is not
    /// a DC.
    pub const FONT: u64 = 0;
    /// `[chars*, count, max items, control*, state*, items out*, count
    /// out*]`: ScriptItemize.
    pub const ITEMIZE: u64 = 1;
    /// `[logfont*, chars*, count, max glyphs, analysis*, glyphs out*,
    /// clusters out*, visattr out*, count out*]`: ScriptShape with the
    /// cache's font.
    pub const SHAPE: u64 = 2;
    /// `[logfont*, glyphs*, count, visattr*, analysis*, advances out*,
    /// offsets out*, abc out*]`: ScriptPlace with the cache's font.
    pub const PLACE: u64 = 3;
    /// `[chars*, count, logattr out*]`: ScriptBreak.
    pub const BREAK: u64 = 4;
    /// `[count, levels*, visual-to-logical out*, logical-to-visual out*]`:
    /// ScriptLayout.
    pub const LAYOUT: u64 = 5;
    /// `[analysis*, chars, glyphs, glyph widths*, clusters*, widths
    /// out*]`: ScriptGetLogicalWidths.
    pub const LOGICAL_WIDTHS: u64 = 6;
}

/// [`MOUSE`] selectors (D429 to D432).
pub mod mouse {
    /// `[target, hit, flags]`: the calling thread's first pointer record
    /// (a [`super::record::POINTER`] retrieval record) is complete: its
    /// message goes to `target` with hit-test code `hit`; flags
    /// [`COMPLETE_DROP`] drops it (eaten, nowhere, a disabled window).
    pub const COMPLETE: u64 = 0;
    pub const COMPLETE_DROP: u64 = 1;
    /// GetDoubleClickTime.
    pub const GET_DOUBLE_TIME: u64 = 1;
    /// `[ms]`: SetDoubleClickTime.
    pub const SET_DOUBLE_TIME: u64 = 2;
    /// `[hwnd, flags, hover]`: TrackMouseEvent's request (TME_HOVER,
    /// TME_LEAVE, TME_NONCLIENT, TME_CANCEL) for the calling thread (D430).
    /// A missing window is ERROR_INVALID_WINDOW_HANDLE (1400).
    pub const TRACK: u64 = 3;
    /// `[out*]`: TME_QUERY: the calling thread's tracking as three u64
    /// (flags, window, hover time).
    pub const TRACK_QUERY: u64 = 4;
    /// `[POINT*, physical]`: GetCursorPos (the caller's view) or
    /// GetPhysicalCursorPos (`physical` 1); a bad buffer is 998 (D432).
    pub const GET_POS: u64 = 5;
    /// `[x, y, physical]`: SetCursorPos or SetPhysicalCursorPos: a warp
    /// inside the surface the pointer is over, else ERROR_ACCESS_DENIED (5).
    pub const SET_POS: u64 = 6;
    /// `[RECT*]`: ClipCursor; 0 ends the clip (D432).
    pub const CLIP: u64 = 7;
    /// `[RECT*]`: GetClipCursor.
    pub const GET_CLIP: u64 = 8;
    /// `[button]`: the press that ended a menu is not eaten (D446): a new
    /// pointer record of button `button` going down at the current cursor
    /// point, routed as a record is routed now, ahead of the receiving
    /// thread's other input; the button and double-click state stay as
    /// they are. 1 when it was queued, 0 when the pointer is over no
    /// surface of the process.
    pub const REPLAY: u64 = 9;
    /// `[RAWINPUTDEVICE*, count, cbSize]`: RegisterRawInputDevices (D431),
    /// all or nothing; 1, or ERROR_INVALID_PARAMETER (87),
    /// ERROR_INVALID_FLAGS (1004) or ERROR_NOACCESS (998).
    pub const RAW_REGISTER: u64 = 10;
    /// `[RAWINPUTDEVICE*, count*, cbSize]`: GetRegisteredRawInputDevices;
    /// the count, the needed count written on 122 or with no buffer.
    pub const RAW_REGISTERED: u64 = 11;
    /// `[RAWINPUTDEVICELIST*, count*, cbSize]`: GetRawInputDeviceList.
    pub const RAW_DEVICES: u64 = 12;
    /// `[device, command, data*, size*, ansi]`: GetRawInputDeviceInfoW or
    /// (`ansi` 1) GetRawInputDeviceInfoA.
    pub const RAW_DEVICE_INFO: u64 = 13;
    /// `[HRAWINPUT, command, data*, size*, cbSizeHeader]`: GetRawInputData.
    pub const RAW_DATA: u64 = 14;
    /// `[RAWINPUT*, size*, cbSizeHeader]`: GetRawInputBuffer.
    pub const RAW_BUFFER: u64 = 15;
    /// GetLastInputInfo (D798): the message time of the last input event
    /// the process's surfaces received, or of the runtime's start.
    pub const LAST_INPUT: u64 = 16;
    /// `[InjectedInput*, count]`: SendInput (D1208): `count` (at most
    /// [`SEND_MAX`]) of [`super::InjectedInput`], in order. The number
    /// inserted in the low 16 bits; the Win32 error that stopped it (0 for
    /// none) in the high 32; and [`SEND_HELD`] when it stopped after an
    /// event a low-level hook has to see first: the caller asks [`HELD`]
    /// until it is through, then sends the rest.
    pub const SEND_INPUT: u64 = 17;
    /// Is input held for a low-level hook (D442)? 1 or 0.
    pub const HELD: u64 = 18;
    /// `[set, on]`: SwapMouseButton for this process: with `set`, whether the
    /// left and right buttons change places in its messages; the setting
    /// before (D1314).
    pub const SWAP: u64 = 19;
    /// `[x, y, time, MovePoint out*, count, high]`: GetMouseMovePointsEx
    /// (D1317): the newest kept point at (`x`, `y`) and, unless 0, `time`, then
    /// the older ones, at most `count`; their number. `high` 1 has them in
    /// 0 to 65535 over the virtual screen. ERROR_POINT_NOT_FOUND (1171)
    /// without such a point.
    pub const HISTORY: u64 = 20;
    /// `[block]`: BlockInput (D1317) by the calling thread.
    pub const BLOCK: u64 = 21;
    pub const SEND_HELD: u64 = 1 << 16;
    pub const SEND_MAX: usize = 16;
    /// The hover timer's id on the tracked window (consumed by retrieval
    /// like the caret's, D430).
    pub const HOVER_TIMER: u64 = 0xFFFF_0B0E;
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// [`mouse::TRACK_QUERY`]'s answer (D706), all zero when the thread
    /// tracks nothing. Written whole by runtime `mouse.rs`; read by user32
    /// `mouse.rs` `TrackMouseEvent`. Before: a `[u64; 3]` on each side.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TrackState {
        /// The `TME_*` flags.
        pub flags: u64 = 0,
        pub hwnd: u64 = 8,
        /// The hover time; 0 for none.
        pub hover: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// One point of [`mouse::HISTORY`]'s answer (D1317), in one layout for both
    /// widths: MOUSEMOVEPOINT's on x64. Written by runtime `mouse.rs`, read by
    /// user32 `pointer.rs`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MovePoint {
        pub x: i32 = 0,
        pub y: i32 = 4,
        pub time: u32 = 8,
        pub reserved: u32 = 12,
        pub extra: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// One event of [`mouse::SEND_INPUT`] (D1208): an INPUT in one layout for
    /// both widths. Written by user32 `inject.rs`, read by runtime
    /// `inject.rs`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InjectedInput {
        /// `dwExtraInfo`.
        pub extra: u64 = 0,
        /// INPUT_MOUSE (0) or INPUT_KEYBOARD (1).
        pub kind: u32 = 8,
        /// `dwFlags`: MOUSEEVENTF_* or KEYEVENTF_*.
        pub flags: u32 = 12,
        /// The event's time stamp in milliseconds; 0 for the system's.
        pub time: u32 = 16,
        /// A mouse event's `mouseData`; a key's `wVk`.
        pub data: u32 = 20,
        /// A mouse event's `dx`; a key's `wScan`.
        pub x: i32 = 24,
        /// A mouse event's `dy`; 0 for a key.
        pub y: i32 = 28,
    }
}

/// [`IMM`] selectors (D410, D417). A context that is not live is
/// ERROR_INVALID_HANDLE (6) unless said otherwise.
pub mod imm {
    /// `[hwnd]`: ImmGetContext: the window's context, 0 for none, NULL or
    /// the desktop window; a bad window ERROR_INVALID_WINDOW_HANDLE.
    pub const GET_CONTEXT: u64 = 0;
    /// ImmCreateContext.
    pub const CREATE: u64 = 1;
    /// `[ctx]`: ImmDestroyContext: 1, or 0 with no error for a default
    /// context; with a lock outstanding, the block to free (> 1).
    pub const DESTROY: u64 = 2;
    /// `[hwnd, ctx, mode]`: an association of `ctx` (0: none) with the
    /// window; mode bit 1 gives the thread's default context instead, bit
    /// 2 covers the window's descendants too, bit 4 skips windows that
    /// have no context. The window's previous context.
    pub const ASSOCIATE: u64 = 3;
    /// `[ctx]`: the context's window (INPUTCONTEXT.hWnd), refreshed from
    /// the caller's focus window.
    pub const WINDOW: u64 = 4;
    /// `[ctx, block*]`: ImmLockIMC with a fresh 608-byte block: the block
    /// in use (the INPUTCONTEXT written into it at the first lock).
    pub const LOCK: u64 = 5;
    /// `[ctx]`: ImmUnlockIMC: the block to free at the last unlock, else 1;
    /// 0 with no error for a context not locked.
    pub const UNLOCK: u64 = 6;
    /// `[ctx]`: ImmGetIMCLockCount.
    pub const LOCK_COUNT: u64 = 7;
    /// `[ctx, form*]`: ImmGetCompositionWindow: 1, or 0 when never set.
    pub const GET_COMP_FORM: u64 = 8;
    /// `[ctx, form*]`: ImmSetCompositionWindow. The setters answer bit 0
    /// for done and bit N for each WM_IME_NOTIFY(N) to send.
    pub const SET_COMP_FORM: u64 = 9;
    /// `[ctx, index, form*]`: ImmGetCandidateWindow: 1 for an index of 4
    /// or more, the buffer untouched; 0 for a form never set.
    pub const GET_CAND_FORM: u64 = 10;
    /// `[ctx, form*]`: ImmSetCandidateWindow; 0 for an index of 4 or more.
    pub const SET_CAND_FORM: u64 = 11;
    /// `[ctx, logfont*]`: ImmGetCompositionFontW (LOGFONTW).
    pub const GET_FONT: u64 = 12;
    /// `[ctx, logfont*]`: ImmSetCompositionFontW.
    pub const SET_FONT: u64 = 13;
    /// `[ctx]`: ImmGetOpenStatus.
    pub const GET_OPEN: u64 = 14;
    /// `[ctx, open]`: ImmSetOpenStatus.
    pub const SET_OPEN: u64 = 15;
    /// `[ctx, conversion*, sentence*]`: ImmGetConversionStatus (either
    /// pointer may be NULL).
    pub const GET_CONVERSION: u64 = 16;
    /// `[ctx, conversion, sentence]`: ImmSetConversionStatus.
    pub const SET_CONVERSION: u64 = 17;
    /// `[ctx, point*]`: ImmGetStatusWindowPos: 0 when never set.
    pub const GET_STATUS: u64 = 18;
    /// `[ctx, point*]`: ImmSetStatusWindowPos.
    pub const SET_STATUS: u64 = 19;
    /// `[ctx, index, buffer*, length]`: ImmGetCompositionStringW in bytes,
    /// as a sign-extended value: IMM_ERROR_GENERAL (-2) for another index.
    pub const GET_STRING: u64 = 20;
    /// `[hkl]`: ImmIsIME: 1 for a loaded layout.
    pub const IS_IME: u64 = 21;
    /// `[record*]`: the calling thread's next composition event (D418):
    /// 1 with the window, message, wParam and lParam in record slots 1 to
    /// 4, its strings put into its context; 0 when none waits.
    pub const TAKE: u64 = 22;
    /// `[ctx, complete]`: ImmNotifyIME's end of the context's running
    /// composition (D418), SDL's composition cleared: 1 + the result's
    /// first unit (1 for a cancel or an empty result); 0 when no
    /// composition runs.
    pub const END: u64 = 23;

    use crate::abi::InputContext;

    crate::abi_struct! {
        #[layout(size = 64, x86 = 64, no_padding, plain)]
        /// One of [`LockedImc`]'s sub-blocks (D417, D696): `dwSize` 64,
        /// then zero. Written by runtime `imm.rs` `write_block` at the
        /// first lock. Before: nt-layer `imm.rs` `SUB_BLOCK` (64), the size
        /// at 0.
        #[repr(C)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct ImcSubBlock {
            pub size: u32 = 0 | 0,
            pub _rest: [u8; 60] = 4 | 4,
        }
    }

    impl ImcSubBlock {
        /// A fresh sub-block: its size, the rest zero.
        pub const FRESH: ImcSubBlock = ImcSubBlock { size: size_of::<ImcSubBlock>() as u32, _rest: [0; 60] };
    }

    crate::abi_struct! {
        #[layout(size = 608, x86 = 608, no_padding)]
        /// ImmLockIMC's block (D417, D696): allocated and freed by imm32
        /// (608 bytes of the process heap), written by the host (the
        /// [`InputContext`] nt-layer builds, at the first lock and after
        /// every setter; the sub-blocks at the first lock), read by the
        /// program. `hCompStr` to `hPrivate` hold the sub-blocks'
        /// addresses. A 32-bit program's [`InputContext`] is 32 bytes
        /// shorter; its sub-blocks stay at 352 (D1143). Before: nt-layer
        /// `imm.rs` `BLOCK_SIZE` (352 + 4 * 64), which imm32's
        /// `BLOCK_SIZE` (608) repeated.
        #[repr(C)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct LockedImc {
            pub input_context: InputContext = 0 | 0,
            /// The hole after a 32-bit [`InputContext`].
            pub _pad: [u8; crate::pick(0, 32)] = 352 | 320,
            pub sub_blocks: [ImcSubBlock; 4] = 352 | 352,
        }
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// [`imm::TAKE`]'s composition event (D418, D706). Written whole by
    /// runtime `imm.rs` when an event is taken; read by user32 `keyboard.rs`
    /// `send_compositions`. Before: five `u64` slots, a `[u64; 8]` in
    /// user32.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ImeEvent {
        /// Zero.
        pub _reserved: u64 = 0,
        pub hwnd: u64 = 8,
        pub message: u64 = 16,
        pub wparam: u64 = 24,
        pub lparam: u64 = 32,
    }
}

/// [`ACCEL`] selectors (D409, D416). The ANSI forms convert in user32.
pub mod accel {
    /// `[entries*, count]`: CreateAcceleratorTableW: a table of `count`
    /// 6-byte ACCELs kept as given; 0 or less is ERROR_INVALID_PARAMETER.
    pub const CREATE: u64 = 0;
    /// `[table, buffer*, count]`: CopyAcceleratorTableW: with a NULL buffer
    /// the table's count, else the entries copied, at most `count`.
    pub const COPY: u64 = 1;
    /// `[table]`: DestroyAcceleratorTable.
    pub const DESTROY: u64 = 2;
    /// `[resource*, size]`: LoadAccelerators' table of an RT_ACCELERATOR
    /// resource's data, the same one while it lives.
    pub const LOAD: u64 = 3;
}

/// [`KEYBOARD`] selectors (D406).
pub mod keyboard {
    /// `[vk]`: GetKeyState's byte of the calling thread's input state (0
    /// for a value outside 0 to 255).
    pub const GET_KEY_STATE: u64 = 0;
    /// `[vk]`: GetAsyncKeyState: 0x8000 for a key the process saw go down
    /// and not up while it held the keyboard, with 1 for one that went down
    /// since this was last asked for it (D1263).
    pub const GET_ASYNC: u64 = 1;
    /// `[buffer*]`: GetKeyboardState: the input state's 256 bytes.
    pub const GET_STATE: u64 = 2;
    /// `[buffer*]`: SetKeyboardState: replaces them.
    pub const SET_STATE: u64 = 3;
    /// `[thread]`: GetKeyboardLayout: the thread's HKL (0 the caller), 0
    /// for a thread without a message queue (D407).
    pub const GET_LAYOUT: u64 = 4;
    /// `[count, buffer*]`: GetKeyboardLayoutList: the loaded HKLs, at most
    /// `count`; the number written, or with `count` 0 the number loaded.
    pub const LAYOUT_LIST: u64 = 5;
    /// `[buffer*, ansi]`: GetKeyboardLayoutNameW: the active KLID, nine
    /// UTF-16 units with the terminator; with `ansi` 1,
    /// GetKeyboardLayoutNameA's nine bytes (D775).
    pub const LAYOUT_NAME: u64 = 6;
    /// `[klid*, flags]`: LoadKeyboardLayoutW: an HKL; flags outside KLF_*
    /// are ERROR_INVALID_FLAGS.
    pub const LOAD: u64 = 7;
    /// `[hkl, flags]`: ActivateKeyboardLayout's change: the previous HKL,
    /// 0 for a bad one; leaving a layout with AltGr posts its Ctrl's
    /// release to the focus window. user32 sends the notifications.
    pub const ACTIVATE: u64 = 8;
    /// `[hkl]`: UnloadKeyboardLayout: 1 or 0, the last error untouched.
    pub const UNLOAD: u64 = 9;
    /// `[vk, scan, keys*, buffer*, size, flags, hkl]`: ToUnicodeEx (`hkl`
    /// 0 the thread's): the count, -1 for a dead key, as a sign-extended
    /// value.
    pub const TO_UNICODE: u64 = 10;
    /// `[code, mode, hkl]`: MapVirtualKeyExW; another mode than 0 to 4 is
    /// ERROR_INVALID_PARAMETER.
    pub const MAP_VK: u64 = 11;
    /// `[char, hkl]`: VkKeyScanExW: 0xFFFF for a character the layout
    /// cannot type or a bad HKL.
    pub const VK_SCAN: u64 = 12;
    /// `[lparam, buffer*, size]`: GetKeyNameTextW: the units copied (at
    /// most size - 1, then a terminator); 0 for size 0 or 1 or no name.
    pub const KEY_NAME: u64 = 13;
    /// `[hwnd, id, modifiers, vk]`: RegisterHotKey (D798): recorded for
    /// the calling thread, no system-wide key.
    pub const HOTKEY_REGISTER: u64 = 14;
    /// `[hwnd, id]`: UnregisterHotKey (D798).
    pub const HOTKEY_UNREGISTER: u64 = 15;
}

/// [`QUERY`] selectors.
pub mod query {
    /// IsWindow: 1 for a window of this process, 0 (no error) otherwise.
    pub const IS_WINDOW: u64 = 0;
    /// IsWindowVisible: WS_VISIBLE on the window and every ancestor.
    pub const VISIBLE: u64 = 1;
    /// IsWindowEnabled: no WS_DISABLED.
    pub const ENABLED: u64 = 2;
    /// GetWindowThreadProcessId's thread id.
    pub const THREAD: u64 = 3;
    /// GetWindowThreadProcessId's process id.
    pub const PROCESS: u64 = 4;
    /// GetParent: the parent of a child, the owner of a popup, else 0.
    pub const PARENT: u64 = 5;
    /// The control id of a child (GetDlgCtrlID).
    pub const CONTROL_ID: u64 = 6;
}

/// [`FOCUS`] selectors (D367).
pub mod focus {
    /// GetActiveWindow, GetFocus, GetCapture of the calling thread's state.
    pub const GET_ACTIVE: u64 = 0;
    pub const GET_FOCUS: u64 = 1;
    pub const GET_CAPTURE: u64 = 2;
    /// GetForegroundWindow.
    pub const GET_FOREGROUND: u64 = 3;
    /// `[hwnd, plan*]`: SetActiveWindow; the previous active window.
    pub const SET_ACTIVE: u64 = 4;
    /// `[hwnd, plan*]`: SetFocus; the previous focus window.
    pub const SET_FOCUS: u64 = 5;
    /// `[hwnd, plan*, forced]`: SetForegroundWindow (TRUE or FALSE);
    /// `forced` 1 for the user's native choice (no foreground lock).
    pub const SET_FOREGROUND: u64 = 6;
    /// `[hwnd, flags]`: the activation a SetWindowPos with these flags
    /// makes, after WM_WINDOWPOSCHANGING; the value is a plan id.
    pub const POS_ACTIVATE: u64 = 7;
    /// `[hwnd, after_pos]`: the window was hidden or minimized, or is being
    /// destroyed: the activation moves on; the value is a plan id. With
    /// `after_pos` 1 (after any SetWindowPos) nothing happens unless the
    /// window is hidden, minimized or being destroyed.
    pub const LEAVE: u64 = 8;
    /// `[hwnd]`: the focus leaves the window and its descendants
    /// (minimizing, disabling); the value is a plan id.
    pub const DROP_FOCUS: u64 = 9;
    /// `[hwnd]`: the window was restored from minimized; a plan id.
    pub const RESTORED: u64 = 10;
    /// `[plan, record*, WINDOWPOS*]`: the plan's next step, 0 when done.
    /// Record slot 0 is [`STEP_SEND`] (1 hwnd, 2 message, 3 wParam, 4
    /// lParam) or [`STEP_ZTOP`] (1 hwnd, 5 nested; WINDOWPOS filled for
    /// WM_WINDOWPOSCHANGING, then [`ZORDER`]).
    pub const NEXT: u64 = 11;
    /// `[hwnd, nested]`: a z-order step's move to the top; the value is 1
    /// when the order changed (send WM_WINDOWPOSCHANGED, flags 0x1803).
    pub const ZORDER: u64 = 12;
    /// `[hwnd, plan*]`: SetCapture; the previous capture window.
    pub const SET_CAPTURE: u64 = 13;
    /// `[plan*]`: ReleaseCapture.
    pub const RELEASE_CAPTURE: u64 = 14;
    /// `[from, to, attach]`: AttachThreadInput.
    pub const ATTACH: u64 = 15;
    /// `[hwnd, plan*]`: DefWindowProc's WM_CANCELMODE (the window's capture
    /// is released).
    pub const CANCEL_MODE: u64 = 16;
    /// `[hwnd, flags]`: FlashWindowEx's state (D401): the value is 0 when
    /// the window was flashing, else 0x8000 (run r3 desk-flash 32768,
    /// desk-flash-stop 0); FLASHW_STOP (0) ends it, other flags start it
    /// and ask the compositor for attention.
    pub const FLASH: u64 = 17;
    /// `[hwnd]`: LockWindowUpdate (0 unlocks; D401): one window locked at a
    /// time; locking again or unlocking nothing is ERROR_INVALID_PARAMETER.
    pub const LOCK_UPDATE: u64 = 18;
    /// `[thread, out*]`: GetGUIThreadInfo for a thread of this process as a
    /// [`super::ThreadInput`], 0 for the foreground's; ERROR_INVALID_PARAMETER
    /// for one without a queue (D1314).
    pub const THREAD_INPUT: u64 = 19;
    /// `[thread]`: does the thread share its input state with the caller, or
    /// for 0 the caller with any thread (AttachThreadInput; D1314)?
    pub const ATTACHED: u64 = 20;
    /// `[hwnd or 0]`: the caller moves or sizes `hwnd`, or no window any more
    /// (D1314).
    pub const MOVE_SIZE: u64 = 21;

    pub const STEP_SEND: u64 = 1;
    pub const STEP_ZTOP: u64 = 2;
}

/// [`RELATION`] selectors (D366).
pub mod relation {
    /// `[cmd]`: GetWindow.
    pub const GET_WINDOW: u64 = 0;
    /// `[flags]`: GetAncestor.
    pub const ANCESTOR: u64 = 1;
    /// `[child]`: IsChild(hwnd, child).
    pub const IS_CHILD: u64 = 2;
    /// GetLastActivePopup.
    pub const LAST_POPUP: u64 = 3;
    /// `[thread or 0, out*, capacity]`: EnumThreadWindows' (or, for 0,
    /// EnumWindows') windows into out (u64 each); the value is how many
    /// there are; an unknown thread is ERROR_INVALID_PARAMETER.
    pub const TOP_LEVEL: u64 = 4;
    /// `[x, y]`: WindowFromPoint (hwnd unused), in the caller's view.
    pub const FROM_POINT: u64 = 5;
    /// `[x, y, flags]`: ChildWindowFromPointEx (client coordinates).
    pub const CHILD_FROM_POINT: u64 = 6;
    /// `[out*, capacity]`: the direct children in z-order (EnumChildWindows
    /// walks them); the value is how many there are.
    pub const CHILDREN: u64 = 7;
    /// `[out*, capacity]`: the windows `hwnd` owns, in z-order (destroyed
    /// before it, D366); the value is how many there are.
    pub const OWNED: u64 = 8;
    /// `[op]`: the "hidden with its minimized owner" mark: 0 clear, 1 set,
    /// 2 read (D366: SW_PARENTCLOSING and SW_PARENTOPENING).
    pub const OWNER_HIDDEN: u64 = 9;
    /// `[hdc]`: WindowFromDC (hwnd unused, D401): a window DC's window, the
    /// screen DC's desktop window, else 0.
    pub const FROM_DC: u64 = 10;
    /// Is the window being destroyed (1; D1314)?
    pub const DESTROYING: u64 = 11;
    /// `[which, mask, value]`: a number kept for a window of this process, a
    /// [`note`]: its bits in `mask` become `value`'s. The number before
    /// (D1314).
    pub const NOTE: u64 = 12;
}

/// The numbers of [`relation::NOTE`] (D1314).
pub mod note {
    /// The system control the window is, 1 and up in user32's order; 0 none.
    pub const CONTROL: u64 = 0;
    /// SetDialogDpiChangeBehavior's DDC_* flags.
    pub const DIALOG_DPI: u64 = 1;
    /// SetDialogControlDpiChangeBehavior's DCDC_* flags.
    pub const CONTROL_DPI: u64 = 2;
    /// The DPI_HOSTING_BEHAVIOR of the thread that made the window.
    pub const DPI_HOSTING: u64 = 3;
    /// SetWindowFeedbackSetting's answers: bit 2n that FEEDBACK_TYPE n + 1 is
    /// configured, bit 2n + 1 its value.
    pub const FEEDBACK: u64 = 4;
    /// FlashWindow left the caption in the other state (1), and the window was
    /// active then (2).
    pub const FLASHED: u64 = 5;
    /// RegisterTouchWindow's TWF_* flags, and bit 31 (D1317).
    pub const TOUCH: u64 = 6;
    pub const COUNT: usize = 7;
}

pub mod gdi_ext;

/// [`GDI_TEXT`] selectors (D385). Strings are UTF-16 with a count of units.
pub mod gdi_text {
    /// `[LOGFONTW*]`: CreateFontIndirectW.
    pub const CREATE_FONT: u64 = 0;
    /// `[hdc, which, set, value]`: the text colour (0), background colour
    /// (1), background mode (2) or text alignment (3); `set` 1 changes it.
    /// The value is the previous one.
    pub const STATE: u64 = 1;
    /// `[hdc, out*, ansi]`: GetTextMetricsW (60 bytes) or A (56).
    pub const METRICS: u64 = 2;
    /// `[hdc, string*, count, max_extent, fit*, dx*, size*, kerned]`:
    /// GetTextExtentExPointW (`max_extent` -1: no fit asked), `kerned` 1 for
    /// text that is kerned (D1404).
    pub const EXTENT: u64 = 3;
    /// `[hdc, x, y, options, rect*, string*, count, dx*]`: ExtTextOutW, with
    /// [`KERNED`] among the options for text that is kerned.
    pub const OUT: u64 = 4;
    /// Beside the ETO_* options, which have 32 bits: DrawText's text, kerned,
    /// which ExtTextOut's is not (native run 51923981536, D1404).
    pub const KERNED: u64 = 1 << 32;
    /// `[face*, out*, capacity, ex, charset]`: EnumFontFamiliesW's fonts
    /// (`ex` 0; `face` NULL or empty: one per family), or with `ex` 1
    /// EnumFontFamiliesExW's for the lfCharSet `charset` (DEFAULT_CHARSET:
    /// each charset). Up to `capacity` records of [`ENUM_RECORD`] bytes
    /// written; the number there are.
    pub const ENUM: u64 = 5;
    /// One [`ENUM`] record: ENUMLOGFONTEXW (348 bytes), then
    /// NEWTEXTMETRICEXW (100). ENUMLOGFONTW and NEWTEXTMETRICW are their
    /// first 284 and 76 bytes.
    pub const ENUM_RECORD: u64 = 448;
    /// Where NEWTEXTMETRICEXW starts in an [`ENUM`] record.
    pub const ENUM_METRICS: u64 = 348;
    /// `[data*, size, flags]`: AddFontResourceExW's font file, read by
    /// gdi32 through ntdll (D439); `flags` FR_NOT_ENUM (0x20) keeps its
    /// faces out of [`ENUM`]. The number of faces added.
    pub const ADD_FONT: u64 = 6;
    /// `[hdc, string*, count, out*, flags]`: GetGlyphIndicesW; the number
    /// of indices written.
    pub const GLYPH_INDICES: u64 = 7;
    /// `[hdc, char, format, metrics*, size, buffer*, m11, m12, m21, m22]`:
    /// GetGlyphOutlineW with the MAT2's four FIXED values as 16.16
    /// integers; its value, GDI_ERROR (0xFFFFFFFF) with no error code.
    pub const GLYPH_OUTLINE: u64 = 8;
    /// `[hdc, size, out*]`: GetOutlineTextMetricsW; the size needed
    /// (`out` NULL), the bytes copied, or 0.
    pub const OUTLINE_METRICS: u64 = 9;
}

/// [`MENU`] selectors (D370). A menu item is named by `item` and `by`
/// (1: a position, 0: a command id, searched in submenus too); `mii` is a
/// MENUITEMINFOW (cbSize 80 or 72) whose string is UTF-16.
pub mod menu {
    /// `[popup]`: CreateMenu (0) or CreatePopupMenu (1).
    pub const CREATE: u64 = 0;
    /// `[menu]`: DestroyMenu, with its submenus.
    pub const DESTROY: u64 = 1;
    /// `[menu]`: IsMenu (1, or ERROR_INVALID_MENU_HANDLE).
    pub const IS: u64 = 2;
    /// `[menu]`: GetMenuItemCount.
    pub const COUNT: u64 = 3;
    /// `[menu, position]`: GetMenuItemID (-1 for a submenu).
    pub const ITEM_ID: u64 = 4;
    /// `[menu, item, by]`: GetMenuState (-1 for a missing item).
    pub const STATE: u64 = 5;
    /// `[menu, item, by, buffer*, capacity]`: GetMenuStringW (a NULL
    /// buffer: the length).
    pub const STRING: u64 = 6;
    /// `[menu, item, by, mii*]`: InsertMenuItemW (an item or position
    /// past the end appends).
    pub const INSERT: u64 = 7;
    /// `[menu, item, by, mii*, replace]`: SetMenuItemInfoW; `replace` 1 is
    /// ModifyMenu's whole replacement (a submenu replaced is destroyed).
    pub const SET_ITEM: u64 = 8;
    /// `[menu, item, by, mii*]`: GetMenuItemInfoW.
    pub const GET_ITEM: u64 = 9;
    /// `[menu, item, by, destroy]`: DeleteMenu (1) or RemoveMenu (0); the
    /// value is 0 for a missing item, with no error (run r3).
    pub const DELETE: u64 = 10;
    /// `[menu, item, by, check]`: CheckMenuItem; the previous MF_CHECKED.
    pub const CHECK: u64 = 11;
    /// `[menu, first, last, check, by]`: CheckMenuRadioItem.
    pub const RADIO: u64 = 12;
    /// `[menu, item, by, enable]`: EnableMenuItem; the previous
    /// MF_GRAYED | MF_DISABLED.
    pub const ENABLE: u64 = 13;
    /// `[menu, by, flags]`: GetMenuDefaultItem.
    pub const DEFAULT_GET: u64 = 14;
    /// `[menu, item, by]`: SetMenuDefaultItem.
    pub const DEFAULT_SET: u64 = 15;
    /// `[menu, position]`: GetSubMenu.
    pub const SUBMENU: u64 = 16;
    /// `[menu, MENUINFO*]`: GetMenuInfo.
    pub const INFO_GET: u64 = 17;
    /// `[menu, MENUINFO*]`: SetMenuInfo.
    pub const INFO_SET: u64 = 18;
    /// `[hwnd, menu]`: SetMenu's change (user32 then recomputes the frame).
    pub const SET_MENU: u64 = 19;
    /// `[hwnd]`: GetMenu.
    pub const GET_MENU: u64 = 20;
    /// `[hwnd, revert]`: GetSystemMenu.
    pub const SYSTEM: u64 = 21;
    /// `[hwnd, object, item, MENUBARINFO*]`: GetMenuBarInfo.
    pub const BAR_INFO: u64 = 22;
    /// `[template*, size]`: LoadMenu of an RT_MENU template; `[template*, 0,
    /// 1]`: LoadMenuIndirect of one in memory, whose size nobody gives
    /// (D1314).
    pub const LOAD: u64 = 23;
    /// `[hwnd, hdc]`: paint window `hwnd`'s menu bar through its window DC
    /// (DefWindowProc's WM_NCPAINT); 0 when it has none.
    pub const DRAW_BAR: u64 = 24;
    /// `[menu, item, by, checked, unchecked]`: SetMenuItemBitmaps.
    pub const BITMAPS: u64 = 25;
    /// `[hwnd]`: DrawMenuBar's check (ERROR_INVALID_WINDOW_HANDLE); 1 when
    /// the window has a menu bar to recompute.
    pub const HAS_BAR: u64 = 26;
    /// `[owner, menu, begin]`: TrackPopupMenu starts (1) or ends (0) on the
    /// calling thread; a second one on a thread is refused (D386).
    pub const TRACK: u64 = 27;
    /// EndMenu: the calling thread's menu ends at the loop's next look.
    pub const END_MENU: u64 = 28;
    /// 1 when the calling thread's menu was ended (EndMenu, or the native
    /// keyboard focus left the process).
    pub const TRACK_ENDED: u64 = 29;
    /// `[menu, owner]`: a popup menu window's size (its window rectangle):
    /// the width in the high 32 bits, the height in the low.
    pub const POPUP_SIZE: u64 = 30;
    /// `[hwnd, hdc, menu, selected]`: paint popup menu window `hwnd`
    /// through its window DC, item `selected` (-1: none) highlighted.
    pub const DRAW_POPUP: u64 = 31;
    /// `[menu, char]`: the items a key chooses: how many in the high 32
    /// bits, the first's position in the low (-1: none).
    pub const MNEMONIC: u64 = 32;
    /// `[window, menu, x, y]`: the item of popup menu window `window`
    /// (showing `menu`) at screen point (x, y), by the popup layout
    /// (D386, D446); -1 for none.
    pub const POPUP_ITEM_AT: u64 = 33;
    /// `[hwnd, x, y]`: the item of window `hwnd`'s menu bar at screen
    /// point (x, y), by the bar's spans (D370, D446); -1 for none.
    pub const BAR_ITEM_AT: u64 = 34;
    /// `[window, menu, item, RECT*]`: item `item`'s rectangle on screen in
    /// popup menu window `window` (GetMenuItemRect, D446); 0 for a
    /// missing item.
    pub const ITEM_RECT: u64 = 35;
}

/// [`CLIPBOARD`] selectors (D368).
pub mod clipboard {
    /// `[hwnd]`: OpenClipboard.
    pub const OPEN: u64 = 0;
    /// CloseClipboard; the value is the viewer chain's head to send
    /// WM_DRAWCLIPBOARD to after a change (listeners are posted
    /// WM_CLIPBOARDUPDATE by the host), else 0.
    pub const CLOSE: u64 = 1;
    /// `[buffer*, capacity]`: EmptyClipboard; the handles to free (u64
    /// each), the value is how many (user32 asked the owner first, for
    /// WM_DESTROYCLIPBOARD).
    pub const EMPTY: u64 = 2;
    /// `[format, handle, old*]`: SetClipboardData; the value is the
    /// handle; `old` gets the handle replaced (to free).
    pub const SET: u64 = 3;
    /// `[format, rendered, record*]`: GetClipboardData's step: record slot
    /// 0 is 1 (slot 1: the handle), 2 (render: slot 1 the owner, 2 the
    /// format) or 3 (convert: slot 1 the source format, 2 its handle).
    pub const GET: u64 = 4;
    /// The render asked for is over.
    pub const RENDER_DONE: u64 = 5;
    /// `[format, handle]`: a synthesized format user32 made.
    pub const STORE_SYNTH: u64 = 6;
    /// `[format]`: IsClipboardFormatAvailable.
    pub const AVAILABLE: u64 = 7;
    /// CountClipboardFormats.
    pub const COUNT: u64 = 8;
    /// `[previous]`: EnumClipboardFormats.
    pub const ENUM: u64 = 9;
    /// GetClipboardOwner.
    pub const OWNER: u64 = 10;
    /// GetOpenClipboardWindow.
    pub const OPEN_WINDOW: u64 = 11;
    /// GetClipboardSequenceNumber.
    pub const SEQUENCE: u64 = 12;
    /// `[name*]`: RegisterClipboardFormat and RegisterWindowMessage.
    pub const REGISTER: u64 = 13;
    /// `[format, buffer*, count]`: GetClipboardFormatName (UTF-16).
    pub const FORMAT_NAME: u64 = 14;
    /// `[hwnd, add]`: Add/RemoveClipboardFormatListener.
    pub const LISTENER: u64 = 15;
    /// `[hwnd]`: SetClipboardViewer; the previous head.
    pub const SET_VIEWER: u64 = 16;
    /// `[hwnd, next]`: ChangeClipboardChain; the head to tell, or 0.
    pub const CHANGE_CHAIN: u64 = 17;
    /// `[hwnd]`: the window is being destroyed: 1 when it must get
    /// WM_RENDERALLFORMATS first.
    pub const OWNER_DESTROYING: u64 = 18;
    /// `[hwnd]`: its render-all is over (or it had none).
    pub const OWNER_GONE: u64 = 19;
    /// GetClipboardViewer.
    pub const VIEWER: u64 = 20;
    /// Did the opener change the clipboard (CloseClipboard publishes)?
    pub const CHANGED: u64 = 21;
    /// `[format, record*]`: a format's data as it is: slot 0 is 1 (slot 1
    /// a handle), 2 delayed, 3 (slot 1 a handle) made from another format, 0
    /// otherwise.
    pub const PEEK: u64 = 22;
    /// Start a new offer for other clients.
    pub const SNAPSHOT_RESET: u64 = 23;
    /// `[format, bytes*, length, delayed]`: one format of the offer (UTF-16
    /// for CF_UNICODETEXT); a render for another client answers with it.
    pub const SNAPSHOT_ADD: u64 = 24;
    /// `[format]`: read a format of another client's selection; the value
    /// is its size in bytes (text as UTF-16 with a NUL), then [`FETCH_COPY`].
    pub const FETCH: u64 = 25;
    /// `[buffer*]`: the bytes [`FETCH`] read.
    pub const FETCH_COPY: u64 = 26;
    /// `[format, handle]`: the global holding them, the clipboard's.
    pub const STORE_FETCHED: u64 = 27;
    /// `[buffer*, capacity]`: handles to free that another client's
    /// selection released; the value is how many.
    pub const ORPHANS: u64 = 28;
    /// `[format, ok]`: a render for another client ended (with or without
    /// data).
    pub const NATIVE_RENDERED: u64 = 29;
    /// `[format]`: a render for another client begins: the owner may store
    /// without having opened.
    pub const RENDER_BEGIN: u64 = 30;
    /// `[formats*, capacity]`: GetUpdatedClipboardFormats: the formats, as
    /// many as fit, whether the clipboard is open or not; how many there are
    /// (D1314).
    pub const FORMATS: u64 = 31;
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// [`clipboard::GET`]'s next step (D706): `kind` 1 a handle (`first`),
    /// 2 a render (`first` the owner window, `second` the format), 3 a
    /// conversion (`first` the source format, `second` its handle), 4 a
    /// fetch from another client (`first` the format); unused slots 0.
    /// Written whole by runtime `clipboard.rs`; read by user32
    /// `clipboard.rs` `GetClipboardData`. Before: a `[u64; 3]` on each side.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ClipboardStep {
        pub kind: u64 = 0,
        pub first: u64 = 8,
        pub second: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`clipboard::PEEK`]'s answer (D706): `kind` 0 none, 1 a handle, 2
    /// delayed, 3 a handle made from another format (D1414). Written whole by runtime `clipboard.rs`; read by user32
    /// `clipboard.rs` (CloseClipboard's snapshot, `native_render`). Before:
    /// a `[u64; 2]` on each side.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ClipboardPeek {
        pub kind: u64 = 0,
        pub handle: u64 = 8,
    }
}

/// [`CURSOR`] selectors (D369).
pub mod cursor {
    /// `[icon, id]`: LoadCursor(NULL, id) or LoadIcon(NULL, id): the
    /// shared system object.
    pub const SYSTEM: u64 = 0;
    /// `[handle, ICONINFO*]`: GetIconInfo (new bitmaps the caller owns).
    pub const INFO: u64 = 1;
    /// `[handle]`: DestroyCursor and DestroyIcon (TRUE or FALSE).
    pub const DESTROY: u64 = 2;
    /// `[icon, hot x, hot y, width, height, and*, xor*]`: CreateCursor and
    /// CreateIcon (monochrome planes, rows word-aligned).
    pub const CREATE: u64 = 3;
    /// `[ICONINFO*]`: CreateIconIndirect (the bitmaps copied).
    pub const INDIRECT: u64 = 4;
    /// `[handle, cx, cy, shared]`: a copy (CopyImage, LoadImage at a
    /// size); `shared` 1 answers the object itself at its own size.
    pub const COPY: u64 = 5;
    /// `[handle]`: SetCursor; the previous cursor.
    pub const SET: u64 = 6;
    /// GetCursor.
    pub const GET: u64 = 7;
    /// `[show]`: ShowCursor; the new count.
    pub const SHOW: u64 = 8;
    /// `[hdc, x, y, handle, cx, cy, flags]`: DrawIconEx.
    pub const DRAW: u64 = 9;
    /// `[handle]`: 1 for a cursor or icon, 0 (no error) otherwise.
    pub const VALID: u64 = 10;
    /// `[hwnd, which, set, value]`: a window's icon (which: 0 ICON_SMALL,
    /// 1 ICON_BIG, 2 ICON_SMALL2); set 1 stores it and answers the old.
    pub const WINDOW_ICON: u64 = 11;
    /// `[hwnd, bitmap, width, height]`: CreateCaret.
    pub const CARET_CREATE: u64 = 12;
    /// DestroyCaret.
    pub const CARET_DESTROY: u64 = 13;
    /// `[hwnd, show]`: ShowCaret (1) and HideCaret (0).
    pub const CARET_SHOW: u64 = 14;
    /// `[x, y]`: SetCaretPos.
    pub const CARET_SET_POS: u64 = 15;
    /// `[POINT*]`: GetCaretPos.
    pub const CARET_GET_POS: u64 = 16;
    /// `[bits*, size, icon, cx, cy]`: CreateIconFromResourceEx of an icon
    /// or cursor image (a cursor's starts with its hot spot); cx and cy 0
    /// keep its size.
    pub const FROM_RESOURCE: u64 = 17;
    /// `[mode, hwnd, record*]`: the caret's drawing: mode 0 erase it, 1
    /// blink, 2 draw it, 3 erase it if it is in `hwnd`; the value is 1 when
    /// user32 inverts record slots 1 to 4 (x, y, width, height) in the
    /// window of slot 0, which holds the caret's window in any case.
    pub const CARET_INVERT: u64 = 18;
    /// The caret's blink timer on its window (a timer id the program never
    /// sees: retrieval hands it out as a [`super::record::CARET`] record).
    pub const CARET_TIMER: u64 = 0xFFFF_CA7E;
    /// `[0, id]` a system bitmap (OBM_*), `[1, bits*, size]` a packed DIB
    /// (an RT_BITMAP resource): a new 32-bpp device bitmap.
    pub const BITMAP: u64 = 19;
    /// GetCursorInfo's display state (D798): ShowCursor's count.
    pub const SHOW_COUNT: u64 = 20;
    /// Where an icon or cursor was loaded from (D1314): `[handle, 0, module,
    /// name]` sets it (`name` an integer resource's id or a UTF-16 string);
    /// `[handle, 1, units*]` answers the module (0: the system's, or none) and
    /// writes the name, 260 units with its end; `[handle, 2]` answers the id,
    /// with bit 32 for a system image.
    pub const ORIGIN: u64 = 21;
    /// `[id, handle]`: SetSystemCursor: the system cursor `id` looks like
    /// `handle` from now on, which is destroyed (D1314).
    pub const REPLACE: u64 = 22;
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// [`cursor::CARET_INVERT`]'s record (D706): the caret's window and the
    /// rectangle to invert in it, sign-extended (the width at least 1).
    /// Written whole by runtime `cursor.rs`, whether or not the caret flips;
    /// read by user32 `cursor.rs` `caret_paint`. Before: five `u64` slots, a
    /// `[u64; 8]` in user32.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CaretRecord {
        pub hwnd: u64 = 0,
        pub x: u64 = 8,
        pub y: u64 = 16,
        pub width: u64 = 24,
        pub height: u64 = 32,
    }
}

/// [`CLASS`] selectors (D366).
pub mod class {
    /// `[hwnd, buffer*, count]`: GetClassName in UTF-16: at most `count - 1`
    /// units and a NUL; the value is the units copied; `count` 0 is
    /// ERROR_INSUFFICIENT_BUFFER.
    pub const NAME: u64 = 0;
    /// `[instance, name or atom, WNDCLASSEXW*, flags]`: GetClassInfoEx: every
    /// field but cbSize and lpszClassName; the value is the class atom.
    /// `flags`: [`INFO_ANSI`], [`INFO_CREATE`].
    pub const INFO: u64 = 1;
    /// lpfnWndProc is for an ANSI caller (D1103).
    pub const INFO_ANSI: u64 = 1;
    /// The class CreateWindowEx would take: a NULL instance finds a class of
    /// any, and hInstance is the class's own (D1103).
    pub const INFO_CREATE: u64 = 2;
    /// `[parent, after, class or 0, title* or 0]`: FindWindowEx (parent 0:
    /// the top-level windows); the value is the window or 0.
    pub const FIND: u64 = 2;
    /// `[hwnd, id]`: GetDlgItem.
    pub const DLG_ITEM: u64 = 3;
}

/// [`PROP`] selectors (D366).
pub mod prop {
    /// GetProp: the value.
    pub const GET: u64 = 0;
    /// `[value]`: SetProp.
    pub const SET: u64 = 1;
    /// RemoveProp: the value removed.
    pub const REMOVE: u64 = 2;
    /// `[out*, capacity]` (name unused): the properties, newest first, a
    /// [`super::PropEntry`] each; the value is how many there are.
    pub const LIST: u64 = 3;
    /// `[buffer*, capacity]` (name: a string atom): the atom's name with a
    /// NUL, at most `capacity` units; the value is its length.
    pub const ATOM_NAME: u64 = 4;
}

/// [`ATOM`] selectors (D862): `[selector, table, ...]`, the table
/// [`atom::LOCAL`] or [`atom::GLOBAL`].
pub mod atom {
    /// The process's local atom table (`AddAtom`).
    pub const LOCAL: u64 = 0;
    /// The process's global atom table (`GlobalAddAtom`), which window
    /// properties' names share (D378).
    pub const GLOBAL: u64 = 1;
    /// `[name, units]`: AddAtom. `name` is an atom when at most 0xFFFF,
    /// else the address of `units` UTF-16 units (no NUL). The value is the
    /// atom.
    pub const ADD: u64 = 0;
    /// `[name, units]`: FindAtom, as [`ADD`] without adding.
    pub const FIND: u64 = 1;
    /// `[atom]`: DeleteAtom; the value is 0.
    pub const DELETE: u64 = 2;
    /// `[atom, buffer*]`: the atom's name (`#n` for an integer atom) and a
    /// NUL into a buffer of [`NAME_UNITS`] units; the value is its length.
    pub const NAME: u64 = 3;
    /// `[atom]`: a string atom's references, with [`PINNED`] for one that is
    /// never removed (D1301).
    pub const COUNT: u64 = 4;
    pub const PINNED: u64 = 1 << 32;
    /// `[buffer*, room]`: the string atoms in order, as many `u16`s as the
    /// buffer has room for; the value is how many there are (D1301).
    pub const LIST: u64 = 5;
    /// The units of [`NAME`]'s buffer: the longest name and its NUL.
    pub const NAME_UNITS: usize = 256;
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// One property of [`prop::LIST`]'s list (D694). Written by runtime
    /// `focus.rs` `prop_op`; read by user32 `props.rs` `enum_props`.
    /// Before: 16 bytes at `16 * i` (atom), `16 * i + 8` (value).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PropEntry {
        /// The name's `ATOM`, zero-extended.
        pub atom: u64 = 0,
        pub value: u64 = 8,
    }
}

/// [`TEXT`] selectors. The text is UTF-16; user32 converts for ANSI.
pub mod text {
    /// `[ptr or 0]`: set the text (a NUL-terminated string, 0 for empty).
    pub const SET: u64 = 0;
    /// `[buffer, count]`: copy at most `count - 1` units and a NUL; the
    /// value is the units copied (0 and nothing written for count 0).
    pub const GET: u64 = 1;
    /// The text's length in units.
    pub const LENGTH: u64 = 2;
}

/// [`DPI`] selectors.
pub mod dpi {
    /// GetThreadDpiAwarenessContext.
    pub const THREAD: u64 = 0;
    /// `[ctx]`: SetThreadDpiAwarenessContext; the old value.
    pub const SET_THREAD: u64 = 1;
    /// `[ctx]`: SetProcessDpiAwarenessContext.
    pub const SET_PROCESS: u64 = 2;
    /// `[value]`: shcore's SetProcessDpiAwareness (an HRESULT).
    pub const SET_SHCORE: u64 = 3;
    /// SetProcessDPIAware.
    pub const SET_AWARE: u64 = 4;
    /// GetProcessDpiAwareness's value of this process.
    pub const PROCESS: u64 = 5;
    /// `[ctx]`: IsValidDpiAwarenessContext.
    pub const VALID: u64 = 6;
    /// `[ctx]`: GetAwarenessFromDpiAwarenessContext.
    pub const AWARENESS: u64 = 7;
    /// `[ctx]`: GetDpiFromDpiAwarenessContext.
    pub const CONTEXT_DPI: u64 = 8;
    /// `[a, b]`: AreDpiAwarenessContextsEqual.
    pub const EQUAL: u64 = 9;
    /// `[hwnd]`: GetWindowDpiAwarenessContext.
    pub const WINDOW: u64 = 10;
    /// `[hwnd]`: GetDpiForWindow.
    pub const WINDOW_DPI: u64 = 11;
    /// GetDpiForSystem.
    pub const SYSTEM: u64 = 12;
    /// `[awareness + 1 or 0, gdi scaling]`: the manifest's, at user32's attach.
    pub const MANIFEST: u64 = 13;
    /// `[hwnd]`: EnableNonClientDpiScaling.
    pub const NONCLIENT: u64 = 14;
    /// `[hwnd]`: before a window procedure the system calls, the thread
    /// takes the window's context; the old context to restore with
    /// [`SET_THREAD`] afterwards, or 0 when they were the same.
    pub const ENTER: u64 = 15;
    /// `[hwnd, POINT*]`: LogicalToPhysicalPointForPerMonitorDPI (D798):
    /// the point from the window's view to physical coordinates; 0 for a
    /// bad window.
    pub const LOGICAL_TO_PHYSICAL: u64 = 16;
    /// `[hwnd, POINT*]`: PhysicalToLogicalPointForPerMonitorDPI (D798).
    pub const PHYSICAL_TO_LOGICAL: u64 = 17;
    /// `[set, value]`: the caller's DPI_HOSTING_BEHAVIOR; with `set`, it
    /// becomes `value`, and the one before is the answer (D1314).
    pub const HOSTING: u64 = 18;
    /// The process's own DPI_AWARENESS_CONTEXT, whatever its threads set
    /// (D1314).
    pub const PROCESS_CONTEXT: u64 = 19;
    /// The system DPI at that context: 96 for an unaware process.
    pub const PROCESS_DPI: u64 = 20;
}

/// SetWindowPos steps ([`POS_BEGIN`] to [`POS_DEFAULT`]).
pub mod pos {
    /// Send WM_WINDOWPOSCHANGING.
    pub const CHANGING: u64 = 1;
    /// Send WM_GETMINMAXINFO (then [`super::POS_CALC`] with it).
    pub const MINMAX: u64 = 2;
    /// Send WM_NCCALCSIZE(TRUE).
    pub const NCCALC: u64 = 4;
    /// Nothing changes: stop.
    pub const DONE: u64 = 8;
    /// Send WM_NCPAINT and WM_ERASEBKGND now.
    pub const ERASE: u64 = 16;
    /// Send WM_WINDOWPOSCHANGED.
    pub const CHANGED: u64 = 32;
    /// DefWindowProc sends WM_MOVE.
    pub const MOVE: u64 = 64;
    /// DefWindowProc sends WM_SIZE.
    pub const SIZE: u64 = 128;
    /// A child moved, shown or hidden: send the parent's WM_ERASEBKGND now
    /// (M9 Task 26, D366).
    pub const PARENT_ERASE: u64 = 1024;
    /// SetWindowPos's source bits: a program (0), the compositor (1),
    /// ShowWindow (2).
    pub const FROM_COMPOSITOR: u64 = 1;
    pub const FROM_SHOW: u64 = 2;
}

/// ShowWindow's plan bits ([`SHOW_PLAN`]).
pub mod show {
    /// Send WM_SHOWWINDOW(wParam = [`VISIBLE`] set).
    pub const SHOWWINDOW: u64 = 1;
    pub const VISIBLE: u64 = 2;
    /// Send WM_QUERYOPEN first (restoring a minimized window).
    pub const QUERYOPEN: u64 = 4;
    /// Send WM_GETMINMAXINFO first (maximizing; then [`super::SHOW_PLAN`]
    /// again with the MINMAXINFO in record slot 6).
    pub const MINMAX: u64 = 8;
    /// Then SetWindowPos with record slots 1 to 5.
    pub const SETPOS: u64 = 16;
    /// Nothing to do.
    pub const NOTHING: u64 = 32;
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// One monitor of [`MONITORS`]' list (D706). Written by runtime
    /// `geometry.rs` `monitors_call`, the first `min(count, capacity)`
    /// entries; read by user32 `geometry.rs` `EnumDisplayMonitors`. Before:
    /// 24 bytes at `24 * i` (handle, then the RECT's bytes), a
    /// `[u64; 3 * 16]` in user32.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MonitorEntry {
        /// The `HMONITOR`.
        pub monitor: u64 = 0,
        /// Its rectangle in the caller's view, clipped.
        pub rect: crate::abi::Rect = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// [`ADJUST`]'s answer (D694's shorter answers, D706): the frame's
    /// thickness on each side, sign-extended. Written whole by runtime
    /// `geometry.rs` `adjust_call`; read by user32 `geometry.rs` `adjust`.
    /// Before: record slots 0 to 3.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FrameSides {
        pub left: u64 = 0,
        pub top: u64 = 8,
        pub right: u64 = 16,
        pub bottom: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// [`SHOW_PLAN`]'s plan ([`ShowPlan::step`]): the [`show`] bits and the
    /// SetWindowPos that follows, its coordinates sign-extended. Written
    /// whole by runtime `geometry.rs` `show_plan`. Before: record slots 0
    /// to 5.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ShowStep {
        /// [`show`] bits.
        pub bits: u64 = 0,
        pub x: u64 = 8,
        pub y: u64 = 16,
        pub cx: u64 = 24,
        pub cy: u64 = 32,
        /// The `SWP_*` flags.
        pub flags: u64 = 40,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// [`SHOW_PLAN`]'s record (D694's shorter answers, D706), a zeroed
    /// local of user32 `geometry.rs` `show_window`. The host writes `step`
    /// alone and only reads `minmax`. Before: record slots 0 to 6.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ShowPlan {
        pub step: ShowStep = 0,
        /// For the second call of a maximize ([`show::MINMAX`]): the
        /// MINMAXINFO user32 had WM_GETMINMAXINFO fill; 0 otherwise.
        pub minmax: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// WM_MOVE's and WM_SIZE's parameters, the answer of [`POS_DEFAULT`]
    /// and [`CREATE_GEOMETRY`]'s step 2 (D694's shorter answers, D706).
    /// Written whole by runtime `geometry.rs` (`pos_default`,
    /// `create_geometry`); read by user32 `geometry.rs`
    /// `default_poschanged` and `lib.rs`'s window creation. Before: record
    /// slots 0 to 3.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MoveSize {
        /// Zero.
        pub _reserved: u64 = 0,
        /// WM_MOVE's lParam: the client's screen position.
        pub move_lparam: u64 = 8,
        /// WM_SIZE's wParam (SIZE_RESTORED, SIZE_MINIMIZED, SIZE_MAXIMIZED).
        pub size_wparam: u64 = 16,
        /// WM_SIZE's lParam: the client's size.
        pub size_lparam: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// [`DPI_CHANGE`]'s answer (D694's shorter answers, D706). Written
    /// whole by runtime `geometry.rs` `dpi_change`; read by user32
    /// `geometry.rs` `serve_private`. Before: record slots 0 to 2.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DpiChange {
        /// Zero.
        pub _reserved: u64 = 0,
        /// The new DPI.
        pub dpi: u64 = 8,
        /// 1 for a per-monitor v2 window (WM_GETDPISCALEDSIZE first).
        pub per_monitor_v2: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`CREATE_GEOMETRY`] step 0's addresses (D694, D706): a local of
    /// user32 `lib.rs`'s window creation, read by runtime `geometry.rs`
    /// `create_geometry`. Before: a `[u64; 2]` and `at`, `at + 8`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CreateGeometry {
        /// The RECT the window rectangle goes into.
        pub rect: u64 = 0,
        /// The MINMAXINFO WM_GETMINMAXINFO filled, or 0.
        pub minmax: u64 = 8,
    }
}

/// What a [`private::DDE`] record is for.
pub mod dde {
    /// A message the receiver's thread finds in its queue.
    pub const POSTED: u64 = 0;
    /// WM_DDE_INITIATE, or the WM_DDE_ACK that answers it: sent.
    pub const SENT: u64 = 1;
    /// To a DDEML instance: a service name was registered.
    pub const REGISTERED: u64 = 2;
    /// To a DDEML instance: a service name was unregistered.
    pub const UNREGISTERED: u64 = 3;
}

/// Private sent work the host queues on a window's thread (notify sends of
/// these message numbers; user32 handles them instead of the procedure).
pub mod private {
    /// The compositor shows the window on another output: SetWindowPos
    /// (wParam = x | y << 32 in the window's view) onto that monitor, its
    /// size kept (a per-monitor window's size is its WM_DPICHANGED's).
    pub const GEOMETRY: u32 = 0x7FFF_0001;
    /// The window's monitor DPI changed ([`super::DPI_CHANGE`]).
    pub const DPI_CHANGED: u32 = 0x7FFF_0002;
    /// ShowWindowAsync(wParam).
    pub const SHOW: u32 = 0x7FFF_0003;
    /// M9 Task 26 (D368): another client reads delayed format wParam of
    /// the clipboard this window owns: send WM_RENDERFORMAT and pass the
    /// data on (CLIPBOARD selectors SNAPSHOT_ADD, NATIVE_RENDERED).
    pub const CLIP_RENDER: u32 = 0x7FFF_0009;
    /// The compositor minimized (1), maximized (2) or restored (0) it.
    pub const STATE: u32 = 0x7FFF_0004;
    /// A SetWindowPos from another thread of the process (a sync send;
    /// lParam points at its six arguments in the sender's memory).
    pub const SETPOS: u32 = 0x7FFF_0005;
    /// The compositor resized the window: a size only, as [`GEOMETRY`]'s
    /// (the host reads the size again when user32 does it).
    pub const SIZE: u32 = 0x7FFF_0006;
    /// M9 Task 26 (D367): the user focused this toplevel natively; it
    /// becomes the foreground window (SetForegroundWindow without the lock,
    /// or its last active popup when it is disabled).
    pub const FOREGROUND: u32 = 0x7FFF_0007;
    /// Send the steps of plan wParam (activation work the host made, such
    /// as the foreground leaving the process).
    pub const PLAN: u32 = 0x7FFF_0008;
    /// M9 Task 27 (D410, D418): composition events wait for this
    /// window's thread; user32 takes them (IMM selector TAKE) and sends
    /// them.
    pub const IME: u32 = 0x7FFF_000A;
    /// M9 Task 46 (D442): a low-level hook call for held input (a sync
    /// send from the host to the installing thread, window 0): wParam the
    /// held event
    /// ([`super::hook::LL_EVENT`]); the hook's result is the reply.
    pub const HOOK_LL: u32 = 0x7FFF_000B;
    /// M9 Task 46 (D442): a low-level hook call forwarded by another
    /// thread ([`super::hook::FORWARD`]): wParam the block in the sender's
    /// memory.
    pub const HOOK_FORWARD: u32 = 0x7FFF_000C;
    /// D1314: a power setting registered for this window (`wparam`: its place
    /// in user32's list): user32 sends its value in a WM_POWERBROADCAST.
    pub const POWER: u32 = 0x7FFF_000D;
    /// P13 (D1316): a WM_DDE_* message for a window of another process. As
    /// WM_COPYDATA's, wParam is the sending window and lParam a
    /// COPYDATASTRUCT, whose data crosses: `dwData` one of [`super::dde`],
    /// the data a record of `crates/dde`.
    pub const DDE: u32 = 0x7FFF_000E;
    /// P13 (D1316): a WinEvent for the thread that hooked it, sent to its
    /// message-only window. From a window of the process wParam is the hook
    /// and lParam a heap block with a [`crate::winevent::Event`], the
    /// receiver's to free; from another process wParam is 0 and lParam a
    /// COPYDATASTRUCT whose data is one.
    pub const WIN_EVENT: u32 = 0x7FFF_000F;
    /// D1499: a new style (wParam: `GWL_STYLE` or `GWL_EXSTYLE`) for the window from
    /// another thread of the process (a sync send; lParam points at it in the sender's
    /// memory): the window's own thread sends WM_STYLECHANGING and WM_STYLECHANGED.
    pub const STYLE: u32 = 0x7FFF_0010;
    /// The first private message number.
    pub const FIRST: u32 = 0x7FFF_0000;
}

crate::abi_struct! {
    #[layout(size = 96, no_padding, plain)]
    /// The call's arguments (D694): twelve slots, those an operation does
    /// not use zero. Written on its stack by each guest DLL's bridge
    /// wrapper (user32, gdi32, shcore, imm32, kernelbase `power.rs`,
    /// xinput1_4, dinput-core, mmdevapi, xaudio2_9); read once by nt-abi
    /// `window.rs` `decode`. Before: `ARG_BYTES` (96) and a `[u64; 12]` in
    /// each wrapper.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowCall {
        pub args: [u64; 12] = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// The call's result (D694). Written whole by runtime `windows.rs`
    /// `window_request`; read by the wrappers that wrote the
    /// [`WindowCall`]. Before: `RESULT_BYTES` (16) and a `[u64; 2]` in
    /// each wrapper.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowResult {
        /// The operation's value.
        pub value: u64 = 0,
        /// A Win32 error; 0 leaves the last error as it is.
        pub error: u32 = 8,
        /// Always 0.
        pub reserved: u32 = 12,
    }
}

/// The record user32 passes for answers with more than one value: eight
/// little-endian u64 slots in a zeroed local of user32 (D694). Each arm
/// gives the slots its own meaning and has its own struct, all 64 bytes:
/// [`MessageRecord`] (the message arm, [`record`]'s kinds), [`HookStep`],
/// [`FocusStep`] and [`PaintRecord`]. The geometry answers that write fewer
/// slots (D694's "shorter answers") stay slots.
pub mod record {
    pub const EMPTY: u64 = 0;
    pub const MESSAGE_KIND: u64 = 1;
    /// Sent work: call PROC(HWND, MESSAGE, WPARAM, LPARAM), then RECEIVED.
    pub const SENT: u64 = 2;
    /// A callback result: call PROC(HWND, MESSAGE, EXTRA, LPARAM=result).
    pub const CALLBACK: u64 = 3;
    /// A send ended: EXTRA is its result.
    pub const DONE: u64 = 4;
    /// A send to a window of this thread: call PROC yourself.
    pub const LOCAL: u64 = 5;
    /// A send that waits: EXTRA is its id, for SEND_WAIT.
    pub const PENDING: u64 = 6;
    /// A notify or callback send queued on another thread.
    pub const QUEUED: u64 = 7;
    /// DispatchMessage of a WM_TIMER with a registered procedure: call
    /// PROC(HWND, WM_TIMER, WPARAM, time) under the timer guard.
    pub const TIMER: u64 = 8;
    /// The caret's blink is due (M9 Task 26, D369): user32 blinks it and
    /// retrieves again.
    pub const CARET: u64 = 9;
    /// A pointer record to complete (M9 Task 28, D430): HWND the top-level
    /// window SDL gave it to (or the capture window), MESSAGE the message
    /// to start from, WPARAM its wParam (buttons, an X button or the wheel's
    /// delta), LPARAM the screen point in the thread's view, FLAGS
    /// [`FLAG_CAPTURED`], EXTRA GetMessageExtraInfo's value. user32 hit
    /// tests, activates, sends WM_SETCURSOR, answers with
    /// [`super::mouse::COMPLETE`] and retrieves again.
    pub const POINTER: u64 = 10;
    pub const FLAG_CAPTURED: u64 = 4;
    /// M9 Task 46 (D442): GetMessage asked to be told (its seventh slot)
    /// and is about to wait: user32 calls WH_FOREGROUNDIDLE and retrieves
    /// again without asking.
    pub const IDLE: u64 = 11;
    /// A [`MESSAGE_KIND`] record of hardware input (a key or mouse message
    /// from the input list, D442): EXTRA is GetMessageExtraInfo's value.
    pub const FLAG_INPUT: u64 = 8;

    pub const FLAG_UNICODE: u64 = 1;
    pub const FLAG_ANSI_SOURCE: u64 = 2;
    /// A [`LOCAL`] or [`SENT`] record whose procedure user32 calls next:
    /// the calling thread is in the window's DPI awareness context already,
    /// so entering it would change nothing (D339, D600). user32 enters it
    /// itself when a hook ran in between.
    pub const FLAG_SAME_DPI: u64 = 16;
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// The record's message arm (D694): [`record`]'s kinds. Written whole by
    /// runtime `windows.rs` `write_record` (PEEK and GET, SEND, SEND_WAIT,
    /// DISPATCH, PROC, CALL_PROC) and runtime `hooks.rs` (`hook::FORWARD`'s
    /// pending send); read by user32 `lib.rs`, `hooks.rs` and `mouse.rs`.
    /// Before: `record::{KIND 0, HWND 8, MESSAGE 16, WPARAM 24, LPARAM 32,
    /// PROC 40, FLAGS 48, EXTRA 56}` and a `[u64; 8]` on each side.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MessageRecord {
        /// One of [`record`]'s kinds.
        pub kind: u64 = 0,
        pub hwnd: u64 = 8,
        pub message: u64 = 16,
        pub wparam: u64 = 24,
        /// A pending send's deadline.
        pub lparam: u64 = 32,
        pub proc: u64 = 40,
        /// [`record::FLAG_UNICODE`] and the other flags; a pending send's
        /// SMTO_BLOCK.
        pub flags: u64 = 48,
        /// A send's id, a callback's data, a reply's result, the input's
        /// extra information.
        pub extra: u64 = 56,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// The record's hook arm (D694): a chain step of [`hook::BEGIN`],
    /// [`hook::BEGIN_AT`] and [`hook::NEXT`]. Written whole by runtime
    /// `hooks.rs` `write_step`; read by user32 `hooks.rs` (`run`,
    /// `forward`). Before: a `[u64; 8]` on each side, slot 0 the procedure
    /// to slot 6 the frame flag, slot 7 zero (the character sets since
    /// D1085).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HookStep {
        pub proc: u64 = 0,
        /// The HHOOK.
        pub hook: u64 = 8,
        /// The installing thread.
        pub thread: u64 = 16,
        /// The install sequence.
        pub sequence: u64 = 24,
        /// 1 for a global hook.
        pub global: u64 = 32,
        /// The `WH_*` type, sign-extended.
        pub id: u64 = 40,
        /// 1 when a call frame was pushed (the hook runs on this thread);
        /// 0 for another thread's low-level hook, to forward.
        pub pushed: u64 = 48,
        /// [`hook::TEXT_ANSI`] and [`hook::TEXT_FROM_ANSI`].
        pub text: u64 = 56,
    }
}

crate::abi_struct! {
    #[layout(size = 72, no_padding, plain)]
    /// [`focus::THREAD_INPUT`]'s answer (D1314). Written whole by runtime
    /// `focus.rs`; read by user32 `query.rs` GetGUIThreadInfo.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ThreadInput {
        /// GUI_CARETBLINKING, GUI_INMOVESIZE, GUI_INMENUMODE and
        /// GUI_POPUPMENUMODE.
        pub flags: u64 = 0,
        pub active: u64 = 8,
        pub focus: u64 = 16,
        pub capture: u64 = 24,
        pub menu_owner: u64 = 32,
        pub move_size: u64 = 40,
        pub caret: u64 = 48,
        /// In `caret`'s client.
        pub caret_rect: crate::abi::Rect = 56,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// The record's focus plan arm (D694): one step of [`focus::NEXT`].
    /// Written whole by runtime `focus.rs`; read by user32 `focus.rs`
    /// `send_steps`. Before: a `[u64; 8]` on each side.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FocusStep {
        /// [`focus::STEP_SEND`] or [`focus::STEP_ZTOP`].
        pub kind: u64 = 0,
        pub hwnd: u64 = 8,
        /// A send's message, wParam and lParam.
        pub message: u64 = 16,
        pub wparam: u64 = 24,
        pub lparam: u64 = 32,
        /// A z-order step's nested flag.
        pub nested: u64 = 40,
        /// Zero.
        pub _reserved: [u64; 2] = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// The record's paint arm (D694): [`BEGIN_PAINT`]'s and [`ERASE_NOW`]'s
    /// answers, in the message arm's HWND, MESSAGE, PROC and EXTRA slots.
    /// Written whole by runtime `paint.rs` (the slots an answer does not
    /// set zero); read by user32 `lib.rs` (`BeginPaint`, `erase_now`).
    /// Before: `[u8; 64]` filled at 8, 16, 40 and 56 by the host, a
    /// `[u64; 8]` read by index in user32.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PaintRecord {
        /// Zero.
        pub _reserved0: u64 = 0,
        /// 1 when WM_NCPAINT is due.
        pub ncpaint: u64 = 8,
        /// BEGIN_PAINT: 1 when the background needs WM_ERASEBKGND.
        pub erase: u64 = 16,
        /// Zero.
        pub _reserved1: [u64; 2] = 24,
        /// ERASE_NOW: a DC on the update region for WM_ERASEBKGND (0 for
        /// none), which user32 releases.
        pub hdc: u64 = 40,
        /// Zero.
        pub _reserved2: u64 = 48,
        /// BEGIN_PAINT: 1 when an earlier WM_ERASEBKGND was not handled
        /// (fErase without a message).
        pub unerased: u64 = 56,
    }
}

/// SEND's flags.
pub mod send {
    pub const ANSI: u64 = 1;
    /// 0 SendMessage, 1 SendMessageTimeout, 2 SendNotifyMessage,
    /// 3 SendMessageCallback.
    pub const KIND_SHIFT: u32 = 4;
    pub const SYNC: u64 = 0;
    pub const TIMEOUT: u64 = 1;
    pub const NOTIFY: u64 = 2;
    pub const CALLBACK: u64 = 3;
    /// `SMTO_*` flags.
    pub const SMTO_SHIFT: u32 = 8;
}

/// Windows' default system colours as COLORREFs, GetSysColor 0 to 31
/// (Task 24 run r2 syscolors; M9 Task 26 run r3 help-syscolors on Windows
/// Server 2025). COLOR_MENUBAR (30) is the last index GetSysColor accepts.
pub const SYS_COLORS: [u32; 32] = [
    0xC8C8C8, 0x000000, 0xD1B499, 0xDBCDBF, 0xF0F0F0, 0xFFFFFF, 0x646464, 0x000000, 0x000000, 0x000000, 0xB4B4B4,
    0xFCF7F4, 0xABABAB, 0xD47800, 0xFFFFFF, 0xF0F0F0, 0xA0A0A0, 0x6D6D6D, 0x000000, 0x000000, 0xFFFFFF, 0x696969,
    0xE3E3E3, 0x000000, 0xE1FFFF, 0x000000, 0xCC6600, 0xEAD1B9, 0xF2E4D7, 0xD47800, 0xF0F0F0, 0x000000,
];

/// [`SCROLL`] selectors (D395). `bar` is SB_HORZ 0, SB_VERT 1 or SB_CTL 2
/// (a scroll bar control's own); SB_BOTH 3 for SHOW and ENABLE.
pub mod scroll {
    /// `[hwnd, bar, out]`: `out` gets the bar's [`super::ScrollState`]; a
    /// window with no scroll bars is ERROR_NO_SCROLLBARS.
    pub const INFO: u64 = 0;
    /// `[hwnd, bar, mask, min, max, page, pos]`: SetScrollInfo's change; the
    /// new position. `out` (slot 7) gets 1 when a window's bar was shown or
    /// hidden (its style changed: the frame must be recalculated).
    pub const SET: u64 = 1;
    /// `[hwnd, bar, show]`: ShowScrollBar of a window's bars; 1 when the
    /// style changed.
    pub const SHOW: u64 = 2;
    /// `[hwnd, bar, arrows]`: EnableScrollBar; 1 when an arrow changed.
    pub const ENABLE: u64 = 3;
    /// `[hwnd, bar, track]`: the tracking position while the thumb moves.
    pub const TRACK: u64 = 4;
    /// `[HRGN, RECT*, count]`: a region set to the rectangles' union
    /// (ScrollWindowEx's update region); its kind.
    pub const REGION: u64 = 5;
}

crate::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// A scroll bar's state, [`scroll::INFO`]'s answer (D706). Written whole
    /// by runtime `scroll.rs` `scroll_op`; read by user32 `scroll.rs`
    /// `state`. Before: seven `i32`s, an `[i32; 7]` in user32.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScrollState {
        pub min: i32 = 0,
        pub max: i32 = 4,
        pub page: u32 = 8,
        pub pos: i32 = 12,
        pub track: i32 = 16,
        /// The disabled arrows (ESB_DISABLE_LTUP, ESB_DISABLE_RTDN).
        pub disabled: u32 = 20,
        /// 1 when the bar shows.
        pub shown: u32 = 24,
    }
}

/// The window bytes of a dialog (`winuser.h`'s `DWLP_*` offsets): three
/// pointer-sized values, 4 bytes each in 32-bit code.
pub mod dwlp {
    pub const MSGRESULT: i32 = 0;
    pub const DLGPROC: i32 = crate::pick(8, 4) as i32;
    pub const USER: i32 = crate::pick(16, 8) as i32;
    /// The first byte after them (`DLGWINDOWEXTRA` is 30 in both).
    pub const PRIVATE: i32 = crate::pick(24, 12) as i32;
}
