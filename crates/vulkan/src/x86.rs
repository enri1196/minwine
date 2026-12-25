//! 32-bit callers (M11, D1155): a command with x86 layouts, converted.
//!
//! The 32-bit `vulkan-1.dll` makes the same `MinwineVulkan` call as the
//! 64-bit one, but its structures have 4-byte pointers and its dispatchable
//! handles are 32-bit values. [`call`] reads them, writes the x86-64 forms
//! into scratch buffers, hands those to `next`, and converts what came back.
//!
//! `next` sees a 64-bit call only: it is the engine's
//! [`call`](crate::engine::Engine::call), or what the process puts in front
//! of it (memory mapped below 4 GiB). Nothing here knows the host driver.
//!
//! The tables that say what differs are generated from the registry
//! (`nt_types::vulkan::x86`, D1160). A command whose arguments are the same in
//! both but for the handle it starts with goes straight to `next`; for the
//! others, [`convert`] builds the x86-64 copies.
//!
//! What cannot be converted fails the call with [`Error::Unconverted`] and is
//! never passed through (invariant 5). Those are the commands and structures
//! of [`nt_types::vulkan::x86::UNCONVERTED`] and the parts in
//! [`refused_parts`].

mod convert;
mod layout;
#[cfg(test)]
pub(crate) mod tests;

use core::mem::offset_of;
use std::cell::RefCell;

use nt_types::vulkan::x86::{Field, Kind, PLANS, Plan, Side};
use nt_types::vulkan::{BLOCK_SLOTS, COMMANDS, Command, Dispatch, Ret, command, result};

use crate::engine::CallError;
use crate::memory::{Memory, Scratch};
use convert::{Converter, Joined, JoinedScratch, NoValue, element, to_driver};

/// Why a converted call did not run, or its result could not be returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The 64-bit call's own failure, or a bad guest pointer met on the way.
    Call(CallError),
    /// The command, or a structure it was given, has no conversion: its name.
    Unconverted(&'static str),
    /// A structure of a `pNext` chain has an `sType` the registry lacks.
    UnknownStructure(u32),
    /// The driver returned an address a 32-bit program cannot hold.
    AddressTooHigh,
}

impl From<CallError> for Error {
    fn from(e: CallError) -> Error {
        Error::Call(e)
    }
}

/// The 32-bit values that stand for the driver's dispatchable handles: the
/// addresses of its objects, which lie above 4 GiB. Every other Vulkan handle
/// is 64 bits wide in both layouts and passes as it is.
///
/// Entries are keyed by kind and handle: a command buffer and a queue may have
/// the same number. Each belongs to a parent, whose end is its own:
///
/// | kind | parent |
/// |---|---|
/// | instance | 0 |
/// | physical device | its instance |
/// | device | its physical device |
/// | queue | its device |
/// | command pool | its device |
/// | command buffer | its command pool |
///
/// A command pool is not dispatchable and needs no value, but the program frees
/// a pool's command buffers with it. [`Dispatch::Global`], which no handle is,
/// stands for one here: [`call`] announces a new pool with
/// `to_program(Global, pool, device)`, ignores the value, and forgets it when
/// the pool is destroyed. `pool` is not the driver's handle, which two devices
/// may both have, but a number [`call`] makes from the device and that handle:
/// its top bit is set, so it is no address either.
///
/// [`call`] asks for a new handle's value after a call that made it, and
/// forgets one before the call that destroys it: the driver may give the same
/// address to another thread's object as soon as it is free (D761).
pub trait Handles {
    /// The driver's handle behind `value`; `None` for one never given out, or
    /// of another kind. 0 is the caller's to handle: it is NULL in both.
    fn to_driver(&self, kind: Dispatch, value: u32) -> Option<u64>;

    /// The value for the driver's `handle`, made on first sight, which stays
    /// the same until `handle` is forgotten. `parent` is the driver's handle
    /// it came from (0 for an instance): forgetting that one forgets this.
    /// `None` when no value is left. Never called with a `handle` of 0.
    fn to_program(&self, kind: Dispatch, handle: u64, parent: u64) -> Option<u32>;

    /// The driver is about to destroy or free `handle`, and with it everything
    /// that has it as its parent, and theirs.
    fn forget(&self, kind: Dispatch, handle: u64);
}

/// The 64-bit call behind a converted one. The memory it is given reads and
/// writes both the program's addresses and the scratch buffers. A
/// `pAllocator` is always NULL.
pub type Next<'a> = dyn FnMut(&dyn Memory, &mut dyn Scratch, u16, &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> + 'a;

/// What is not converted inside a structure that otherwise is: the name in the
/// [`Error::Unconverted`], and why.
pub const fn refused_parts() -> &'static [(&'static str, &'static str)] {
    &convert::REFUSED_PARTS
}

/// The index of a command that the converter treats by name.
const fn index_of(name: &str) -> u16 {
    let name = name.as_bytes();
    let mut i = 0;
    while i < COMMANDS.len() {
        let c = COMMANDS[i].name.as_bytes();
        let mut k = 0;
        while k < c.len() && k < name.len() && c[k] == name[k] {
            k += 1;
        }
        if k == c.len() && k == name.len() {
            return i as u16;
        }
        i += 1;
    }
    panic!("no such command")
}

/// The number that stands for a command pool in [`Handles`] (D1164): the
/// device's address and the pool's handle, mixed. For one device no two pools
/// share all 64 bits before the top one is set; across devices, and for that
/// bit, it is a 63-bit hash.
fn pool_key(device: u64, pool: u64) -> u64 {
    // The finalizer of SplitMix64.
    let mix = |mut z: u64| {
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    mix(pool ^ mix(device)) | 1 << 63
}

const VK_OPERATION_NOT_DEFERRED_KHR: u64 = 1_000_268_003;

const DESTROY_INSTANCE: u16 = index_of("vkDestroyInstance");
const DESTROY_DEVICE: u16 = index_of("vkDestroyDevice");
const CREATE_COMMAND_POOL: u16 = index_of("vkCreateCommandPool");
const DESTROY_COMMAND_POOL: u16 = index_of("vkDestroyCommandPool");
const ALLOCATE_COMMAND_BUFFERS: u16 = index_of("vkAllocateCommandBuffers");
const FREE_COMMAND_BUFFERS: u16 = index_of("vkFreeCommandBuffers");
const GET_SHADER_INFO: u16 = index_of("vkGetShaderInfoAMD");

/// One command of a 32-bit caller: `index` is checked by the decoder,
/// `args` holds one slot per Vulkan parameter, a 64-bit one already joined
/// from its two stack words and a `float` as its bits. The value is the
/// result slot's.
pub fn call(
    next: &mut Next<'_>,
    mem: &dyn Memory,
    scratch: &mut dyn Scratch,
    handles: &dyn Handles,
    index: u16,
    args: &[u64; BLOCK_SLOTS],
) -> Result<u64, Error> {
    let Some(c) = command(index) else { return Err(Error::Unconverted("a command outside the table")) };
    let (fields, side) = match PLANS[usize::from(index)] {
        Plan::Passes => return passes(next, mem, scratch, handles, index, c, args),
        Plan::Converts(fields, side) => (fields, side),
        Plan::Unconverted => return Err(Error::Unconverted(c.name)),
    };
    let host = match side {
        Side::Device => false,
        Side::Host => true,
        // VK_ACCELERATION_STRUCTURE_BUILD_TYPE_HOST_KHR
        Side::Asked(i) => args[usize::from(i)] as u32 == 0,
    };
    let scratch = RefCell::new(scratch);
    let joined = || Joined { program: mem, scratch: &scratch };
    let mut converter = Converter::new(mem, &scratch, handles, host);
    let mut block = [0; BLOCK_SLOTS];
    let params = usize::from(c.params);
    block[..params].copy_from_slice(&converter.arguments(c.name, fields, &args[..params])?);
    without_allocator(c, &mut block);

    let device = block[0];
    let pool = match index {
        ALLOCATE_COMMAND_BUFFERS => {
            let info = u64::from(args[1] as u32);
            mem.read_u64(info + offset_of!(layout::CommandBufferAllocateInfo, command_pool) as u64)?
        }
        _ => 0,
    };
    // The driver's handle that what the call makes belongs to.
    let parent = match index {
        ALLOCATE_COMMAND_BUFFERS => pool_key(device, pool),
        _ if c.dispatch == Dispatch::Global => 0,
        _ => device,
    };
    if index == FREE_COMMAND_BUFFERS && block[3] != 0 {
        for i in 0..args[2] as u32 as usize {
            let buffer = joined().read_u64(element(block[3], i, size_of::<u64>()))?;
            if buffer != 0 {
                handles.forget(Dispatch::CommandBuffer, buffer);
            }
        }
    }
    // Its statistics are the one structure behind a plain pointer that has two
    // layouts, and pInfoSize is the size of it.
    let statistics = index == GET_SHADER_INFO && args[3] as u32 == 0;
    if statistics {
        block[5] = converter.shader_statistics(args[5] as u32, block[4])?;
    }

    let mut run = |index, block: &[u64; BLOCK_SLOTS]| next(&joined(), &mut JoinedScratch(joined()), index, block);
    let r = run(index, &block)?;
    let made = c.ret != Ret::I32 || r as i32 >= 0;
    if statistics {
        converter.shader_statistics_size(block[4])?;
    }
    if let Err(NoValue { kind, handles: orphans, at }) = converter.finish(parent, made)? {
        // The program never sees them, so they go now.
        for &h in &orphans {
            if h != 0 {
                handles.forget(kind, h);
            }
        }
        let mut undo = [0; BLOCK_SLOTS];
        match kind {
            Dispatch::Instance | Dispatch::Device => {
                undo[0] = orphans[0];
                run(if kind == Dispatch::Instance { DESTROY_INSTANCE } else { DESTROY_DEVICE }, &undo)?;
            }
            Dispatch::CommandBuffer => {
                undo[..4].copy_from_slice(&[device, pool, orphans.len() as u64, at]);
                run(FREE_COMMAND_BUFFERS, &undo)?;
            }
            // Those are the driver's own, and nobody frees them.
            Dispatch::Global | Dispatch::PhysicalDevice | Dispatch::Queue => {}
        }
        return if c.ret == Ret::I32 {
            Ok(u64::from(result::ERROR_OUT_OF_HOST_MEMORY as u32))
        } else {
            Err(Error::AddressTooHigh)
        };
    }
    if index == CREATE_COMMAND_POOL && made {
        let pool = mem.read_u64(u64::from(args[3] as u32))?;
        let _ = handles.to_program(Dispatch::Global, pool_key(device, pool), device);
    }
    // The driver was given no operation, so it did the work in the call. The
    // program's stays as it was made: complete, with VK_SUCCESS.
    let deferrable = |(f, &a): (&Field, &u64)| f.kind == Kind::Deferred && a != 0;
    if c.ret == Ret::I32 && r as u32 == 0 && fields.iter().zip(args).any(deferrable) {
        return Ok(VK_OPERATION_NOT_DEFERRED_KHR);
    }
    Ok(r)
}

/// A command whose arguments are the same in both layouts but for the handle
/// it starts with. Nothing is allocated: most of a frame's commands are here.
fn passes(
    next: &mut Next<'_>,
    mem: &dyn Memory,
    scratch: &mut dyn Scratch,
    handles: &dyn Handles,
    index: u16,
    c: &Command,
    args: &[u64; BLOCK_SLOTS],
) -> Result<u64, Error> {
    let mut block = *args;
    if c.dispatch != Dispatch::Global {
        block[0] = to_driver(handles, c.dispatch, args[0] as u32)?;
    }
    without_allocator(c, &mut block);
    let gone = match index {
        DESTROY_INSTANCE => (Dispatch::Instance, block[0]),
        DESTROY_DEVICE => (Dispatch::Device, block[0]),
        DESTROY_COMMAND_POOL if block[1] != 0 => (Dispatch::Global, pool_key(block[0], block[1])),
        _ => (Dispatch::Global, 0),
    };
    if gone.1 != 0 {
        handles.forget(gone.0, gone.1);
    }
    let scratch = RefCell::new(scratch);
    let joined = || Joined { program: mem, scratch: &scratch };
    Ok(next(&joined(), &mut JoinedScratch(joined()), index, &block)?)
}

/// The engine makes every `pAllocator` NULL (D754 "Filtering"), but not
/// everything that `next` may be.
fn without_allocator(c: &Command, block: &mut [u64; BLOCK_SLOTS]) {
    let mut left = c.allocator;
    while left != 0 {
        block[left.trailing_zeros() as usize] = 0;
        left &= left - 1;
    }
}
