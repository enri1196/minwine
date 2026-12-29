//! Managed (.NET Framework) images: the COR20 header, which process width
//! such a program runs in, and the form a 64-bit process loads an AnyCPU
//! image in (D1621).
//!
//! A compiler writes "AnyCPU" code as a PE32 i386 file whose header says it
//! holds IL only. A 64-bit Windows turns such an image into a PE32+ one in
//! memory (Microsoft's documentation of `_CorValidateImage`): [`for_x64`]
//! does that to the file's bytes, so the rest of the loader sees an ordinary
//! PE32+ image.

use std::borrow::Cow;
use std::mem::offset_of;

use nt_types::abi::Plain;
use pe_core::clr::ImageCor20Header;
use pe_core::image::{ImageDosHeader, ImageHeaders, ImageNtHeaders32};

use crate::bytes::{u16_at, u32_at};
use crate::{Image, MACHINE_AMD64, file_offset, parse_x86};

/// `COMIMAGE_FLAGS_*` (ECMA-335 II.25.3.3.1; `32BITPREFERRED` is winnt.h's).
pub const ILONLY: u32 = 0x1;
pub const REQUIRED_32BIT: u32 = 0x2;
pub const PREFERRED_32BIT: u32 = 0x2_0000;

/// The part of `IMAGE_COR20_HEADER` the loader goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClrHeader {
    /// (`MajorRuntimeVersion`, `MinorRuntimeVersion`): the header's version,
    /// 2.0 from the .NET Framework 1.x compilers and 2.5 since 2.0.
    pub version: (u16, u16),
    pub flags: u32,
}

impl ClrHeader {
    /// Does the image hold IL only, no native code?
    pub fn il_only(&self) -> bool {
        self.flags & ILONLY != 0
    }

    /// Does a PE32 *program* with this header run as a 64-bit process? One
    /// that needs or prefers 32 bits does not. That one with a 2.0 header,
    /// from before 64-bit .NET, does not either is inferred.
    fn program_runs_as_x64(&self) -> bool {
        self.il_only() && self.flags & (REQUIRED_32BIT | PREFERRED_32BIT) == 0 && self.version >= (2, 5)
    }

    /// Can a 64-bit process load a PE32 *library* with this header? One that
    /// needs 32 bits is a bad image there; one that only prefers them (both
    /// bits set) is AnyCPU.
    fn library_loads_in_x64(&self) -> bool {
        self.il_only() && self.flags & (REQUIRED_32BIT | PREFERRED_32BIT) != REQUIRED_32BIT
    }
}

/// The COR20 header of an image file, if it has one.
pub fn clr_header(bytes: &[u8], image: &Image) -> Option<ClrHeader> {
    let d = image.dirs.clr?;
    let at = |off: usize| u32::try_from(file_offset(image, d.rva.checked_add(off as u32)?)?).ok();
    let major = at(offset_of!(ImageCor20Header, major_runtime_version))?;
    let minor = at(offset_of!(ImageCor20Header, minor_runtime_version))?;
    let flags = at(offset_of!(ImageCor20Header, flags))?;
    Some(ClrHeader { version: (u16_at(bytes, major)?, u16_at(bytes, minor)?), flags: u32_at(bytes, flags)? })
}

/// Whose rule an AnyCPU image is taken by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// The program a process is made for: the image picks the width.
    Program,
    /// A library a 64-bit process loads.
    Library,
}

/// The file as a 64-bit process loads it: the PE32+ form of an IL-only PE32
/// image that `how` lets in, and any other file as it is.
pub fn for_x64(bytes: &[u8], how: Use) -> Cow<'_, [u8]> {
    let Ok(image) = parse_x86(bytes) else { return Cow::Borrowed(bytes) };
    let takes = clr_header(bytes, &image).is_some_and(|h| match how {
        Use::Program => h.program_runs_as_x64(),
        Use::Library => h.library_loads_in_x64(),
    });
    match takes.then(|| widen(bytes, &image)).flatten() {
        Some(wide) => Cow::Owned(wide),
        None => Cow::Borrowed(bytes),
    }
}

/// Leave out what native code an IL-only image has: its entry stub and the
/// import of `mscoree.dll` the stub jumps through, which only loaders from
/// before Windows XP use. The runtime reads the image itself. Nothing of an
/// image with native code changes.
pub fn drop_native_start(bytes: &[u8], image: &mut Image) {
    if clr_header(bytes, image).is_some_and(|h| h.il_only()) {
        image.entry_rva = 0;
        image.dirs.import = None;
        image.dirs.iat = None;
        image.dirs.delay_import = None;
        image.dirs.tls = None;
    }
}

/// Sizes in the headers: signature and COFF header, and what PE32+'s
/// optional header has more than PE32's.
const NT_FIXED: usize = 24;
const GROWTH: usize = 16;
/// Offsets from the signature.
const MACHINE: usize = offset_of!(ImageNtHeaders32, file_header.machine);
const SIZE_OF_OPTIONAL_HEADER: usize = offset_of!(ImageNtHeaders32, file_header.size_of_optional_header);
const CHARACTERISTICS: usize = offset_of!(ImageNtHeaders32, file_header.characteristics);
/// Where PE32's data directories start in its optional header.
const DIRS32: usize = 96;
const DOS_HEADER: usize = size_of::<ImageDosHeader>();
const SECTION_HEADER: usize = 40;

const IMAGE_FILE_RELOCS_STRIPPED: u16 = 0x0001;
const IMAGE_FILE_LARGE_ADDRESS_AWARE: u16 = 0x0020;
const IMAGE_FILE_32BIT_MACHINE: u16 = 0x0100;

/// The PE32 image's file with PE32+ headers. The headers grow by 16 bytes:
/// into the room after the section table, or else over the end of the DOS
/// stub. `None` when neither has it. The directories native code uses are
/// cleared; the sections stay where they are.
fn widen(bytes: &[u8], image: &Image) -> Option<Vec<u8>> {
    let nt = ImageHeaders::<[u8]>::e_lfanew(bytes, 0).ok()? as usize;
    let opt = nt + NT_FIXED;
    let opt_size = u16_at(bytes, (nt + SIZE_OF_OPTIONAL_HEADER) as u32)? as usize;
    let table = opt.checked_add(opt_size)?;
    let table_end = table + image.sections.len() * SECTION_HEADER;
    if opt_size < DIRS32 {
        return None;
    }
    let first_raw = image.sections.iter().filter(|s| s.raw_size != 0).map(|s| s.raw_offset as usize).min();
    let room_end = first_raw.unwrap_or(usize::MAX).min(image.size_of_headers as usize);
    let new_nt = if table_end + GROWTH <= room_end {
        nt
    } else if nt >= DOS_HEADER + GROWTH {
        nt - GROWTH
    } else {
        return None;
    };
    let old = bytes.get(opt..table)?;
    let field = |at: usize| old[at..at + 4].iter().copied();
    let zero = [0u8; 4];

    let mut new = Vec::with_capacity(table_end + GROWTH - nt);
    new.extend_from_slice(bytes.get(nt..opt)?);
    // Magic, linker version, code and data sizes; no entry point; BaseOfCode.
    // PE32's BaseOfData gives way to ImageBase's upper half.
    new.extend_from_slice(&0x20Bu16.to_le_bytes());
    new.extend_from_slice(&old[2..16]);
    new.extend_from_slice(&zero);
    new.extend_from_slice(&old[20..24]);
    new.extend(field(28));
    new.extend_from_slice(&zero);
    // SectionAlignment to DllCharacteristics are the same in both.
    new.extend_from_slice(&old[32..72]);
    // The stack and heap sizes are 8 bytes wide.
    for at in [72, 76, 80, 84] {
        new.extend(field(at));
        new.extend_from_slice(&zero);
    }
    // LoaderFlags, NumberOfRvaAndSizes and the directories.
    new.extend_from_slice(&old[88..]);
    let dirs = NT_FIXED + DIRS32 + GROWTH;
    // Import, base relocation, TLS, import address table, delay import.
    for index in [1, 5, 9, 12, 13] {
        if let Some(d) = new.get_mut(dirs + index * 8..dirs + index * 8 + 8) {
            d.fill(0);
        }
    }
    new.extend_from_slice(bytes.get(table..table_end)?);

    MACHINE_AMD64.write_to(&mut new[MACHINE..]);
    let size = u16::try_from(opt_size + GROWTH).ok()?;
    size.write_to(&mut new[SIZE_OF_OPTIONAL_HEADER..]);
    let was = u16::read_from(&new[CHARACTERISTICS..])?;
    let now = was & !(IMAGE_FILE_RELOCS_STRIPPED | IMAGE_FILE_32BIT_MACHINE) | IMAGE_FILE_LARGE_ADDRESS_AWARE;
    now.write_to(&mut new[CHARACTERISTICS..]);

    let mut out = bytes.to_vec();
    (new_nt as u32).write_to(&mut out[offset_of!(ImageDosHeader, e_lfanew)..]);
    out.get_mut(new_nt..new_nt + new.len())?.copy_from_slice(&new);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::{Builder, put16, put32};
    use crate::{MACHINE_I386, PeError, map, parse};

    /// A PE32 i386 file with a COR20 header at the start of `.data`, and
    /// the import and relocation directories a compiler writes.
    fn anycpu(version: (u16, u16), flags: u32, dll: bool) -> Vec<u8> {
        let mut b = Builder {
            machine: MACHINE_I386,
            magic: 0x10B,
            pe32: true,
            image_base: 0x40_0000,
            characteristics: 0x0102,
            dll,
            ..Builder::default()
        };
        let mut clr = vec![0u8; 72];
        put32(&mut clr, 0, 72);
        put16(&mut clr, 4, version.0);
        put16(&mut clr, 6, version.1);
        put32(&mut clr, 16, flags);
        b.sections[1].data = clr;
        b.dirs[1] = (0x1000, 0x10);
        b.dirs[2] = (0x2000, 0x20);
        b.dirs[5] = (0x2100, 0x0C);
        b.dirs[12] = (0x1008, 8);
        b.dirs[14] = (0x2000, 72);
        b.build()
    }

    const V25: (u16, u16) = (2, 5);

    #[test]
    fn an_anycpu_program_becomes_an_x64_image() {
        let file = anycpu(V25, ILONLY, false);
        assert_eq!(parse(&file).unwrap_err(), PeError::UnsupportedMachine(MACHINE_I386));
        let wide = for_x64(&file, Use::Program);
        let (old, new) = (parse_x86(&file).unwrap(), parse(&wide).unwrap());
        assert_eq!(wide.len(), file.len());
        assert!(new.pe32plus && !new.relocs_stripped);
        assert_eq!(new.entry_rva, 0);
        assert_eq!(new.preferred_base, old.preferred_base);
        assert_eq!((new.stack_reserve, new.stack_commit), (old.stack_reserve, old.stack_commit));
        assert_eq!((new.subsystem, new.dll_characteristics), (old.subsystem, old.dll_characteristics));
        assert_eq!(new.sections, old.sections);
        assert_eq!((new.dirs.import, new.dirs.base_reloc, new.dirs.iat), (None, None, None));
        assert_eq!(new.dirs.clr, old.dirs.clr);
        assert_eq!(clr_header(&wide, &new), Some(ClrHeader { version: V25, flags: ILONLY }));
        // Past the headers the image is the same.
        assert_eq!(map(&wide, &new)[0x1000..], map(&file, &old)[0x1000..]);
    }

    #[test]
    fn the_headers_grow_over_the_dos_stub_when_the_table_ends_them() {
        let mut file = anycpu(V25, ILONLY, false);
        // The headers end right after the section table.
        let table_end = 0x40 + 24 + 224 + 2 * 40;
        assert_eq!(parse_x86(&file).unwrap().sections.len(), 2);
        put32(&mut file, 0x40 + 24 + 60, table_end as u32);
        assert!(matches!(for_x64(&file, Use::Program), Cow::Borrowed(_)), "no stub to grow over");
        // The same with a stub of 16 bytes.
        let nt = file[0x40..table_end].to_vec();
        file[0x50..0x50 + nt.len()].copy_from_slice(&nt);
        put32(&mut file, 0x3C, 0x50);
        put32(&mut file, 0x50 + 24 + 60, table_end as u32 + 16);
        let wide = for_x64(&file, Use::Program);
        assert_eq!(wide[0x3C], 0x40);
        assert_eq!(parse(&wide).unwrap().sections, parse_x86(&file).unwrap().sections);
    }

    #[test]
    fn the_header_picks_the_width() {
        let takes = |version, flags, how| matches!(for_x64(&anycpu(version, flags, false), how), Cow::Owned(_));
        for (version, flags, program, library) in [
            (V25, ILONLY, true, true),
            (V25, ILONLY | REQUIRED_32BIT, false, false),
            (V25, ILONLY | REQUIRED_32BIT | PREFERRED_32BIT, false, true),
            (V25, 0, false, false),
            (V25, REQUIRED_32BIT, false, false),
            ((2, 0), ILONLY, false, true),
        ] {
            assert_eq!(takes(version, flags, Use::Program), program, "program {version:?} {flags:#x}");
            assert_eq!(takes(version, flags, Use::Library), library, "library {version:?} {flags:#x}");
        }
        // Neither a native PE32 file nor an x64 one changes.
        let native =
            Builder { machine: MACHINE_I386, magic: 0x10B, pe32: true, image_base: 0x40_0000, ..Builder::default() };
        assert!(matches!(for_x64(&native.build(), Use::Library), Cow::Borrowed(_)));
        assert!(matches!(for_x64(&Builder::default().build(), Use::Library), Cow::Borrowed(_)));
        assert!(matches!(for_x64(b"MZ", Use::Library), Cow::Borrowed(_)));
    }

    #[test]
    fn only_an_il_only_image_loses_its_native_start() {
        for (flags, kept) in [(ILONLY, false), (ILONLY | REQUIRED_32BIT, false), (0, true)] {
            let file = anycpu(V25, flags, true);
            let mut image = parse_x86(&file).unwrap();
            drop_native_start(&file, &mut image);
            assert_eq!((image.entry_rva != 0, image.dirs.import.is_some()), (kept, kept), "{flags:#x}");
        }
    }
}
