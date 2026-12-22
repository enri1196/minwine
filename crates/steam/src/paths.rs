//! File names between the guest and the client (D1043), over the runtime's
//! [`PathMap`]: a name the client opens (`Arg::PathIn`), or a list of them
//! (`Arg::PathInArray`, D1057), a path it writes into the guest's buffer
//! (`Arg::PathOut`), and a string it owns (`Ret::HostPath`). Nothing here holds the engine's lock while a name is
//! converted or the client called.

use std::collections::HashMap;
use std::ffi::CString;

use nt_types::NtStatus;
use runtime::extension::PathMap;
use steam_abi::{self as steam, Arg, Method, Ret};

use crate::{CallError, Engine, Host, Memory};

/// The client's buffer for a path, its NUL included: Linux's `PATH_MAX`.
pub(crate) const PATH_ROOM: usize = 4096;

/// The most distinct strings kept for [`Ret::HostPath`]. Steam Input has
/// some hundreds of glyph files.
pub(crate) const MAX_NAMES: usize = 4096;

/// The DOS names given to the guest, by the client's string: NUL-terminated
/// UTF-8 that never moves and is never freed, for the game keeps the
/// pointer.
#[derive(Debug, Default)]
pub(crate) struct Names(HashMap<Vec<u8>, Box<[u8]>>);

/// A method's arguments with its file names replaced by the client's, and
/// what they point at.
#[derive(Debug)]
pub(crate) struct ClientArgs {
    pub(crate) args: Vec<u64>,
    _names: Vec<CString>,
    /// NULL-terminated arrays of pointers into `_names` (D1057).
    _lists: Vec<Vec<u64>>,
    out: Option<OutPath>,
}

/// The client's side of an `Arg::PathOut`, and the guest's.
#[derive(Debug)]
struct OutPath {
    buf: Vec<u8>,
    guest: u64,
    size: usize,
}

/// Whether a file name of `m` is converted before or after the call.
pub(crate) fn has_names(m: &Method) -> bool {
    m.args.iter().any(|a| matches!(a, Arg::PathIn | Arg::PathOut(_) | Arg::PathInArray))
}

/// The guest's UTF-16 name at `addr`, read a unit at a time so that one that
/// ends just before an unmapped page reads.
fn read_name(mem: &dyn Memory, addr: u64) -> Result<Vec<u16>, CallError> {
    let mut name = Vec::new();
    for i in 0..=steam::MAX_PATH_UNITS as u64 {
        let mut unit = [0u8; 2];
        mem.read(addr.checked_add(2 * i).ok_or(CallError::Fault)?, &mut unit).map_err(|_| CallError::Fault)?;
        match u16::from_le_bytes(unit) {
            0 => return Ok(name),
            u => name.push(u),
        }
    }
    Err(CallError::Fault)
}

/// The addresses in the guest's NULL-terminated array at `addr`, read one at a
/// time as a name is; `None` when there are more than
/// [`steam::MAX_PATH_NAMES`].
fn read_list(mem: &dyn Memory, addr: u64) -> Result<Option<Vec<u64>>, CallError> {
    let mut list = Vec::new();
    for i in 0..=steam::MAX_PATH_NAMES as u64 {
        let mut entry = [0u8; 8];
        mem.read(addr.checked_add(8 * i).ok_or(CallError::Fault)?, &mut entry).map_err(|_| CallError::Fault)?;
        match u64::from_le_bytes(entry) {
            0 => return Ok(Some(list)),
            name => list.push(name),
        }
    }
    Ok(None)
}

/// The client's `name` as the guest knows it, in UTF-8 without a NUL. What
/// is no absolute host path stays as it is.
fn guest_name(paths: &dyn PathMap, name: &[u8]) -> Result<Vec<u8>, NtStatus> {
    if !name.starts_with(b"/") {
        return Ok(name.to_vec());
    }
    Ok(String::from_utf16_lossy(&paths.dos_path(name)?).into_bytes())
}

impl Engine {
    /// The host path of the guest's name at `addr`, empty for an empty name.
    /// `None` (logged once) when it has none.
    fn client_name(
        &self,
        mem: &dyn Memory,
        paths: &dyn PathMap,
        log: &dyn Fn(&str),
        m: &Method,
        addr: u64,
        version: &str,
    ) -> Result<Option<CString>, CallError> {
        let dos = read_name(mem, addr)?;
        let host = if dos.is_empty() { Ok(Vec::new()) } else { paths.host_path(&dos) };
        match host {
            Ok(h) => CString::new(h).map(Some).map_err(|_| CallError::Fault),
            Err(s) => {
                self.once(
                    log,
                    format!(
                        "steam: {version}::{} got a name with no host path (status {:#x}); it returns 0 (D1043)",
                        m.name,
                        s.to_raw()
                    ),
                );
                Ok(None)
            }
        }
    }

    /// The arguments of `m` with the client's file names. `None` (logged
    /// once) when a name has no host path, or a list has too many names
    /// (D1057): the method then returns 0 uncalled.
    pub(crate) fn client_args(
        &self,
        mem: &dyn Memory,
        paths: &dyn PathMap,
        log: &dyn Fn(&str),
        m: &Method,
        args: &[u64],
        version: &str,
    ) -> Result<Option<ClientArgs>, CallError> {
        let mut given = ClientArgs { args: args.to_vec(), _names: Vec::new(), _lists: Vec::new(), out: None };
        for (i, (&a, kind)) in args.iter().zip(m.args).enumerate() {
            match *kind {
                Arg::PathIn if a != 0 => {
                    let Some(name) = self.client_name(mem, paths, log, m, a, version)? else { return Ok(None) };
                    given.args[i] = name.as_ptr() as u64;
                    given._names.push(name);
                }
                Arg::PathInArray if a != 0 => {
                    let Some(entries) = read_list(mem, a)? else {
                        self.once(
                            log,
                            format!(
                                "steam: {version}::{} got more than {} file names; it returns 0 (D1057)",
                                m.name,
                                steam::MAX_PATH_NAMES
                            ),
                        );
                        return Ok(None);
                    };
                    let mut list = Vec::with_capacity(entries.len() + 1);
                    for entry in entries {
                        let Some(name) = self.client_name(mem, paths, log, m, entry, version)? else {
                            return Ok(None);
                        };
                        list.push(name.as_ptr() as u64);
                        given._names.push(name);
                    }
                    list.push(0);
                    given.args[i] = list.as_ptr() as u64;
                    given._lists.push(list);
                }
                Arg::PathOut(n) => {
                    let n = usize::from(n);
                    let size = *args.get(n).ok_or(CallError::NotBridged)? as u32;
                    // A bool or i32 method's size is an int; with no room
                    // there, or no buffer, a bool is the client's own.
                    let none = a == 0 || size == 0 || (m.ret != Ret::U32 && size > i32::MAX as u32);
                    let mut buf = vec![0u8; PATH_ROOM];
                    given.args[i] = buf.as_mut_ptr() as u64;
                    given.args[n] = if none && m.ret == Ret::Bool { 0 } else { PATH_ROOM as u64 };
                    given.out = Some(OutPath { buf, guest: a, size: if none { 0 } else { size as usize } });
                }
                _ => {}
            }
        }
        Ok(Some(given))
    }

    /// The result of `m` for the guest, its path written: the client's `r`
    /// for a `bool` or a negative `i32` (D1047); for a count, the bytes the
    /// whole DOS path takes with its NUL, whatever the guest's buffer holds.
    /// As the client itself does (observed, D1043), a short buffer gets the
    /// start of the path and a NUL, and a call that gave 0 leaves it as it
    /// was.
    pub(crate) fn write_path(
        &self,
        mem: &dyn Memory,
        paths: &dyn PathMap,
        log: &dyn Fn(&str),
        m: &Method,
        version: &str,
        (given, r): (&ClientArgs, u64),
    ) -> Result<u64, CallError> {
        let Some(out) = given.out.as_ref().filter(|_| r != 0) else { return Ok(r) };
        let len = out.buf.iter().position(|&b| b == 0).unwrap_or(out.buf.len());
        let mut name = match guest_name(paths, &out.buf[..len]) {
            Ok(n) => n,
            Err(s) => return Ok(self.no_dos_name(log, m, version, s)),
        };
        let whole = name.len() as u64 + 1;
        if out.size != 0 {
            name.truncate(out.size - 1);
            name.push(0);
            mem.write(out.guest, &name).map_err(|_| CallError::Fault)?;
        }
        let own = m.ret == Ret::Bool || (m.ret == Ret::I32 && (r as i32) < 0);
        Ok(if own { r } else { whole })
    }

    /// The guest's string for the client's path at `text` ([`Ret::HostPath`]).
    pub(crate) fn kept_name(
        &self,
        host: &dyn Host,
        paths: &dyn PathMap,
        log: &dyn Fn(&str),
        m: &Method,
        version: &str,
        text: u64,
    ) -> u64 {
        if text == 0 {
            return 0;
        }
        let name = host.string(text, PATH_ROOM);
        if !name.starts_with(b"/") {
            return text;
        }
        if name.len() == PATH_ROOM {
            return self.no_dos_name(log, m, version, NtStatus::NAME_TOO_LONG);
        }
        if let Some(kept) = self.lock().names.0.get(&name) {
            return kept.as_ptr() as u64;
        }
        let mut dos = match guest_name(paths, &name) {
            Ok(d) => d,
            Err(s) => return self.no_dos_name(log, m, version, s),
        };
        dos.push(0);
        let mut st = self.lock();
        if st.names.0.len() >= MAX_NAMES && !st.names.0.contains_key(&name) {
            drop(st);
            self.once(
                log,
                format!("steam: more than {MAX_NAMES} different file names from the client; no more are kept (D1043)"),
            );
            return 0;
        }
        st.names.0.entry(name).or_insert_with(|| dos.into_boxed_slice()).as_ptr() as u64
    }

    /// 0, the result of a method whose path has no DOS name, logged once.
    fn no_dos_name(&self, log: &dyn Fn(&str), m: &Method, version: &str, s: NtStatus) -> u64 {
        self.once(
            log,
            format!(
                "steam: {version}::{} gave a path with no DOS name (status {:#x}); it returns 0 (D1043)",
                m.name,
                s.to_raw()
            ),
        );
        0
    }
}
