//! Direct Vulkan calls from 32-bit code (M11, D1169).
//!
//! A 64-bit program's thunk calls the driver itself (D827). 32-bit code cannot:
//! the transition page's Vulkan entry (`crate::wow64`) switches to 64-bit code
//! and calls [`direct`] on the thread's gate stack, without the gate. It takes
//! the commands whose arguments need no conversion and that D827 publishes for
//! their device; for every other it answers "not done", and the thunk makes its
//! gate call.
//!
//! To the park and the fault handler it is a direct call as a 64-bit
//! program's: the TEB block names the command while the driver runs. Before
//! and after that the thread is in host code outside the gate, which holds no
//! lock: a stop is asked for again (`crate::park`).

use core::mem::offset_of;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering, compiler_fence};

use nt_types::abi::TebBlock;
use nt_types::layout::{VULKAN32_DONE, VULKAN32_STOP};
use nt_types::vulkan::BLOCK_SLOTS;

use super::{FAST, TABLES, VkFn, call, dispatch_key};

/// The driver's handle behind the 32-bit `value` a program gives command
/// `index`, or 0 when that call takes the gate. Takes no lock and allocates
/// nothing.
pub type Resolve = fn(index: u16, value: u32) -> u64;

static RESOLVE: OnceLock<Resolve> = OnceLock::new();

/// Let 32-bit code call the driver directly, its handles through `resolve`.
/// The first one stays.
pub fn direct_from_32(resolve: Resolve) {
    let _ = RESOLVE.set(resolve);
}

/// EDX:EAX and ECX of the answer.
#[repr(C)]
pub(crate) struct Answer {
    value: u64,
    flags: u64,
}

const NOT_DONE: Answer = Answer { value: 0, flags: 0 };

/// The published function of command `index` for `handle`'s device, 0 when it
/// has none.
fn published(handle: u64, index: u16) -> usize {
    let key = dispatch_key(handle);
    if key == 0 {
        return 0;
    }
    let Some(slot) = FAST.keys.iter().position(|k| k.load(Ordering::Acquire) == key) else { return 0 };
    let table = TABLES[slot].get().and_then(|t| t.get(usize::from(index)));
    table.map_or(0, |f| f.load(Ordering::Relaxed) as usize)
}

/// Command `index` with the slots at `args`, on the thread whose TEB64 is at
/// `teb`. Called by `minwine_wow64_vulkan` only.
pub(crate) extern "sysv64" fn direct(index: u32, args: *const u64, teb: u64) -> Answer {
    let Some(resolve) = RESOLVE.get() else { return NOT_DONE };
    let index = index as u16;
    let Some(c) = nt_types::vulkan::command(index) else { return NOT_DONE };
    // SAFETY: the 32-bit `vulkan-1.dll` passes the address of an array on its
    // stack with a slot for each of the command's parameters, which it wrote
    // just before; the page's entry is for its thunks only.
    let args = unsafe { core::slice::from_raw_parts(args, usize::from(c.params).min(BLOCK_SLOTS)) };
    let Some(&first) = args.first() else { return NOT_DONE };
    let handle = resolve(index, first as u32);
    if handle == 0 {
        return NOT_DONE;
    }
    let addr = published(handle, index);
    if addr == 0 {
        return NOT_DONE;
    }
    // A `float`'s place among the integers does not matter to the System V
    // call (`vulkan::args`).
    let (mut ints, mut floats) = ([0; BLOCK_SLOTS], [0.0; 3]);
    let (mut n, mut m) = (0, 0);
    for (i, &slot) in args.iter().enumerate() {
        if c.floats & (1 << i) != 0 {
            let Some(f) = floats.get_mut(m) else { return NOT_DONE };
            *f = f32::from_bits(slot as u32);
            m += 1;
        } else if c.allocator & (1 << i) != 0 && slot != 0 {
            // The gate passes NULL (D754 "Filtering").
            return NOT_DONE;
        } else {
            ints[n] = slot;
            n += 1;
        }
    }
    ints[0] = handle;

    let word = |offset: usize| {
        // SAFETY: `teb` is this thread's TEB64, in two pages the runtime keeps
        // committed for the thread's life; the word is minwine's and 8-byte
        // aligned, and only this thread and its signal handlers touch it.
        unsafe { &*((teb + offset as u64) as *const AtomicU64) }
    };
    let (running, stop) = (word(offset_of!(TebBlock, vulkan_call)), word(offset_of!(TebBlock, vulkan_park)));
    running.store(u64::from(index) + 1, Ordering::Relaxed);
    compiler_fence(Ordering::SeqCst);
    let value = call(VkFn { addr, command: index }, &ints[..n], &floats[..m]);
    // Plain accesses, in this order, as D827's thunk makes them.
    compiler_fence(Ordering::SeqCst);
    running.store(0, Ordering::Relaxed);
    compiler_fence(Ordering::SeqCst);
    let mut flags = if value.is_some() { VULKAN32_DONE } else { 0 };
    if stop.load(Ordering::Relaxed) != 0 {
        stop.store(0, Ordering::Relaxed);
        flags |= VULKAN32_STOP;
    }
    Answer { value: value.unwrap_or(0), flags: u64::from(flags) }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use nt_types::vulkan::command_index;

    /// The program's value of the one object these tests know.
    pub(crate) const VALUE: u32 = 0x0100_0008;

    thread_local! {
        /// The TEB64 the driver's functions below look at.
        pub(crate) static TEB: core::cell::Cell<u64> = const { core::cell::Cell::new(0) };
    }

    fn teb_word(offset: usize) -> &'static AtomicU64 {
        // SAFETY: a test sets `TEB` to its block of memory, at least a TEB
        // long, before it calls and keeps it until after.
        unsafe { &*((TEB.get() + offset as u64) as *const AtomicU64) }
    }

    /// The object: its first word, the loader's key, is its own address.
    fn object() -> u64 {
        static OBJECT: AtomicU64 = AtomicU64::new(0);
        let at = &raw const OBJECT as u64;
        OBJECT.store(at, Ordering::Relaxed);
        at
    }

    extern "C" fn dispatch(handle: u64, x: u64, y: u64, z: u64) -> u64 {
        assert_eq!(handle, object());
        let running = teb_word(offset_of!(TebBlock, vulkan_call)).load(Ordering::Relaxed);
        assert_eq!(running, u64::from(command_index("vkCmdDispatch").unwrap()) + 1);
        // Another thread asks this one to stop.
        teb_word(offset_of!(TebBlock, vulkan_park)).store(z, Ordering::Relaxed);
        x << 32 | y
    }

    extern "C" fn depth_bias(handle: u64, a: f32, b: f32, c: f32) -> u64 {
        assert_eq!(handle, object());
        (a + b * 10.0 + c * 100.0) as u64
    }

    extern "C" fn destroy(_: u64, _: u64, _: u64) -> u64 {
        1
    }

    /// The object's device has three commands of the driver's.
    pub(crate) fn publish() {
        static ONCE: OnceLock<()> = OnceLock::new();
        ONCE.get_or_init(|| {
            direct_from_32(|_, value| if value == VALUE { object() } else { 0 });
            let f = |name, addr| {
                let command = command_index(name).unwrap();
                (command, VkFn { addr, command })
            };
            super::super::publish_device(
                object(),
                &[
                    f("vkCmdDispatch", dispatch as *const () as usize),
                    f("vkCmdSetDepthBias", depth_bias as *const () as usize),
                    f("vkDestroyFence", destroy as *const () as usize),
                ],
            );
        });
    }

    #[test]
    fn what_is_published_runs_and_the_rest_is_left_to_the_gate() {
        publish();
        let teb = vec![0u64; size_of::<TebBlock>().div_ceil(8)];
        TEB.set(teb.as_ptr() as u64);
        let run = |name: &str, args: &[u64]| {
            let a = direct(command_index(name).unwrap().into(), args.as_ptr(), TEB.get());
            (a.value, a.flags as u32)
        };
        let v = u64::from(VALUE);
        assert_eq!(run("vkCmdDispatch", &[v, 3, 4, 0]), (3 << 32 | 4, VULKAN32_DONE));
        assert_eq!(run("vkCmdDispatch", &[v, 3, 4, 1]), (3 << 32 | 4, VULKAN32_DONE | VULKAN32_STOP));
        assert_eq!(run("vkCmdDispatch", &[v, 0, 1, 0]), (1, VULKAN32_DONE), "a stop is asked for once");
        let bias = [v, 1f32.to_bits().into(), 2f32.to_bits().into(), 3f32.to_bits().into()];
        assert_eq!(run("vkCmdSetDepthBias", &bias), (321, VULKAN32_DONE));
        assert_eq!(run("vkDestroyFence", &[v, 5, 0]), (1, VULKAN32_DONE));
        assert_eq!(run("vkDestroyFence", &[v, 5, 0x1000]), (0, 0), "the program's allocator");
        assert_eq!(run("vkCmdDispatch", &[v + 8, 3, 4, 0]), (0, 0), "no object of the program's");
        assert_eq!(run("vkCmdDraw", &[v, 1, 1, 0, 0]), (0, 0), "not published");
        assert_eq!(direct(u32::from(u16::MAX), [v].as_ptr(), TEB.get()).flags, 0, "no such command");
        assert!(teb.iter().all(|&w| w == 0), "nothing is left in the TEB");
    }
}
