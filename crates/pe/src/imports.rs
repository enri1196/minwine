//! The import directory (data directory 1).
//!
//! Each descriptor names a DLL and two parallel tables of 8-byte thunks: the
//! lookup table (`OriginalFirstThunk`, what to import) and the IAT
//! (`FirstThunk`, where the loader writes the address). When the lookup
//! table is absent the IAT itself is read, as Windows does. The delay-load
//! directory is a different structure and is not read here.

use crate::bytes::{name_at, u16_at, u32_at, u64_at};
use crate::{Image, ImageBytes, PeError, Symbol};

/// `IMAGE_IMPORT_DESCRIPTOR`.
const DESCRIPTOR_SIZE: u32 = 20;
/// Bounds on what we accept; real images are far below both.
pub const MAX_IMPORT_DLLS: u32 = 4096;
pub const MAX_IMPORTS_PER_DLL: u32 = 0x1_0000;

const ORDINAL_FLAG: u64 = 1 << 63;

/// One DLL's imports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportDll {
    /// The DLL name as written in the image (case preserved).
    pub dll: String,
    pub entries: Vec<Import>,
}

/// One imported symbol and the IAT slot that receives its address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub slot_rva: u32,
    pub symbol: Symbol,
    /// For a name, where the linker saw it in the DLL's name table: looked
    /// at first, and right when the DLL is the one linked with. 0 for an
    /// ordinal.
    pub hint: u16,
}

/// Parse the import directory of a mapped image.
pub fn imports(mapped: &(impl ImageBytes + ?Sized), image: &Image) -> Result<Vec<ImportDll>, PeError> {
    let Some(dir) = image.dirs.import else { return Ok(Vec::new()) };
    let bad = |reason| PeError::BadImportDirectory { reason };
    let mut out = Vec::new();
    for i in 0..=MAX_IMPORT_DLLS {
        let field = |off: u32| {
            dir.rva
                .checked_add(i * DESCRIPTOR_SIZE + off)
                .and_then(|a| u32_at(mapped, a))
                .ok_or(bad("descriptor outside the image"))
        };
        let (lookup, name_rva, iat) = (field(0)?, field(12)?, field(16)?);
        // The list ends at the first descriptor without a name or an IAT.
        if name_rva == 0 || iat == 0 {
            return Ok(out);
        }
        if i == MAX_IMPORT_DLLS {
            break;
        }
        let dll = name_at(mapped, name_rva)?;
        let table = if lookup != 0 { lookup } else { iat };
        let mut entries = Vec::new();
        for j in 0..=MAX_IMPORTS_PER_DLL {
            let at = |base: u32| base.checked_add(8 * j).ok_or(bad("thunk table outside the image"));
            let thunk = u64_at(mapped, at(table)?).ok_or(bad("thunk table outside the image"))?;
            if thunk == 0 {
                break;
            }
            if j == MAX_IMPORTS_PER_DLL {
                return Err(bad("too many imports from one DLL"));
            }
            let slot_rva = at(iat)?;
            if slot_rva as u64 + 8 > mapped.size() as u64 {
                return Err(bad("IAT slot outside the image"));
            }
            let (symbol, hint) = if thunk & ORDINAL_FLAG != 0 {
                if thunk & !ORDINAL_FLAG > 0xFFFF {
                    return Err(bad("reserved bits set in an ordinal thunk"));
                }
                (Symbol::Ordinal(thunk as u16), 0)
            } else {
                // Bits 31..62 are reserved; the hint/name entry is a u16
                // hint followed by the name.
                let hint_rva = u32::try_from(thunk).ok().filter(|r| r & 0x8000_0000 == 0);
                let hint_rva = hint_rva.ok_or(bad("reserved bits set in a name thunk"))?;
                let name = name_at(mapped, hint_rva.checked_add(2).ok_or(bad("name outside the image"))?)?;
                (Symbol::Name(name), u16_at(mapped, hint_rva).unwrap_or(0))
            };
            entries.push(Import { slot_rva, symbol, hint });
        }
        out.push(ImportDll { dll, entries });
    }
    Err(bad("too many imported DLLs"))
}
