//! `GetProcessMitigationPolicy` (D861): the answers Windows Server 2025
//! (26100) gives a default process with no mitigation asked for (native run
//! 49113584341 of `m11_exports_probe`, `mitig-*`). minwine enforces none of
//! these mitigations (D89); the values describe Windows' defaults, which a
//! program reading them expects, not anything minwine checks.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::answer::{R, Win32, boolean};
use crate::create::process_id;
use crate::handle::Handle;
use crate::ptr::GuestPtr;
use crate::text::put;

/// `PROCESS_MITIGATION_POLICY` values the run answers.
const DEP: u32 = 0;
const ASLR: u32 = 1;
const OPTIONS_MASK: u32 = 5;
const USER_SHADOW_STACK: u32 = 15;
const USER_POINTER_AUTH: u32 = 17;
const SEHOP: u32 = 18;

/// `PROCESS_MITIGATION_DEP_POLICY`: `Enable | DisableAtlThunkEmulation`,
/// `Permanent` TRUE (`mitig-dep bytes 0300000001aaaaaa`: five bytes
/// written, the padding left alone).
const DEP_FLAGS: u32 = 3;
/// `EnableBottomUpRandomization`, `EnableHighEntropy`.
const ASLR_BOTTOM_UP: u32 = 1;
const ASLR_HIGH_ENTROPY: u32 = 4;
/// `CetDynamicApisOutOfProcOnly` (bit 8), the only user shadow stack flag
/// set.
const SHADOW_STACK_FLAGS: u32 = 0x100;
const SEHOP_FLAGS: u32 = 1;
/// The supported mitigation options mask (`mitig-options-mask bytes`).
pub(crate) const OPTIONS: [u64; 2] = [0x3333_3333_3333_3303, 0x0333_3333_3333_3330];

/// `IMAGE_DLLCHARACTERISTICS_HIGH_ENTROPY_VA | DYNAMIC_BASE`.
const HIGH_ENTROPY_VA: u16 = 0x20;
const DYNAMIC_BASE: u16 = 0x40;
/// `IMAGE_DLLCHARACTERISTICS_NX_COMPAT`.
const NX_COMPAT: u16 = 0x100;
/// `OptionalHeader.DllCharacteristics`'s offset in `IMAGE_NT_HEADERS64`, and
/// in `IMAGE_NT_HEADERS32`.
const DLL_CHARACTERISTICS: usize = 24 + 70;

/// What one policy answers once the process is known.
enum Answer {
    Flags(u32),
    Dep,
    Options(usize),
    NotSupported,
}

/// The exe's `DllCharacteristics`.
fn characteristics() -> u16 {
    let exe = GuestPtr::<u8>::new(crate::module::GetModuleHandleW(0));
    let headers = exe.add(0x3C).cast::<u32>().read() as usize;
    exe.add(headers + DLL_CHARACTERISTICS).cast::<u16>().read()
}

/// Whether data pages do not run: always in a 64-bit process, in a 32-bit one
/// when its exe is marked compatible (the OptIn policy, D1199).
fn dep() -> bool {
    cfg!(not(target_pointer_width = "32")) || characteristics() & NX_COMPAT != 0
}

/// The ASLR flags: bottom-up always (the system default), high entropy
/// when the exe asks for it with `DYNAMIC_BASE` (the run's exe has both;
/// the rule for one without them is inferred).
fn aslr() -> u32 {
    let dc = characteristics();
    let both = HIGH_ENTROPY_VA | DYNAMIC_BASE;
    ASLR_BOTTOM_UP | if dc & both == both { ASLR_HIGH_ENTROPY } else { 0 }
}

/// The answer for `policy` and a buffer of `length` bytes: every policy
/// wants its structure's exact size (`mitig-*-plus4`, `-short` 87), the
/// options mask at least one ULONG64 (16 and 20 bytes observed; 8 to 15
/// inferred); an unknown policy is `ERROR_INVALID_PARAMETER`
/// (`mitig-policy-19`, `-20`, `-100`, `-minus-1`).
fn answer(policy: u32, length: usize) -> R<Answer> {
    let exact = |size: usize, a: Answer| if length == size { Ok(a) } else { Err(Win32::INVALID_PARAMETER) };
    match policy {
        DEP => exact(8, Answer::Dep),
        ASLR => exact(4, Answer::Flags(aslr())),
        OPTIONS_MASK if length >= 16 => Ok(Answer::Options(2)),
        OPTIONS_MASK if length >= 8 => Ok(Answer::Options(1)),
        USER_SHADOW_STACK => exact(4, Answer::Flags(SHADOW_STACK_FLAGS)),
        // Not on x64: `mitig-user-pointer-auth 0 50`.
        USER_POINTER_AUTH => exact(4, Answer::NotSupported),
        SEHOP => exact(4, Answer::Flags(SEHOP_FLAGS)),
        // Dynamic code, strict handle checks, system call disable, extension
        // points, CFG, signature, fonts, image load, system call filter,
        // payload restriction, child process, side channel isolation,
        // redirection trust: no flag set.
        2..=4 | 6..=14 | 16 => exact(4, Answer::Flags(0)),
        _ => Err(Win32::INVALID_PARAMETER),
    }
}

/// `BOOL GetProcessMitigationPolicy(HANDLE hProcess, PROCESS_MITIGATION_POLICY
/// MitigationPolicy, PVOID lpBuffer, SIZE_T dwLength)`.
///
/// The policy and length are checked first, then the handle (a NULL or
/// unknown handle `ERROR_INVALID_HANDLE`, `mitig-aslr-null-process 0 6`; the
/// order of the two checks is inferred). The buffer is written without a
/// check: a NULL one faults (`mitig-dep-null-buffer exception 0xc0000005`).
/// Success leaves the last error alone. Another process gets the same
/// answers, its ASLR flags from this process's exe (a limit: every minwine
/// process answers alike).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessMitigationPolicy(
    process: Handle,
    policy: u32,
    buffer: GuestPtr<u8>,
    length: usize,
) -> u32 {
    boolean(get(process, policy, buffer, length))
}

fn get(process: Handle, policy: u32, buffer: GuestPtr<u8>, length: usize) -> R<()> {
    let answer = answer(policy, length)?;
    process_id(process)?;
    match answer {
        Answer::Flags(flags) => buffer.cast::<u32>().write(flags),
        Answer::Dep => {
            buffer.cast::<u32>().write(if dep() { DEP_FLAGS } else { 0 });
            // `Permanent`, the BOOLEAN after the flags. A process without DEP
            // cannot turn it on either (a limit, D1199).
            buffer.add(4).write(1);
        }
        Answer::Options(n) => put(buffer.cast::<u64>(), &OPTIONS[..n]),
        Answer::NotSupported => return Err(Win32::NOT_SUPPORTED),
    }
    Ok(())
}

/// `ProcessControlFlowGuardPolicy`.
const CONTROL_FLOW_GUARD: u32 = 7;

/// The flags `SetProcessMitigationPolicy` takes for a policy that restricts
/// the process that asks (`winnt.h`), or the error of one a running process
/// cannot turn on (native run 51620172278, D1157; observed for flag 1 of
/// each): control flow guard and shadow stacks `ERROR_ACCESS_DENIED`, the
/// system call filter, payload restriction, pointer authentication and SEHOP
/// `ERROR_INVALID_PARAMETER`, as the options mask, which is read only
/// (Learn).
fn settable(policy: u32) -> R<u32> {
    Ok(match policy {
        ASLR => 0xF,
        2 => 0xF,       // dynamic code
        3 => 0x3,       // strict handle checks
        4 => 0x3,       // system call disable
        6 => 0x1,       // extension points
        8 | 10 => 0x1F, // signature, image load
        9 | 16 => 0x3,  // fonts, redirection trust
        13 => 0x7,      // child process
        14 => 0x1F,     // side channel isolation
        CONTROL_FLOW_GUARD | USER_SHADOW_STACK => return Err(Win32::ACCESS_DENIED),
        _ => return Err(Win32::INVALID_PARAMETER),
    })
}

/// The flags each policy was set to. A policy cannot be made less
/// restrictive (Learn).
static SET: [AtomicU32; 17] = [const { AtomicU32::new(0) }; 17];

/// `BOOL SetProcessMitigationPolicy(PROCESS_MITIGATION_POLICY
/// MitigationPolicy, PVOID lpBuffer, SIZE_T dwLength)` (D1110).
///
/// These policies restrict the process that asks for them. minwine is no
/// sandbox (D89) and enforces none, so the call checks its arguments and
/// succeeds, and `GetProcessMitigationPolicy` goes on answering that the
/// policy is off: Chromium ends the process when one is refused
/// (`process_mitigations.cc`), and a program that asks back is told the
/// truth.
///
/// Observed (native run 51620172278, `policy-*`, D1157): a call that leaves
/// out a flag that is on is `ERROR_ACCESS_DENIED` (ASLR's own flags and
/// strict handle checks; for the other policies inferred); DEP is
/// `ERROR_NOT_SUPPORTED` in a 64-bit process, on or off; a reserved flag is
/// `ERROR_INVALID_PARAMETER`; a NULL buffer faults. In a 32-bit process DEP is
/// permanent as the exe has it (D1199), and asking for either state is
/// `ERROR_ACCESS_DENIED` (native run 51756426351, D1260). Sizes and unknown
/// policies as in [`GetProcessMitigationPolicy`].
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessMitigationPolicy(policy: u32, buffer: GuestPtr<u32>, length: usize) -> u32 {
    boolean(set(policy, buffer, length))
}

fn set(policy: u32, buffer: GuestPtr<u32>, length: usize) -> R<()> {
    answer(policy, length)?;
    let flags = buffer.read();
    if policy == DEP {
        return Err(match flags {
            _ if cfg!(target_pointer_width = "64") => Win32::NOT_SUPPORTED,
            flags if flags & !DEP_FLAGS == 0 => Win32::ACCESS_DENIED,
            _ => Win32::INVALID_PARAMETER,
        });
    }
    if flags & !settable(policy)? != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let given = if policy == ASLR { aslr() } else { 0 };
    // Every settable policy is below 17.
    let more = SET[policy as usize]
        .try_update(Relaxed, Relaxed, |now| (flags & (now | given) == now | given).then_some(flags));
    more.map(|_| ()).map_err(|_| Win32::ACCESS_DENIED)
}
