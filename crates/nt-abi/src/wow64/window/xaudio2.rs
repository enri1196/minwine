//! XAudio2's and X3DAudio's structures from 32-bit code (operation 115,
//! D1185): the ones with a pointer. A structure the thunk cannot read
//! passes on where it is, and the handler refuses it as it does a 64-bit
//! caller's.

use guest_mem::{GuestMemoryExt, to_bytes};
use nt_types::NtStatus;
use nt_types::abi::{
    VoiceState, X3dAudioDistanceCurve, X3dAudioDspSettings, X3dAudioEmitter, X3dAudioListener, Xaudio2Buffer,
};
use nt_types::window::xaudio2 as sel;

use super::{Build, widened};

impl Build<'_, '_> {
    pub(super) fn xaudio2(&mut self) -> Result<(), NtStatus> {
        match self.a[0] {
            sel::SUBMIT => self.one::<Xaudio2Buffer>(2),
            sel::STATE => self.one::<VoiceState>(2),
            sel::X3D_CALC => {
                self.one::<X3dAudioListener>(2)?;
                self.emitter()?;
                self.one::<X3dAudioDspSettings>(5)
            }
            _ => Ok(()),
        }
    }

    /// The emitter and its five distance curves, read only.
    fn emitter(&mut self) -> Result<(), NtStatus> {
        let Ok(x86) = self.t.mem.read_vec(self.a[3], X3dAudioEmitter::X86_SIZE) else { return Ok(()) };
        let mut emitter: X3dAudioEmitter = widened(&x86);
        emitter.volume_curve = self.curve(emitter.volume_curve)?;
        emitter.lfe_curve = self.curve(emitter.lfe_curve)?;
        emitter.lpf_direct_curve = self.curve(emitter.lpf_direct_curve)?;
        emitter.lpf_reverb_curve = self.curve(emitter.lpf_reverb_curve)?;
        emitter.reverb_curve = self.curve(emitter.reverb_curve)?;
        self.a[3] = self.t.put(&to_bytes(&emitter))?;
        Ok(())
    }

    fn curve(&mut self, at: u64) -> Result<u64, NtStatus> {
        if at == 0 {
            return Ok(0);
        }
        let Ok(x86) = self.t.mem.read_vec(at, X3dAudioDistanceCurve::X86_SIZE) else { return Ok(at) };
        self.t.put(&to_bytes(&widened::<X3dAudioDistanceCurve>(&x86)))
    }
}

#[cfg(test)]
#[path = "xaudio2_tests.rs"]
mod tests;
