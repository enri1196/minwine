//! The engine's sound on the default endpoint: a shared WASAPI client that
//! takes the decoder's samples as they are, and converts the rate itself.

use guest_common::com::{
    Com, Guid, IAudioClient, IAudioRenderClient, IMFMediaBuffer, IMMDevice, IMMDeviceEnumerator, IUnknown, guid_at,
    received,
};
use guest_common::ptr::GuestSlice;
use wasapi::format::{Encoding, Wave, speaker_mask};
use wasapi::guid as g;

use crate::GuestPtr;
use crate::base::function;
use crate::picture::Locked;

const CLSCTX_ALL: u32 = 0x17;
const SHARED: u32 = 0;
/// `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM` and `_SRC_DEFAULT_QUALITY`.
const CONVERT: u32 = 0x8000_0000 | 0x0800_0000;
const SILENT: u32 = 2;
/// How much the device has ready, in 100-ns units.
const ROOM: i64 = 1_000_000;

type CoCreateInstance = extern "system" fn(
    clsid: GuestPtr<Guid>,
    outer: GuestPtr<IUnknown>,
    context: u32,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32;

pub struct Sound {
    client: Com<IAudioClient>,
    render: Com<IAudioRenderClient>,
    frames: u32,
    channels: usize,
    running: bool,
}

impl Sound {
    /// Sound of `channels` at `rate` on the endpoint of `role`.
    pub fn open(channels: u16, rate: u32, role: u32) -> Result<Sound, u32> {
        let create = function::<CoCreateInstance>("combase.dll", c"CoCreateInstance").ok_or(wasapi::hr::E_FAIL)?;
        let devices = received(|out: GuestPtr<GuestPtr<IMMDeviceEnumerator>>| {
            let (clsid, iid) = (guid_at(&g::CLSID_MMDEVICEENUMERATOR), guid_at(&g::IID_IMMDEVICEENUMERATOR));
            create.call((clsid, GuestPtr::null(), CLSCTX_ALL, iid, out.cast()))
        })?;
        // Render endpoints are flow 0.
        let device: Com<IMMDevice> = received(|out| devices.ptr().get_default_audio_endpoint(0, role.min(2), out))?;
        let client = received(|out: GuestPtr<GuestPtr<IAudioClient>>| {
            device.ptr().activate(guid_at(&g::IID_IAUDIOCLIENT), CLSCTX_ALL, GuestPtr::null(), out.cast())
        })?;
        let wave =
            Wave { encoding: Encoding::Float, channels, rate, bits: 32, valid: 32, mask: Some(speaker_mask(channels)) };
        let mut format = wave.extensible();
        let c = client.ptr();
        check(c.initialize(SHARED, CONVERT, ROOM, 0, GuestPtr::of(&mut format).cast(), GuestPtr::null()))?;
        let mut frames = 0;
        check(c.get_buffer_size(GuestPtr::of(&mut frames)))?;
        let render = received(|out: GuestPtr<GuestPtr<IAudioRenderClient>>| {
            c.get_service(guid_at(&g::IID_IAUDIORENDERCLIENT), out.cast())
        })?;
        Ok(Sound { client, render, frames, channels: usize::from(channels), running: false })
    }

    /// The frames that wait in the device, and the room for more.
    pub fn level(&self) -> Result<(u32, u32), u32> {
        let mut waiting = 0;
        check(self.client.ptr().get_current_padding(GuestPtr::of(&mut waiting)))?;
        Ok((waiting, self.frames.saturating_sub(waiting)))
    }

    pub fn run(&mut self, on: bool) -> Result<(), u32> {
        if on != self.running {
            let c = self.client.ptr();
            check(if on { c.start() } else { c.stop() })?;
            self.running = on;
        }
        Ok(())
    }

    /// Stop, and forget what waits.
    pub fn empty(&mut self) -> Result<(), u32> {
        self.run(false)?;
        check(self.client.ptr().reset())
    }

    pub fn silence(&self, frames: u32) -> Result<(), u32> {
        self.room(frames)?;
        check(self.render.ptr().release_buffer(frames, SILENT))
    }

    fn room(&self, frames: u32) -> Result<GuestPtr<f32>, u32> {
        let mut data = GuestPtr::<u8>::null();
        check(self.render.ptr().get_buffer(frames, GuestPtr::of(&mut data)))?;
        if data.is_null() { Err(wasapi::hr::E_FAIL) } else { Ok(data.cast()) }
    }

    /// `frames` of `samples`, from its frame `from` on, as loud as `gains` say:
    /// the first channel, the second one, and the others.
    pub fn write(&self, samples: &Com<IMFMediaBuffer>, from: u32, frames: u32, gains: [f32; 3]) -> Result<(), u32> {
        let locked = Locked::new(samples)?;
        let to = self.room(frames)?;
        let count = frames as usize * self.channels;
        let source = GuestSlice::new(locked.data().cast::<f32>().add(from as usize * self.channels), count);
        for (i, v) in source.iter().enumerate() {
            to.add(i).write(v * gains[(i % self.channels).min(2)]);
        }
        check(self.render.ptr().release_buffer(frames, 0))
    }
}

fn check(hr: u32) -> Result<(), u32> {
    guest_common::object::check(hr).map(drop)
}
