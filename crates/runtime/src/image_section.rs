//! The image parser of image sections (D445): the NT layer does not parse
//! PE (D90), so the runtime installs the loader's own PE code
//! (`pe::section_image`: `pe::parse_image_file`, `pe::layout`,
//! `pe::page_protections`) as the NT layer's [`ImageParser`].

use nt_layer::sections::{ImageLayout, ImageParser, ImageSection};
use nt_types::NtStatus;

/// The status Windows' memory manager gives for a file that is not an
/// image (D445; D281's rule for a file with no PE signature).
fn status(e: &pe::ImageFileError) -> NtStatus {
    match e {
        // "An attempt to map a file with a length of 0 fails with
        // ERROR_FILE_INVALID" (CreateFileMapping).
        pe::ImageFileError::Empty => NtStatus::MAPPED_FILE_SIZE_ZERO,
        pe::ImageFileError::NotPe => NtStatus::INVALID_IMAGE_NOT_MZ,
        pe::ImageFileError::Bad(_) => NtStatus::INVALID_IMAGE_FORMAT,
    }
}

/// Validate and lay out an image file for an image section.
pub fn parse(bytes: &[u8], no_execute: bool) -> Result<ImageLayout, NtStatus> {
    let s = pe::section_image(bytes, no_execute).map_err(|e| status(&e))?;
    Ok(ImageLayout {
        size: s.size,
        copies: s.layout,
        section: ImageSection {
            pages: s.pages,
            preferred_base: s.preferred_base,
            relocs_stripped: s.relocs_stripped,
            machine: s.machine,
            no_execute,
            info: s.info,
        },
    })
}

/// Install [`parse`] in the NT layer, once per process.
pub fn install() {
    nt_layer::sections::install_image_parser(parse as ImageParser);
}
