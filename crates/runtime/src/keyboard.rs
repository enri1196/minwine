//! The keyboard behind the private window bridge (M9 Task 27, D406,
//! D407): operation 104's key-state, layout and character selectors, and
//! operation 105's accelerator tables (D409, D416). The key path itself is
//! `nt_layer::keys`, fed by `post_events`; the layout data and queries are
//! the `keyboard` crate's.

use crate::{Runtime, dispatch::lock, vm::Host};
use guest_mem::{GuestMemoryExt, GuestPtr, Plain};
use nt_layer::accels::{self, Accel};
use nt_layer::focus::KeyState;
use nt_layer::keys::Loaded;
use nt_layer::messages::Message;
use nt_types::abi;
use nt_types::window::{self as op, accel as acc, keyboard as sel};

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const WM_KEYUP: u32 = 0x101;
/// The release of AltGr's fake Ctrl when a thread leaves a layout with
/// AltGr (r1 `kl-activate-usx-trace`: `ku:0x11,0x801d0001`).
const FAKE_CTRL_UP: u64 = 0x801D_0001;

impl<H: Host> Runtime<H> {
    /// The Task 27 operations; `None` for another operation.
    pub(crate) fn keyboard_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        match operation {
            op::KEYBOARD => Some(self.keyboard_op(a)),
            op::ACCEL => Some(self.accel_op(a)),
            op::IMM => Some(self.imm_op(a)),
            _ => None,
        }
    }

    fn keyboard_op(&self, a: [u64; 12]) -> R {
        let tid = self.tid();
        match a[0] {
            sel::GET_KEY_STATE => {
                let Ok(vk) = u8::try_from(a[1]) else { return Ok(0) };
                Ok(u64::from(lock(&self.windows).input.state(tid).keys.0[usize::from(vk)]))
            }
            sel::GET_ASYNC => {
                // Keys pressed in other clients are not visible (D406's
                // row): while the process lacks the keyboard every key is up.
                let mut ui = lock(&self.windows);
                if !ui.input.keyboard && ui.input.note_restriction("async-keys-unfocused") {
                    drop(ui);
                    self.log(
                        "restriction async-keys-unfocused protocol: keys pressed while another client has the \
                         keyboard are not visible; GetAsyncKeyState answers up",
                    );
                    ui = lock(&self.windows);
                }
                let Ok(vk) = u8::try_from(a[1]) else { return Ok(0) };
                // The mouse buttons follow SDL at once (M9 Task 28, D429).
                let (down, pressed) = match ui.mouse.async_key(vk) {
                    Some(button) => button,
                    None => (ui.input.async_keys.down(vk), ui.input.pressed.remove(&vk)),
                };
                // Learn: the low bit is a press since the last question
                // (D1263).
                Ok(if down { 0x8000 } else { 0 } | u64::from(pressed))
            }
            sel::GET_STATE => {
                let keys = lock(&self.windows).input.state(tid).keys;
                self.mem.write(a[1], &keys.0).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET_STATE => {
                let b = self.mem.read_vec(a[1], 256).map_err(|_| BAD_POINTER)?;
                let mut keys = KeyState::default();
                keys.0.copy_from_slice(&b);
                lock(&self.windows).input.set_keys(tid, keys);
                Ok(1)
            }
            sel::GET_LAYOUT => {
                let t = if a[1] == 0 { tid } else { a[1] as u32 };
                let mut ui = lock(&self.windows);
                if !ui.queues.has(t) {
                    return Ok(0);
                }
                Ok(ui.keys.layout_of(t))
            }
            sel::LAYOUT_LIST => {
                let list = lock(&self.windows).keys.list();
                if a[1] == 0 {
                    return Ok(list.len() as u64);
                }
                let n = list.len().min(a[1] as usize);
                let b: Vec<u8> = list[..n].iter().flat_map(|h| h.to_le_bytes()).collect();
                self.mem.write(a[2], &b).map_err(|_| BAD_POINTER)?;
                Ok(n as u64)
            }
            sel::LAYOUT_NAME => {
                // a[2] 1: GetKeyboardLayoutNameA's bytes (D775); a KLID is
                // hex digits, each byte its character.
                let klid = lock(&self.windows).keys.keymap_of(tid).layout.klid;
                let b: Vec<u8> = if a[2] == 1 {
                    klid.bytes().chain([0]).collect()
                } else {
                    klid.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
                };
                self.mem.write(a[1], &b).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::LOAD => {
                let name = self.klid_string(a[1])?;
                let loaded = lock(&self.windows).keys.load(&name, a[2] as u32)?;
                Ok(match loaded {
                    Loaded::Table(h) => h,
                    Loaded::Default { hkl, real } => {
                        if real && lock(&self.windows).input.note_restriction("layout-table-missing") {
                            self.log(&format!(
                                "restriction layout-table-missing windows-local: no table for keyboard layout \
                                 {name}; the default layout is used"
                            ));
                        }
                        hkl
                    }
                })
            }
            sel::ACTIVATE => {
                let mut ui = lock(&self.windows);
                let Some(r) = ui.keys.activate(tid, a[1], a[2] as u32) else { return Ok(0) };
                if r.left_altgr {
                    let st = ui.input.state(tid);
                    let to = if st.focus != 0 { st.focus } else { st.active };
                    if to != 0 {
                        let now = self.now_ms();
                        let m = Message {
                            hwnd: to,
                            message: WM_KEYUP,
                            wparam: 0x11,
                            lparam: FAKE_CTRL_UP,
                            time: now as u32,
                            ..Message::default()
                        };
                        let _ = ui.queues.post(tid, m, now);
                    }
                }
                Ok(r.previous)
            }
            sel::UNLOAD => Ok(u64::from(lock(&self.windows).keys.unload(a[1]))),
            sel::TO_UNICODE => {
                let (vk, sc, size, flags, hkl) = (a[1] as u32, a[2] as u32, a[5] as usize, a[6] as u32, a[7]);
                let mut ui = lock(&self.windows);
                let Some(l) = ui.keys.query_layout(tid, hkl) else { return Ok(0) };
                if size == 0 {
                    return Ok(0);
                }
                let b = self.mem.read_vec(a[3], 256).map_err(|_| BAD_POINTER)?;
                let mut keys = [0u8; 256];
                keys.copy_from_slice(&b);
                let before = ui.keys.dead_state(tid, l.hkl);
                let mut dead = before;
                let c = l.to_unicode(vk as u8, sc, &keys, size, flags, &mut dead);
                let units: &[u16] = if c.rc == -1 { &c.units[..1] } else { c.as_slice() };
                let out: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
                self.mem.write(a[4], &out).map_err(|_| BAD_POINTER)?;
                ui.keys.set_dead_state(tid, l.hkl, before, dead);
                Ok(i64::from(c.rc) as u64)
            }
            sel::MAP_VK => {
                let mut ui = lock(&self.windows);
                let Some(l) = ui.keys.query_layout(tid, a[3]) else { return Ok(0) };
                l.map_virtual_key(a[1] as u32, a[2] as u32).map(u64::from).ok_or(INVALID_PARAMETER)
            }
            sel::VK_SCAN => {
                let mut ui = lock(&self.windows);
                let Some(l) = ui.keys.query_layout(tid, a[2]) else { return Ok(0xFFFF) };
                Ok(u64::from(l.vk_key_scan(a[1] as u16)))
            }
            sel::HOTKEY_REGISTER | sel::HOTKEY_UNREGISTER => {
                // Recorded for the thread (D798); fired only from the key
                // events of the process's own focused window (D803): no
                // keystroke is taken from the desktop.
                let mut ui = lock(&self.windows);
                let (hwnd, id) = (a[1], a[2] as i32);
                if hwnd != 0 && ui.windows.get(hwnd)?.owner.tid != tid {
                    // ERROR_WINDOW_OF_OTHER_THREAD (Learn for RegisterHotKey).
                    return Err(1408);
                }
                if a[0] == sel::HOTKEY_UNREGISTER {
                    ui.hotkeys.unregister(tid, hwnd, id)?;
                    return Ok(1);
                }
                if ui.input.note_restriction("hotkey-delivery") {
                    drop(ui);
                    self.log(
                        "restriction hotkey-delivery protocol: hot keys are the process's only and fire only while \
                         one of its windows has the keyboard focus; the keyboard is not grabbed",
                    );
                    ui = lock(&self.windows);
                }
                let nt_layer::windows::Desktop { hotkeys, windows, .. } = &mut *ui;
                hotkeys.register(tid, hwnd, id, a[3] as u32, a[4] as u32, |h| windows.get(h).is_ok())?;
                Ok(1)
            }
            sel::KEY_NAME => {
                let size = a[3] as usize;
                if size < 2 {
                    return Ok(0);
                }
                let name = lock(&self.windows).keys.keymap_of(tid).layout.key_name(a[1] as u32);
                let units: Vec<u16> = name.encode_utf16().take(size - 1).collect();
                if units.is_empty() {
                    return Ok(0);
                }
                let b: Vec<u8> = units.iter().copied().chain([0]).flat_map(u16::to_le_bytes).collect();
                self.mem.write(a[2], &b).map_err(|_| BAD_POINTER)?;
                Ok(units.len() as u64)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// Operation 105: the accelerator tables (D409, D416).
    fn accel_op(&self, a: [u64; 12]) -> R {
        match a[0] {
            acc::CREATE => {
                let n = a[2] as i32;
                if n <= 0 {
                    return Err(accels::INVALID_PARAMETER);
                }
                let n = n as usize;
                if n > accels::MAX_ENTRIES {
                    return Err(accels::NOT_ENOUGH_MEMORY);
                }
                let b = self.mem.read_vec(a[1], abi::Accel::SIZE * n).map_err(|_| BAD_POINTER)?;
                let entries = b.as_chunks::<{ abi::Accel::SIZE }>().0.iter().map(Accel::read).collect();
                lock(&self.windows).accels.create(entries)
            }
            acc::COPY => {
                let entries = lock(&self.windows).accels.get(a[1])?.to_vec();
                if a[2] == 0 {
                    return Ok(entries.len() as u64);
                }
                let n = entries.len().min(a[3] as u32 as usize);
                let b: Vec<u8> = entries[..n].iter().flat_map(Accel::bytes).collect();
                self.mem.write(a[2], &b).map_err(|_| BAD_POINTER)?;
                Ok(n as u64)
            }
            acc::DESTROY => lock(&self.windows).accels.destroy(a[1]).map(|()| 1),
            acc::LOAD => {
                let size = (a[2] as usize).min(8 * accels::MAX_ENTRIES);
                let b = self.mem.read_vec(a[1], size).map_err(|_| BAD_POINTER)?;
                lock(&self.windows).accels.load(a[1], &b)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// LoadKeyboardLayoutW's string: up to 32 UTF-16 units before a NUL.
    fn klid_string(&self, at: u64) -> std::result::Result<String, u32> {
        let mut units = Vec::new();
        let text = GuestPtr::<u16>::new(at);
        for i in 0..32 {
            let u = self.mem.read_pod(text.add(i)).map_err(|_| BAD_POINTER)?;
            if u == 0 {
                break;
            }
            units.push(u);
        }
        Ok(String::from_utf16_lossy(&units))
    }
}
