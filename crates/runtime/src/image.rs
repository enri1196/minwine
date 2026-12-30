//! The contents of an image the loader puts in the guest (D1064): where
//! they come from, how the loader reads them before they are in place, and
//! how they get there.
//!
//! - minwine's own DLLs (the files of the `--system32` overlay, linked with
//!   every section page aligned in the file) are mapped copy-on-write from
//!   the file. The loader reads the few parts it needs of them (exports,
//!   imports) with `pread`, and only the pages it changes are copied.
//! - Every other image is read straight into its laid-out buffer, relocated
//!   and bound there, and copied into the guest ([`write_image`]).
//!
//! The guest sees the same memory either way. No byte of a file is ever
//! read by the host through a mapping, so a file cut short is an error
//! status, never a fault.

use std::borrow::Cow;
use std::io::ErrorKind;
use std::sync::Arc;

use loader::LoadError;
use nt_layer::sections::LoaderFile;
use nt_types::NtStatus;
use nt_types::layout::PAGE_SIZE;
use pe::{FileBytes, Image, ImageBytes, PeError};
use sys::mm::Backing;

use crate::RunError;
use crate::process::{image_page_protections, reserve_image, reserve_preferred, write_image};
use crate::vm::{Host, Vm, VmError};

/// An image file as the loader's environment gives it.
#[derive(Debug)]
pub enum ImageFile {
    /// Its bytes.
    Bytes(Vec<u8>),
    /// The open file.
    File(LoaderFile),
}

/// How much of a file is read for its headers. An image whose headers go on
/// past it is read whole.
const START: usize = 0x1000;

fn read(file: &LoaderFile, offset: usize, buf: &mut [u8]) -> Result<(), RunError> {
    file.backing.read_at(offset as u64, buf).map_err(|e| match e.kind() {
        // The file shrank since it was opened.
        ErrorKind::UnexpectedEof => LoadError::Pe(PeError::Malformed("the file ends early".into())).into(),
        _ => RunError::Status { what: format!("reading an image: {e}"), status: NtStatus::IN_PAGE_ERROR },
    })
}

/// An image file with its headers validated: [`Opened::contents`] gives what
/// is to be mapped.
#[derive(Debug)]
pub struct Opened {
    pub image: Image,
    file: ImageFile,
}

impl Opened {
    /// Validate the headers: [`pe::parse`], or [`pe::parse_x86`] for an
    /// image of a WoW64 process (D1126). An AnyCPU library is taken in its
    /// PE32+ form by a 64-bit process, and an IL-only one has no code to
    /// bind or run (D1621).
    pub fn new(file: ImageFile, wow64: bool) -> Result<Opened, RunError> {
        let bytes = match file {
            ImageFile::Bytes(b) => b,
            ImageFile::File(f) => {
                let len = f.len as usize;
                let mut start = [0u8; START];
                let start = &mut start[..len.min(START)];
                read(&f, 0, start)?;
                // A PE32 image is always read whole.
                // So is a managed one, for its COR20 header.
                if !wow64
                    && let Ok(image) = pe::parse_start(start, len)
                    && image.dirs.clr.is_none()
                {
                    return Ok(Opened { image, file: ImageFile::File(f) });
                }
                // Refused, or longer headers: the whole file tells.
                let mut bytes = vec![0u8; len];
                read(&f, 0, &mut bytes)?;
                bytes
            }
        };
        let bytes = match wow64 {
            true => bytes,
            false => match pe::managed::for_x64(&bytes, pe::managed::Use::Library) {
                Cow::Owned(wide) => wide,
                Cow::Borrowed(_) => bytes,
            },
        };
        let mut image = if wow64 { pe::parse_x86(&bytes) } else { pe::parse(&bytes) }.map_err(LoadError::Pe)?;
        pe::managed::drop_native_start(&bytes, &mut image);
        Ok(Opened { image, file: ImageFile::Bytes(bytes) })
    }

    /// The file's resource `id` of the type `kind`, `None` without one. A DLL
    /// of minwine's own that is mapped from its file has none that is asked
    /// for here, and is not read for it.
    pub fn resource(&self, kind: u32, id: u32) -> Option<Vec<u8>> {
        let of = |bytes: &[u8]| pe::resource_file::resource(bytes, kind, id).ok().flatten().map(<[u8]>::to_vec);
        let resources = self.image.dirs.resource?;
        let f = match &self.file {
            ImageFile::Bytes(b) => return of(b),
            ImageFile::File(f) if f.overlay => return None,
            ImageFile::File(f) => f,
        };
        // The headers and the section that holds the resources; the rest
        // stays zero, and untouched.
        let mut bytes = vec![0u8; f.len as usize];
        let headers = (self.image.size_of_headers as usize).min(bytes.len());
        read(f, 0, &mut bytes[..headers]).ok()?;
        let s = self
            .image
            .sections
            .iter()
            .find(|s| (s.rva..s.rva.saturating_add(s.virtual_size.max(s.raw_size))).contains(&resources.rva))?;
        let from = s.raw_offset as usize;
        let to = from.checked_add(s.raw_size as usize)?.min(bytes.len());
        read(f, from, bytes.get_mut(from..to)?).ok()?;
        of(&bytes)
    }

    /// The image and its contents before relocation. `map` allows mapping
    /// them from the file; without it they are laid out in a buffer.
    pub fn contents(self, map: bool) -> Result<(Image, Contents), RunError> {
        let Opened { image, file } = self;
        let contents = match file {
            ImageFile::Bytes(b) => Contents::Laid(pe::map(&b, &image)),
            ImageFile::File(f) if map && f.overlay && mappable(&image, f.len as usize) => {
                Contents::Mapped(Mapped::new(&image, f))
            }
            ImageFile::File(f) => Contents::Laid(lay_out(&image, &f)?),
        };
        Ok((image, contents))
    }
}

/// Can the image's parts be mapped from its file as they are: each a whole
/// number of pages, page aligned in both? An image with no code is left out:
/// whether the host lets the file be executed shows only when code is mapped.
fn mappable(image: &Image, file_len: usize) -> bool {
    let page = |v: usize| v.is_multiple_of(PAGE_SIZE as usize);
    !image.mapped_flat()
        && image.sections.iter().any(|s| s.prot.execute && s.raw_size != 0)
        && pe::layout(image, file_len).into_iter().all(|(dst, src, n)| page(dst) && page(src) && page(n))
}

/// [`pe::map`], reading each part of the file into its place.
fn lay_out(image: &Image, file: &LoaderFile) -> Result<Vec<u8>, RunError> {
    let mut out = vec![0u8; image.size_of_image as usize];
    for (dst, src, n) in pe::layout(image, file.len as usize) {
        read(file, src, &mut out[dst..dst + n])?;
    }
    Ok(out)
}

/// Reads a file at an offset, and says whether it could.
type Reader = Box<dyn Fn(usize, &mut [u8]) -> bool>;

/// An image to be mapped from its file.
#[derive(Debug)]
pub struct Mapped {
    file: LoaderFile,
    /// What the loader reads of it, with the changes it made.
    bytes: FileBytes<Reader>,
    /// Those changes, in order: offset in the image, bytes.
    patches: Vec<(u64, Vec<u8>)>,
}

impl Mapped {
    fn new(image: &Image, file: LoaderFile) -> Mapped {
        let backing: Arc<Backing> = file.backing.clone();
        let read: Reader = Box::new(move |at, buf| backing.read_at(at as u64, buf).is_ok());
        Mapped { bytes: FileBytes::new(image, file.len as usize, read), file, patches: Vec::new() }
    }

    /// The laid-out image with the changes made so far.
    fn lay_out(&self, image: &Image) -> Result<Vec<u8>, RunError> {
        let mut out = lay_out(image, &self.file)?;
        for (at, bytes) in &self.patches {
            out[*at as usize..*at as usize + bytes.len()].copy_from_slice(bytes);
        }
        Ok(out)
    }
}

/// An image's contents until they are in the guest.
#[derive(Debug)]
pub enum Contents {
    /// Laid out in a buffer.
    Laid(Vec<u8>),
    /// In the file it will be mapped from.
    Mapped(Mapped),
}

impl ImageBytes for Contents {
    fn size(&self) -> usize {
        match self {
            Contents::Laid(b) => b.len(),
            Contents::Mapped(m) => m.bytes.size(),
        }
    }
    fn at_rva(&self, rva: usize) -> &[u8] {
        match self {
            Contents::Laid(b) => b.at_rva(rva),
            Contents::Mapped(m) => m.bytes.at_rva(rva),
        }
    }
}

impl Contents {
    /// [`reserve_image`]: an image that must move is relocated in a buffer.
    pub fn reserve<H: Host>(&mut self, vm: &mut Vm<H>, image: &Image) -> Result<u64, RunError> {
        if let Contents::Mapped(m) = self {
            if let Some(base) = reserve_preferred(vm, image)? {
                return Ok(base);
            }
            *self = Contents::Laid(m.lay_out(image)?);
        }
        match self {
            Contents::Laid(b) => reserve_image(vm, image, b),
            Contents::Mapped(_) => unreachable!("laid out above"),
        }
    }

    /// Change `data.len()` bytes at `rva`, which the caller knows to be in
    /// the image.
    pub fn write(&mut self, rva: u32, data: &[u8]) {
        let at = rva as usize;
        match self {
            Contents::Laid(b) => b[at..at + data.len()].copy_from_slice(data),
            Contents::Mapped(m) => {
                assert!(m.bytes.write(at, data), "outside the image");
                match m.patches.last_mut() {
                    // The next IAT slot.
                    Some((from, bytes)) if *from + bytes.len() as u64 == rva as u64 => bytes.extend_from_slice(data),
                    _ => m.patches.push((rva as u64, data.to_vec())),
                }
            }
        }
    }

    /// Put the image in its reservation at `base` with its pages' final
    /// protections.
    pub fn place<H: Host>(self, vm: &mut Vm<H>, image: &Image, base: u64) -> Result<(), RunError> {
        let m = match self {
            Contents::Laid(b) => return write_image(vm, image, base, &b),
            Contents::Mapped(m) => m,
        };
        if !m.bytes.intact() {
            return Err(RunError::Status { what: "reading an image".into(), status: NtStatus::IN_PAGE_ERROR });
        }
        let pieces: Vec<(u64, u64, u64)> = pe::layout(image, m.file.len as usize)
            .into_iter()
            .map(|(dst, src, n)| (dst as u64, src as u64, n as u64))
            .collect();
        let source = H::source(m.file.backing.clone());
        match vm.map_image_file(base, &image_page_protections(image), &pieces, &m.patches, &source) {
            // The host does not map this file for execution (a `noexec`
            // mount): the bytes are copied, as for any other image.
            Err(VmError::AccessDenied { .. }) => write_image(vm, image, base, &m.lay_out(image)?),
            r => r.map_err(|err| RunError::Vm { what: "image", err }),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
