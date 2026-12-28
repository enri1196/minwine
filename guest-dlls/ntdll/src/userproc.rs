//! `RtlCreateUserStack` and `RtlCreateUserProcess` (D1277): a stack with the
//! sizes a thread's has, and a process through `NtCreateUserProcess` (D991).

use guest_common::field;
use nt_types::abi::{
    IoStatusBlock, ObjectAttributes, Peb, PsAttribute, PsAttributeList, SectionImageInformation, UnicodeString,
};
use nt_types::create_process::user;
use nt_types::file::{OBJ_CASE_INSENSITIVE, access, options, share};
use nt_types::layout::PAGE_SIZE;
use nt_types::memory::PAGE_READONLY;
use nt_types::{Handle, NtStatus, Ptr, SPtr, narrow, wide, wide_s};

use crate::image::RtlImageNtHeader;
use crate::ptr::{self, GuestPtr, addr_of};
use crate::{heap, stubs};

nt_types::abi_struct! {
    #[layout(size = 40, x86 = 20, no_padding)]
    /// `INITIAL_TEB` (phnt).
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub(crate) struct InitialTeb {
        old_stack_base: Ptr = 0 | 0,
        old_stack_limit: Ptr = 8 | 4,
        stack_base: Ptr = 16 | 8,
        stack_limit: Ptr = 24 | 12,
        stack_allocation_base: Ptr = 32 | 16,
    }
}

/// `SEC_IMAGE` (`winnt.h`).
const SEC_IMAGE: u32 = 0x0100_0000;

/// The executable's `SizeOfStackCommit` and `SizeOfStackReserve`.
fn image_stack_sizes() -> (u64, u64) {
    let nt = RtlImageNtHeader(field!(ptr::peb(), Peb.image_base_address).read());
    // As pointers into the headers: the reserve is at 0x60 in both widths.
    let sizes = GuestPtr::<Ptr>::new(nt).add(0x60 / size_of::<Ptr>());
    if nt == 0 { (0, 0) } else { (wide(sizes.add(1).read()), wide(sizes.read())) }
}

/// `NTSTATUS RtlCreateUserStack(SIZE_T CommittedStackSize, SIZE_T
/// MaximumStackSize, ULONG_PTR ZeroBits, SIZE_T PageSize, ULONG_PTR
/// ReserveAlignment, PINITIAL_TEB InitialTeb)`: the sizes are those Learn gives
/// a thread's stack ("Thread Stack Size"), the reservation then rounded up to
/// `ReserveAlignment`. All of it is committed but the lowest page, as a
/// thread's is here (D795): there is no guard page to grow it. A page size or
/// an alignment of 0 is `STATUS_INVALID_PARAMETER` (seen running Wine).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUserStack(
    committed: Ptr,
    maximum: Ptr,
    zero_bits: Ptr,
    page: Ptr,
    alignment: Ptr,
    out: Ptr,
) -> u32 {
    if page == 0 || alignment == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let (image_commit, image_reserve) = image_stack_sizes();
    let sizes = rtl::fiber::stack_sizes(wide(committed), wide(maximum), image_commit, image_reserve);
    let Some(reserve) = sizes.and_then(|s| s.reserve.checked_next_multiple_of(wide(alignment).max(PAGE_SIZE))) else {
        return NtStatus::INVALID_PARAMETER.to_raw();
    };
    let base = match heap::commit_stack(reserve, zero_bits) {
        Ok(base) => base,
        Err(s) => return s,
    };
    GuestPtr::<InitialTeb>::new(wide(out)).write(InitialTeb {
        stack_base: narrow(base + reserve),
        stack_limit: narrow(base + PAGE_SIZE),
        stack_allocation_base: narrow(base),
        ..Default::default()
    });
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlFreeUserStack(PVOID AllocationBase)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeUserStack(base: Ptr) -> u32 {
    heap::free_stack(wide(base))
}

nt_types::abi_struct! {
    #[layout(size = 0x68, x86 = 0x44, no_padding)]
    /// `RTL_USER_PROCESS_INFORMATION` (phnt).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct UserProcessInformation {
        length: u32 = 0 | 0,
        _pad: [u8; nt_types::pick(4, 0)] = 4 | 4,
        process: Ptr = 8 | 4,
        thread: Ptr = 0x10 | 8,
        client_id: [Ptr; 2] = 0x18 | 0xC,
        image: SectionImageInformation = 0x28 | 0x14,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x38, x86 = 0x1C, no_padding)]
    /// `RTL_USER_PROCESS_EXTENDED_PARAMETERS` (phnt).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct ExtendedParameters {
        version: u16 = 0 | 0,
        node_number: u16 = 2 | 2,
        _pad: [u8; nt_types::pick(4, 0)] = 4 | 4,
        process_security_descriptor: Ptr = 8 | 4,
        thread_security_descriptor: Ptr = 0x10 | 8,
        parent_process: Ptr = 0x18 | 0xC,
        debug_port: Ptr = 0x20 | 0x10,
        token: Ptr = 0x28 | 0x14,
        job: Ptr = 0x30 | 0x18,
    }
}

/// `RTL_USER_PROCESS_EXTENDED_PARAMETERS_VERSION`.
const VERSION: u16 = 1;

/// What the image file of the NT path at `path` is.
fn image_information(path: u64) -> Result<SectionImageInformation, u32> {
    /// `SECTION_QUERY`, and the information class.
    const QUERY: u32 = 1;
    const SECTION_IMAGE_INFORMATION: u32 = 1;
    let checked = |s: u32| if s == 0 { Ok(()) } else { Err(s) };
    let mut attributes = ObjectAttributes::new(path, OBJ_CASE_INSENSITIVE);
    let (mut file, mut section, mut iosb) = (0u64, 0u64, IoStatusBlock::default());
    checked(stubs::NtOpenFile(
        narrow(addr_of(&mut file)),
        access::FILE_GENERIC_READ | access::FILE_GENERIC_EXECUTE,
        narrow(addr_of(&mut attributes)),
        narrow(addr_of(&mut iosb)),
        share::READ | share::DELETE,
        options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_NON_DIRECTORY_FILE,
    ))?;
    let made = checked(stubs::NtCreateSection(
        narrow(addr_of(&mut section)),
        QUERY,
        0,
        0,
        PAGE_READONLY,
        SEC_IMAGE,
        narrow(file) as SPtr,
    ));
    stubs::NtClose(narrow(file) as SPtr);
    made?;
    let mut info = SectionImageInformation::default();
    let size = narrow(size_of::<SectionImageInformation>() as u64);
    let asked =
        stubs::NtQuerySection(narrow(section) as SPtr, SECTION_IMAGE_INFORMATION, narrow(addr_of(&mut info)), size, 0);
    stubs::NtClose(narrow(section) as SPtr);
    checked(asked).map(|()| info)
}

/// The new process's and its first thread's descriptors, and where to tell of
/// them.
struct Wanted {
    image: u64,
    parameters: u64,
    process_descriptor: Ptr,
    thread_descriptor: Ptr,
    inherit: bool,
    out: u64,
}

/// The process, with its first thread suspended.
fn create(w: Wanted) -> Result<(), u32> {
    if w.image == 0 || w.parameters == 0 || w.out == 0 {
        return Err(NtStatus::INVALID_PARAMETER.to_raw());
    }
    let information = image_information(w.image)?;
    let name = GuestPtr::<UnicodeString>::new(w.image).read();
    crate::procparams::RtlNormalizeProcessParams(GuestPtr::new(w.parameters));
    let mut client_id = [0 as Ptr; 2];
    let attribute = |attribute: u64, size: usize, value: u64| PsAttribute {
        attribute: narrow(attribute),
        size: narrow(size as u64),
        value: narrow(value),
        return_length: 0,
    };
    let mut list = PsAttributeList {
        total_length: narrow(size_of::<PsAttributeList<2>>() as u64),
        attributes: [
            attribute(user::ATTRIBUTE_IMAGE_NAME, name.length.into(), name.buffer.addr()),
            attribute(user::ATTRIBUTE_CLIENT_ID, size_of_val(&client_id), addr_of(&mut client_id)),
        ],
    };
    let described =
        |descriptor: Ptr| ObjectAttributes { security_descriptor: descriptor, ..ObjectAttributes::new(0, 0) };
    let (mut process_attributes, mut thread_attributes) =
        (described(w.process_descriptor), described(w.thread_descriptor));
    const INFO: u64 = if cfg!(target_arch = "x86") { user::CREATE_INFO_SIZE_X86 } else { user::CREATE_INFO_SIZE };
    let mut info = [0 as Ptr; INFO as usize / size_of::<Ptr>()];
    info[0] = narrow(INFO);
    let (mut process, mut thread) = (0u64, 0u64);
    /// `MAXIMUM_ALLOWED`.
    const ACCESS: u32 = 0x0200_0000;
    let s = stubs::NtCreateUserProcess(
        narrow(addr_of(&mut process)),
        narrow(addr_of(&mut thread)),
        ACCESS,
        ACCESS,
        narrow(addr_of(&mut process_attributes)),
        narrow(addr_of(&mut thread_attributes)),
        if w.inherit { user::PROCESS_INHERIT_HANDLES } else { 0 },
        user::THREAD_SUSPENDED,
        narrow(w.parameters),
        narrow(addr_of(&mut info)),
        narrow(addr_of(&mut list)),
    );
    if s != 0 {
        return Err(s);
    }
    GuestPtr::<UserProcessInformation>::new(w.out).write(UserProcessInformation {
        length: size_of::<UserProcessInformation>() as u32,
        _pad: Default::default(),
        process: narrow(process),
        thread: narrow(thread),
        client_id,
        image: information,
    });
    Ok(())
}

/// Another process as the parent, a port, a token or a job: none is there
/// (D991). A token or job handle that is none has its own error first; a
/// pseudo-handle is no token here (native run 51923981536, D1400).
fn supported(parent: Ptr, port: Ptr, token: Ptr, job: Ptr) -> Result<(), u32> {
    /// `JobObjectBasicAccountingInformation` and `TokenType`.
    const ACCOUNTING: u32 = 1;
    const TOKEN_TYPE: u32 = 8;
    let checked = |s: u32| if s == 0 { Ok(()) } else { Err(s) };
    let mut info = [0u64; 6];
    let at = narrow(addr_of(&mut info));
    if job != 0 {
        checked(stubs::NtQueryInformationJobObject(job as SPtr, ACCOUNTING, at, size_of_val(&info) as u32, 0))?;
    }
    if token != 0 {
        if wide_s(token as SPtr) as i64 <= 0 {
            return Err(NtStatus::INVALID_HANDLE.to_raw());
        }
        let mut size = 0u32;
        checked(stubs::NtQueryInformationToken(token as SPtr, TOKEN_TYPE, at, 4, narrow(addr_of(&mut size))))?;
    }
    let own = parent == 0 || wide_s(parent as SPtr) == Handle::CURRENT_PROCESS.0;
    if own && [port, token, job] == [0; 3] { Ok(()) } else { Err(NtStatus::NOT_SUPPORTED.to_raw()) }
}

/// `NTSTATUS RtlCreateUserProcess(PCUNICODE_STRING NtImagePathName, ULONG
/// ExtendedParameters, PRTL_USER_PROCESS_PARAMETERS ProcessParameters,
/// PSECURITY_DESCRIPTOR ProcessSecurityDescriptor, PSECURITY_DESCRIPTOR
/// ThreadSecurityDescriptor, HANDLE ParentProcess, BOOLEAN InheritHandles,
/// HANDLE DebugPort, HANDLE TokenHandle, PRTL_USER_PROCESS_INFORMATION
/// ProcessInformation)`: the first thread is suspended, and the parameters
/// become normalized (both seen running Wine). `Length` is set (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUserProcess(
    image: Ptr,
    _node: u32,
    parameters: Ptr,
    process_descriptor: Ptr,
    thread_descriptor: Ptr,
    parent: Ptr,
    inherit: u8,
    debug_port: Ptr,
    token: Ptr,
    out: Ptr,
) -> u32 {
    let wanted = Wanted {
        image: wide(image),
        parameters: wide(parameters),
        process_descriptor,
        thread_descriptor,
        inherit: inherit != 0,
        out: wide(out),
    };
    supported(parent, debug_port, token, 0).and_then(|()| create(wanted)).err().unwrap_or(0)
}

/// `NTSTATUS RtlCreateUserProcessEx(PCUNICODE_STRING NtImagePathName,
/// PRTL_USER_PROCESS_PARAMETERS ProcessParameters, BOOLEAN InheritHandles,
/// PRTL_USER_PROCESS_EXTENDED_PARAMETERS ProcessExtendedParameters,
/// PRTL_USER_PROCESS_INFORMATION ProcessInformation)`: another version of the
/// extended parameters is `STATUS_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUserProcessEx(
    image: Ptr,
    parameters: Ptr,
    inherit: u8,
    extended: Ptr,
    out: Ptr,
) -> u32 {
    let mut wanted = Wanted {
        image: wide(image),
        parameters: wide(parameters),
        process_descriptor: 0,
        thread_descriptor: 0,
        inherit: inherit != 0,
        out: wide(out),
    };
    if extended != 0 {
        let e = GuestPtr::<ExtendedParameters>::new(wide(extended)).read();
        if e.version != VERSION {
            return NtStatus::INVALID_PARAMETER.to_raw();
        }
        if let Err(s) = supported(e.parent_process, e.debug_port, e.token, e.job) {
            return s;
        }
        wanted.process_descriptor = e.process_security_descriptor;
        wanted.thread_descriptor = e.thread_security_descriptor;
    }
    create(wanted).err().unwrap_or(0)
}
