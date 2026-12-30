//! `RtlCreateUserStack` and `RtlCreateUserProcess` (D1277): a stack with the
//! sizes a thread's has, and a process through `NtCreateUserProcess` (D991).

use core::ffi::c_void;
use core::mem::{ManuallyDrop, size_of};

use guest_common::field;
use guest_common::handle::Handle;
use nt_types::abi::{
    ClientId, IoStatusBlock, ObjectAttributes, Peb, PsAttribute, PsAttributeList, RtlUserProcessParameters,
    SectionImageInformation, UnicodeString,
};
use nt_types::create_process::user;
use nt_types::file::{OBJ_CASE_INSENSITIVE, access, options, share};
use nt_types::layout::PAGE_SIZE;
use nt_types::memory::PAGE_READONLY;
use nt_types::{NtStatus, Ptr, narrow, pick};

use crate::image::RtlImageNtHeader;
use crate::ntbase::checked;
use crate::ownhandle::OwnedHandle;
use crate::ptr::{self, GuestPtr};
use crate::{heap, stubs};

nt_types::abi_struct! {
    #[layout(size = 40, x86 = 20, no_padding)]
    /// `INITIAL_TEB` (phnt).
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct InitialTeb {
        old_stack_base: StackPtr = 0 | 0,
        old_stack_limit: StackPtr = 8 | 4,
        stack_base: StackPtr = 16 | 8,
        stack_limit: StackPtr = 24 | 12,
        stack_allocation_base: StackPtr = 32 | 16,
    }
}

/// A place in a stack.
type StackPtr = GuestPtr<u8>;

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding)]
    /// The sizes asked for a thread's stack, 0 for the program's own.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct StackSizes {
        pub(crate) reserve: usize = 0 | 0,
        pub(crate) commit: usize = 8 | 4,
    }
}

/// `SEC_IMAGE` (`winnt.h`).
const SEC_IMAGE: u32 = 0x0100_0000;

/// The executable's `SizeOfStackReserve` and `SizeOfStackCommit`.
pub(crate) fn image_stack_sizes() -> StackSizes {
    let nt = RtlImageNtHeader(field!(ptr::peb(), Peb.image_base_address).cast().read());
    // As pointers into the headers: the reserve is at 0x60 in both widths.
    let sizes = nt.cast::<u8>().add(0x60).cast::<StackSizes>();
    if nt.is_null() { StackSizes::default() } else { sizes.read() }
}

/// How much `RtlCreateUserStack` reserves: a size of 0 is the image's, a commit size that
/// is not below the reserve makes it a multiple of 1 MB (Learn, "Thread Stack Size"), and
/// then the low bits of `alignment` less 1 go, which need not be a power of 2 (native run
/// A31). `None` when it overflows.
fn stack_reserve(asked: StackSizes, image: StackSizes, alignment: usize) -> Option<usize> {
    let or = |asked: usize, image: usize| if asked == 0 { image } else { asked };
    let (commit, mut reserve) = (or(asked.commit, image.commit), or(asked.reserve, image.reserve));
    if commit >= reserve {
        reserve = commit.checked_next_multiple_of(rtl::fiber::RESERVE_ROUND as usize)?;
    }
    let low = alignment - 1;
    (reserve.checked_add(low)? & !low).checked_next_multiple_of(PAGE_SIZE as usize)
}

/// `NTSTATUS RtlCreateUserStack(SIZE_T CommittedStackSize, SIZE_T
/// MaximumStackSize, ULONG_PTR ZeroBits, SIZE_T PageSize, ULONG_PTR
/// ReserveAlignment, PINITIAL_TEB InitialTeb)`: [`stack_reserve`] bytes. All of it is committed but the lowest page, as a
/// thread's is here (D795): there is no guard page to grow it. A page size or
/// an alignment of 0 is `STATUS_INVALID_PARAMETER` (native run A31).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUserStack(
    committed: usize,
    maximum: usize,
    zero_bits: usize,
    page: usize,
    alignment: usize,
    out: GuestPtr<InitialTeb>,
) -> NtStatus {
    if page == 0 || alignment == 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    let asked = StackSizes { reserve: maximum, commit: committed };
    let Some(reserve) = stack_reserve(asked, image_stack_sizes(), alignment) else {
        return NtStatus::INVALID_PARAMETER;
    };
    let stack = match heap::OwnedStack::new(reserve, zero_bits) {
        Ok(stack) => stack,
        Err(status) => return status,
    };
    let base = stack.start();
    let teb = InitialTeb {
        stack_base: base.add(reserve),
        stack_limit: base.add(PAGE_SIZE as usize),
        stack_allocation_base: base,
        ..Default::default()
    };
    // Freed if it cannot be told of, where Windows leaves it (native run A31).
    let (stack, ()) = ptr::keeping(stack, |_| out.write(teb));
    // The program's, for `RtlFreeUserStack`.
    let _ = ManuallyDrop::new(stack);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlFreeUserStack(PVOID AllocationBase)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeUserStack(base: StackPtr) -> NtStatus {
    heap::free_stack(base)
}

nt_types::abi_struct! {
    #[layout(size = 0x68, x86 = 0x44, no_padding)]
    /// `RTL_USER_PROCESS_INFORMATION` (phnt).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct UserProcessInformation {
        length: u32 = 0 | 0,
        _pad: [u8; pick(4, 0)] = 4 | 4,
        process: Handle = 8 | 4,
        thread: Handle = 0x10 | 8,
        client_id: ClientId = 0x18 | 0xC,
        image: SectionImageInformation = 0x28 | 0x14,
    }
}

/// A `SECURITY_DESCRIPTOR`, which the kernel reads.
type DescriptorPtr = GuestPtr<c_void>;
type ParamsPtr = GuestPtr<RtlUserProcessParameters>;

nt_types::abi_struct! {
    #[layout(size = 0x38, x86 = 0x1C, no_padding)]
    /// `RTL_USER_PROCESS_EXTENDED_PARAMETERS` (phnt).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct ExtendedParameters {
        version: u16 = 0 | 0,
        node_number: u16 = 2 | 2,
        _pad: [u8; pick(4, 0)] = 4 | 4,
        process_descriptor: DescriptorPtr = 8 | 4,
        thread_descriptor: DescriptorPtr = 0x10 | 8,
        parent: Handle = 0x18 | 0xC,
        debug_port: Handle = 0x20 | 0x10,
        token: Handle = 0x28 | 0x14,
        job: Handle = 0x30 | 0x18,
    }
}

/// `RTL_USER_PROCESS_EXTENDED_PARAMETERS_VERSION`.
const VERSION: u16 = 1;

/// What the image file of the NT path `path` is.
fn image_information(mut path: UnicodeString) -> Result<SectionImageInformation, NtStatus> {
    /// `SECTION_QUERY`, and the information class.
    const QUERY: u32 = 1;
    const SECTION_IMAGE_INFORMATION: u32 = 1;
    let name = GuestPtr::of(&mut path).addr(); // raw-address: nt-types' structure takes a number
    let mut attributes = ObjectAttributes::new(name, OBJ_CASE_INSENSITIVE);
    let (attributes, mut iosb) = (GuestPtr::of(&mut attributes), IoStatusBlock::default());
    let iosb = GuestPtr::of(&mut iosb);
    let file = OwnedHandle::made(|out| {
        stubs::NtOpenFile(
            out,
            access::FILE_GENERIC_READ | access::FILE_GENERIC_EXECUTE,
            attributes,
            iosb,
            share::READ | share::DELETE,
            options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_NON_DIRECTORY_FILE,
        )
    })?;
    let section = OwnedHandle::made(|out| {
        stubs::NtCreateSection(out, QUERY, GuestPtr::null(), GuestPtr::null(), PAGE_READONLY, SEC_IMAGE, file.get())
    })?;
    let mut info = SectionImageInformation::default();
    let (at, size) = (GuestPtr::of(&mut info).cast(), size_of::<SectionImageInformation>());
    checked(stubs::NtQuerySection(section.get(), SECTION_IMAGE_INFORMATION, at, size, GuestPtr::null()))?;
    Ok(info)
}

/// The new process's and its first thread's descriptors, and where to tell of
/// them.
struct Wanted {
    image: GuestPtr<UnicodeString>,
    parameters: ParamsPtr,
    process_descriptor: DescriptorPtr,
    thread_descriptor: DescriptorPtr,
    inherit: bool,
    out: GuestPtr<UserProcessInformation>,
}

/// A process that has not run yet, whose creator has not got it: it ends with this.
struct NewProcess {
    process: OwnedHandle,
    thread: OwnedHandle,
}

impl Drop for NewProcess {
    fn drop(&mut self) {
        stubs::NtTerminateProcess(self.process.get(), NtStatus::ACCESS_VIOLATION);
    }
}

/// `Length` is set before anything is looked at, for a call that fails too (native run
/// A31).
fn set_length(out: GuestPtr<UserProcessInformation>) {
    if !out.is_null() {
        field!(out, UserProcessInformation.length).write(size_of::<UserProcessInformation>() as u32);
    }
}

/// The process, with its first thread suspended.
fn create(w: Wanted) -> Result<(), NtStatus> {
    if w.image.is_null() || w.parameters.is_null() || w.out.is_null() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let name = w.image.read();
    let information = image_information(name)?;
    crate::procparams::RtlNormalizeProcessParams(w.parameters);
    let mut client_id = ClientId::default();
    type Value = Ptr; // raw-address: an attribute's value is a number or an address
    let attribute = |attribute: u64, size: usize, value: Value| PsAttribute {
        attribute: narrow(attribute),
        size: size as Ptr, // raw-address: a size, as wide as a pointer
        value,
        return_length: 0,
    };
    let text = GuestPtr::from(name.buffer);
    let mut list = PsAttributeList {
        total_length: size_of::<PsAttributeList<2>>() as Ptr, // raw-address: a size, as wide as a pointer
        attributes: [
            attribute(user::ATTRIBUTE_IMAGE_NAME, name.length.into(), text.arg()),
            attribute(user::ATTRIBUTE_CLIENT_ID, size_of::<ClientId>(), GuestPtr::of(&mut client_id).arg()),
        ],
    };
    let described = |descriptor: DescriptorPtr| ObjectAttributes {
        security_descriptor: descriptor.arg(),
        ..ObjectAttributes::new(0, 0)
    };
    let (mut process_attributes, mut thread_attributes) =
        (described(w.process_descriptor), described(w.thread_descriptor));
    const INFO: u64 = if cfg!(target_arch = "x86") { user::CREATE_INFO_SIZE_X86 } else { user::CREATE_INFO_SIZE };
    let mut info = [0 as Ptr; INFO as usize / size_of::<Ptr>()]; // raw-address: a structure of which only the size is known
    info[0] = narrow(INFO);
    /// `MAXIMUM_ALLOWED`.
    const ACCESS: u32 = 0x0200_0000;
    let mut first = Err(NtStatus::UNSUCCESSFUL);
    let process = OwnedHandle::made(|process| {
        let mut status = NtStatus::SUCCESS;
        first = OwnedHandle::made(|thread| {
            status = stubs::NtCreateUserProcess(
                process,
                thread,
                ACCESS,
                ACCESS,
                GuestPtr::of(&mut process_attributes),
                GuestPtr::of(&mut thread_attributes),
                if w.inherit { user::PROCESS_INHERIT_HANDLES } else { 0 },
                user::THREAD_SUSPENDED,
                w.parameters,
                GuestPtr::of(&mut info).cast(),
                GuestPtr::of(&mut list).cast(),
            );
            status
        });
        status
    })?;
    let new = NewProcess { process, thread: first? };
    let made = UserProcessInformation {
        length: size_of::<UserProcessInformation>() as u32,
        _pad: Default::default(),
        process: new.process.get(),
        thread: new.thread.get(),
        client_id,
        image: information,
    };
    let (new, ()) = ptr::keeping(new, |_| w.out.write(made));
    // The caller's.
    let _ = ManuallyDrop::new(new);
    Ok(())
}

/// Another process as the parent, a port, a token or a job: none is there
/// (D991). A token or job handle that is none has its own error first; a
/// pseudo-handle is no token here (native run 51923981536, D1400).
fn supported(parent: Handle, port: Handle, token: Handle, job: Handle) -> Result<(), NtStatus> {
    /// `JobObjectBasicAccountingInformation` and `TokenType`.
    const ACCOUNTING: u32 = 1;
    const TOKEN_TYPE: u32 = 8;
    let mut info = [0u64; 6];
    let at = GuestPtr::of(&mut info).cast();
    if !job.is_null() {
        checked(stubs::NtQueryInformationJobObject(
            job,
            ACCOUNTING,
            at,
            size_of::<[u64; 6]>() as u32,
            GuestPtr::null(),
        ))?;
    }
    if !token.is_null() {
        let number = token.wide() as i64; // raw-address: a pseudo handle is negative
        if number < 0 {
            return Err(NtStatus::INVALID_HANDLE);
        }
        let mut size = 0u32;
        checked(stubs::NtQueryInformationToken(token, TOKEN_TYPE, at, 4, GuestPtr::of(&mut size)))?;
    }
    let own = parent.is_null() || parent == Handle::CURRENT_PROCESS;
    if own && [port, token, job] == [Handle::NULL; 3] { Ok(()) } else { Err(NtStatus::NOT_SUPPORTED) }
}

/// `NTSTATUS RtlCreateUserProcess(PCUNICODE_STRING NtImagePathName, ULONG
/// ExtendedParameters, PRTL_USER_PROCESS_PARAMETERS ProcessParameters,
/// PSECURITY_DESCRIPTOR ProcessSecurityDescriptor, PSECURITY_DESCRIPTOR
/// ThreadSecurityDescriptor, HANDLE ParentProcess, BOOLEAN InheritHandles,
/// HANDLE DebugPort, HANDLE TokenHandle, PRTL_USER_PROCESS_INFORMATION
/// ProcessInformation)`: the first thread is suspended, and the parameters
/// become normalized (seen running Wine).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlCreateUserProcess(
    image: GuestPtr<UnicodeString>,
    _node: u32,
    parameters: ParamsPtr,
    process_descriptor: DescriptorPtr,
    thread_descriptor: DescriptorPtr,
    parent: Handle,
    inherit: u8,
    debug_port: Handle,
    token: Handle,
    out: GuestPtr<UserProcessInformation>,
) -> NtStatus {
    set_length(out);
    let wanted = Wanted { image, parameters, process_descriptor, thread_descriptor, inherit: inherit != 0, out };
    match supported(parent, debug_port, token, Handle::NULL).and_then(|()| create(wanted)) {
        Ok(()) => NtStatus::SUCCESS,
        Err(status) => status,
    }
}

/// `NTSTATUS RtlCreateUserProcessEx(PCUNICODE_STRING NtImagePathName,
/// PRTL_USER_PROCESS_PARAMETERS ProcessParameters, BOOLEAN InheritHandles,
/// PRTL_USER_PROCESS_EXTENDED_PARAMETERS ProcessExtendedParameters,
/// PRTL_USER_PROCESS_INFORMATION ProcessInformation)`: another version of the
/// extended parameters is `STATUS_INVALID_PARAMETER` (native run A31).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUserProcessEx(
    image: GuestPtr<UnicodeString>,
    parameters: ParamsPtr,
    inherit: u8,
    extended: GuestPtr<ExtendedParameters>,
    out: GuestPtr<UserProcessInformation>,
) -> NtStatus {
    set_length(out);
    let (mut process_descriptor, mut thread_descriptor) = (GuestPtr::null(), GuestPtr::null());
    if !extended.is_null() {
        let e = extended.read();
        if e.version != VERSION {
            return NtStatus::INVALID_PARAMETER;
        }
        if let Err(status) = supported(e.parent, e.debug_port, e.token, e.job) {
            return status;
        }
        (process_descriptor, thread_descriptor) = (e.process_descriptor, e.thread_descriptor);
    }
    create(Wanted { image, parameters, process_descriptor, thread_descriptor, inherit: inherit != 0, out })
        .err()
        .unwrap_or(NtStatus::SUCCESS)
}
