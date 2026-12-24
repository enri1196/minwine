//! `MinwineVulkan` from 32-bit code (D1165): the call goes through the
//! converter ([`vulkan::x86`]), with the process's table of handle values
//! (D1166) and the memory mapped below the program's limit (D1167) between
//! it and the engine.

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

use nt_types::layout::ALLOCATION_GRANULARITY;
use vulkan::engine::CallError;
use vulkan::handles32::Table;
use vulkan::low_memory::{LowMemory, Space};
use vulkan::memory::Scratch;
use vulkan::x86::Error;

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
    HANDLES.get_or_init(Table::new)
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
}
