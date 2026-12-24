//! The DLL directory of `SetDllDirectory` (M11, D908, D912): ntdll keeps
//! it, as Windows' loader does, so that every `LdrLoadDll` without a search
//! path sees it: kernelbase's `LoadLibraryEx` without `LOAD_LIBRARY_SEARCH_*`
//! flags, the delay-load resolver ([`crate::delayload`]) and ntdll's own
//! loads. `LdrLoadDll` passes the runtime's loader a search path string
//! (`DllPath`):
//!
//! - none set (never, or after NULL): `;<current directory>;<PATH>`, the
//!   current directory after System32 (native run 49848658812 found a DLL
//!   only there; its rank after System32 is the documented one, D912);
//! - a directory set: `<directory>;;<PATH>`, made absolute against the
//!   current directory of the moment, searched after the application
//!   directory and before System32, and the current directory is not
//!   searched;
//! - "" set: `;<PATH>`, the current directory is not searched (run
//!   49848658812: `empty-a fail 126`).
//!
//! The directories of the `PATH` variable of the moment end every one of
//! them, as Microsoft documents the standard order (D1210; that they stay
//! after `SetDllDirectory` is documented too, not observed).
//!
//! `LdrSetDllDirectory` and `LdrGetDllDirectory` are real ntdll exports; their
//! prototypes are phnt's (`ntldr.h`) and what they do beyond storing and
//! returning the string is inferred, not observed (D908).

use nt_types::NtStatus;
use nt_types::Ptr;
use nt_types::abi::UnicodeString;

use guest_common::sync::SpinLock;

use crate::path::{self, Scratch};
use crate::ptr::{GuestPtr, GuestSlice};

/// The DLL directory's state.
enum State {
    /// Never set, or set to NULL: the standard order, the current
    /// directory in it.
    Default,
    /// Set to "": the standard order without the current directory.
    Empty,
    /// Set to a directory (no NUL), kept as given.
    Dir(Scratch),
}

static DLL_DIRECTORY: SpinLock<State> = SpinLock::new(State::Default);

/// What [`snapshot`] copies.
enum Seen {
    Default,
    Empty,
    Dir(Scratch),
}

/// A copy of the state, a directory with room for one more unit. The copy
/// is made under the lock into a block allocated outside it, so no heap
/// call or guest write happens under the lock.
fn snapshot() -> Result<Seen, NtStatus> {
    loop {
        let n = match &*DLL_DIRECTORY.lock() {
            State::Default => return Ok(Seen::Default),
            State::Empty => return Ok(Seen::Empty),
            State::Dir(v) => v.len(),
        };
        let mut copy = path::scratch(n + 1).ok_or(NtStatus::NO_MEMORY)?;
        let fits = DLL_DIRECTORY.with(|d| match d {
            State::Dir(cur) if cur.len() <= n => {
                copy.truncate(cur.len());
                copy.copy_from_slice(cur);
                Some(true)
            }
            State::Dir(_) => Some(false),
            State::Default | State::Empty => None,
        });
        match fits {
            Some(true) => return Ok(Seen::Dir(copy)),
            Some(false) | None => continue,
        }
    }
}

/// `NTSTATUS LdrSetDllDirectory(PCUNICODE_STRING DllDirectory)`: replaces
/// the directory. NULL restores the default order; an empty string
/// (`Length` 0) sets none and takes the current directory out of the
/// order (D912; how kernelbase hands "" over is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LdrSetDllDirectory(dir: Ptr) -> u32 {
    let dir = nt_types::wide(dir);
    let new = if dir == 0 {
        State::Default
    } else {
        let s = GuestPtr::<UnicodeString>::new(dir).read();
        let n = usize::from(s.length) / 2;
        if n == 0 || s.buffer.addr() == 0 {
            State::Empty
        } else {
            let Some(mut v) = path::scratch(n) else { return NtStatus::NO_MEMORY.to_raw() };
            GuestSlice::new(GuestPtr::<u16>::new(s.buffer.addr()), n).read_into(&mut v);
            State::Dir(v)
        }
    };
    // The old copy is freed after the lock is let go.
    let old = DLL_DIRECTORY.with(|d| core::mem::replace(d, new));
    drop(old);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS LdrGetDllDirectory(PUNICODE_STRING DllDirectory)`: the
/// directory into the caller's buffer with a NUL, `Length` its bytes
/// without the NUL; with no room for both, `STATUS_BUFFER_TOO_SMALL` and
/// `Length` still the bytes it needs without the NUL (D908, inferred). No
/// directory is an empty string.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllDirectory(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let dir = match snapshot() {
        Ok(d) => d,
        Err(s) => return s.to_raw(),
    };
    let units: &[u16] = match &dir {
        Seen::Dir(v) => v,
        Seen::Default | Seen::Empty => &[],
    };
    let s = GuestPtr::<UnicodeString>::new(out);
    let cur = s.read();
    let bytes = 2 * units.len();
    if bytes + 2 > usize::from(cur.maximum_length) || cur.buffer.addr() == 0 {
        s.write(UnicodeString { length: bytes.min(0xFFFE) as u16, ..cur });
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    let buf = GuestPtr::<u16>::new(cur.buffer.addr());
    GuestSlice::new(buf, units.len()).copy_from(units);
    buf.add(units.len()).write(0);
    s.write(UnicodeString { length: bytes as u16, ..cur });
    NtStatus::SUCCESS.to_raw()
}

/// Longest search path string the loader takes, without its NUL.
const MAX_SEARCH_PATH: usize = 32766;

/// The search path string `LdrLoadDll` passes for a load without one,
/// NUL-terminated (see the module documentation); `Ok(None)` for none.
pub(crate) fn search_path() -> Result<Option<Scratch>, NtStatus> {
    // What comes before the variable's directories, and the separators
    // that keep those behind System32.
    let (head, separators) = match snapshot()? {
        Seen::Dir(d) => (absolute(d)?, 2),
        Seen::Empty => (None, 1),
        Seen::Default => (current_directory()?, 1),
    };
    let head = head.as_deref().unwrap_or(&[]);
    let list = crate::env::query(&PATH)?;
    let room = MAX_SEARCH_PATH.saturating_sub(head.len() + separators);
    let list = rtl::path::list_within(list.as_deref().unwrap_or(&[]), room);
    if head.is_empty() && list.is_empty() {
        return Ok(None);
    }
    let end = head.len() + separators;
    let mut out = path::scratch(end + list.len() + 1).ok_or(NtStatus::NO_MEMORY)?;
    out[..head.len()].copy_from_slice(head);
    out[head.len()..end].fill(b';' as u16);
    out[end..end + list.len()].copy_from_slice(list);
    Ok(Some(out))
}

/// `PATH`.
const PATH: [u16; 4] = [b'P' as u16, b'A' as u16, b'T' as u16, b'H' as u16];

/// The DLL directory made absolute, or `None` for one that has no full
/// path.
fn absolute(mut dir: Scratch) -> Result<Option<Scratch>, NtStatus> {
    dir.push(0);
    let src = dir.as_ptr() as u64;
    let need = path::RtlGetFullPathName_U(nt_types::narrow(src), 0, 0, 0);
    if need == 0 {
        return Ok(None);
    }
    let mut full = path::scratch(need as usize / 2 + 1).ok_or(NtStatus::NO_MEMORY)?;
    let len = path::RtlGetFullPathName_U(
        nt_types::narrow(src),
        2 * full.len() as u32,
        nt_types::narrow(full.as_mut_ptr() as u64),
        0,
    );
    if len == 0 || len as usize >= 2 * full.len() {
        return Ok(None);
    }
    full.truncate(len as usize / 2);
    Ok(Some(full))
}

/// `;<current directory>`: the current directory after System32 (D912).
fn current_directory() -> Result<Option<Scratch>, NtStatus> {
    let need = path::RtlGetCurrentDirectory_U(0, 0) as usize;
    // One more unit for the leading `;`, and room for a racing change.
    let mut s = path::scratch(need / 2 + 64).ok_or(NtStatus::NO_MEMORY)?;
    let cap = 2 * (s.len() - 1) as u32;
    let len = path::RtlGetCurrentDirectory_U(cap, nt_types::narrow(s.as_mut_ptr() as u64 + 2)) as usize;
    if len == 0 || len >= cap as usize {
        return Ok(None);
    }
    s[0] = b';' as u16;
    s.truncate(len / 2 + 1);
    Ok(Some(s))
}
