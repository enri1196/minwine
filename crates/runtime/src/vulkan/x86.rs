//! `MinwineVulkan` from 32-bit code (D1165): the call goes through the
//! converter ([`vulkan::x86`]), with the process's table of handle values
//! (D1166) and the memory mapped below the program's limit (D1167) between
//! it and the engine.

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

use nt_types::layout::ALLOCATION_GRANULARITY;
use nt_types::vulkan::{Command, Dispatch};
use vulkan::engine::CallError;
use vulkan::handles32::Table;
use vulkan::low_memory::{LowMemory, Space};
use vulkan::memory::Scratch;
use vulkan::x86::{Error, Handles};

use super::*;
use crate::dispatch::Runtime;
use crate::vm::{Host as VmHost, MemType, Protect};

/// The VA manager's ranges for mapped device memory: they are the process's
/// allocations like any other, so nothing else is placed there and
/// `VirtualQuery` sees them.
///
/// What they are to a program is inferred, no Windows run shows it: mapped,
/// committed, read and write. `VirtualFree` refuses them as it refuses a
/// section's view.
pub(crate) struct ProcessSpace<'a, H: VmHost>(pub(crate) &'a Runtime<H>);

impl<H: VmHost> Space for ProcessSpace<'_, H> {
    fn limit(&self) -> u64 {
        self.0.with_vm(|vm| vm.limit32()).unwrap_or(u64::MAX)
    }

    fn granularity(&self) -> u64 {
        ALLOCATION_GRANULARITY
    }

    fn take(&self, size: u64) -> Option<u64> {
        self.0.with_vm(|vm| vm.reserve_committed(None, size, MemType::Mapped, Protect::ReadWrite)).ok()
    }

    fn give_back(&self, base: u64) {
        // A host that cannot unmap keeps the range reserved: lost, but never
        // handed out twice.
        let _ = self.0.with_vm(|vm| vm.release(base));
    }
}

fn low_memory() -> &'static LowMemory {
    static LOW: OnceLock<LowMemory> = OnceLock::new();
    LOW.get_or_init(LowMemory::new)
}

fn handles() -> &'static Table {
    static HANDLES: OnceLock<Table> = OnceLock::new();
    HANDLES.get_or_init(|| {
        let kind = |(c, i): (&Command, u16)| direct(i).then_some(c.dispatch);
        let _ = DIRECT.set(nt_types::vulkan::COMMANDS.iter().zip(0..).map(kind).collect());
        host::direct_from_32(direct_handle);
        Table::new()
    })
}

/// Per command that may run directly, the kind of its first handle. Made in a
/// gate call: a direct one must not allocate, as the thread can be parked in
/// it for good.
static DIRECT: OnceLock<Box<[Option<Dispatch>]>> = OnceLock::new();

/// Whether 32-bit code may run command `index` in the driver itself (D1169):
/// - it needs no conversion but its first handle's
///   ([`nt_types::vulkan::x86::passes`]);
/// - a 64-bit program's call is direct too (D827: not served, no window
///   system, no wait, no compiler);
/// - neither the handle table nor the low memory has a part in it.
fn direct(index: u16) -> bool {
    nt_types::vulkan::x86::passes(index)
        && vulkan::engine::direct(index)
        && !vulkan::low_memory::has_part_in(index)
        && !ENDS_HANDLES.contains(&nt_types::vulkan::COMMANDS[usize::from(index)].name)
}

/// The commands without a conversion that make the converter forget handles.
const ENDS_HANDLES: [&str; 3] = ["vkDestroyInstance", "vkDestroyDevice", "vkDestroyCommandPool"];

/// [`sys::vulkan::Resolve`]: the driver's handle for a direct call.
fn direct_handle(index: u16, value: u32) -> u64 {
    let kind = DIRECT.get().and_then(|d| d.get(usize::from(index)).copied().flatten());
    let Some(kind) = kind else { return 0 };
    handles().to_driver(kind, value).unwrap_or(0)
}

type Block = [u64; BLOCK_SLOTS];

/// [`call`](super::call) for a 32-bit caller. What has no conversion does not
/// run (invariant 5): it is logged once, and the DLL's thunk answers the
/// command's failure value.
pub(super) fn call(
    host: &SysHost<'_>,
    space: &dyn Space,
    log: &dyn Fn(&str),
    mem: &Guest<'_>,
    command: u16,
    block: &Block,
) -> Result<u64, NtStatus> {
    let mut next = |mem: &dyn Memory, scratch: &mut dyn Scratch, c: u16, b: &Block| {
        let mut driver =
            |mem: &dyn Memory, scratch: &mut dyn Scratch, c: u16, b: &Block| engine().call(host, mem, scratch, c, b);
        low_memory().call(space, log, &mut driver, mem, scratch, c, b)
    };
    let mut scratch = HostScratch::new();
    match vulkan::x86::call(&mut next, mem, &mut scratch, handles(), command, block) {
        Ok(v) => Ok(v),
        Err(Error::Call(e)) => {
            report_void(log, command, e);
            Err(status_of(e))
        }
        Err(e) => {
            report_unconverted(log, command, e);
            Err(NtStatus::NOT_IMPLEMENTED)
        }
    }
}

/// The diagnostic of a call without a conversion, once per command and
/// reason.
fn report_unconverted(log: &dyn Fn(&str), command: u16, e: Error) {
    static REPORTED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let Some(line) = unconverted(nt_types::vulkan::command(command).map_or("?", |c| c.name), e) else { return };
    if REPORTED.lock().unwrap_or_else(|p| p.into_inner()).insert(line.clone()) {
        log(&line);
    }
}

/// The text of [`report_unconverted`]'s line.
fn unconverted(name: &str, e: Error) -> Option<String> {
    let why = match e {
        Error::Call(CallError::Fault | CallError::Dispatch(_)) => return None,
        Error::Unconverted(what) if what == name => "it has no conversion".to_string(),
        Error::Unconverted(what) => format!("{what} has no conversion"),
        Error::UnknownStructure(s_type) => format!("the registry has no structure of type {s_type}"),
        Error::AddressTooHigh => "the driver answered an address above 4 GiB".to_string(),
    };
    Some(format!("vulkan: {name} from 32-bit code failed: {why} (reported once)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reason_is_logged_once() {
        let lines = std::cell::RefCell::new(Vec::new());
        let log = |m: &str| lines.borrow_mut().push(m.to_string());
        let c = nt_types::vulkan::command_index("vkGetBufferDeviceAddress").unwrap();
        for _ in 0..3 {
            report_unconverted(&log, c, Error::Unconverted("vkGetBufferDeviceAddress"));
            report_unconverted(&log, c, Error::Unconverted("VkBufferDeviceAddressInfo"));
            report_unconverted(&log, c, Error::UnknownStructure(7));
            report_unconverted(&log, c, Error::AddressTooHigh);
            report_unconverted(&log, c, Error::Call(CallError::Fault));
        }
        assert_eq!(
            *lines.borrow(),
            ["it has no conversion", "VkBufferDeviceAddressInfo has no conversion"]
                .into_iter()
                .chain(["the registry has no structure of type 7", "the driver answered an address above 4 GiB"])
                .map(|why| format!("vulkan: vkGetBufferDeviceAddress from 32-bit code failed: {why} (reported once)"))
                .collect::<Vec<_>>()
        );
    }

    /// What a direct call skips does nothing for its command: neither the
    /// converter nor the handle table, checked against the converter itself.
    #[test]
    fn a_direct_call_is_what_the_converter_makes_of_it() {
        struct Fake;
        impl Handles for Fake {
            fn to_driver(&self, _: Dispatch, value: u32) -> Option<u64> {
                Some(0x7F00_0000_0000 + u64::from(value))
            }
            fn to_program(&self, _: Dispatch, _: u64, _: u64) -> Option<u32> {
                panic!("a new handle")
            }
            fn forget(&self, _: Dispatch, _: u64) {
                panic!("a handle goes")
            }
        }
        let mut names = Vec::new();
        for (c, index) in nt_types::vulkan::COMMANDS.iter().zip(0..).filter(|&(_, i)| direct(i)) {
            names.push(c.name);
            let mut block = [0u64; BLOCK_SLOTS];
            for (i, slot) in block.iter_mut().enumerate().take(c.params.into()) {
                *slot = if c.allocator & (1 << i) != 0 { 0 } else { 0x100 * (i as u64 + 1) };
            }
            let mut made = Vec::new();
            let mut next = |_: &dyn Memory, _: &mut dyn Scratch, c: u16, b: &Block| {
                made.push((c, *b));
                Ok(0x9_0000_0001)
            };
            let r = vulkan::x86::call(&mut next, &HostScratch::new(), &mut HostScratch::new(), &Fake, index, &block);
            assert_eq!(r, Ok(0x9_0000_0001), "{}", c.name);
            block[0] += 0x7F00_0000_0000;
            assert_eq!(made, [(index, block)], "{}", c.name);
        }
        for name in
            ["vkCmdSetViewport", "vkCmdBindDescriptorSets", "vkCmdPushConstants", "vkCmdDraw", "vkCmdDrawIndexed"]
        {
            assert!(names.contains(&name), "{name}");
        }
        for name in ["vkUnmapMemory", "vkFreeMemory", "vkDestroyDevice", "vkDeviceWaitIdle", "vkGetDeviceProcAddr"] {
            assert!(!names.contains(&name), "{name}");
        }
    }
}
