//! Building the guest process in the VA manager (plan §5 M2): the fixed
//! pages, the image, the main thread's stack, and the environment, process
//! parameters, PEB and TEB. The loader supplies the bytes (D28).

use loader::LoadError;
use loader::process::{self as lp, PebInfo, ProcessParams, TebInfo};
use nt_types::layout::{self, ALLOCATION_GRANULARITY, GATE_PAGE, KUSER_SHARED_DATA, PAGE_SIZE};
use pe::{Image, PeError};

use crate::RunError;
use crate::vm::{Host, MemType, Protect, Vm, VmError};

/// Largest guest stack reservation accepted (`SizeOfStackReserve`), so a
/// hostile header cannot ask for an unbounded commit (D36).
pub const MAX_STACK_RESERVE: u64 = 1 << 30;

/// The process id the guest sees (`ClientId.UniqueProcess`). Process and
/// thread ids share one namespace, as on Windows: multiples of 4, never 0
/// (Idle) or 4 (System), and never host pids or tids (D37). M3's broker
/// takes over assigning them.
pub const PROCESS_ID: u64 = 8;
/// The main thread's id (`ClientId.UniqueThread`), the next id after
/// [`PROCESS_ID`].
pub const MAIN_THREAD_ID: u64 = 12;

/// Is `id` a valid Windows process or thread id: a multiple of 4 that is
/// not 0 or 4?
pub fn valid_client_id(id: u64) -> bool {
    id.is_multiple_of(4) && id > 4 && id <= u32::MAX as u64
}

/// What to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessSpec {
    pub exe: Vec<u8>,
    /// The exe's file name, which becomes `C:\app\<file_name>`.
    pub file_name: String,
    /// Guest arguments after `argv[0]`.
    pub args: Vec<String>,
    /// `--env K=V` additions to the fixed environment.
    pub env: Vec<(String, String)>,
    /// Guest-visible ids; see [`PROCESS_ID`].
    pub process_id: u64,
    pub thread_id: u64,
    /// Reported in the PEB and as `NUMBER_OF_PROCESSORS`.
    pub number_of_processors: u32,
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
}

fn vm_err(what: &'static str) -> impl FnOnce(VmError) -> RunError {
    move |err| RunError::Vm { what, err }
}

/// Reserve and commit fresh memory for `len` bytes, write `bytes(base)`
/// there and leave it with `protect`. `addr` places it, or `None` for
/// anywhere.
fn place<H: Host>(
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

/// The protection of a section's pages. Writable sections are reported as
/// `PAGE_WRITECOPY`, as Windows does for images. `pe::parse` already
/// rejected W+X sections.
fn section_protect(p: pe::Prot) -> Protect {
    match (p.read, p.write, p.execute) {
        (_, true, _) => Protect::WriteCopy,
        (true, false, true) => Protect::ExecuteRead,
        (false, false, true) => Protect::Execute,
        (true, false, false) => Protect::ReadOnly,
        (false, false, false) => Protect::NoAccess,
    }
}

/// The protection of every page of a mapped image: headers and gaps
/// read-only, each section per its characteristics.
pub fn image_page_protections(image: &Image) -> Vec<Protect> {
    let pages = (image.size_of_image as u64).div_ceil(PAGE_SIZE) as usize;
    let mut prot = vec![Protect::ReadOnly; pages];
    for s in &image.sections {
        let first = (s.rva as u64 / PAGE_SIZE) as usize;
        let last = ((s.rva as u64 + s.virtual_size as u64).div_ceil(PAGE_SIZE) as usize).min(pages);
        prot[first..last].fill(section_protect(s.prot));
    }
    prot
}

/// Map an image: at its preferred base if that is free, otherwise anywhere
/// with relocations applied. Committed read-write while the bytes are
/// written, then each run of pages gets its final protection, so no page
/// is ever writable and executable. Returns the base.
pub fn map_image<H: Host>(vm: &mut Vm<H>, image: &Image, mut mapped: Vec<u8>) -> Result<u64, RunError> {
    let size = image.size_of_image as u64;
    let at_preferred = if image.preferred_base.is_multiple_of(ALLOCATION_GRANULARITY) {
        match vm.reserve(Some(image.preferred_base), size, MemType::Image, Protect::ReadOnly) {
            Ok(b) => Some(b),
            Err(VmError::Conflict { .. } | VmError::OutOfRange { .. }) => None,
            Err(e) => return Err(RunError::Vm { what: "image", err: e }),
        }
    } else {
        None
    };
    let base = match at_preferred {
        Some(b) => b,
        None => {
            if image.relocs_stripped {
                return Err(LoadError::Pe(PeError::RelocsStripped).into());
            }
            let b = vm.reserve(None, size, MemType::Image, Protect::ReadOnly).map_err(vm_err("image"))?;
            pe::relocate(&mut mapped, image, b).map_err(LoadError::Pe)?;
            b
        }
    };
    vm.commit(base, size, Protect::ReadWrite).map_err(vm_err("image"))?;
    vm.write(base, &mapped).map_err(vm_err("image"))?;
    let prot = image_page_protections(image);
    let mut i = 0;
    while i < prot.len() {
        let run = prot[i..].iter().take_while(|&&p| p == prot[i]).count();
        if prot[i] != Protect::ReadWrite {
            vm.protect(base + i as u64 * PAGE_SIZE, run as u64 * PAGE_SIZE, prot[i]).map_err(vm_err("image"))?;
        }
        i += run;
    }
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

/// Build the process: everything the entry point expects to find. Nothing
/// is mapped unless the image passes the M2 checks.
pub fn build<H: Host>(vm: &mut Vm<H>, spec: &ProcessSpec) -> Result<Process, RunError> {
    let image = pe::parse(&spec.exe).map_err(LoadError::Pe)?;
    let mapped = pe::map(&spec.exe, &image);
    lp::check_m2_image(&mapped, &image)?;
    let image_path = lp::image_path(&spec.file_name)?;
    let mut argv = vec![image_path.clone()];
    argv.extend(spec.args.iter().cloned());
    let command_line = lp::command_line(&argv)?;
    debug_assert!(valid_client_id(spec.process_id) && valid_client_id(spec.thread_id));
    let env_block = lp::environment_block(&lp::environment(spec.number_of_processors, &spec.env)?)?;
    let stack_size = stack_reserve(image.stack_reserve)?;

    // Fixed pages first, then the image at its preferred base, so our own
    // allocations never push the image off it.
    let kusd = lp::kuser_shared_data();
    place(vm, "KUSER_SHARED_DATA", Some(KUSER_SHARED_DATA), kusd.len(), Protect::ReadOnly, |_| Ok(kusd))?;
    // The gate entry slot stays 0 until the gate exists (M3, D32).
    let gate = vec![0u8; PAGE_SIZE as usize];
    place(vm, "gate page", Some(GATE_PAGE), gate.len(), Protect::ReadOnly, |_| Ok(gate))?;
    let image_base = map_image(vm, &image, mapped)?;

    // The stack: the lowest page stays reserved as the guard page, the rest
    // is committed.
    let stack = vm.reserve(None, stack_size, MemType::Private, Protect::ReadWrite).map_err(vm_err("stack"))?;
    vm.commit(stack + PAGE_SIZE, stack_size - PAGE_SIZE, Protect::ReadWrite).map_err(vm_err("stack"))?;
    let (stack_base, stack_limit) = (stack + stack_size, stack + PAGE_SIZE);

    let env_size = env_block.len() as u64;
    let environment = place(vm, "environment", None, env_block.len(), Protect::ReadWrite, |_| Ok(env_block))?;
    let params = ProcessParams::new(image_path, command_line, environment, env_size);
    let params_len = lp::process_parameters_len(&params)?;
    let process_parameters = place(vm, "process parameters", None, params_len, Protect::ReadWrite, |base| {
        Ok(lp::process_parameters(&params, base)?)
    })?;
    let peb_info = PebInfo {
        image_base,
        process_parameters,
        number_of_processors: spec.number_of_processors,
        subsystem: image.subsystem,
    };
    let peb = place(vm, "PEB", None, layout::peb::ALLOC_SIZE, Protect::ReadWrite, |_| Ok(lp::peb(&peb_info)))?;
    let teb = place(vm, "TEB", None, layout::teb::ALLOC_SIZE, Protect::ReadWrite, |base| {
        Ok(lp::teb(&TebInfo {
            teb: base,
            peb,
            stack_base,
            stack_limit,
            deallocation_stack: stack,
            process_id: spec.process_id,
            thread_id: spec.thread_id,
        }))
    })?;

    Ok(Process {
        image_base,
        entry: image_base + image.entry_rva as u64,
        peb,
        teb,
        stack_base,
        stack_limit,
        deallocation_stack: stack,
    })
}

#[cfg(test)]
mod tests;
