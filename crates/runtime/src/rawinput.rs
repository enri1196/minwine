//! Raw input in the runtime (M9 Task 28, D431): SDL's pointer and key
//! events also become WM_INPUT records for the registered window, ahead of
//! their legacy messages; operation 107's raw selectors answer the
//! registration, the device list and information, and copy records into
//! guest buffers.
use crate::{Runtime, dispatch::lock, vm::Host};
use guest_mem::{GuestMemoryExt, to_bytes};
use nt_layer::messages::Message;
use nt_layer::rawinput::{self as raw, Data, Kind, Record, Registration};
use nt_layer::windows::Desktop;
use nt_types::abi::{Plain, RawInputDevice, RawInputDeviceList, RawInputHeader, RidDeviceInfo};
use nt_types::window::mouse as sel;

type R = std::result::Result<u64, u32>;

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_NOACCESS: u32 = 998;

/// The most entries one RegisterRawInputDevices call reads.
const MAX_ENTRIES: u64 = 0x1_0000;

/// The window a registration's input or notification goes to now: its own
/// window, or the foreground state's focus window (r1
/// `t-raw-target0-focus-child`), else its active window; with its thread.
fn window_of(ui: &Desktop, r: &Registration) -> Option<(u32, u64)> {
    let hwnd = match (r.hwnd, ui.input.foreground_focus()) {
        (0, 0) => ui.input.foreground_window(),
        (0, f) => f,
        (h, _) => h,
    };
    let w = ui.windows.get(hwnd).ok()?;
    Some((w.owner.tid, hwnd))
}

/// Device `kind`'s event as raw input (D431): a WM_INPUT carrying `data`,
/// queued before the legacy message made from the same event. Nothing is
/// delivered while no window of the process is foreground (no background
/// raw input). DirectInput's devices get the event first (D463). True when
/// the registration holds RIDEV_NOLEGACY, or an exclusive DirectInput
/// device of the kind is acquired: the event then makes no legacy message.
pub(crate) fn deliver(ui: &mut Desktop, kind: Kind, data: Data, now: u64, errors: &mut Vec<String>) -> bool {
    deliver_from(ui, kind, data, Source { device: kind.handle(), extra: 0, time: now as u32 }, now, errors)
}

/// Where an event comes from: its device's handle (0 for an injected one,
/// D1208; Task 28 runs `dev-zero`), extra information and time stamp.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Source {
    pub(crate) device: u64,
    pub(crate) extra: u32,
    pub(crate) time: u32,
}

/// [`deliver`] for an event of `from`.
pub(crate) fn deliver_from(
    ui: &mut Desktop,
    kind: Kind,
    data: Data,
    from: Source,
    now: u64,
    errors: &mut Vec<String>,
) -> bool {
    let exclusive = crate::dinput::feed(ui, kind, data, from.time);
    let Some(r) = ui.raw.for_kind(kind) else { return exclusive };
    if ui.input.foreground_window() != 0
        && let Some((tid, hwnd)) = window_of(ui, &r)
    {
        let record = Record { device: from.device, wparam: raw::RIM_INPUT, data, extra: from.extra };
        let (x, y) = crate::mouse::view_point(ui, tid, ui.mouse.x, ui.mouse.y);
        let m = Message { hwnd, wparam: raw::RIM_INPUT, time: from.time, x, y, ..Message::default() };
        if let Err(e) = ui.queues.raw_input(tid, m, record, now) {
            errors.push(format!("raw input for thread {tid}: error {e}"));
        }
    }
    r.nolegacy() || exclusive
}

/// Device `kind`'s events make no legacy messages now: a raw registration
/// with RIDEV_NOLEGACY (D431) or an exclusive DirectInput device (D463).
pub(crate) fn nolegacy(ui: &Desktop, kind: Kind) -> bool {
    ui.raw.for_kind(kind).is_some_and(|r| r.nolegacy()) || crate::dinput::suppresses(ui, kind)
}

/// A mouse record's motion part: SDL relative mode's deltas (`rel`, whole
/// units, the fractions carried), else the cursor's place on the virtual
/// screen normalized to 0..65535 (MOUSE_MOVE_ABSOLUTE |
/// MOUSE_VIRTUAL_DESKTOP). Absolute positions are never relative motion.
pub(crate) fn motion(ui: &Desktop, rel: Option<(i32, i32)>) -> (u16, i32, i32) {
    match rel {
        Some((dx, dy)) => (0, dx, dy),
        None if ui.raw.relative => (0, 0, 0),
        None => {
            let v = ui.display.topology.virtual_screen(display::topology::View::Physical);
            let (x, y) = raw::normalized(ui.mouse.x, ui.mouse.y, v.left, v.top, v.right - v.left, v.bottom - v.top);
            (raw::MOUSE_ABSOLUTE_VIRTUAL, x, y)
        }
    }
}

/// A mouse record of `buttons` (usButtonFlags) and `data` (usButtonData)
/// with the motion part of [`motion`].
pub(crate) fn mouse_data(ui: &Desktop, rel: Option<(i32, i32)>, buttons: u16, data: u16) -> Data {
    let (flags, x, y) = motion(ui, rel);
    Data::Mouse { flags, buttons, data, x, y }
}

/// The key path's raw record (D406, D431): from evdev code `evdev` and the
/// messages `Keyboard::key` made (the last is the key's own; AltGr's fake
/// Ctrl makes no record). True when the legacy messages are suppressed.
pub(crate) fn key(
    ui: &mut Desktop,
    evdev: u16,
    down: bool,
    messages: &[(u32, Message)],
    now: u64,
    errors: &mut Vec<String>,
) -> bool {
    let (Some((_, m)), Some(sc)) = (messages.last(), keyboard::scan::from_evdev(evdev)) else {
        return nolegacy(ui, Kind::Keyboard);
    };
    let data = raw::key_data(sc, down, m.wparam as u8, m.message);
    deliver(ui, Kind::Keyboard, data, now, errors)
}

/// WM_INPUT_DEVICE_CHANGE(`wparam`, device) for registration `r`.
fn notify(ui: &mut Desktop, r: &Registration, kind: Kind, wparam: u64, now: u64) {
    if let Some((tid, hwnd)) = window_of(ui, r) {
        let m = Message {
            hwnd,
            message: raw::WM_INPUT_DEVICE_CHANGE,
            wparam,
            lparam: kind.handle(),
            time: now as u32,
            ..Message::default()
        };
        let _ = ui.queues.post(tid, m, now);
    }
}

/// Is a device of `kind` present?
fn present(ui: &Desktop, kind: Kind) -> bool {
    match kind {
        Kind::Mouse => ui.mouse.present,
        Kind::Keyboard => ui.raw.keyboard,
    }
}

/// SDL reported that the seat's device of `kind` arrived or went (D431):
/// GIDC_ARRIVAL or GIDC_REMOVAL to a registration with RIDEV_DEVNOTIFY.
pub(crate) fn device_change(ui: &mut Desktop, kind: Kind, arrived: bool, now: u64) {
    if present(ui, kind) == arrived {
        return;
    }
    match kind {
        Kind::Mouse => ui.mouse.present = arrived,
        Kind::Keyboard => ui.raw.keyboard = arrived,
    }
    if let Some(r) = ui.raw.for_kind(kind).filter(|r| r.devnotify()) {
        notify(ui, &r, kind, if arrived { raw::GIDC_ARRIVAL } else { raw::GIDC_REMOVAL }, now);
    }
}

/// New registrations with RIDEV_DEVNOTIFY: the devices of their kinds
/// present now arrive (r1 `t-raw-devnotify`: one).
pub(crate) fn arrivals(ui: &mut Desktop, added: &[Registration], now: u64) {
    for r in added.iter().filter(|r| r.devnotify()) {
        for kind in nt_layer::rawinput::RawInput::kinds_of(r) {
            if present(ui, kind) {
                notify(ui, r, kind, raw::GIDC_ARRIVAL, now);
            }
        }
    }
}

/// The devices present now, in GetRawInputDeviceList's order.
fn devices(ui: &Desktop) -> Vec<Kind> {
    [Kind::Mouse, Kind::Keyboard].into_iter().filter(|&k| present(ui, k)).collect()
}

impl<H: Host> Runtime<H> {
    /// Operation 107's raw-input selectors (D431).
    pub(crate) fn raw_call(&self, a: [u64; 12]) -> R {
        match a[0] {
            sel::RAW_REGISTER => self.raw_register(a[1], a[2] as u32, a[3] as u32),
            sel::RAW_REGISTERED => self.raw_registered(a[1], a[2], a[3] as u32),
            sel::RAW_DEVICES => self.raw_devices(a[1], a[2], a[3] as u32),
            sel::RAW_DEVICE_INFO => self.raw_device_info(a[1], a[2] as u32, a[3], a[4], a[5] != 0),
            sel::RAW_DATA => self.raw_data(a[1], a[2] as u32, a[3], a[4], a[5] as u32),
            sel::RAW_BUFFER => self.raw_buffer(a[1], a[2], a[3] as u32),
            _ => Err(ERROR_INVALID_PARAMETER),
        }
    }

    /// The count at `at` (a null pointer is ERROR_NOACCESS).
    fn count_in(&self, at: u64) -> R {
        if at == 0 {
            return Err(ERROR_NOACCESS);
        }
        Ok(u64::from(self.mem.read_u32(at).map_err(|_| ERROR_NOACCESS)?))
    }

    fn count_out(&self, at: u64, n: usize) -> std::result::Result<(), u32> {
        self.mem.write_u32(at, n as u32).map_err(|_| ERROR_NOACCESS)
    }

    /// RegisterRawInputDevices (r1 `reg-*`).
    fn raw_register(&self, list: u64, count: u32, size: u32) -> R {
        if size as usize != size_of::<RawInputDevice>() || list == 0 || count == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if u64::from(count) > MAX_ENTRIES {
            return Err(ERROR_INVALID_PARAMETER);
        }
        // The array in one read.
        let b = self.mem.read_vec(list, count as usize * size_of::<RawInputDevice>()).map_err(|_| ERROR_NOACCESS)?;
        let entries: Vec<raw::Entry> = b
            .as_chunks::<{ size_of::<RawInputDevice>() }>()
            .0
            .iter()
            .map(|e| {
                let d = RawInputDevice::read_from(e).expect("a whole RAWINPUTDEVICE");
                (d.usage_page, d.usage, d.flags, d.hwnd_target)
            })
            .collect();
        let now = self.now_ms();
        let background = {
            let mut ui = lock(&self.windows);
            let added = {
                let Desktop { raw, windows, .. } = &mut *ui;
                raw.register(&entries, &|h| windows.get(h).ok().map(|w| w.owner.tid))?
            };
            arrivals(&mut ui, &added, now);
            added.iter().any(|r| r.background())
        };
        if background {
            self.restriction(
                "raw-input-background",
                "absent",
                "RIDEV_INPUTSINK or RIDEV_EXINPUTSINK registered; raw input comes only while the process has the \
                 pointer or the keyboard",
            );
        }
        Ok(1)
    }

    /// GetRegisteredRawInputDevices.
    fn raw_registered(&self, list: u64, count: u64, size: u32) -> R {
        if size as usize != size_of::<RawInputDevice>() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let have = self.count_in(count)?;
        let regs = lock(&self.windows).raw.registered();
        if list == 0 {
            self.count_out(count, regs.len())?;
            return Ok(0);
        }
        if have < regs.len() as u64 {
            self.count_out(count, regs.len())?;
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        let b: Vec<u8> = regs
            .iter()
            .flat_map(|&(usage_page, usage, flags, hwnd_target)| {
                to_bytes(&RawInputDevice { usage_page, usage, flags, hwnd_target })
            })
            .collect();
        self.mem.write(list, &b).map_err(|_| ERROR_NOACCESS)?;
        Ok(regs.len() as u64)
    }

    /// GetRawInputDeviceList (r1 `ridl-*`): the count stays as given on
    /// success.
    fn raw_devices(&self, list: u64, count: u64, size: u32) -> R {
        if size as usize != size_of::<RawInputDeviceList>() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let have = self.count_in(count)?;
        let devs = devices(&lock(&self.windows));
        if list == 0 {
            self.count_out(count, devs.len())?;
            return Ok(0);
        }
        if have < devs.len() as u64 {
            self.count_out(count, devs.len())?;
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        let b: Vec<u8> = devs
            .iter()
            .flat_map(|k| {
                to_bytes(&RawInputDeviceList { device: k.handle(), ty: k.rim(), ..RawInputDeviceList::default() })
            })
            .collect();
        self.mem.write(list, &b).map_err(|_| ERROR_NOACCESS)?;
        Ok(devs.len() as u64)
    }

    /// Copy `bytes` to `data` under the size at `size`, `need` in the
    /// size's units: with no buffer the size and 0, a short one the size
    /// and ERROR_INSUFFICIENT_BUFFER, else the bytes and `answer`.
    fn sized_out(&self, data: u64, size: u64, bytes: &[u8], need: usize, answer: u64) -> R {
        if data == 0 {
            self.count_out(size, need)?;
            return Ok(0);
        }
        if self.count_in(size)? < need as u64 {
            self.count_out(size, need)?;
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        self.mem.write(data, bytes).map_err(|_| ERROR_NOACCESS)?;
        Ok(answer)
    }

    /// GetRawInputDeviceInfoW, or with `ansi` GetRawInputDeviceInfoA (r1
    /// `ridi-*`).
    fn raw_device_info(&self, device: u64, command: u32, data: u64, size: u64, ansi: bool) -> R {
        let kind = Kind::of_handle(device).filter(|&k| present(&lock(&self.windows), k)).ok_or(ERROR_INVALID_HANDLE)?;
        if size == 0 {
            return Err(ERROR_NOACCESS);
        }
        match command {
            raw::RIDI_DEVICENAME => {
                // In characters with the terminating zero; the A function
                // reports twice the count (r1 `ridi-name-chars-a-mouse`).
                let name = kind.name();
                let chars = name.len() + 1;
                let bytes: Vec<u8> = if ansi {
                    name.bytes().chain([0]).collect()
                } else {
                    name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
                };
                self.sized_out(data, size, &bytes, if ansi { 2 * chars } else { chars }, chars as u64)
            }
            raw::RIDI_DEVICEINFO => {
                // cbSize is not checked: 0 is accepted (r1 `ridi-info-cbsize0`).
                let info = size_of::<RidDeviceInfo>();
                self.sized_out(data, size, &to_bytes(&kind.info()), info, info as u64)
            }
            raw::RIDI_PREPARSEDDATA => {
                // No HID data (D428): no bytes.
                self.count_out(size, 0)?;
                Ok(0)
            }
            _ => Err(ERROR_INVALID_PARAMETER),
        }
    }

    /// GetRawInputData (r1 `life-*`): the header size first, then the
    /// handle (readable on this thread), then the command.
    fn raw_data(&self, h: u64, command: u32, data: u64, size: u64, header: u32) -> R {
        if header as usize != size_of::<RawInputHeader>() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let record = lock(&self.windows).queues.raw.read(self.tid(), h).ok_or(ERROR_INVALID_HANDLE)?;
        let mut bytes = record.bytes();
        match command {
            raw::RID_INPUT => {}
            raw::RID_HEADER => bytes.truncate(size_of::<RawInputHeader>()),
            _ => return Err(ERROR_INVALID_PARAMETER),
        }
        if size == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        self.sized_out(data, size, &bytes, bytes.len(), bytes.len() as u64)
    }

    /// GetRawInputBuffer (r1 `rib-*`): the calling thread's records whose
    /// WM_INPUT is still queued, oldest first, as many as fit, each at the
    /// next 8-byte boundary (NEXTRAWINPUTBLOCK); their WM_INPUT messages go.
    fn raw_buffer(&self, data: u64, size: u64, header: u32) -> R {
        if header as usize != size_of::<RawInputHeader>() || size == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let have = self.count_in(size)?;
        let tid = self.tid();
        let mut ui = lock(&self.windows);
        let queued = ui.queues.raw_queued(tid);
        let first = queued.first().map_or(0, |(_, r)| r.size());
        if data == 0 {
            self.count_out(size, first)?;
            return Ok(0);
        }
        if have < first as u64 {
            self.count_out(size, first)?;
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        let end = data.saturating_add(have);
        let mut at = data;
        let mut n = 0;
        for (h, r) in queued {
            let next = at + r.size() as u64;
            if next > end {
                break;
            }
            self.mem.write(at, &r.bytes()).map_err(|_| ERROR_NOACCESS)?;
            ui.queues.raw_taken(tid, h);
            n += 1;
            at = (next + 7) & !7;
        }
        Ok(n)
    }
}

#[cfg(test)]
#[path = "rawinput_tests.rs"]
mod tests;
