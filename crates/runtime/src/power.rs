//! Window-bridge operation 108 (D436): SetThreadExecutionState's state per
//! thread, with the screen saver inhibited on the host while some thread
//! keeps the display on, and GetSystemPowerStatus from the host's power
//! supplies.
use crate::{Runtime, dispatch::lock, vm::Host};
use nt_types::window::power as sel;
use platform::video::Command as Video;

type R = std::result::Result<u64, u32>;

const INVALID_PARAMETER: u32 = 87;
const BAD_POINTER: u32 = 998;

impl<H: Host> Runtime<H> {
    /// The power operation; `None` for another operation. It comes before
    /// the thread's queue is made: it is kernelbase's, not a user32 call.
    pub(crate) fn power_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        (operation == nt_types::window::POWER).then(|| self.power_op(a))
    }

    fn power_op(&self, a: [u64; 12]) -> R {
        match a[0] {
            sel::EXECUTION_STATE => {
                let tid = self.tid();
                let old = lock(&self.windows).power.set(tid, a[1] as u32).ok_or(INVALID_PARAMETER)?;
                self.sync_screen_saver();
                Ok(u64::from(old))
            }
            sel::STATUS => {
                let list = sys::power::supplies(std::path::Path::new(sys::power::POWER_SUPPLY));
                let s = nt_layer::power::status(list.as_deref());
                self.mem.write(a[1], &s.bytes()).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// Ask the host for what the threads' states need now, if it changed:
    /// the screen saver inhibited while one keeps the display on. A host
    /// that cannot (no platform, no display) is logged once and asked again
    /// at the next change.
    pub(crate) fn sync_screen_saver(&self) {
        let want = {
            let ui = lock(&self.windows);
            let want = ui.power.display_required();
            if want == ui.power.inhibit_sent {
                return;
            }
            want
        };
        let sent = self.video(Video::ScreenSaver { allow: !want });
        let first_failure = {
            let mut ui = lock(&self.windows);
            if sent {
                ui.power.inhibit_sent = want;
            }
            !sent && want && !std::mem::replace(&mut ui.power.logged, true)
        };
        if first_failure {
            self.log("restriction screen-saver: the display cannot be kept on (no platform service or display)");
        }
    }
}
