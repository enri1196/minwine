//! The export directory (data directory 0).
//!
//! An export is reached by name (through the name pointer and name ordinal
//! tables) or by ordinal (`ordinal - Base` indexes the address table). An
//! address that points back inside the export directory is a forwarder
//! string, `dll.Name` or `dll.#ordinal`.

use std::collections::BTreeMap;

use crate::bytes::{name_at, u16_at, u32_at};
use crate::{Image, ImageBytes, PeError, Symbol};

/// `IMAGE_EXPORT_DIRECTORY`.
const DIR_SIZE: u32 = 40;
/// Ordinals are 16 bits, so neither table can be longer than this.
const MAX_ENTRIES: u32 = 0x1_0000;

/// Where an export leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportTarget {
    /// Code or data at this RVA of the exporting image.
    Rva(u32),
    /// Resolved through another export, possibly in another module.
    Forward(Forwarder),
}

/// A forwarder string, split: `kernelbase.Sleep` or `ntdll.#12`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forwarder {
    /// The module part as written (usually without `.dll`; may be an API
    /// set name).
    pub dll: String,
    pub symbol: Symbol,
}

/// The parsed export directory of one module.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exports {
    /// The `Name` field: the DLL's own idea of its file name (may be empty).
    pub dll_name: String,
    /// Ordinal of `functions[0]`.
    pub ordinal_base: u16,
    /// The address table, indexed by `ordinal - ordinal_base`. Unused slots
    /// (address 0) are `None`.
    pub functions: Vec<Option<ExportTarget>>,
    /// Exported name -> index into `functions`.
    pub names: BTreeMap<String, u16>,
}

impl Exports {
    /// An empty table, for building mock modules by hand.
    pub fn new(dll_name: &str, ordinal_base: u16) -> Self {
        Exports { dll_name: dll_name.to_string(), ordinal_base, ..Default::default() }
    }

    /// Append an export at the next ordinal (named or not) and return the
    /// ordinal. Panics past 65535 ordinals; meant for tests and mocks.
    pub fn push(&mut self, name: Option<&str>, target: ExportTarget) -> u16 {
        let index = u16::try_from(self.functions.len()).expect("too many exports");
        self.functions.push(Some(target));
        if let Some(n) = name {
            self.names.insert(n.to_string(), index);
        }
        self.ordinal_base.checked_add(index).expect("ordinal overflow")
    }

    pub fn by_ordinal(&self, ordinal: u16) -> Option<&ExportTarget> {
        let index = ordinal.checked_sub(self.ordinal_base)?;
        self.functions.get(index as usize)?.as_ref()
    }

    /// Exact, case-sensitive lookup, as `GetProcAddress` does.
    pub fn by_name(&self, name: &str) -> Option<&ExportTarget> {
        self.functions.get(*self.names.get(name)? as usize)?.as_ref()
    }

    pub fn get(&self, symbol: &Symbol) -> Option<&ExportTarget> {
        match symbol {
            Symbol::Name(n) => self.by_name(n),
            Symbol::Ordinal(o) => self.by_ordinal(*o),
        }
    }
}

fn parse_forwarder(s: &str) -> Option<Forwarder> {
    let (dll, sym) = s.rsplit_once('.')?;
    if dll.is_empty() || sym.is_empty() {
        return None;
    }
    let symbol = match sym.strip_prefix('#') {
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => Symbol::Ordinal(n.parse().ok()?),
        Some(_) => return None,
        None => Symbol::Name(sym.to_string()),
    };
    Some(Forwarder { dll: dll.to_string(), symbol })
}

/// Parse the export directory of a mapped image. `Ok(None)` if it has none.
pub fn exports(mapped: &(impl ImageBytes + ?Sized), image: &Image) -> Result<Option<Exports>, PeError> {
    let Some(dir) = image.dirs.export else { return Ok(None) };
    let bad = |reason| PeError::BadExportDirectory { reason };
    if dir.size < DIR_SIZE {
        return Err(bad("smaller than IMAGE_EXPORT_DIRECTORY"));
    }
    let field = |off: u32| u32_at(mapped, dir.rva + off).ok_or(bad("truncated"));
    let (name_rva, base, n_funcs, n_names) = (field(12)?, field(16)?, field(20)?, field(24)?);
    let (funcs_rva, names_rva, ords_rva) = (field(28)?, field(32)?, field(36)?);

    if n_funcs > MAX_ENTRIES || n_names > MAX_ENTRIES {
        return Err(bad("too many entries"));
    }
    let ordinal_base = u16::try_from(base).map_err(|_| bad("ordinal base above 65535"))?;
    if n_funcs > 0 && base + n_funcs - 1 > u16::MAX as u32 {
        return Err(bad("ordinals above 65535"));
    }
    let table_fits = |rva: u32, len: u32, width: u32| rva as u64 + len as u64 * width as u64 <= mapped.size() as u64;
    if !table_fits(funcs_rva, n_funcs, 4) || !table_fits(names_rva, n_names, 4) || !table_fits(ords_rva, n_names, 2) {
        return Err(bad("table outside the image"));
    }

    // Not read by Windows' loader either: no name when it is no name (D969).
    let dll_name = if name_rva == 0 { String::new() } else { name_at(mapped, name_rva).unwrap_or_default() };
    let in_dir = |rva: u32| rva >= dir.rva && (rva as u64) < dir.rva as u64 + dir.size as u64;
    let mut functions = Vec::with_capacity(n_funcs as usize);
    for i in 0..n_funcs {
        let ordinal = (base + i) as u16;
        let rva = u32_at(mapped, funcs_rva + 4 * i).ok_or(bad("truncated"))?;
        functions.push(match rva {
            0 => None,
            rva if in_dir(rva) => {
                let s = name_at(mapped, rva)?;
                Some(ExportTarget::Forward(parse_forwarder(&s).ok_or(PeError::BadForwarder { ordinal })?))
            }
            rva if rva as usize >= mapped.size() => return Err(PeError::ExportOutOfImage { ordinal }),
            rva => Some(ExportTarget::Rva(rva)),
        });
    }

    // Windows' loader does not check the names when it maps an image;
    // GetProcAddress compares them as it searches (D969). A name that is no
    // name (empty, unterminated, too long or not printable ASCII: a packer
    // zeroed it) cannot be asked for here, so it is left out, and a
    // repeated name keeps its first entry.
    let mut names = BTreeMap::new();
    for i in 0..n_names {
        let nrva = u32_at(mapped, names_rva + 4 * i).ok_or(bad("truncated"))?;
        let index = u16_at(mapped, ords_rva + 2 * i).ok_or(bad("truncated"))?;
        if index as u32 >= n_funcs {
            return Err(bad("name ordinal outside the address table"));
        }
        if let Ok(name) = name_at(mapped, nrva) {
            names.entry(name).or_insert(index);
        }
    }
    Ok(Some(Exports { dll_name, ordinal_base, functions, names }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarder_strings() {
        let f = |s| parse_forwarder(s);
        assert_eq!(
            f("kernelbase.Sleep").unwrap(),
            Forwarder { dll: "kernelbase".into(), symbol: Symbol::Name("Sleep".into()) }
        );
        assert_eq!(f("NTDLL.#12").unwrap(), Forwarder { dll: "NTDLL".into(), symbol: Symbol::Ordinal(12) });
        assert_eq!(f("api-ms-win-core-synch-l1-2-0.Sleep").unwrap().dll, "api-ms-win-core-synch-l1-2-0");
        assert_eq!(f("kernel.appcore.AppX").unwrap().dll, "kernel.appcore");
        for bad in ["nodot", ".Name", "dll.", "dll.#", "dll.#x1", "dll.#70000", "dll.#-1"] {
            assert_eq!(f(bad), None, "{bad}");
        }
    }

    #[test]
    fn lookups() {
        let mut e = Exports::new("x.dll", 5);
        assert_eq!(e.push(Some("A"), ExportTarget::Rva(0x1000)), 5);
        assert_eq!(e.push(None, ExportTarget::Rva(0x2000)), 6);
        assert_eq!(e.by_name("A"), Some(&ExportTarget::Rva(0x1000)));
        assert_eq!(e.by_name("a"), None, "names are case-sensitive");
        assert_eq!(e.by_ordinal(6), Some(&ExportTarget::Rva(0x2000)));
        assert_eq!(e.by_ordinal(4), None);
        assert_eq!(e.by_ordinal(7), None);
    }
}
