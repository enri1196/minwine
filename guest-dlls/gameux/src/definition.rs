//! A game's definition: resource `__GDF_XML` of type `DATA` in the default
//! language of its program or of a DLL beside it. The rating in it has no
//! reader here.

use guest_common::ptr::start_of;

use crate::imports as k;
use crate::text::w;
use crate::{GuestPtr, HModule, Handle};

static DATA: [u16; 5] = w("DATA");
static GDF_XML: [u16; 10] = w("__GDF_XML");

/// A file mapped for its resources, until it is dropped.
struct ResourceFile(HModule);

impl ResourceFile {
    fn open(path: GuestPtr<u16>) -> Option<ResourceFile> {
        /// `LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE`.
        const AS_DATA: u32 = 0x22;
        let module = HModule::from_wide(k::LoadLibraryExW(path, Handle::NULL, AS_DATA));
        (!module.is_null()).then_some(ResourceFile(module))
    }
}

impl Drop for ResourceFile {
    fn drop(&mut self) {
        k::FreeLibrary(self.0);
    }
}

/// Does the file at `path` hold one?
pub fn is_in(path: GuestPtr<u16>) -> bool {
    ResourceFile::open(path).is_some_and(|f| k::FindResourceExW(f.0, start_of(&DATA), start_of(&GDF_XML), 0) != 0)
}
