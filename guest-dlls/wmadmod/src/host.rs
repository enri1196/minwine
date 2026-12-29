//! The host's decoder for one stream, behind the media extension
//! (`mfcore::bridge`).

use guest_common::ptr::{GuestPtr, gate_call};
use mfcore::bridge::{self, op};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::types::{Input, Sample};

/// One call of the extension: its result, and the first number of its reply.
fn call(operation: u64, args: &[u64]) -> Result<(u64, u64), NtStatus> {
    let mut reply = [0u64; bridge::REPLY_SLOTS];
    let mut block = [0u64; bridge::SLOTS];
    block[..args.len()].copy_from_slice(args);
    block[bridge::REPLY] = GuestPtr::of(&mut reply).addr(); // raw-address: a slot of the extension's block
    let mut result = 0u64;
    let status = gate_call(&RawCall::new(
        Sysno::MinwineExtension,
        &[
            u64::from(bridge::EXTENSION_ID),
            operation,
            GuestPtr::of(&mut block).addr(), // raw-address: an argument of the gate's
            bridge::BLOCK_SIZE as u64,
            GuestPtr::of(&mut result).addr(), // raw-address: an argument of the gate's
        ],
    ));
    if status == NtStatus::SUCCESS { Ok((result, reply[0])) } else { Err(status) }
}

/// A decoder of the host's, closed when it drops.
pub struct Host(u64);

impl Host {
    /// `None` when the host has none for `input`; it says why in the log.
    pub fn open(input: &Input) -> Option<Host> {
        let f = &input.format;
        let mut extra = input.extra;
        let args = [
            f.tag.into(),
            f.rate.into(),
            f.channels.into(),
            f.bytes_per_second.into(),
            f.block_align.into(),
            GuestPtr::of(&mut extra).addr(), // raw-address: a slot of the extension's block
            input.extra_len as u64,
        ];
        call(op::OPEN_PACKETS, &args).ok().map(|(handle, _)| Host(handle))
    }

    /// Decode the `len` bytes of packets at `data` to samples of `kind`; no
    /// bytes, and it is the stream's end.
    pub fn send(&self, data: GuestPtr<u8>, len: u32, kind: Sample) -> Result<(), NtStatus> {
        let args = [self.0, data.addr(), len.into(), kind.wire()]; // raw-address: a slot of the extension's block
        call(op::SEND, &args).map(drop)
    }

    /// The next of what was decoded into the `room` bytes at `to`: how many,
    /// 0 when there is no more.
    pub fn receive(&self, to: GuestPtr<u8>, room: u32) -> Result<u32, NtStatus> {
        let args = [self.0, to.addr(), room.into()]; // raw-address: a slot of the extension's block
        call(op::RECEIVE, &args).map(|(_, bytes)| bytes as u32)
    }

    /// Another stream begins. `false` leaves a decoder that is of no use.
    pub fn restart(&self) -> bool {
        call(op::RESTART, &[self.0]).is_ok_and(|(done, _)| done == bridge::DONE)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = call(op::CLOSE, &[self.0]);
    }
}
