//! The logic behind ntdll's `Rtl*` functions, without guest memory.
//!
//! Guest DLLs are `no_std` with `test = false`, so what can be tested on
//! the host lives here (CLAUDE.md, "Known pitfalls"). This crate is
//! `no_std`, has no allocator and no `unsafe`; ntdll wraps each function
//! with the guest-pointer access of its `ptr` module.
//!
//! - [`case`] for `RtlUpcaseUnicodeChar`, `RtlDowncaseUnicodeChar` and
//!   `RtlUpperChar`;
//! - [`cp1252`], the ANSI code page (D48), and [`cp437`], the OEM one;
//! - [`console`] for `RtlConsoleMultiByteToUnicodeN` (D664);
//! - [`utf8`] for `RtlUTF8ToUnicodeN` and `RtlUnicodeToUTF8N`;
//! - [`number`] for `RtlCharToInteger` and the `RtlIntegerToChar` family;
//! - [`error`] for `RtlNtStatusToDosError`;
//! - [`hash`] for `RtlHashUnicodeString`;
//! - [`heap`], the `RtlAllocateHeap` family over an abstract memory;
//! - [`path`], DOS path types, device names, full and NT paths (M4);
//! - [`wildcard`], `RtlIsNameInExpression` and its DOS wildcards (M4);
//! - [`env`], environment blocks (M4);
//! - [`time`], calendar fields of `LARGE_INTEGER` times (M4);
//! - [`version`], `RtlVerifyVersionInfo` and `VerSetConditionMask` (M4);
//! - [`unwind`], x64 unwind data, function tables and `RtlVirtualUnwind`
//!   (M7);
//! - [`except`], exception dispatch, `RtlUnwindEx` and
//!   `__C_specific_handler` (M7);
//! - [`message`], the text rules of `RtlFormatMessage` (D183);
//! - [`uilang`], UI-language names, lists and their resolution (D667);
//! - [`delayload`], delay-load descriptors and their binding (D667 item 4);
//! - [`sid`], SIDs and the process token's enabled groups (D738 item 12);
//! - [`sddl`], security descriptor strings (D793);
//! - [`secdesc`], `BuildSecurityDescriptorW`'s merge (D794),
//!   `SetEntriesInAclW` and ACE inheritance (D844);
//! - [`account`], the names of the well-known accounts (D844);
//! - [`privilege`], privilege names and their LUIDs (D798);
//! - [`stackwalk`], the guest call stack of a fatal end, for minwine's
//!   diagnostic (D843);
//! - [`atom`], the naming rules of atom tables (D862);
//! - [`acl`], absolute security descriptors and ACLs edited in place
//!   (D880);
//! - [`volume`], the volume GUID paths of the C: and Z: drives (D882);
//! - [`rawsys`], the numbers of raw `syscall` instructions (D953);
//! - [`md5`], `MD5Init`, `MD5Update` and `MD5Final` over an `MD5_CTX`
//!   (D971);
//! - [`procparams`], the blocks of `RtlCreateProcessParametersEx` and
//!   their normal and offset forms (D986);
//! - [`normalize`], the Unicode normalization forms, and [`idn`], domain
//!   names in IDNA2003 (D1116);
//! - [`message_table`], the messages of an `RT_MESSAGETABLE` resource
//!   (D1115).
//! - P03 (D1275), over the program's own structures through [`mem`]:
//!   [`bitmap`], [`crc`], [`md4`] and [`sha1`]; the trees
//!   [`splay`] and [`balanced`], with [`generic_table`], [`avl_table`] and
//!   [`prefix`] on them; [`hash_table`], [`atom_table`], [`handle_table`],
//!   [`rw_resource`] and [`zone`]; and [`compress`].
//! - P04 (D1277): [`codepage`], code page tables; [`localename`]; 8.3 and
//!   computer names in [`shortname`]; [`strbuf`], growing strings;
//!   [`regquery`], the registry helpers.
//! - P08 (D1281): [`aclinfo`], what an ACL says to advapi32;
//!   [`condition`], the text and bytes of a conditional entry; [`textuni`],
//!   `IsTextUnicode`.
//! - P07 (D1305): [`computername`]; [`exetype`], what kind of program a file
//!   is; [`wer`], what an error report may be given.
//! - [`random`], `RtlUniform` and `RtlRandomEx` (D1400).

#![no_std]

pub mod access;
pub mod account;
pub mod acl;
pub mod aclinfo;
pub mod apiset;
mod apiset_table;
pub mod atom;
pub mod atom_table;
pub mod avl_table;
pub mod backup;
pub mod balanced;
pub mod bitmap;
pub mod boundary;
pub mod bytechar;
pub mod case;
pub mod claims;
pub mod codepage;
pub mod comm;
pub mod compress;
pub mod computername;
pub mod condition;
pub mod console;
pub mod cp1252;
pub mod cp437;
pub mod crc;
pub mod credential;
pub mod debug;
pub mod delayload;
pub mod descriptor;
pub mod env;
pub mod error;
pub mod eventlog;
// x64 unwinding and function tables; x86 has its own (D1131).
#[cfg(not(target_arch = "x86"))]
pub mod except;
pub mod exetype;
pub mod fiber;
pub mod generic_table;
pub mod handle_table;
pub mod hash;
pub mod hash_table;
pub mod heap;
pub mod idn;
pub mod image_sum;
pub mod localename;
pub mod lsa;
pub mod md4;
pub mod md5;
pub mod mem;
pub mod message;
pub mod message_table;
pub mod mui;
pub mod normalize;
pub mod number;
pub mod object_security;
pub mod path;
pub mod pathtext;
pub mod prefix;
pub mod privilege;
pub mod procparams;
pub mod profile;
pub mod protection;
pub mod random;
pub mod rawsys;
pub mod regquery;
pub mod reloc;
pub mod rw_resource;
#[rustfmt::skip]
mod script_data;
pub mod scm;
pub mod scripts;
pub mod sddl;
pub mod secdesc;
pub mod secerror;
pub mod sha1;
pub mod shortname;
pub mod sid;
pub mod sidstr;
pub mod splay;
// x64 unwinding and function tables; x86 has its own (D1131).
#[cfg(not(target_arch = "x86"))]
pub mod stackwalk;
pub mod strbuf;
pub mod szdd;
pub mod textuni;
pub mod time;
pub mod tone;
pub mod uilang;
#[rustfmt::skip]
mod unicode_data;
// x64 unwinding and function tables; x86 has its own (D1131).
#[cfg(not(target_arch = "x86"))]
pub mod unwind;
pub mod utf8;
pub mod version;
pub mod volume;
pub mod wer;
pub mod wildcard;
pub mod zone;

/// Compare two strings of `T`, after `fold`: the difference of the first
/// differing pair, or of the lengths, as `RtlCompareUnicodeString` and
/// `RtlCompareString` return it.
pub fn compare<T: Copy + Into<i32>>(
    a: impl IntoIterator<Item = T>,
    b: impl IntoIterator<Item = T>,
    fold: impl Fn(T) -> T,
) -> i32 {
    let (mut a, mut b) = (a.into_iter(), b.into_iter());
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) => {
                let d = fold(x).into() - fold(y).into();
                if d != 0 {
                    return d;
                }
            }
            (Some(_), None) => return 1 + a.count() as i32,
            (None, Some(_)) => return -1 - b.count() as i32,
            (None, None) => return 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_is_the_first_difference_or_the_length_difference() {
        let (abc, abd, ab) = ([97u16, 98, 99], [97u16, 98, 100], [97u16, 98]);
        assert_eq!(compare(abc, abd, |c| c), -1);
        assert_eq!(compare(abc, ab, |c| c), 1);
        assert_eq!(compare(ab, abc, |c| c), -1);
        assert_eq!(compare([65u16, 66, 67], abc, case::upcase), 0);
        assert_eq!(compare([65u16, 66, 67], abc, |c| c), -32);
        assert_eq!(compare(*b"b", *b"A", case::upper_char), 1);
        assert_eq!(compare(*b"\xE9", *b"\xC9", case::upper_char), 0x20, "ASCII-only case folding");
    }
}
