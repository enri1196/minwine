//! Windows ABI structures as `#[repr(C)]` types (D674 item 5, the plan's
//! §2.3): what a guest DLL builds on its own stack and passes by address,
//! in place of a copy of the struct in each DLL. Each layout is checked at
//! compile time against the offsets in [`crate::layout`], the phnt/SDK
//! values the rest of minwine reads guest memory with.
//!
//! Addresses are `u64`, as everywhere in the guest DLLs: these types
//! describe memory, they do not own or borrow it.

use core::mem::{offset_of, size_of};

use crate::layout::{ansi_string, io_status_block, object_attributes, unicode_string};

/// `UNICODE_STRING`: a counted UTF-16 string, its lengths in bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnicodeString {
    pub length: u16,
    pub maximum_length: u16,
    pub buffer: u64,
}

/// The most bytes a `UNICODE_STRING` built here counts: the even maximum
/// below `u16::MAX`, leaving room for a NUL.
const MAX_BYTES: usize = 0xFFFC;

impl UnicodeString {
    /// Over `units` UTF-16 units at `buffer`, with no NUL after them (both
    /// lengths the same).
    pub const fn counted(buffer: u64, units: usize) -> UnicodeString {
        let n = min_bytes(units);
        UnicodeString { length: n, maximum_length: n, buffer }
    }

    /// Over the NUL-terminated string of `units` units (the NUL not
    /// counted) at `buffer`: `MaximumLength` counts the NUL.
    pub const fn terminated(buffer: u64, units: usize) -> UnicodeString {
        let n = min_bytes(units);
        UnicodeString { length: n, maximum_length: n + 2, buffer }
    }
}

/// `2 * units` bytes, at most [`MAX_BYTES`].
const fn min_bytes(units: usize) -> u16 {
    let n = units.saturating_mul(2);
    (if n < MAX_BYTES { n } else { MAX_BYTES }) as u16
}

/// `ANSI_STRING` (`STRING`): `UNICODE_STRING`'s layout over bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnsiString {
    pub length: u16,
    pub maximum_length: u16,
    pub buffer: u64,
}

/// `OBJECT_ATTRIBUTES` (x64).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectAttributes {
    pub length: u32,
    pub root_directory: u64,
    pub object_name: u64,
    pub attributes: u32,
    pub security_descriptor: u64,
    pub security_quality_of_service: u64,
}

impl ObjectAttributes {
    /// The object named by the `UNICODE_STRING` at `object_name`, with
    /// `attributes` (`OBJ_*`): no root directory, no security.
    pub const fn new(object_name: u64, attributes: u32) -> ObjectAttributes {
        ObjectAttributes {
            length: size_of::<ObjectAttributes>() as u32,
            root_directory: 0,
            object_name,
            attributes,
            security_descriptor: 0,
            security_quality_of_service: 0,
        }
    }
}

/// `IO_STATUS_BLOCK`: the status (or pointer) word, then the information.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IoStatusBlock {
    pub status: u64,
    pub information: u64,
}

// The layouts, against the offsets the rest of minwine uses.
const _: () = {
    assert!(size_of::<UnicodeString>() == unicode_string::SIZE);
    assert!(offset_of!(UnicodeString, length) == unicode_string::LENGTH);
    assert!(offset_of!(UnicodeString, maximum_length) == unicode_string::MAXIMUM_LENGTH);
    assert!(offset_of!(UnicodeString, buffer) == unicode_string::BUFFER);

    assert!(size_of::<AnsiString>() == ansi_string::SIZE);
    assert!(offset_of!(AnsiString, length) == ansi_string::LENGTH);
    assert!(offset_of!(AnsiString, maximum_length) == ansi_string::MAXIMUM_LENGTH);
    assert!(offset_of!(AnsiString, buffer) == ansi_string::BUFFER);

    assert!(size_of::<ObjectAttributes>() == object_attributes::SIZE);
    assert!(offset_of!(ObjectAttributes, length) == object_attributes::LENGTH);
    assert!(offset_of!(ObjectAttributes, root_directory) == object_attributes::ROOT_DIRECTORY);
    assert!(offset_of!(ObjectAttributes, object_name) == object_attributes::OBJECT_NAME);
    assert!(offset_of!(ObjectAttributes, attributes) == object_attributes::ATTRIBUTES);
    assert!(offset_of!(ObjectAttributes, security_descriptor) == object_attributes::SECURITY_DESCRIPTOR);
    assert!(
        offset_of!(ObjectAttributes, security_quality_of_service) == object_attributes::SECURITY_QUALITY_OF_SERVICE
    );

    assert!(size_of::<IoStatusBlock>() == io_status_block::SIZE);
    assert!(offset_of!(IoStatusBlock, status) == io_status_block::STATUS);
    assert!(offset_of!(IoStatusBlock, information) == io_status_block::INFORMATION);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_string_lengths_count_bytes_and_cap() {
        assert_eq!(UnicodeString::counted(0x1000, 5), UnicodeString { length: 10, maximum_length: 10, buffer: 0x1000 });
        assert_eq!(
            UnicodeString::terminated(0x1000, 5),
            UnicodeString { length: 10, maximum_length: 12, buffer: 0x1000 }
        );
        assert_eq!(UnicodeString::counted(0, 0x10000).length, 0xFFFC);
        assert_eq!(UnicodeString::terminated(0, usize::MAX).maximum_length, 0xFFFE);
    }

    #[test]
    fn object_attributes_name_an_object_without_root_or_security() {
        let oa = ObjectAttributes::new(0x2000, 0x40);
        assert_eq!(oa.length, 48);
        assert_eq!((oa.root_directory, oa.object_name, oa.attributes), (0, 0x2000, 0x40));
        assert_eq!((oa.security_descriptor, oa.security_quality_of_service), (0, 0));
    }
}
