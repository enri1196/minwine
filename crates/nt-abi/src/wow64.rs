//! The calls of 32-bit code (WoW64, D1125 option 2; D1130, D1132).
//!
//! The 32-bit ntdll builds the same [`RawCall`] record as the 64-bit one:
//! each argument widened to 64 bits, handles sign-extended, pointers
//! zero-extended (D1127). What differs is the memory the arguments point
//! at: a pointer-sized field is 4 bytes in 32-bit code. A thunk here
//! rewrites each call for the 64-bit decoder, as Windows' wow64.dll does
//! (D1132):
//!
//! - each argument has a shape ([`A`]): a plain value passes as it is; a
//!   pointer to a 32-bit structure is widened into the calling thread's
//!   thunk area, and the argument then points there;
//! - outputs written there (handles, pointers, `IO_STATUS_BLOCK`s,
//!   information classes with pointer-sized fields) are narrowed back into
//!   the caller's memory once the handler returns ([`finish`]);
//! - an information class not converted yet fails with
//!   `STATUS_NOT_IMPLEMENTED` ("fail visibly"), and the runtime logs it.
//!
//! A pointer the thunk cannot read (NULL, misaligned, unmapped) is passed
//! on as it is, so the handler answers it with the status Windows gives.

mod context;
mod icb;
mod info;
mod native;
mod token;
mod window;

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::abi::{
    ClientId, ClientId32, IoStatusBlock32, KeyValueEntry, KeyValueEntry32, ObjectAttributes, ObjectAttributes32, Plain,
    SecurityDescriptor, UnicodeString, UnicodeString32, Wow64Struct,
};
use nt_types::{NtStatus, RawCall, Sysno};

pub use info::Out;
pub use native::Native;
pub use window::Window;

/// What the thunks need of the calling thread and its process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ctx {
    /// The thread's thunk area: 16-aligned, written only by the thunks.
    pub scratch: u64,
    pub scratch_len: u64,
    /// The process's PEB, and the PEB32 32-bit code is given instead.
    pub peb64: u64,
    pub peb32: u64,
    /// What a TEB64's address adds to give its TEB32.
    pub teb32_delta: u64,
    /// The highest address 32-bit code can use (D1124).
    pub user_max: u64,
    /// Whether the thread's file-system redirection is on (D1128): file
    /// names under `System32` then name `SysWOW64`.
    pub fs_redirect: bool,
}

/// How a call's argument is passed from 32-bit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A {
    /// A value, or a pointer to memory with no pointer-sized field.
    V,
    /// `PHANDLE`: a handle written (or read and written); sign-extended.
    H,
    /// `PVOID *`, `PSIZE_T`, `PULONG_PTR`: zero-extended.
    P,
    /// `PIO_STATUS_BLOCK`.
    Io,
    /// `POBJECT_ATTRIBUTES` (with its `UNICODE_STRING` and absolute
    /// security descriptor).
    Oa,
    /// `PUNICODE_STRING` or `PSTRING`, read.
    Us,
    /// `PCLIENT_ID`, read.
    Cid,
    /// `PSECURITY_DESCRIPTOR`, read.
    Sd,
}

use A::{Cid, H, Io, Oa, P, Sd, Us, V};

/// How a call from 32-bit code is handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind32 {
    /// Every argument a plain value: the call passes as it is.
    Same,
    /// Converted here.
    Native32,
}

/// The kind of call `nr` from 32-bit code.
pub fn kind(nr: Sysno) -> Kind32 {
    match plan(nr) {
        Plan::Args(a) if a.iter().all(|k| *k == V) => Kind32::Same,
        Plan::Args(_) | Plan::Special => Kind32::Native32,
    }
}

/// The argument shapes of call `nr`, when they do not depend on an
/// argument (the table the tests check against each call's `argc`).
pub fn shapes(nr: Sysno) -> Option<&'static [A]> {
    match plan(nr) {
        Plan::Args(a) => Some(a),
        _ => None,
    }
}

enum Plan {
    Args(&'static [A]),
    Special,
}

/// Each call's argument shapes (the 64-bit decoders' order and count), or
/// `Special` for the calls whose conversion depends on an argument. Every
/// call is named: a new one does not compile without its conversion.
fn plan(nr: Sysno) -> Plan {
    use Sysno as S;
    Plan::Args(match nr {
        S::NtTerminateProcess => &[V, V],
        S::NtWriteFile | S::NtReadFile => &[V, V, V, V, Io, V, V, V, V],
        S::NtCreateFile => &[H, V, Oa, Io, V, V, V, V, V, V, V],
        S::NtClose => &[V],
        S::NtQueryInformationFile => &[V, Io, V, V, V],
        S::NtSetInformationFile => return Plan::Special,
        S::NtQueryInformationProcess => return Plan::Special,
        S::NtQuerySystemInformation => return Plan::Special,
        S::NtAllocateVirtualMemory => &[V, P, V, P, V, V],
        S::NtFreeVirtualMemory => &[V, P, P, V],
        S::NtProtectVirtualMemory => &[V, P, P, V, V],
        S::NtQueryVirtualMemory => return Plan::Special,
        S::NtOpenFile => &[H, V, Oa, Io, V, V],
        S::LdrLoadDll => &[V, V, Us, P],
        S::LdrGetDllHandle => &[V, V, Us, P],
        S::LdrGetProcedureAddress => &[V, Us, V, P],
        S::LdrUnloadDll => &[V],
        S::LdrShutdownProcess => &[],
        S::LdrAddRefDll => &[V, V],
        S::LdrDisableThreadCalloutsForDll => &[V],
        S::MinwineFailClosedThunk => &[V],
        S::NtQuerySystemTime => &[V],
        S::NtQueryPerformanceCounter => &[V, V],
        S::NtFlushInstructionCache => &[V, V, V],
        S::NtQueryAttributesFile | S::NtQueryFullAttributesFile => &[Oa, V],
        S::NtQueryDirectoryFile => &[V, V, V, V, Io, V, V, V, V, Us, V],
        S::NtQueryDirectoryFileEx => &[V, V, V, V, Io, V, V, V, V, Us],
        S::NtDeleteFile => &[Oa],
        S::NtFlushBuffersFile => &[V, Io],
        S::NtQueryVolumeInformationFile => &[V, Io, V, V, V],
        S::NtDuplicateObject => &[V, V, V, H, V, V, V],
        S::NtQueryObject => return Plan::Special,
        S::NtSetInformationObject => &[V, V, V, V],
        S::NtLockFile => &[V, V, V, V, Io, V, V, V, V, V],
        S::NtUnlockFile => &[V, Io, V, V, V],
        S::MinwineLog => &[V, V],
        S::NtCreateEvent => &[H, V, Oa, V, V],
        S::NtOpenEvent | S::NtOpenMutant | S::NtOpenSemaphore | S::NtOpenTimer => &[H, V, Oa],
        S::NtSetEvent | S::NtResetEvent | S::NtPulseEvent | S::NtReleaseMutant => &[V, V],
        S::NtClearEvent | S::NtSetEventBoostPriority => &[V],
        S::NtQueryEvent | S::NtQuerySemaphore => &[V, V, V, V, V],
        S::NtQueryMutant => return Plan::Special,
        S::NtCreateMutant => &[H, V, Oa, V],
        S::NtCreateSemaphore => &[H, V, Oa, V, V],
        S::NtReleaseSemaphore => &[V, V, V],
        S::NtWaitForSingleObject => &[V, V, V],
        S::NtWaitForMultipleObjects => return Plan::Special,
        S::NtSignalAndWaitForSingleObject => &[V, V, V, V],
        S::NtTerminateThread | S::NtResumeThread | S::NtSuspendThread | S::NtAlertResumeThread => &[V, V],
        S::NtOpenThread | S::NtOpenProcess => &[H, V, Oa, Cid],
        S::NtQueryInformationThread | S::NtSetInformationThread => return Plan::Special,
        S::NtDelayExecution | S::NtWaitForAlertByThreadId => &[V, V],
        S::NtYieldExecution | S::LdrShutdownThread | S::NtTestAlert | S::NtFlushProcessWriteBuffers => &[],
        S::NtAlertThreadByThreadId | S::NtAlertThread => &[V],
        S::LdrLockLoaderLock => &[V, V, P],
        S::LdrUnlockLoaderLock => &[V, V],
        // The request to cancel is known by its status block's address.
        S::NtCancelIoFileEx | S::NtCancelSynchronousIoFile => &[V, Io, Io],
        S::NtCreateSection => &[H, V, Oa, V, V, V, V],
        S::NtOpenSection => &[H, V, Oa],
        S::NtMapViewOfSection => &[V, V, P, V, V, V, P, V, V, V],
        S::NtUnmapViewOfSection => &[V, V],
        S::NtFlushVirtualMemory => &[V, P, P, Io],
        // minwine's private calls: fixed-width payloads (nt-types).
        S::MinwinePlatformRequest => &[V, V, V, V],
        S::MinwineCallback => &[V, V, V, V, V],
        // Its structures depend on the operation (D1133 rule 7).
        S::MinwineWindow => return Plan::Special,
        S::MinwineCreateProcess => &[V],
        // A read's header names an IO_STATUS_BLOCK (D1135).
        S::MinwineConsole => return Plan::Special,
        S::MinwineSocket | S::MinwineHttp | S::MinwineMsi => &[V, V, V, V, V, V, V],
        S::MinwinePowerInformation => &[V, V, V],
        // A block of an extension's own fixed widths (D1180, D1186).
        S::MinwineExtension => &[V, V, V, V, V],
        // A record of fixed offsets (nt_types::hid, D940).
        S::MinwineHidDevice => &[V, V, V],
        // A block of 64-bit slots in both widths (nt_types::gpushare, D1661).
        S::MinwineGpuShare => &[V, V],
        // A block of 64-bit slots and a 64-bit result, in both widths (D1165).
        S::MinwineVulkan => &[V, V, V],
        S::NtCreateTimer => &[H, V, Oa, V],
        // A routine runs on 32-bit code's own thread, from ntdll (D1143).
        S::NtSetTimer => &[V, V, V, V, V, V, V],
        S::NtQueueApcThread => &[V, V, V, V, V],
        S::NtQueueApcThreadEx => &[V, V, V, V, V, V],
        S::MinwineNextUserApc | S::MinwineUserApcFrame => &[V],
        S::NtCancelTimer | S::NtCancelTimer2 => &[V, V],
        S::NtCancelIoFile => &[V, Io],
        S::NtCreateIoCompletion => &[H, V, Oa, V],
        S::NtOpenIoCompletion => &[H, V, Oa],
        S::NtSetIoCompletion => &[V, V, V, V, V],
        S::NtSetIoCompletionEx => &[V, V, V, V, V, V],
        S::NtRemoveIoCompletion => &[V, P, P, Io, V],
        S::NtRemoveIoCompletionEx => return Plan::Special,
        S::NtQueryIoCompletion => &[V, V, V, V, V],
        S::NtGetNextProcess => &[V, V, V, V, H],
        S::NtCreateNamedPipeFile => &[H, V, Oa, Io, V, V, V, V, V, V, V, V, V, V],
        S::NtFsControlFile | S::NtDeviceIoControlFile => &[V, V, V, V, Io, V, V, V, V, V],
        S::NtNotifyChangeDirectoryFile => &[V, V, V, V, Io, V, V, V, V],
        S::NtNotifyChangeDirectoryFileEx => &[V, V, V, V, Io, V, V, V, V, V],
        S::NtCreateKey => &[H, V, Oa, V, Us, V, V],
        S::NtOpenKey => &[H, V, Oa],
        S::NtOpenKeyEx => &[H, V, Oa, V],
        S::NtQueryKey => &[V, V, V, V, V],
        S::NtEnumerateKey | S::NtEnumerateValueKey => &[V, V, V, V, V, V],
        S::NtQueryValueKey | S::NtSetValueKey => &[V, Us, V, V, V, V],
        S::NtDeleteKey | S::NtFlushKey | S::NtCompressKey => &[V],
        S::NtDeleteValueKey | S::NtRenameKey => &[V, Us],
        S::NtSetInformationKey => &[V, V, V, V],
        S::NtNotifyChangeKey => &[V, V, V, V, Io, V, V, V, V, V],
        S::NtNotifyChangeMultipleKeys => return Plan::Special,
        S::NtCreateKeyTransacted => &[H, V, Oa, V, Us, V, V, V],
        S::NtLoadKey => &[Oa, Oa],
        S::NtLoadKeyEx => &[Oa, Oa, V, V, V, V, H, Io],
        S::NtUnloadKey => &[Oa],
        S::NtUnloadKeyEx => &[Oa, V],
        S::NtSaveKey => &[V, V],
        S::NtSaveKeyEx | S::NtRestoreKey => &[V, V, V],
        S::NtReplaceKey => &[Oa, V, Oa],
        S::NtCompactKeys | S::NtQueryMultipleValueKey => return Plan::Special,
        S::NtQueryOpenSubKeys => &[Oa, V],
        S::MinwineQueryKeySecurity | S::NtQuerySecurityObject => &[V, V, V, V, V],
        S::MinwineSetKeySecurity | S::NtSetSecurityObject => &[V, V, Sd],
        S::NtQueryTimer => &[V, V, V, V, V],
        S::NtQueryTimerResolution | S::NtSetTimerResolution => &[V, V, V],
        S::NtCreateTimer2 => &[H, V, Oa, V, V],
        S::NtSetTimer2 => &[V, V, V, V],
        S::NtQuerySection => return Plan::Special,
        S::NtOpenProcessToken => &[V, V, H],
        S::NtOpenProcessTokenEx => &[V, V, V, H],
        S::NtQueryInformationToken => return Plan::Special,
        S::NtResetWriteWatch => &[V, V, V],
        // The address array is as long as the range has pages: written in
        // place, 4 bytes each (D1152).
        S::NtGetWriteWatch => &[V, V, V, V, Io, P, V],
        S::NtAdjustPrivilegesToken => &[V, V, V, V, V, V],
        S::NtCreateJobObject | S::NtOpenJobObject => &[H, V, Oa],
        S::NtAssignProcessToJobObject | S::NtIsProcessInJob => &[V, V],
        S::NtSetInformationJobObject | S::NtQueryInformationJobObject => return Plan::Special,
        S::NtOpenThreadToken => &[V, V, V, H],
        S::NtOpenThreadTokenEx => &[V, V, V, V, H],
        // SECURITY_QUALITY_OF_SERVICE has no pointers.
        S::NtImpersonateThread => &[V, V, V],
        S::NtAccessCheck => &[Sd, V, V, V, V, V, V, V],
        // PRIVILEGE_SET has no pointers, nor has SECURITY_QUALITY_OF_SERVICE.
        S::NtDuplicateToken => &[V, V, Oa, V, V, H],
        S::NtPrivilegeCheck | S::NtCompareTokens => &[V, V, V],
        S::NtImpersonateAnonymousToken => &[V],
        S::NtCreateDirectoryObjectEx => &[H, V, Oa, V, V],
        S::NtCreateSymbolicLinkObject => &[H, V, Oa, Us],
        S::NtSetInformationSymbolicLink => &[V, V, V, V],
        // OBJECT_BOUNDARY_DESCRIPTOR has no pointers.
        S::NtCreatePrivateNamespace | S::NtOpenPrivateNamespace => &[H, V, Oa, V],
        S::NtMakeTemporaryObject | S::NtMakePermanentObject | S::NtDeletePrivateNamespace => &[V],
        S::NtCompareObjects => &[V, V],
        S::NtSuspendProcess | S::NtResumeProcess => &[V],
        S::NtCreateProcessStateChange | S::NtCreateThreadStateChange => &[H, V, Oa, V, V],
        S::NtChangeProcessState | S::NtChangeThreadState => &[V, V, V, V, V, V],
        S::NtQueryEaFile => &[V, Io, V, V, V, V, V, V, V],
        S::NtSetEaFile => &[V, Io, V, V],
        S::NtCreateMailslotFile => &[H, V, Oa, Io, V, V, V, V],
        S::NtAllocateReserveObject => &[H, Oa, V],
        S::NtExtendSection => &[V, V],
        S::NtSetVolumeInformationFile => &[V, Io, V, V, V],
        S::MinwineDosDevices => &[V, Us, Us, V, V, V],
        S::NtOpenSession => &[H, V, Oa],
        S::NtNotifyChangeSession => &[V, V, V, V, V, V, V, V],
        S::NtAcquireProcessActivityReference => &[H, V, V],
        S::NtCreateDebugObject => &[H, V, Oa, V],
        S::NtDebugActiveProcess | S::NtRemoveProcessDebug => &[V, V],
        S::NtDebugContinue => &[V, Cid, V],
        S::NtSetInformationDebugObject => &[V, V, V, V, V],
        // Answered in the x64 form for either width: ntdll makes the x86 one
        // of it (D1326).
        S::NtWaitForDebugEvent => &[V, V, V, V],
        // The record and the context are made by ntdll in the x64 form.
        S::MinwineDebugReport => &[V, V, V],
        S::NtSetInformationToken
        | S::NtFilterToken
        | S::NtAdjustGroupsToken
        | S::NtAccessCheckByType
        | S::NtAccessCheckByTypeResultList => return Plan::Special,
        S::NtCreateKeyedEvent => &[H, V, Oa, V],
        S::NtOpenKeyedEvent | S::NtOpenDirectoryObject | S::NtOpenSymbolicLinkObject => &[H, V, Oa],
        S::NtWaitForKeyedEvent | S::NtReleaseKeyedEvent => &[V, V, V, V],
        S::NtQuerySymbolicLinkObject => return Plan::Special,
        S::NtReadVirtualMemory => &[V, V, V, V, P],
        S::NtGetNextThread => &[V, V, V, V, V, H],
        S::NtQuerySystemInformationEx => return Plan::Special,
        S::NtCreateThreadEx => return Plan::Special,
        // `MEM_EXTENDED_PARAMETER` is 16 bytes in both (a `DWORD64` union).
        S::NtAllocateVirtualMemoryEx => &[V, P, P, V, V, V, V],
        S::NtSetInformationProcess => return Plan::Special,
        S::NtGetContextThread | S::NtSetContextThread => return Plan::Special,
        S::NtWriteVirtualMemory => &[V, V, V, V, P],
        S::NtLockVirtualMemory | S::NtUnlockVirtualMemory => &[V, P, P, V],
        S::NtSetInformationVirtualMemory => return Plan::Special,
        S::NtTerminateJobObject => &[V, V],
        S::MinwineAdviseVirtualMemory => &[V, V, V],
        S::NtCreateUserProcess | S::NtSetTimerEx | S::NtQueryDirectoryObject | S::NtQueryOpenSubKeysEx => {
            return Plan::Special;
        }
    })
}

/// A call from 32-bit code, as the 64-bit decoder takes it.
#[derive(Debug)]
pub struct Translated {
    pub call: RawCall,
    pub fixups: Vec<Fixup>,
    /// The call is answered here: the handler is not called, and the
    /// caller receives this status (after [`finish`]).
    pub answer: Option<NtStatus>,
}

/// What [`finish`] does once the handler has returned.
#[derive(Debug)]
pub enum Fixup {
    /// A pointer-sized slot: 8 bytes at `scratch`, 4 at `guest`, written
    /// back if the handler changed it from `before`.
    Slot { scratch: u64, guest: u64, before: u64 },
    /// An information class's output.
    Out(Out),
    /// `NtRemoveIoCompletionEx`'s entries: as many as the caller's count
    /// at `removed` says, 32 bytes each at `scratch`, 16 at `guest`.
    Entries { scratch: u64, guest: u64, removed: u64 },
    /// A new thread's `CLIENT_ID` (16 bytes at `scratch`, 8 at `guest`),
    /// on success.
    ClientId { scratch: u64, guest: u64 },
    /// A new thread's TEB (8 bytes at `scratch`): its TEB32 at `guest`,
    /// on success.
    Teb { scratch: u64, guest: u64 },
    /// An information buffer of `len` bytes the handler wrote at an
    /// 8-aligned `scratch` instead of the caller's `guest`, copied back
    /// (D1128: 32-bit callers get no alignment checks).
    Bounce { scratch: u64, guest: u64, len: u64 },
    /// A `UNICODE_STRING` (16 bytes at `scratch`) whose buffer the handler
    /// filled: its length in the caller's at `guest`, on success.
    StringLength { scratch: u64, guest: u64 },
    /// `NtQueryMultipleValueKey`'s `count` entries (24 bytes each at
    /// `scratch`, 16 at `guest`): what the handler wrote after the name.
    Values { scratch: u64, guest: u64, count: usize },
    /// `SystemProcessInformation`'s records, which the handler wrote to the
    /// caller's buffer of `len` bytes at `guest` in the x64 layout: narrowed
    /// in place, where they are shorter (D1143), and the length at `ret`.
    Processes { guest: u64, len: u32, ret: u64 },
    /// The structures of a `MinwineWindow` operation.
    Window(Window),
    /// The native calls of [`native`] (D1222).
    Native(Native),
    /// `NtGetContextThread`'s registers (minwine's x64 form at `scratch`):
    /// the parts the x86 `CONTEXT` at `guest` asks for, on success (D1190).
    Context { scratch: u64, guest: u64 },
}

/// The folders under `System32` that 32-bit code sees unredirected: D1128's
/// native run, and the file-system redirector's documented list. Lower
/// case, each a whole path component sequence.
const REDIRECT_EXEMPT: [&str; 6] = ["catroot", "catroot2", "driverstore", r"drivers\etc", "logfiles", "spool"];

/// A file name as a WoW64 thread with its redirection on (`redirect`) or
/// off sees it (D1128): `\??\C:\Windows\System32\...` (or
/// `\SystemRoot\System32\...`) names `SysWOW64` except under the exempt
/// folders, and `Sysnative` always names the real `System32`. `None` if the
/// name stays as it is.
pub fn redirect_system32(name: &[u16], redirect: bool) -> Option<Vec<u16>> {
    let text = String::from_utf16(name).ok()?;
    let lower = text.to_ascii_lowercase();
    let (root, rest) =
        [r"\??\c:\windows\", r"\systemroot\"].iter().find_map(|r| lower.strip_prefix(r).map(|rest| (r.len(), rest)))?;
    let folder_end = rest.find('\\').unwrap_or(rest.len());
    let (folder, tail) = rest.split_at(folder_end);
    let into = match folder {
        "sysnative" => "System32",
        "system32" if redirect => {
            let sub = tail.trim_start_matches('\\');
            let exempt = REDIRECT_EXEMPT
                .iter()
                .any(|e| sub.strip_prefix(e).is_some_and(|after| after.is_empty() || after.starts_with('\\')));
            if exempt {
                return None;
            }
            "SysWOW64"
        }
        _ => return None,
    };
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..root]);
    out.push_str(into);
    out.push_str(&text[root + folder_end..]);
    Some(out.encode_utf16().collect())
}

/// The status of a call whose converted arguments do not fit in the thunk
/// area.
const NO_ROOM: NtStatus = NtStatus::INSUFFICIENT_RESOURCES;

/// A call being converted: its record, the thunk area used so far and what
/// to do afterwards.
pub(crate) struct Thunk<'a> {
    mem: &'a dyn GuestMemory,
    ctx: &'a Ctx,
    next: u64,
    call: RawCall,
    fixups: Vec<Fixup>,
    answer: Option<NtStatus>,
    /// The call names a file: its object name is redirected (D1128).
    file_name: bool,
}

/// Sign-extend a 32-bit handle.
pub(crate) fn handle64(v: u32) -> u64 {
    v as i32 as i64 as u64
}

impl Thunk<'_> {
    /// `len` bytes of the thunk area, 16-aligned.
    pub(crate) fn alloc(&mut self, len: u64) -> Result<u64, NtStatus> {
        let at = self.next.checked_add(15).ok_or(NO_ROOM)? & !15;
        let end = at.checked_add(len).ok_or(NO_ROOM)?;
        if end > self.ctx.scratch + self.ctx.scratch_len {
            return Err(NO_ROOM);
        }
        self.next = end;
        Ok(at)
    }

    /// The thunk area left.
    pub(crate) fn room(&self) -> u64 {
        (self.ctx.scratch + self.ctx.scratch_len).saturating_sub((self.next + 15) & !15)
    }

    /// `bytes` copied into the thunk area: their address.
    pub(crate) fn put(&mut self, bytes: &[u8]) -> Result<u64, NtStatus> {
        let at = self.alloc(bytes.len() as u64)?;
        self.mem.write(at, bytes).map_err(|_| NO_ROOM)?;
        Ok(at)
    }

    /// The `T` at `p` in 32-bit memory, if `p` is 4-aligned and readable.
    pub(crate) fn read<T: Plain>(&self, p: u64) -> Option<T> {
        if p == 0 || !p.is_multiple_of(4) {
            return None;
        }
        self.mem.read_pod(GuestPtr::<T>::new(p)).ok()
    }

    /// Convert argument `i`, of shape `k`.
    pub(crate) fn arg(&mut self, i: usize, k: A) -> Result<(), NtStatus> {
        let p = self.call.args[i];
        let new = match k {
            V => return Ok(()),
            H | P => {
                let Some(v) = self.read::<u32>(p) else { return Ok(()) };
                let before = if k == H { handle64(v) } else { u64::from(v) };
                let at = self.put(&before.to_le_bytes())?;
                self.fixups.push(Fixup::Slot { scratch: at, guest: p, before });
                at
            }
            Io => {
                // The guest's own block, marked as the x86 form: a pended
                // request writes it after this call (D1135).
                if p == 0 || !p.is_multiple_of(4) {
                    return Ok(());
                }
                crate::iosb32(p as u32)
            }
            Oa => match self.object_attributes(p)? {
                Some(at) => at,
                None => return Ok(()),
            },
            Us => match self.unicode_string(p)? {
                Some(at) => at,
                None => return Ok(()),
            },
            Cid => {
                let Some(c) = self.read::<ClientId32>(p) else { return Ok(()) };
                let x64 =
                    ClientId { unique_process: handle64(c.unique_process), unique_thread: handle64(c.unique_thread) };
                self.put(&guest_mem::to_bytes(&x64))?
            }
            Sd => match self.security_descriptor(p)? {
                Some(at) => at,
                None => return Ok(()),
            },
        };
        self.call.args[i] = new;
        Ok(())
    }

    pub(crate) fn args(&mut self, kinds: &[A]) -> Result<(), NtStatus> {
        for (i, k) in kinds.iter().enumerate() {
            self.arg(i, *k)?;
        }
        Ok(())
    }

    /// A `UNICODE_STRING` (or `STRING`) at `p`, widened: the buffer stays
    /// where it is.
    fn unicode_string(&mut self, p: u64) -> Result<Option<u64>, NtStatus> {
        let Some(s) = self.read::<UnicodeString32>(p) else { return Ok(None) };
        let x64 = UnicodeString {
            length: s.length,
            maximum_length: s.maximum_length,
            buffer: nt_types::abi::BuffPtr::new(u64::from(s.buffer)),
        };
        self.put(&guest_mem::to_bytes(&x64)).map(Some)
    }

    /// An absolute `SECURITY_DESCRIPTOR` at `p`, widened; a self-relative
    /// one has no pointers and stays where it is.
    fn security_descriptor(&mut self, p: u64) -> Result<Option<u64>, NtStatus> {
        const SE_SELF_RELATIVE: u16 = 0x8000;
        let Some(head) = self.read::<[u8; SecurityDescriptor::X86_SIZE]>(p) else { return Ok(None) };
        let mut x64 = [0u8; SecurityDescriptor::SIZE];
        SecurityDescriptor::convert(true, &head, &mut x64, &mut |v| v);
        let sd = SecurityDescriptor::read_from(&x64).expect("the struct's size");
        if sd.control & SE_SELF_RELATIVE != 0 {
            return Ok(None);
        }
        self.put(&x64).map(Some)
    }

    /// An `OBJECT_ATTRIBUTES` at `p`, widened with its name and security
    /// descriptor. A length other than the x86 size passes as 0, which the
    /// decoder refuses as Windows does.
    fn object_attributes(&mut self, p: u64) -> Result<Option<u64>, NtStatus> {
        let Some(oa) = self.read::<ObjectAttributes32>(p) else { return Ok(None) };
        let object_name = match u64::from(oa.object_name) {
            0 => 0,
            n if self.file_name && oa.root_directory == 0 => match self.redirected_name(n)? {
                Some(at) => at,
                None => self.unicode_string(n)?.unwrap_or(n),
            },
            n => self.unicode_string(n)?.unwrap_or(n),
        };
        let security_descriptor = match u64::from(oa.security_descriptor) {
            0 => 0,
            s => self.security_descriptor(s)?.unwrap_or(s),
        };
        let x64 = ObjectAttributes {
            length: if oa.length as usize == ObjectAttributes32::SIZE { ObjectAttributes::SIZE as u32 } else { 0 },
            root_directory: handle64(oa.root_directory),
            object_name,
            attributes: oa.attributes,
            security_descriptor,
            security_quality_of_service: u64::from(oa.security_quality_of_service),
        };
        self.put(&guest_mem::to_bytes(&x64)).map(Some)
    }

    /// Argument `i`, a buffer of argument `length`'s bytes the thunk did not
    /// replace (it is still the caller's `original`), moved to an 8-aligned
    /// copy if it is not 8-aligned, and copied back afterwards (D1128). A
    /// buffer the thunk area cannot hold, or cannot read, stays.
    fn bounce(&mut self, original: u64, i: usize, length: usize) -> Result<(), NtStatus> {
        let p = self.call.args[i];
        let len = self.call.args[length] & 0xFFFF_FFFF;
        if p != original || p == 0 || p.is_multiple_of(8) || len == 0 || len > self.room() {
            return Ok(());
        }
        let Ok(bytes) = self.mem.read_vec(p, len as usize) else { return Ok(()) };
        let at = self.put(&bytes)?;
        self.call.args[i] = at;
        self.fixups.push(Fixup::Bounce { scratch: at, guest: p, len });
        Ok(())
    }

    /// The file name at `p` (a 32-bit `UNICODE_STRING`) as
    /// [`redirect_system32`] gives it, in the thunk area; `None` if it is
    /// not redirected or cannot be read.
    fn redirected_name(&mut self, p: u64) -> Result<Option<u64>, NtStatus> {
        let Some(s) = self.read::<UnicodeString32>(p) else { return Ok(None) };
        if s.buffer == 0 || s.length % 2 != 0 {
            return Ok(None);
        }
        let Ok(raw) = self.mem.read_vec(u64::from(s.buffer), usize::from(s.length)) else { return Ok(None) };
        let name: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        let Some(new) = redirect_system32(&name, self.ctx.fs_redirect) else { return Ok(None) };
        let Ok(length) = u16::try_from(new.len() * 2) else { return Ok(None) };
        let bytes: Vec<u8> = new.iter().flat_map(|c| c.to_le_bytes()).collect();
        let buffer = self.put(&bytes)?;
        let x64 = UnicodeString { length, maximum_length: length, buffer: nt_types::abi::BuffPtr::new(buffer) };
        self.put(&guest_mem::to_bytes(&x64)).map(Some)
    }

    /// The `PS_ATTRIBUTE_LIST` at argument `i`, widened; the client id and
    /// TEB outputs go through the thunk area. A list the thunk cannot read
    /// passes on as it is, for the decoder to refuse.
    fn thread_attributes(&mut self, i: usize) -> Result<(), NtStatus> {
        use nt_types::abi::PsAttribute;
        use nt_types::sync::thread::{ATTRIBUTE_CLIENT_ID, ATTRIBUTE_TEB_ADDRESS, MAX_ATTRIBUTES};
        let p = self.call.args[i];
        let Some(total) = self.read::<u32>(p) else { return Ok(()) };
        // `TotalLength`, then the attributes, 4 and 16 bytes each in x86.
        let (head86, head64) = (u32::SIZE, u64::SIZE);
        let total = total as usize;
        if total < head86
            || !(total - head86).is_multiple_of(PsAttribute::X86_SIZE)
            || (total - head86) / PsAttribute::X86_SIZE > MAX_ATTRIBUTES
        {
            return Ok(());
        }
        let Ok(raw) = self.mem.read_vec(p + head86 as u64, total - head86) else { return Ok(()) };
        let n = raw.len() / PsAttribute::X86_SIZE;
        let mut list = ((head64 + n * PsAttribute::SIZE) as u64).to_le_bytes().to_vec();
        for a in raw.as_chunks::<{ PsAttribute::X86_SIZE }>().0 {
            let mut x64 = [0u8; PsAttribute::SIZE];
            PsAttribute::convert(true, a, &mut x64, &mut |v| v);
            let mut attr = PsAttribute::read_from(&x64).expect("the struct's size");
            let guest = attr.value;
            match (attr.attribute, attr.size) {
                (ATTRIBUTE_CLIENT_ID, 8) => {
                    attr.value = self.alloc(ClientId::SIZE as u64)?;
                    attr.size = ClientId::SIZE as u64;
                    self.fixups.push(Fixup::ClientId { scratch: attr.value, guest });
                }
                (ATTRIBUTE_TEB_ADDRESS, 4) => {
                    attr.value = self.alloc(u64::SIZE as u64)?;
                    attr.size = u64::SIZE as u64;
                    self.fixups.push(Fixup::Teb { scratch: attr.value, guest });
                }
                _ => {}
            }
            list.extend(guest_mem::to_bytes(&attr));
        }
        self.call.args[i] = self.put(&list)?;
        Ok(())
    }

    /// The `count` `KEY_VALUE_ENTRY` structures at argument `i`, widened
    /// with their names, and what the handler writes to them brought back.
    fn value_entries(&mut self, i: usize, count: usize) -> Result<(), NtStatus> {
        let p = self.call.args[i];
        if count == 0 || count > crate::registry::MAX_ENTRIES || p == 0 || !p.is_multiple_of(4) {
            return Ok(());
        }
        let mut list = Vec::with_capacity(count * KeyValueEntry::SIZE);
        for n in 0..count {
            let at = p + (n * KeyValueEntry32::SIZE) as u64;
            let e = self.read::<KeyValueEntry32>(at).ok_or(NtStatus::ACCESS_VIOLATION)?;
            let name = u64::from(e.value_name);
            list.extend(guest_mem::to_bytes(&KeyValueEntry {
                value_name: self.unicode_string(name)?.unwrap_or(name),
                data_length: e.data_length,
                data_offset: e.data_offset,
                type_: e.type_,
                ..KeyValueEntry::default()
            }));
        }
        let scratch = self.put(&list)?;
        self.fixups.push(Fixup::Values { scratch, guest: p, count });
        self.call.args[i] = scratch;
        Ok(())
    }

    /// The array of `count` 32-bit handles at argument `i`, widened.
    fn handles(&mut self, i: usize, count: u64, max: u64) -> Result<(), NtStatus> {
        let p = self.call.args[i];
        if count == 0 || count > max || p == 0 || !p.is_multiple_of(4) {
            return Ok(());
        }
        let Ok(b) = self.mem.read_vec(p, 4 * count as usize) else { return Ok(()) };
        let wide: Vec<u8> =
            b.as_chunks::<4>().0.iter().flat_map(|h| handle64(u32::from_le_bytes(*h)).to_le_bytes()).collect();
        self.call.args[i] = self.put(&wide)?;
        Ok(())
    }
}

/// Translate `call` (number `nr`) from 32-bit code for the thread `ctx`
/// describes. `Err` is the status the caller receives; nothing has
/// happened then but writes into the thunk area.
pub fn translate(nr: Sysno, call: &RawCall, ctx: &Ctx, mem: &dyn GuestMemory) -> Result<Translated, NtStatus> {
    let file_name = matches!(
        nr,
        Sysno::NtCreateFile
            | Sysno::NtOpenFile
            | Sysno::NtQueryAttributesFile
            | Sysno::NtQueryFullAttributesFile
            | Sysno::NtDeleteFile
    );
    let mut t = Thunk { mem, ctx, next: ctx.scratch, call: *call, fixups: Vec::new(), answer: None, file_name };
    match plan(nr) {
        Plan::Args(kinds) => t.args(kinds)?,
        Plan::Special => special(nr, &mut t)?,
    }
    if let Some((buffer, length)) = info_buffer(nr)
        && !t.fixups.iter().any(|f| matches!(f, Fixup::Processes { .. }))
    {
        t.bounce(call.args[buffer], buffer, length)?;
    }
    // 32-bit code opens keys in the registry's 32-bit view unless it names
    // a view itself (D305, D1128). A name relative to an open key stays in
    // the view that key was opened in (D1151).
    if matches!(nr, Sysno::NtCreateKey | Sysno::NtOpenKey | Sysno::NtOpenKeyEx | Sysno::NtCreateKeyTransacted) {
        use nt_types::registry::access as acc;
        let object = GuestPtr::<nt_types::abi::ObjectAttributes32>::new(u64::from(call.args[2] as u32));
        let absolute = mem.read_pod(object).is_ok_and(|o| o.root_directory == 0);
        if absolute && t.call.args[1] as u32 & acc::WOW64_RES == 0 {
            t.call.args[1] |= u64::from(acc::WOW64_32KEY);
        }
    }
    Ok(Translated { call: t.call, fixups: t.fixups, answer: t.answer })
}

/// The (buffer, length) arguments of the calls whose information buffer
/// passes on as it is when its class needs no conversion.
fn info_buffer(nr: Sysno) -> Option<(usize, usize)> {
    use Sysno as S;
    Some(match nr {
        S::NtQueryInformationFile
        | S::NtSetInformationFile
        | S::NtQueryVolumeInformationFile
        | S::NtQueryInformationProcess
        | S::NtSetInformationProcess
        | S::NtQueryInformationThread
        | S::NtSetInformationThread
        | S::NtQueryInformationToken
        | S::NtQueryKey
        | S::NtQueryInformationJobObject
        | S::NtQueryObject => (2, 3),
        S::NtQuerySystemInformationEx => (3, 4),
        S::NtQuerySystemInformation => (1, 2),
        S::NtQueryDirectoryFile | S::NtQueryDirectoryFileEx => (5, 6),
        S::NtEnumerateKey | S::NtEnumerateValueKey | S::NtQueryValueKey => (3, 4),
        _ => return None,
    })
}

/// The calls whose conversion depends on an argument.
fn special(nr: Sysno, t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use Sysno as S;
    let a = t.call.args;
    match nr {
        S::NtWaitForMultipleObjects => t.handles(1, a[0] & 0xFFFF_FFFF, 64),
        S::NtCompactKeys => t.handles(1, a[0] & 0xFFFF_FFFF, 1024),
        S::NtQueryMultipleValueKey => t.value_entries(1, a[2] as u32 as usize),
        S::NtNotifyChangeMultipleKeys => {
            // The one subordinate key's OBJECT_ATTRIBUTES; more are refused
            // without a look at them.
            let keys = if a[1] as u32 == 1 { Oa } else { V };
            t.args(&[V, V, keys, V, V, V, Io, V, V, V, V, V])
        }
        S::NtRemoveIoCompletionEx => {
            use nt_types::abi::FileIoCompletionInformation;
            let count = (a[2] as u32 as usize).min(nt_types::sync::io_completion::MAX_REMOVE);
            if a[1] != 0 && a[1].is_multiple_of(4) && a[3] != 0 && count != 0 {
                let at = t.alloc((count * FileIoCompletionInformation::SIZE) as u64)?;
                t.fixups.push(Fixup::Entries { scratch: at, guest: a[1], removed: a[3] });
                t.call.args[1] = at;
            }
            Ok(())
        }
        S::NtCreateThreadEx => {
            t.args(&[H, V, Oa, V, V, V, V, V, V, V, V])?;
            t.thread_attributes(10)
        }
        S::NtQuerySymbolicLinkObject => {
            t.args(&[V, Us, V])?;
            if t.call.args[1] != a[1] {
                t.fixups.push(Fixup::StringLength { scratch: t.call.args[1], guest: a[1] });
            }
            Ok(())
        }
        S::MinwineConsole => {
            use nt_types::console::{InputHeader, ReadHeader, input_op};
            // kernelbase's own block, so the header is marked in place.
            if a[1] as u32 == input_op::READ
                && a[3] as u32 as usize >= ReadHeader::SIZE
                && let Some(mut h) = t.read::<ReadHeader>(a[2])
                && let Ok(p @ 1..) = u32::try_from(h.io_status)
            {
                h.io_status = crate::iosb32(p);
                t.mem.write_pod(GuestPtr::new(a[2]), &h).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
            }
            if a[1] as u32 == input_op::READ_INPUT
                && a[3] as u32 as usize >= InputHeader::SIZE
                && let Some(mut h) = t.read::<InputHeader>(a[2])
                && let Ok(p @ 1..) = u32::try_from(h.io_status)
            {
                h.io_status = crate::iosb32(p);
                t.mem.write_pod(GuestPtr::new(a[2]), &h).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
            }
            Ok(())
        }
        S::NtSetInformationVirtualMemory => info::memory_ranges(t),
        S::NtSetInformationProcess => info::set_process(t),
        S::NtGetContextThread => context::context(t, true),
        S::NtSetContextThread => context::context(t, false),
        S::NtSetInformationJobObject => info::set_job(t),
        S::NtQueryInformationJobObject => info::job(t),
        S::NtQuerySystemInformationEx => info::system_ex(t),
        S::NtSetInformationFile => info::set_file(t),
        S::NtQueryInformationProcess => info::process(t),
        S::NtQuerySystemInformation => info::system(t),
        S::NtQueryVirtualMemory => info::memory(t),
        S::NtQueryObject => info::object(t),
        S::NtQueryInformationThread => info::thread(t),
        S::NtSetInformationThread => info::set_thread(t),
        S::NtQuerySection => info::section(t),
        S::NtCreateUserProcess => native::create_user_process(t),
        S::NtSetTimerEx => native::set_timer_ex(t),
        S::NtQueryDirectoryObject => native::query_directory(t),
        S::NtQueryOpenSubKeysEx => native::open_subkeys(t),
        S::NtQueryInformationToken => info::token(t),
        S::NtSetInformationToken => token::set(t),
        S::NtFilterToken => token::filter(t),
        S::NtAdjustGroupsToken => token::adjust_groups(t),
        S::NtAccessCheckByType | S::NtAccessCheckByTypeResultList => token::check_by_type(t),
        S::NtQueryMutant => info::mutant(t),
        S::MinwineWindow => window::window(t),
        _ => Err(NtStatus::NOT_IMPLEMENTED),
    }
}

/// Write back what the handler of a translated call wrote, and give the
/// status the 32-bit caller receives: `status`, or `ACCESS_VIOLATION`
/// when its memory cannot take a write-back.
pub fn finish(fixups: &[Fixup], status: NtStatus, ctx: &Ctx, mem: &dyn GuestMemory) -> NtStatus {
    let mut result = status;
    for f in fixups {
        if let Err(s) = finish_one(f, status, ctx, mem) {
            result = s;
        }
    }
    result
}

fn finish_one(f: &Fixup, status: NtStatus, ctx: &Ctx, mem: &dyn GuestMemory) -> Result<(), NtStatus> {
    let av = |_| NtStatus::ACCESS_VIOLATION;
    match f {
        Fixup::Slot { scratch, guest, before } => {
            let v = mem.read_u64(*scratch).map_err(av)?;
            if v != *before {
                // A value 32-bit code cannot hold would come back cut, as the
                // loader lock's cookie did (D1143); a handle is sign-extended.
                debug_assert!(u32::try_from(v).is_ok() || i32::try_from(v as i64).is_ok(), "{v:#x} is no 32-bit value");
                mem.write_u32(*guest, v as u32).map_err(av)?;
            }
        }
        Fixup::Out(o) => o.finish(status, ctx, mem)?,
        Fixup::Processes { guest, len, ret } if status.is_success() => info::narrow_processes(mem, *guest, *len, *ret)?,
        Fixup::Processes { .. } => {}
        Fixup::Values { scratch, guest, count } => {
            for i in 0..*count {
                let from = GuestPtr::<KeyValueEntry>::new(*scratch + (i * KeyValueEntry::SIZE) as u64);
                let to = GuestPtr::<KeyValueEntry32>::new(*guest + (i * KeyValueEntry32::SIZE) as u64);
                let e = mem.read_pod(from).map_err(av)?;
                let mut x86 = mem.read_pod(to).map_err(av)?;
                (x86.data_length, x86.data_offset, x86.type_) = (e.data_length, e.data_offset, e.type_);
                mem.write_pod(to, &x86).map_err(av)?;
            }
        }
        Fixup::Window(w) if status.is_success() => w.finish(mem)?,
        Fixup::Window(_) => {}
        Fixup::Native(n) => n.finish(status, mem)?,
        Fixup::Context { scratch, guest } if status.is_success() => context::finish(mem, *scratch, *guest)?,
        Fixup::Context { .. } => {}
        Fixup::ClientId { scratch, guest } if status.is_success() => {
            let c = mem.read_pod(GuestPtr::<ClientId>::new(*scratch)).map_err(av)?;
            let x86 = ClientId32 { unique_process: c.unique_process as u32, unique_thread: c.unique_thread as u32 };
            mem.write_pod(GuestPtr::new(*guest), &x86).map_err(av)?;
        }
        Fixup::Teb { scratch, guest } if status.is_success() => {
            let teb = mem.read_u64(*scratch).map_err(av)?;
            let teb32 = if teb == 0 { 0 } else { teb + ctx.teb32_delta };
            mem.write_u32(*guest, teb32 as u32).map_err(av)?;
        }
        Fixup::StringLength { scratch, guest } if status.is_success() => {
            let length = mem.read_pod(GuestPtr::<UnicodeString>::new(*scratch)).map_err(av)?.length;
            mem.write(*guest, &length.to_le_bytes()).map_err(av)?;
        }
        Fixup::ClientId { .. } | Fixup::Teb { .. } | Fixup::StringLength { .. } => {}
        Fixup::Bounce { scratch, guest, len } => {
            let b = mem.read_vec(*scratch, *len as usize).map_err(av)?;
            mem.write(*guest, &b).map_err(av)?;
        }
        Fixup::Entries { scratch, guest, removed } => {
            use nt_types::abi::{FileIoCompletionInformation, FileIoCompletionInformation32};
            if status.is_error() {
                return Ok(());
            }
            let n = (mem.read_u32(*removed).map_err(av)? as usize).min(nt_types::sync::io_completion::MAX_REMOVE);
            for i in 0..n {
                let at = *scratch + (i * FileIoCompletionInformation::SIZE) as u64;
                let e = mem.read_pod(GuestPtr::<FileIoCompletionInformation>::new(at)).map_err(av)?;
                let x86 = FileIoCompletionInformation32 {
                    key_context: e.key_context as u32,
                    apc_context: e.apc_context as u32,
                    io_status_block: IoStatusBlock32 {
                        status: e.io_status_block.status as u32,
                        information: e.io_status_block.information as u32,
                    },
                };
                let to = *guest + (i * FileIoCompletionInformation32::SIZE) as u64;
                mem.write_pod(GuestPtr::new(to), &x86).map_err(av)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod debug_tests;
#[cfg(test)]
mod native_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod token_tests;
