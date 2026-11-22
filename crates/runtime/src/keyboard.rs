//! The keyboard behind the private window bridge (M9 Task 27, D406):
//! operation 104's key-state selectors. The key path itself is
//! `nt_layer::keys`, fed by `post_events`.

use crate::{Runtime, dispatch::lock, vm::Host};
use guest_mem::GuestMemoryExt;
use nt_layer::focus::KeyState;
use nt_types::window::{self as op, keyboard as sel};

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;

impl<H: Host> Runtime<H> {
    /// The Task 27 operations; `None` for another operation.
    pub(crate) fn keyboard_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        match operation {
            op::KEYBOARD => Some(self.keyboard_op(a)),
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
                Ok(if ui.input.async_keys.down(vk) { 0x8000 } else { 0 })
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
            _ => Err(INVALID_PARAMETER),
        }
    }
}
