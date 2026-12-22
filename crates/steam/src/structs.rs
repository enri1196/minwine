//! The structs a method's arguments point to (`Arg::Struct`, D1045), in guest
//! memory in the Windows layout and for the client in its own. The field lists
//! are the generated table's, as the callbacks' are.

use steam_abi::{self as steam, Arg, Layout, Method};

use crate::{CallError, Memory, aligned, copy_fields};

/// A method's arguments with its structs replaced by the client's, and what
/// they point at.
#[derive(Debug)]
pub(crate) struct ClientStructs {
    pub(crate) args: Vec<u64>,
    held: Vec<Held>,
}

/// One argument's structs.
#[derive(Debug)]
struct Held {
    layout: &'static Layout,
    out: bool,
    /// Where the guest's are, and their bytes before the call.
    guest: u64,
    windows: Vec<u8>,
    /// The client's, from `start` on: 8-byte aligned.
    linux: Vec<u8>,
    start: usize,
}

impl ClientStructs {
    /// The arguments of `m` with a host copy, in the Linux layout, of each
    /// struct whose layouts differ; `None` when none does. A NULL pointer, and
    /// one to no struct (a count of 0), stays the guest's. One the guest
    /// cannot read, and a count above [`steam::MAX_STRUCTS`] (or below 0), is
    /// a fault before the client is called.
    pub(crate) fn read(mem: &dyn Memory, m: &Method, args: &[u64]) -> Result<Option<ClientStructs>, CallError> {
        let mut given = ClientStructs { args: args.to_vec(), held: Vec::new() };
        for (i, (&guest, kind)) in args.iter().zip(m.args).enumerate() {
            let Arg::Struct { layout, count, out } = *kind else { continue };
            let layout = steam::STRUCTS.get(usize::from(layout)).ok_or(CallError::NotBridged)?;
            let count = match count {
                Some(n) => *args.get(usize::from(n)).ok_or(CallError::NotBridged)? as u32,
                None => 1,
            };
            if guest == 0 || count == 0 || layout.same_layout() {
                continue;
            }
            if count > steam::MAX_STRUCTS {
                return Err(CallError::Fault);
            }
            let count = count as usize;
            let mut held = Held {
                layout,
                out,
                guest,
                windows: vec![0; layout.windows_size as usize * count],
                linux: Vec::new(),
                start: 0,
            };
            mem.read(guest, &mut held.windows).map_err(|_| CallError::Fault)?;
            held.start = aligned(&mut held.linux, layout.linux_size as usize * count);
            for (w, l) in held
                .windows
                .chunks(layout.windows_size.into())
                .zip(held.linux[held.start..].chunks_mut(layout.linux_size.into()))
            {
                copy_fields(layout, w, l, |f| (f.windows, f.linux));
            }
            given.args[i] = held.linux[held.start..].as_mut_ptr() as u64;
            given.held.push(held);
        }
        Ok((!given.held.is_empty()).then_some(given))
    }

    /// The `out` structs the client changed to the guest, in the Windows
    /// layout, whatever the method returned (D1049): a client may write and
    /// answer false. A member the client left has the guest's own value, and so
    /// has the padding.
    pub(crate) fn write(self, mem: &dyn Memory) -> Result<(), CallError> {
        for h in self.held.into_iter().filter(|h| h.out) {
            let (w, l) = (usize::from(h.layout.windows_size), usize::from(h.layout.linux_size));
            let mut windows = h.windows.clone();
            for (w, l) in windows.chunks_mut(w).zip(h.linux[h.start..].chunks(l)) {
                copy_fields(h.layout, l, w, |f| (f.linux, f.windows));
            }
            if windows != h.windows {
                mem.write(h.guest, &windows).map_err(|_| CallError::Fault)?;
            }
        }
        Ok(())
    }
}
