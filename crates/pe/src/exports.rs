//! The export directory (data directory 0).
//!
//! An export is reached by name (through the name pointer and name ordinal
//! tables) or by ordinal (`ordinal - Base` indexes the address table). An
//! address that points back inside the export directory is a forwarder
//! string, `dll.Name` or `dll.#ordinal`.

use crate::bytes::{append_name, bytes_at, graphic_len, name_at, u32_at};
use crate::{Image, ImageBytes, MAX_NAME_LEN, PeError, Symbol};

/// `IMAGE_EXPORT_DIRECTORY`.
const DIR_SIZE: u32 = 40;
/// Ordinals are 16 bits, so neither table can be longer than this.
const MAX_ENTRIES: u32 = 0x1_0000;
/// The largest directory whose bytes are kept whole; the strings of a larger
/// one are copied one by one.
const MAX_WHOLE: u32 = 1 << 24;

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

/// The parsed export directory of one module. The names and the forwarder
/// strings lie in one text (D1065): a system DLL has thousands of them, and a
/// process asks for a few hundred. The text starts with the directory itself,
/// where a linker puts them all (D1069).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exports {
    /// The `Name` field: the DLL's own idea of its file name (may be empty).
    pub dll_name: String,
    /// The first entry's ordinal.
    pub ordinal_base: u16,
    /// The address table, indexed by `ordinal - ordinal_base`.
    slots: Vec<Slot>,
    /// Sorted by name, each name once.
    names: Vec<Name>,
    text: Vec<u8>,
}

/// An entry of the address table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    /// Address 0.
    Unused,
    Rva(u32),
    /// A valid forwarder string.
    Forward(Text),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Name {
    text: Text,
    /// Its entry in the address table.
    index: u16,
}

/// A string in `Exports::text`. Both numbers fit: after the directory there
/// are at most 65536 names and as many forwarders, of at most
/// [`MAX_NAME_LEN`] bytes each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Text {
    at: u32,
    len: u16,
}

const _: () = assert!(MAX_NAME_LEN <= u16::MAX as usize);
const _: () = assert!(MAX_WHOLE as u64 + 2 * MAX_ENTRIES as u64 * MAX_NAME_LEN as u64 <= u32::MAX as u64);

impl Text {
    fn of(self, text: &[u8]) -> &[u8] {
        &text[self.at as usize..][..self.len as usize]
    }

    /// What was appended to `text` since it was `from` long.
    fn since(from: usize, text: &[u8]) -> Text {
        Text { at: from as u32, len: (text.len() - from) as u16 }
    }
}

/// A string of the text: `string` took only ASCII, and `push` a `str`.
fn str_of(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap_or_default()
}

impl Exports {
    /// An empty table, for building mock modules by hand.
    pub fn new(dll_name: &str, ordinal_base: u16) -> Self {
        Exports { dll_name: dll_name.to_string(), ordinal_base, ..Default::default() }
    }

    /// Append an export at the next ordinal (named or not) and return the
    /// ordinal. A name already there leads to the new export. Panics past
    /// 65535 ordinals; meant for tests, mocks and synthesized modules.
    pub fn push(&mut self, name: Option<&str>, target: ExportTarget) -> u16 {
        let index = u16::try_from(self.slots.len()).expect("too many exports");
        let slot = match target {
            ExportTarget::Rva(rva) => Slot::Rva(rva),
            ExportTarget::Forward(f) => Slot::Forward(self.append(&match f.symbol {
                Symbol::Name(n) => format!("{}.{n}", f.dll),
                Symbol::Ordinal(o) => format!("{}.#{o}", f.dll),
            })),
        };
        self.slots.push(slot);
        if let Some(n) = name {
            match self.find(n.as_bytes()) {
                Ok(i) => self.names[i].index = index,
                Err(i) => {
                    let text = self.append(n);
                    self.names.insert(i, Name { text, index });
                }
            }
        }
        self.ordinal_base.checked_add(index).expect("ordinal overflow")
    }

    fn append(&mut self, s: &str) -> Text {
        assert!(s.len() <= MAX_NAME_LEN, "name too long");
        let from = self.text.len();
        self.text.extend_from_slice(s.as_bytes());
        Text::since(from, &self.text)
    }

    fn find(&self, name: &[u8]) -> Result<usize, usize> {
        self.names.binary_search_by(|n| n.text.of(&self.text).cmp(name))
    }

    fn target(&self, slot: Slot) -> Option<ExportTarget> {
        match slot {
            Slot::Unused => None,
            Slot::Rva(rva) => Some(ExportTarget::Rva(rva)),
            Slot::Forward(t) => parse_forwarder(t.of(&self.text)).map(ExportTarget::Forward),
        }
    }

    pub fn by_ordinal(&self, ordinal: u16) -> Option<ExportTarget> {
        let index = ordinal.checked_sub(self.ordinal_base)?;
        self.target(*self.slots.get(index as usize)?)
    }

    /// Exact, case-sensitive lookup, as `GetProcAddress` does.
    pub fn by_name(&self, name: &str) -> Option<ExportTarget> {
        let i = self.find(name.as_bytes()).ok()?;
        self.named(i)
    }

    /// [`Exports::by_name`], looking first at `hint`, the import table's
    /// guess of the name's place in the name table.
    pub fn by_hint(&self, name: &str, hint: u16) -> Option<ExportTarget> {
        let i = hint as usize;
        match self.names.get(i) {
            Some(n) if n.text.of(&self.text) == name.as_bytes() => self.named(i),
            _ => self.by_name(name),
        }
    }

    fn named(&self, i: usize) -> Option<ExportTarget> {
        self.target(*self.slots.get(self.names[i].index as usize)?)
    }

    pub fn get(&self, symbol: &Symbol) -> Option<ExportTarget> {
        match symbol {
            Symbol::Name(n) => self.by_name(n),
            Symbol::Ordinal(o) => self.by_ordinal(*o),
        }
    }

    /// The address table; an unused entry (address 0) is `None`.
    pub fn targets(&self) -> impl Iterator<Item = Option<ExportTarget>> {
        self.slots.iter().map(|&s| self.target(s))
    }

    /// The names in ascending order, with their entries in the address table.
    pub fn names(&self) -> impl ExactSizeIterator<Item = (&str, u16)> {
        self.names.iter().map(|n| (str_of(n.text.of(&self.text)), n.index))
    }
}

/// A forwarder string's module, symbol, and the ordinal if the symbol is
/// one (`#12`).
fn split_forwarder(s: &[u8]) -> Option<(&[u8], &[u8], Option<u16>)> {
    let dot = s.iter().rposition(|&b| b == b'.')?;
    let (dll, sym) = (&s[..dot], &s[dot + 1..]);
    if dll.is_empty() || sym.is_empty() {
        return None;
    }
    let ordinal = match sym.strip_prefix(b"#") {
        Some(n) if !n.is_empty() && n.iter().all(|b| b.is_ascii_digit()) => Some(str_of(n).parse().ok()?),
        Some(_) => return None,
        None => None,
    };
    Some((dll, sym, ordinal))
}

fn parse_forwarder(s: &[u8]) -> Option<Forwarder> {
    let (dll, sym, ordinal) = split_forwarder(s)?;
    let symbol = ordinal.map_or_else(|| Symbol::Name(str_of(sym).to_string()), Symbol::Ordinal);
    Some(Forwarder { dll: str_of(dll).to_string(), symbol })
}

/// The name at `rva` ([`append_name`]) in `text`, which starts with the
/// `whole` bytes of the image from `start` on: where it is among them, or
/// appended.
fn string(
    mapped: &(impl ImageBytes + ?Sized),
    rva: u32,
    (start, whole): (u32, usize),
    text: &mut Vec<u8>,
) -> Result<Text, PeError> {
    if let Some(at) = rva.checked_sub(start)
        && let Some(part) = text[..whole].get(at as usize..)
    {
        let part = &part[..part.len().min(MAX_NAME_LEN + 1)];
        let n = graphic_len(part);
        if n != 0 && part.get(n) == Some(&0) {
            return Ok(Text { at, len: n as u16 });
        }
    }
    let from = text.len();
    append_name(mapped, rva, text)?;
    Ok(Text::since(from, text))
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
    let mut text = Some(dir.size as usize)
        .filter(|&n| n <= MAX_WHOLE as usize)
        .and_then(|n| bytes_at(mapped, dir.rva, n))
        .unwrap_or_default();
    let whole = (dir.rva, text.len());
    let table = |rva: u32, len: u32| bytes_at(mapped, rva, len as usize).ok_or(bad("truncated"));
    let mut slots = Vec::with_capacity(n_funcs as usize);
    for (i, rva) in table(funcs_rva, 4 * n_funcs)?.as_chunks().0.iter().enumerate() {
        let ordinal = (base + i as u32) as u16;
        slots.push(match u32::from_le_bytes(*rva) {
            0 => Slot::Unused,
            rva if in_dir(rva) => {
                let forwarder = string(mapped, rva, whole, &mut text)?;
                // Split when it is asked for; what no split gives is refused
                // here.
                if split_forwarder(forwarder.of(&text)).is_none() {
                    return Err(PeError::BadForwarder { ordinal });
                }
                Slot::Forward(forwarder)
            }
            rva if rva as usize >= mapped.size() => return Err(PeError::ExportOutOfImage { ordinal }),
            rva => Slot::Rva(rva),
        });
    }

    // Windows' loader does not check the names when it maps an image;
    // GetProcAddress compares them as it searches (D969). A name that is no
    // name (empty, unterminated, too long or not printable ASCII: a packer
    // zeroed it) cannot be asked for here, so it is left out, and a
    // repeated name keeps its first entry.
    let mut names: Vec<Name> = Vec::with_capacity(n_names as usize);
    let mut ascending = true;
    let (rvas, indices) = (table(names_rva, 4 * n_names)?, table(ords_rva, 2 * n_names)?);
    for (rva, index) in rvas.as_chunks().0.iter().zip(indices.as_chunks().0) {
        let index = u16::from_le_bytes(*index);
        if index as u32 >= n_funcs {
            return Err(bad("name ordinal outside the address table"));
        }
        if let Ok(t) = string(mapped, u32::from_le_bytes(*rva), whole, &mut text) {
            let name = Name { text: t, index };
            ascending &= names.last().is_none_or(|last| last.text.of(&text) < name.text.of(&text));
            names.push(name);
        }
    }
    if !ascending {
        // The format asks for this order; nothing makes a file keep it. The
        // sort is stable, so the first of equal names comes first.
        names.sort_by(|a, b| a.text.of(&text).cmp(b.text.of(&text)));
        names.dedup_by(|b, a| a.text.of(&text) == b.text.of(&text));
    }
    Ok(Some(Exports { dll_name, ordinal_base, slots, names, text }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarder_strings() {
        let f = |s: &str| parse_forwarder(s.as_bytes());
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
        assert_eq!(e.by_name("A"), Some(ExportTarget::Rva(0x1000)));
        assert_eq!(e.by_name("a"), None, "names are case-sensitive");
        assert_eq!(e.by_ordinal(6), Some(ExportTarget::Rva(0x2000)));
        assert_eq!(e.by_ordinal(4), None);
        assert_eq!(e.by_ordinal(7), None);
        // Pushed in any order, found by name; a repeated name moves.
        let to = Forwarder { dll: "ntdll".into(), symbol: Symbol::Ordinal(12) };
        e.push(Some("0"), ExportTarget::Forward(to.clone()));
        e.push(Some("A"), ExportTarget::Rva(0x3000));
        assert_eq!(e.by_name("0"), Some(ExportTarget::Forward(to)));
        assert_eq!(e.by_name("A"), Some(ExportTarget::Rva(0x3000)));
        assert_eq!(e.names().collect::<Vec<_>>(), [("0", 2), ("A", 3)]);
        // The hint is only a place to look at first.
        for hint in [0, 1, 2, u16::MAX] {
            assert_eq!(e.by_hint("A", hint), Some(ExportTarget::Rva(0x3000)));
            assert_eq!(e.by_hint("B", hint), None);
        }
        assert_eq!(e.targets().count(), 4);
    }
}
