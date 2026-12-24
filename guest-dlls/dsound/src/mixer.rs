//! A device object's mixing thread (D818): a shared-mode WASAPI client of
//! our mmdevapi.dll on the default render endpoint, in its mix format as
//! 32-bit float, which mixes the device's playing secondary buffers into
//! the endpoint's buffer, as Windows' DirectSound does since Vista
//! (inferred: Microsoft's documentation says DirectSound sits on WASAPI
//! there; how its mixer is built is not on file).
//!
//! The thread waits on the device's wake event (`Play`, the last
//! `Release`) and, once the stream runs, on the client's buffer event,
//! with a 50 ms bound. Each pass fills the endpoint's free frames: each
//! playing buffer from its position on, converted, resampled at its
//! frequency, at its volume and pan, through [`ds::mix`]; the whole mix at
//! the primary buffer's volume and pan. The stream starts at the first
//! `Play` and then runs until the device object goes, silent when nothing
//! plays (inferred).
//!
//! A buffer's position is the mixer's (its write cursor); its play cursor
//! trails it by its frames still queued at the endpoint, counted per pass
//! from the client's padding ([`crate::state::Buffer::lag`]).

use alloc::vec::Vec;
use ds::flags::*;
use ds::format::MAX_CHANNELS;
use ds::gain;
use ds::mix::{self, MAX_OUT, Source};
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{IAudioClientVtbl, IAudioRenderClientVtbl, Plain, WaveFormatEx, WaveFormatExtensible};
use wasapi::hr::{AUDCLNT_E_DEVICE_INVALIDATED, S_OK};

use crate::base;
use crate::com::{self, CoTaskBlock};
use crate::imports as k;
use crate::ptr::{self, GuestPtr, call1, call2, call3, call9, vtbl};
use crate::state::{Buffer, Device, State, with};

const STREAM_FLAGS: u64 = 0x8000_0000 | 0x0800_0000 | 0x0004_0000;
/// The endpoint buffer asked for: 40 ms, in 100-ns units (inferred:
/// Windows' DirectSound latency on a shared-mode endpoint is not on file).
const BUFFER_HNS: u64 = 400_000;
const AUDCLNT_BUFFERFLAGS_SILENT: u64 = 2;
/// The output frames rendered at once from a buffer.
const CHUNK: usize = 256;
/// The longest wait while the stream runs (ms).
const POLL_MS: u32 = 50;
const INFINITE: u32 = u32::MAX;

fn ac(client: u64) -> GuestPtr<IAudioClientVtbl> {
    vtbl::<IAudioClientVtbl>(client)
}

fn rc(render: u64) -> GuestPtr<IAudioRenderClientVtbl> {
    vtbl::<IAudioRenderClientVtbl>(render)
}

/// The device of slot `slot` (the thread's own, alive while it runs).
fn dev(st: &mut State, slot: usize) -> Option<&mut Device> {
    st.devices.get_mut(slot)?.as_deref_mut()
}

/// Tell `create` how the start went (1 ready, 2 failed).
fn ready(slot: usize, v: u32, h: u32) {
    let event = with(|st| {
        dev(st, slot).map_or(0, |d| {
            d.ready = v;
            d.ready_hr = h;
            d.ready_event
        })
    });
    k::SetEvent(event);
}

/// `WAVEFORMATEXTENSIBLE`, 32-bit float, `channels` at `rate`.
fn float_format(channels: u16, rate: u32) -> [u8; WaveFormatExtensible::SIZE] {
    let align = channels * 4;
    let f = WaveFormatExtensible {
        format: WaveFormatEx {
            format_tag: wasapi::format::WAVE_FORMAT_EXTENSIBLE,
            channels,
            samples_per_sec: rate,
            avg_bytes_per_sec: rate * u32::from(align),
            block_align: align,
            bits_per_sample: 32,
            cb_size: wasapi::format::EXTENSIBLE_CB,
        },
        valid_bits_per_sample: 32,
        channel_mask: wasapi::format::speaker_mask(channels),
        sub_format: nt_types::abi::Guid::from_bytes(ds::guid::subtype(ds::format::WAVE_FORMAT_IEEE_FLOAT)),
    };
    let mut b = [0u8; WaveFormatExtensible::SIZE];
    f.write_to(&mut b);
    b
}

/// The client in the endpoint's mix format: (client, render client,
/// capacity, rate, stream channels, endpoint channels).
fn open(enumerator: u64, buf_event: u64) -> Result<(u64, u64, u32, u32, u16, u16), u32> {
    let client = com::activate_default(enumerator)?;
    let fail = |h: u32, render: u64| {
        com::release(render);
        com::release(client);
        Err(h)
    };
    let mut raw = 0u64;
    let h = call2(
        nt_types::wide(field!(ac(client), IAudioClientVtbl.get_mix_format).read()),
        client,
        ptr::addr_of(&mut raw),
    ) as u32;
    // The format is this call's to free.
    let Some(mix) = CoTaskBlock::from_raw(raw).filter(|_| h == S_OK) else {
        return fail(if h == S_OK { wasapi::hr::E_FAIL } else { h }, 0);
    };
    let format = GuestPtr::<WaveFormatEx>::new(mix.addr());
    let (endpoint_channels, rate) =
        (field!(format, WaveFormatEx.channels).read(), field!(format, WaveFormatEx.samples_per_sec).read());
    drop(mix);
    if usize::from(endpoint_channels) > MAX_OUT {
        base::once(
            4096,
            &[b"dsound: the endpoint has more than 8 channels; dsound mixes 8 and WASAPI converts (D818)"],
        );
    }
    let channels = endpoint_channels.clamp(1, MAX_OUT as u16);
    let fmt = float_format(channels, rate);
    let init = field!(ac(client), IAudioClientVtbl.initialize).read();
    #[cfg(not(target_pointer_width = "32"))]
    let args = [client, 0, STREAM_FLAGS, BUFFER_HNS, 0, fmt.as_ptr() as u64, 0, 0, 0];
    // The two REFERENCE_TIMEs take two stack slots each on x86.
    #[cfg(target_pointer_width = "32")]
    let args = [client, 0, STREAM_FLAGS, BUFFER_HNS, 0, 0, 0, fmt.as_ptr() as u64, 0];
    let mut h = call9(nt_types::wide(init), args) as u32;
    let mut capacity = 0u32;
    if h == S_OK {
        let get = field!(ac(client), IAudioClientVtbl.get_buffer_size).read();
        h = call2(nt_types::wide(get), client, ptr::addr_of(&mut capacity)) as u32;
    }
    if h == S_OK {
        h = call2(nt_types::wide(field!(ac(client), IAudioClientVtbl.set_event_handle).read()), client, buf_event)
            as u32;
    }
    let mut render = 0u64;
    if h == S_OK {
        let get = field!(ac(client), IAudioClientVtbl.get_service).read();
        h = call3(
            nt_types::wide(get),
            client,
            wasapi::guid::IID_IAUDIORENDERCLIENT.as_ptr() as u64,
            ptr::addr_of(&mut render),
        ) as u32;
    }
    if h != S_OK || render == 0 || capacity == 0 || rate == 0 {
        return fail(if h == S_OK { wasapi::hr::E_FAIL } else { h }, render);
    }
    Ok((client, render, capacity, rate, channels, endpoint_channels))
}

/// The thread of device slot `slot` (see the module docs).
pub extern "system" fn thread(slot: Ptr) -> u32 {
    let slot = nt_types::wide(slot);
    let slot = slot as usize;
    let Some((wake, buf_event)) = with(|st| dev(st, slot).map(|d| (d.wake, d.buf_event))) else {
        return 0;
    };
    let enumerator = match com::init() {
        Ok(e) => e,
        Err(h) => {
            base::once(
                2,
                &[b"dsound: COM or mmdevapi is not available; DirectSoundCreate answers DSERR_NODRIVER (D818)"],
            );
            ready(slot, 2, h);
            return 0;
        }
    };
    let (client, render, capacity, rate, channels, endpoint_channels) = match open(enumerator, buf_event) {
        Ok(x) => x,
        Err(h) => {
            base::once(
                2,
                &[b"dsound: no render endpoint took the stream; DirectSoundCreate answers DSERR_NODRIVER (D818)"],
            );
            com::uninit(enumerator);
            ready(slot, 2, h);
            return 0;
        }
    };
    with(|st| {
        if let Some(d) = dev(st, slot) {
            d.client = client;
            d.render = render;
            d.capacity = capacity;
            d.rate = rate;
            d.channels = channels;
            d.endpoint_channels = endpoint_channels;
        }
    });
    ready(slot, 1, S_OK);
    let mut started = false;
    loop {
        let handles = [wake, buf_event].map(nt_types::narrow);
        let (n, ms) = if started { (2, POLL_MS) } else { (1, INFINITE) };
        k::WaitForMultipleObjects(n, handles.as_ptr() as u64, 0, ms);
        let (quit, lost, want) = with(|st| {
            let Some(d) = dev(st, slot) else { return (true, false, false) };
            let (quit, lost) = (d.quit, d.lost);
            let want =
                d.primary_playing || st.buffers.iter().flatten().any(|b| b.device == slot && b.playing && !b.primary);
            (quit, lost, want)
        });
        if quit {
            break;
        }
        if lost {
            started = false;
            continue;
        }
        if started || want {
            fill(slot, client, render, capacity);
        }
        if want && !started {
            let h = call1(nt_types::wide(field!(ac(client), IAudioClientVtbl.start).read()), client) as u32;
            if h == S_OK {
                with(|st| {
                    if let Some(d) = dev(st, slot) {
                        d.started = true;
                    }
                });
                started = true;
            } else {
                lost_if_invalidated(slot, h);
            }
        }
    }
    // The device object went: its stream ends with the thread.
    if started {
        call1(nt_types::wide(field!(ac(client), IAudioClientVtbl.stop).read()), client);
    }
    with(|st| {
        if let Some(d) = dev(st, slot) {
            d.client = 0;
            d.render = 0;
            d.started = false;
            d.mix = Vec::new_in(crate::imports::ProcessHeap::new());
            d.scratch = Vec::new_in(crate::imports::ProcessHeap::new());
        }
    });
    com::release(render);
    com::release(client);
    com::uninit(enumerator);
    0
}

/// The client answered `h`: on `AUDCLNT_E_DEVICE_INVALIDATED` the
/// endpoint went, and the device makes no more passes (its buffers' play
/// cursors stop; inferred, Windows' DirectSound then answers
/// `DSERR_BUFFERLOST` on later calls, which minwine does not).
fn lost_if_invalidated(slot: usize, h: u32) {
    if h != AUDCLNT_E_DEVICE_INVALIDATED {
        return;
    }
    base::once(16, &[b"dsound: the render endpoint went; the device object mixes no more (D818)"]);
    with(|st| {
        if let Some(d) = dev(st, slot) {
            d.lost = true;
        }
    });
}

/// One pass: the endpoint's free frames, mixed.
fn fill(slot: usize, client: u64, render: u64, capacity: u32) {
    let mut padding = 0u32;
    let h = call2(
        nt_types::wide(field!(ac(client), IAudioClientVtbl.get_current_padding).read()),
        client,
        ptr::addr_of(&mut padding),
    ) as u32;
    if h != S_OK {
        lost_if_invalidated(slot, h);
        return;
    }
    let n = capacity.saturating_sub(padding);
    if n == 0 {
        return;
    }
    let mut data = 0u64;
    let h = call3(
        nt_types::wide(field!(rc(render), IAudioRenderClientVtbl.get_buffer).read()),
        render,
        u64::from(n),
        ptr::addr_of(&mut data),
    ) as u32;
    if h != S_OK || data == 0 {
        lost_if_invalidated(slot, h);
        return;
    }
    let mixed = with(|st| mix_pass(st, slot, padding, n as usize, data));
    let flags = if mixed { 0 } else { AUDCLNT_BUFFERFLAGS_SILENT };
    call3(
        nt_types::wide(field!(rc(render), IAudioRenderClientVtbl.release_buffer).read()),
        render,
        u64::from(n),
        flags,
    );
}

/// Grow `v` to `len` elements of `zero`; false without memory.
fn ensure<T: Copy>(v: &mut Vec<T, crate::imports::ProcessHeap>, len: usize, zero: T) -> bool {
    if v.len() < len {
        if v.try_reserve(len - v.len()).is_err() {
            return false;
        }
        v.resize(len, zero);
    }
    true
}

/// Mix `n` frames into the endpoint's buffer at `data`, the endpoint
/// holding `padding` frames before them; false when nothing was written
/// (the frames go out silent).
fn mix_pass(st: &mut State, slot: usize, padding: u32, n: usize, data: u64) -> bool {
    let State { devices, buffers, .. } = st;
    let Some(d) = devices.get_mut(slot).and_then(|d| d.as_deref_mut()) else { return false };
    d.mixed += n as u64;
    let ch = usize::from(d.channels);
    if ch == 0 || !ensure(&mut d.mix, n * ch, 0.0) {
        return false;
    }
    let out = &mut d.mix[..n * ch];
    out.fill(0.0);
    let mut any = false;
    for b in buffers.iter_mut().flatten() {
        if b.device != slot || b.primary || !b.playing {
            continue;
        }
        // The endpoint played what it no longer holds.
        b.lag = b.lag.min(padding);
        any = true;
        let rendered = voice(b, d.rate, ch, &mut d.scratch, out);
        b.lag = b.lag.saturating_add(rendered as u32).min(d.capacity);
    }
    if !any {
        return false;
    }
    // The primary buffer's volume and pan, on the whole mix.
    let master = gain::gain(d.primary_volume);
    let (l, r) = if ch >= 2 { gain::pan_gains(d.primary_pan) } else { (1.0, 1.0) };
    let mut bytes = [0u8; 1024];
    let mut at = data;
    for part in out.chunks(bytes.len() / 4) {
        for (i, s) in part.iter().enumerate() {
            // The channel, from the sample's place in the whole mix.
            let c = ((at - data) as usize / 4 + i) % ch;
            let side = match c {
                0 => l,
                1 => r,
                _ => 1.0,
            };
            let v = (s * master * side).clamp(-1.0, 1.0);
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        let len = part.len() * 4;
        ptr::write_bytes(GuestPtr::new(at), &bytes[..len]);
        at += len as u64;
    }
    true
}

/// Mix one playing buffer into `out` (frames of `ch` channels at `rate`)
/// and advance it: the output frames it filled. A one-shot buffer at its
/// end stops, back at its start.
fn voice(
    b: &mut Buffer,
    rate: u32,
    ch: usize,
    scratch: &mut Vec<u8, crate::imports::ProcessHeap>,
    out: &mut [f32],
) -> usize {
    let step = mix::step(b.freq, rate);
    let block = usize::from(b.format.block_align);
    if step == 0 || b.voice.frames == 0 || block == 0 {
        return 0;
    }
    let volume = if b.flags & DSBCAPS_CTRLVOLUME != 0 { gain::gain(b.volume) } else { 1.0 };
    let pan = if b.flags & DSBCAPS_CTRLPAN != 0 { gain::pan_gains(b.pan) } else { (1.0, 1.0) };
    let m = mix::matrix(usize::from(b.format.channels).min(MAX_CHANNELS), ch, volume, pan);
    let n = out.len() / ch;
    let mut done = 0;
    while done < n {
        let want = (n - done).min(CHUNK);
        let span = b.voice.span(step, want);
        if !ensure(scratch, span * block, 0) {
            break;
        }
        gather(b, span, &mut scratch[..span * block]);
        let src = Source {
            sample: b.format.sample,
            channels: usize::from(b.format.channels),
            block,
            bytes: &scratch[..span * block],
        };
        let r = mix::render(&mut b.voice, step, &src, &m, &mut out[done * ch..(done + want) * ch], ch);
        done += r.frames;
        if r.ended {
            b.playing = false;
            break;
        }
        if r.frames < want {
            break;
        }
    }
    done
}

/// Copy `span` frames of the buffer from its position on into `out`:
/// wrapped at its end when it loops, silence past its end otherwise.
fn gather(b: &Buffer, span: usize, out: &mut [u8]) {
    let block = usize::from(b.format.block_align);
    let frames = b.voice.frames as usize;
    let mut f = b.voice.frame() as usize;
    let mut i = 0;
    while i < span {
        if f >= frames {
            if b.voice.looping {
                f = 0;
            } else {
                out[i * block..].fill(b.format.sample.silence());
                return;
            }
        }
        let take = (frames - f).min(span - i);
        ptr::read_bytes_into(GuestPtr::new(b.addr + (f * block) as u64), &mut out[i * block..(i + take) * block]);
        i += take;
        f += take;
    }
}
