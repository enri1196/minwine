//! Window-bridge operation 120 (D862): kernel32's local and global atom
//! functions over the process's atom tables (`nt_layer::atoms`). The
//! global table is the windows' (D378), so a window property's name is a
//! global atom. kernel32's operation, not a user32 call: it gives the
//! thread no queue.
use crate::{Runtime, dispatch::lock, vm::Host};
use guest_mem::GuestMemoryExt;
use nt_layer::atoms::{Arg, Atoms, INVALID_HANDLE, INVALID_PARAMETER};
use nt_layer::windows::Desktop;
use nt_types::window::atom as sel;

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;

fn table(ui: &mut Desktop, which: u64) -> std::result::Result<&mut Atoms, u32> {
    match which {
        sel::LOCAL => Ok(&mut ui.local_atoms),
        sel::GLOBAL => Ok(&mut ui.windows.atoms),
        _ => Err(INVALID_PARAMETER),
    }
}

impl<H: Host> Runtime<H> {
    /// The atom operation; `None` for another operation.
    pub(crate) fn atom_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        (operation == nt_types::window::ATOM).then(|| self.atom_op(a))
    }

    fn atom_op(&self, a: [u64; 12]) -> R {
        let (selector, which) = (a[0], a[1]);
        // A name argument: an atom, or kernel32's copy of the string.
        let text = || -> std::result::Result<Option<Vec<u16>>, u32> {
            if a[2] <= 0xFFFF {
                return Ok(None);
            }
            let n = (a[3] as usize).min(sel::NAME_UNITS);
            let b = self.mem.read_vec(a[2], 2 * n).map_err(|_| BAD_POINTER)?;
            Ok(Some(b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect()))
        };
        match selector {
            sel::ADD | sel::FIND => {
                let t = text()?;
                let arg = t.as_deref().map_or(Arg::Atom(a[2] as u16), Arg::Text);
                let mut ui = lock(&self.windows);
                let t = table(&mut ui, which)?;
                let atom = if selector == sel::ADD { t.add(arg)? } else { t.find(arg)? };
                Ok(u64::from(atom))
            }
            sel::DELETE => {
                let atom = u16::try_from(a[2]).map_err(|_| INVALID_HANDLE)?;
                table(&mut lock(&self.windows), which)?.delete(atom)?;
                Ok(0)
            }
            sel::NAME => {
                let atom = u16::try_from(a[2]).map_err(|_| INVALID_HANDLE)?;
                let name: Vec<u16> = if rtl::atom::is_integer(atom) {
                    let mut b = [0u16; rtl::atom::INTEGER_NAME_UNITS];
                    let n = rtl::atom::integer_name(atom, &mut b);
                    b[..n].to_vec()
                } else if atom == 0 {
                    return Err(INVALID_PARAMETER);
                } else {
                    let mut ui = lock(&self.windows);
                    table(&mut ui, which)?.name(atom).ok_or(INVALID_HANDLE)?.to_vec()
                };
                let mut b: Vec<u8> = name.iter().flat_map(|u| u.to_le_bytes()).collect();
                b.extend_from_slice(&[0, 0]);
                self.mem.write(a[3], &b).map_err(|_| BAD_POINTER)?;
                Ok(name.len() as u64)
            }
            sel::COUNT => {
                let atom = u16::try_from(a[2]).map_err(|_| INVALID_HANDLE)?;
                let (refs, pinned) = table(&mut lock(&self.windows), which)?.count(atom).ok_or(INVALID_HANDLE)?;
                Ok(u64::from(refs) | if pinned { sel::PINNED } else { 0 })
            }
            sel::LIST => {
                let all = table(&mut lock(&self.windows), which)?.list();
                let fit = all.len().min(a[3] as usize);
                let b: Vec<u8> = all[..fit].iter().flat_map(|a| a.to_le_bytes()).collect();
                if !b.is_empty() {
                    self.mem.write(a[2], &b).map_err(|_| BAD_POINTER)?;
                }
                Ok(all.len() as u64)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }
}
