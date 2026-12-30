//! Building the guest process in the VA manager (plan §5 M2): the fixed
//! pages, the images, the main thread's stack, and the environment, process
//! parameters, PEB and TEB. The loader supplies the bytes (D28); the module
//! loader ([`crate::modules`]) maps the images with [`reserve_image`] and
//! [`write_image`].

use std::mem::offset_of;

use loader::LoadError;
use loader::process::{self as lp, PebInfo, ProcessParams, TebInfo};
use nt_types::Handle;
use nt_types::abi::{Peb, Plain, Teb, TebBlock};
use nt_types::layout::{ALLOCATION_GRANULARITY, GATE_PAGE, HOST_RETURN_SLOT, KUSER_SHARED_DATA, PAGE_SIZE};
use pe::{Image, PeError};

use crate::RunError;
use crate::vm::{Host, MemType, Protect, Vm, VmError};

/// Largest guest stack reservation accepted (`SizeOfStackReserve`), so a
/// hostile header cannot ask for an unbounded commit (D36).
pub const MAX_STACK_RESERVE: u64 = 1 << 30;

/// Is `id` a valid Windows process or thread id: a multiple of 4 that is
/// not 0 or 4?
pub fn valid_client_id(id: u64) -> bool {
    id.is_multiple_of(4) && id > 4 && id <= u32::MAX as u64
}

/// What to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessSpec {
    /// Absolute DOS image and initial directory names.
    pub image_path: String,
    pub current_directory_path: String,
    /// Guest arguments after `argv[0]`.
    pub args: Vec<String>,
    /// `--env K=V` additions to the fixed environment.
    pub env: Vec<(String, String)>,
    /// Guest-visible ids, assigned by the broker (D37, D40): multiples of
    /// 4 in one namespace for processes and threads, never 0 or 4.
    pub process_id: u64,
    pub thread_id: u64,
    /// Reported in the PEB and as `NUMBER_OF_PROCESSORS`.
    pub number_of_processors: u32,
    /// The broker's std handles and current-directory handle, stored in
    /// the process parameters.
    pub std_handles: [Handle; 3],
    pub current_directory: Handle,
    /// The process is attached to a console (D651 item 1): its
    /// `ConsoleHandle` is the connection marker.
    pub console: bool,
    /// The initial `ConsoleFlags` (D654 item 2).
    pub console_flags: u32,
    /// `STARTUPINFO.wShowWindow`, with `STARTF_USESHOWWINDOW` (D1138).
    pub show_window: Option<u16>,
    /// An application child's exact command line and environment block
    /// (D278), instead of `args` and `env`.
    pub command_line: Option<String>,
    pub environment_block: Option<Vec<u8>>,
    /// An application child's `RuntimeData`: its creator's
    /// `STARTUPINFO.lpReserved2` bytes (D674 item 7).
    pub runtime_data: Option<Vec<u8>>,
}

impl ProcessSpec {
    /// The command line the process starts with.
    pub fn whole_command_line(&self) -> Result<String, RunError> {
        if let Some(c) = &self.command_line {
            return Ok(c.clone());
        }
        let mut argv = vec![self.image_path.clone()];
        argv.extend(self.args.iter().cloned());
        Ok(lp::command_line(&argv)?)
    }
}

/// The mapped executable, as [`build`] needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExeInfo {
    pub base: u64,
    pub entry: u64,
    /// `SizeOfStackReserve`.
    pub stack_reserve: u64,
    pub subsystem: u16,
    /// `MajorSubsystemVersion`, `MinorSubsystemVersion` (D791).
    pub subsystem_version: (u16, u16),
    /// A PE32 (i386) exe: its threads' TEB blocks hold a TEB32 after the
    /// TEB64 (D1124).
    pub wow64: bool,
}

impl ExeInfo {
    pub fn new(image: &Image, base: u64) -> ExeInfo {
        ExeInfo {
            base,
            entry: base + image.entry_rva as u64,
            stack_reserve: image.stack_reserve,
            subsystem: image.subsystem,
            subsystem_version: image.subsystem_version,
            wow64: !image.pe32plus,
        }
    }
}

/// The built process: where everything the entry needs is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    pub image_base: u64,
    pub entry: u64,
    pub peb: u64,
    pub teb: u64,
    /// Top of the guest stack (exclusive); the entry runs from here.
    pub stack_base: u64,
    /// Lowest committed stack address.
    pub stack_limit: u64,
    /// Base of the stack reservation (the guard page).
    pub deallocation_stack: u64,
    /// Base of the raw-syscall stack's reservation (D977).
    pub raw_syscall_stack: u64,
}

fn vm_err(what: &'static str) -> impl FnOnce(VmError) -> RunError {
    move |err| RunError::Vm { what, err }
}

/// Reserve and commit fresh memory for `len` bytes, write `bytes(base)`
/// there and leave it with `protect`. `addr` places it, or `None` for
/// anywhere.
pub(crate) fn place<H: Host>(
    vm: &mut Vm<H>,
    what: &'static str,
    addr: Option<u64>,
    len: usize,
    protect: Protect,
    bytes: impl FnOnce(u64) -> Result<Vec<u8>, RunError>,
) -> Result<u64, RunError> {
    let base = vm.reserve(addr, len as u64, MemType::Private, protect).map_err(vm_err(what))?;
    vm.commit(base, len as u64, Protect::ReadWrite).map_err(vm_err(what))?;
    let data = bytes(base)?;
    debug_assert_eq!(data.len(), len);
    vm.write(base, &data).map_err(vm_err(what))?;
    if protect != Protect::ReadWrite {
        vm.protect(base, len as u64, protect).map_err(vm_err(what))?;
    }
    Ok(base)
}

/// The protection of every page of a mapped image: headers and gaps
/// read-only, each section per its characteristics, writable sections
/// copy-on-write as Windows reports them (D98). Shared with image sections
/// (`pe::page_protections`, D445).
pub fn image_page_protections(image: &Image) -> Vec<Protect> {
    pe::page_protections(image)
        .into_iter()
        .map(|p| Protect::from_win32(p).expect("pe gives valid PAGE_* values"))
        .collect()
}

/// Reserve an image's address range at its preferred base; `None` when that
/// is not free, or no base an image can have.
pub fn reserve_preferred<H: Host>(vm: &mut Vm<H>, image: &Image) -> Result<Option<u64>, RunError> {
    if !image.preferred_base.is_multiple_of(ALLOCATION_GRANULARITY) {
        return Ok(None);
    }
    match vm.reserve(Some(image.preferred_base), image.size_of_image as u64, MemType::Image, Protect::ReadOnly) {
        Ok(b) => Ok(Some(b)),
        Err(VmError::Conflict { .. } | VmError::OutOfRange { .. }) => Ok(None),
        Err(e) => Err(RunError::Vm { what: "image", err: e }),
    }
}

/// Reserve an image's address range: at its preferred base if that is
/// free, otherwise anywhere, with relocations applied to `mapped`. Returns
/// the base.
pub fn reserve_image<H: Host>(vm: &mut Vm<H>, image: &Image, mapped: &mut [u8]) -> Result<u64, RunError> {
    let base = match reserve_preferred(vm, image)? {
        Some(b) => b,
        None => {
            if image.relocs_stripped {
                return Err(LoadError::Pe(PeError::RelocsStripped).into());
            }
            let size = image.size_of_image as u64;
            let b = vm.reserve(None, size, MemType::Image, Protect::ReadOnly).map_err(vm_err("image"))?;
            if let Err(e) = pe::relocate(mapped, image, b) {
                let _ = vm.release(b);
                return Err(LoadError::Pe(e).into());
            }
            b
        }
    };
    Ok(base)
}

/// Commit a reserved image read-write, write its bytes, then give each run
/// of pages its final protection, so no page is ever writable and
/// executable.
pub fn write_image<H: Host>(vm: &mut Vm<H>, image: &Image, base: u64, mapped: &[u8]) -> Result<(), RunError> {
    let size = image.size_of_image as u64;
    vm.commit(base, size, Protect::ReadWrite).map_err(vm_err("image"))?;
    vm.write(base, mapped).map_err(vm_err("image"))?;
    let prot = image_page_protections(image);
    let mut i = 0;
    while i < prot.len() {
        let run = prot[i..].iter().take_while(|&&p| p == prot[i]).count();
        if prot[i] != Protect::ReadWrite {
            vm.protect(base + i as u64 * PAGE_SIZE, run as u64 * PAGE_SIZE, prot[i]).map_err(vm_err("image"))?;
        }
        i += run;
    }
    Ok(())
}

/// Map an image with no imports to bind: [`reserve_image`], then
/// [`write_image`]. Returns the base.
pub fn map_image<H: Host>(vm: &mut Vm<H>, image: &Image, mut mapped: Vec<u8>) -> Result<u64, RunError> {
    let base = reserve_image(vm, image, &mut mapped)?;
    write_image(vm, image, base, &mapped)?;
    Ok(base)
}

/// The size of the stack reservation for `SizeOfStackReserve`: at least one
/// allocation granule, rounded up to granules, at most
/// [`MAX_STACK_RESERVE`].
pub fn stack_reserve(size_of_stack_reserve: u64) -> Result<u64, RunError> {
    size_of_stack_reserve
        .max(ALLOCATION_GRANULARITY)
        .checked_next_multiple_of(ALLOCATION_GRANULARITY)
        .filter(|&size| size <= MAX_STACK_RESERVE)
        .ok_or(RunError::StackTooLarge(size_of_stack_reserve))
}

/// Map the fixed pages: `KUSER_SHARED_DATA`, the gate page, whose
/// entry slot holds `gate_entry` (D32) and whose second slot holds where a
/// call from the host returns (D1642), and the fast-sync arena's range
/// (D421). They come first, before any image,
/// so nothing can take their addresses.
pub fn map_fixed_pages<H: Host>(vm: &mut Vm<H>, gate_entry: u64) -> Result<(), RunError> {
    // The entry slot is the page's first `u64` (`docs/abi.md`), which
    // guest-common's `gate_call` and the loader's thunks read.
    let mut gate = vec![0u8; PAGE_SIZE as usize];
    gate_entry.write_to(&mut gate);
    let slot = (HOST_RETURN_SLOT - GATE_PAGE) as usize;
    sys::entry::return_address().write_to(&mut gate[slot..]);
    map_fixed(vm, "gate page", gate, Protect::ReadOnly)
}

/// [`map_fixed_pages`] for a process whose exe is i386 (D1128): the
/// transition page `sys::wow64::transition_page` built, executable, where
/// the gate page goes.
pub fn map_fixed_pages_wow64<H: Host>(vm: &mut Vm<H>, transition: Vec<u8>) -> Result<(), RunError> {
    map_fixed(vm, "transition page", transition, Protect::ExecuteRead)
}

fn map_fixed<H: Host>(vm: &mut Vm<H>, what: &'static str, page: Vec<u8>, protect: Protect) -> Result<(), RunError> {
    let kusd = lp::kuser_shared_data();
    place(vm, "KUSER_SHARED_DATA", Some(KUSER_SHARED_DATA), kusd.len(), Protect::ReadOnly, |_| Ok(kusd))?;
    place(vm, what, Some(GATE_PAGE), page.len(), protect, |_| Ok(page))?;
    // The fast-sync arena's range (D421): zero-filled here, so that guest
    // code finds no entries; the runtime maps the shared arena over it.
    let (base, size) = (nt_types::fastsync::BASE, nt_types::fastsync::SIZE);
    let arena =
        vm.reserve(Some(base), size, MemType::Private, Protect::ReadWrite).map_err(vm_err("fast-sync arena"))?;
    vm.commit(arena, size, Protect::ReadWrite).map_err(vm_err("fast-sync arena"))?;
    Ok(())
}

/// Build the rest of the process around the mapped exe: the main thread's
/// stack, the environment, the process parameters, the PEB and the TEB.
pub fn build<H: Host>(vm: &mut Vm<H>, spec: &ProcessSpec, exe: &ExeInfo) -> Result<Process, RunError> {
    let image_path = spec.image_path.clone();
    let command_line = spec.whole_command_line()?;
    debug_assert!(valid_client_id(spec.process_id) && valid_client_id(spec.thread_id));
    let env_block = match &spec.environment_block {
        Some(b) => lp::x86::environment64(b.clone()),
        None => lp::environment_block(&lp::environment(spec.number_of_processors, &spec.env)?)?,
    };
    let stack_size = stack_reserve(exe.stack_reserve)?;

    // The stack: the lowest page stays reserved as the guard page, the rest
    // is committed.
    let stack = vm.reserve(None, stack_size, MemType::Private, Protect::ReadWrite).map_err(vm_err("stack"))?;
    vm.commit(stack + PAGE_SIZE, stack_size - PAGE_SIZE, Protect::ReadWrite).map_err(vm_err("stack"))?;
    let (stack_base, stack_limit) = (stack + stack_size, stack + PAGE_SIZE);

    let env_size = env_block.len() as u64;
    let environment = place(vm, "environment", None, env_block.len(), Protect::ReadWrite, |_| Ok(env_block))?;
    let mut params = ProcessParams::new(image_path, command_line, environment, env_size);
    params.current_directory = spec.current_directory_path.clone();
    params.std_handles = spec.std_handles;
    params.current_directory_handle = spec.current_directory;
    if spec.console {
        params.console_handle = nt_types::console::CONNECTION_MARKER;
    }
    params.console_flags = spec.console_flags;
    params.show_window = spec.show_window;
    params.runtime_data = spec.runtime_data.clone();
    let params_len = lp::process_parameters_len(&params)?;
    let process_parameters = place(vm, "process parameters", None, params_len, Protect::ReadWrite, |base| {
        Ok(lp::process_parameters(&params, base)?)
    })?;
    let peb_info = PebInfo {
        image_base: exe.base,
        process_parameters,
        number_of_processors: spec.number_of_processors,
        subsystem: exe.subsystem,
        subsystem_version: exe.subsystem_version,
    };
    let peb = place(vm, "PEB", None, Peb::ALLOC_SIZE, Protect::ReadWrite, |_| Ok(lp::peb(&peb_info)))?;
    // A WoW64 thread's block: the TEB64, then its TEB32 (D1124), which
    // `wow64::build32` writes, then its thunk area (D1132).
    let teb_len = if exe.wow64 { loader::process::x86::TEB_BLOCK_SIZE } else { Teb::ALLOC_SIZE };
    let teb = place(vm, "TEB", None, teb_len, Protect::ReadWrite, |base| {
        let mut b = lp::teb(&TebInfo {
            teb: base,
            peb,
            stack_base,
            stack_limit,
            deallocation_stack: stack,
            process_id: spec.process_id,
            thread_id: spec.thread_id,
        });
        b.resize(teb_len, 0);
        Ok(b)
    })?;
    // Kept for the process's life, as the main thread's stack is.
    let raw_syscall_stack = raw_syscall_stack(vm, teb)?;

    Ok(Process {
        image_base: exe.base,
        entry: exe.entry,
        peb,
        teb,
        stack_base,
        stack_limit,
        deallocation_stack: stack,
        raw_syscall_stack,
    })
}

/// The thread's raw-syscall stack (D977): a
/// [`TebBlock::RAW_SYSCALL_STACK_SIZE`] reservation, its lowest page left
/// reserved as a guard and the rest committed, its end written to the
/// thread's TEB block (`raw_syscall_stack`), where ntdll's
/// `minwine_raw_syscall` finds it. Returns the reservation; nothing is left
/// behind on failure.
fn raw_syscall_stack<H: Host>(vm: &mut Vm<H>, teb: u64) -> Result<u64, RunError> {
    let size = TebBlock::RAW_SYSCALL_STACK_SIZE;
    let base = vm.reserve(None, size, MemType::Private, Protect::ReadWrite).map_err(vm_err("raw syscall stack"))?;
    let top = (base + size).to_le_bytes();
    let made = vm
        .commit(base + PAGE_SIZE, size - PAGE_SIZE, Protect::ReadWrite)
        .and_then(|()| vm.write(teb + offset_of!(TebBlock, raw_syscall_stack) as u64, &top));
    if let Err(e) = made {
        let _ = vm.release(base);
        return Err(vm_err("raw syscall stack")(e));
    }
    Ok(base)
}

/// Place the compiled activation contexts read-only and name them in the
/// PEB (D314): `ActivationContextData` (absent without a manifest) and
/// `SystemDefaultActivationContextData`, in a 32-bit process's PEB32 too
/// (D1153).
pub fn place_activation_contexts<H: Host>(
    vm: &mut Vm<H>,
    peb: u64,
    peb32: Option<u32>,
    process: Option<&[u8]>,
    system: &[u8],
) -> Result<(), RunError> {
    // One field store each into the PEB, before the first guest
    // instruction.
    let mut put = |field: usize, field32: usize, blob: &[u8]| -> Result<(), RunError> {
        let b = blob.to_vec();
        let at = place(vm, "activation context", None, b.len(), Protect::ReadOnly, |_| Ok(b))?;
        vm.write(peb + field as u64, &at.to_le_bytes()).map_err(vm_err("PEB"))?;
        let Some(peb32) = peb32 else { return Ok(()) };
        vm.write(u64::from(peb32) + field32 as u64, &(at as u32).to_le_bytes()).map_err(vm_err("PEB32"))
    };
    if let Some(p) = process {
        put(offset_of!(Peb, activation_context_data), Peb::x86_offset("activation_context_data"), p)?;
    }
    let system32 = Peb::x86_offset("system_default_activation_context_data");
    put(offset_of!(Peb, system_default_activation_context_data), system32, system)
}

/// A new thread's stack and TEB (M6), and its raw-syscall stack (D977).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadMemory {
    pub teb: u64,
    /// Top of the stack (exclusive); the thread starts here.
    pub stack_base: u64,
    /// Base of the stack reservation (the guard page).
    pub deallocation_stack: u64,
    /// Base of the raw-syscall stack's reservation.
    pub raw_syscall_stack: u64,
}

/// Reserve a stack of `reserve` bytes (all but the guard page committed,
/// as for the main thread), a TEB for thread `thread_id` of the process
/// whose PEB is `peb`, in a block of `teb_len` bytes (a WoW64 thread's TEB
/// block holds its TEB32 and call-thunk area too, D1132), and the thread's
/// raw-syscall stack (D977). Nothing is left behind on failure.
pub fn build_thread<H: Host>(
    vm: &mut Vm<H>,
    peb: u64,
    process_id: u64,
    thread_id: u64,
    reserve: u64,
    teb_len: usize,
) -> Result<ThreadMemory, RunError> {
    let stack_size = stack_reserve(reserve)?;
    let stack = vm.reserve(None, stack_size, MemType::Private, Protect::ReadWrite).map_err(vm_err("stack"))?;
    if let Err(e) = vm.commit(stack + PAGE_SIZE, stack_size - PAGE_SIZE, Protect::ReadWrite) {
        let _ = vm.release(stack);
        return Err(vm_err("stack")(e));
    }
    let (stack_base, stack_limit) = (stack + stack_size, stack + PAGE_SIZE);
    let teb = place(vm, "TEB", None, teb_len, Protect::ReadWrite, |base| {
        let mut b = lp::teb(&TebInfo {
            teb: base,
            peb,
            stack_base,
            stack_limit,
            deallocation_stack: stack,
            process_id,
            thread_id,
        });
        b.resize(teb_len, 0);
        Ok(b)
    });
    let teb = match teb {
        Ok(teb) => teb,
        Err(e) => {
            let _ = vm.release(stack);
            return Err(e);
        }
    };
    match raw_syscall_stack(vm, teb) {
        Ok(raw) => Ok(ThreadMemory { teb, stack_base, deallocation_stack: stack, raw_syscall_stack: raw }),
        Err(e) => {
            let _ = vm.release(teb);
            let _ = vm.release(stack);
            Err(e)
        }
    }
}

/// Free what [`build_thread`] made.
pub fn free_thread<H: Host>(vm: &mut Vm<H>, t: &ThreadMemory) {
    let _ = vm.release(t.deallocation_stack);
    let _ = vm.release(t.teb);
    let _ = vm.release(t.raw_syscall_stack);
}

#[cfg(test)]
mod tests;
