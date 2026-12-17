//! The byte codec of the ABI structs (D688 rules 6, 9 and 10): what the
//! host crates, which may not use `unsafe`, read and write guest memory and
//! byte buffers with, where the guest DLLs use guest-common's `Pod`.
//!
//! - [`Plain`]: a value with a fixed little-endian layout, written and read
//!   field by field at the offsets of its `#[repr(C)]` (or packed)
//!   definition. Safe: no bytes are reinterpreted.
//! - [`abi_struct!`](crate::abi_struct): declares a struct once, with its
//!   layout asserts and, when asked (`plain`), its [`Plain`] impl.
//! - [`plain_impl!`](crate::plain_impl): the [`Plain`] impl of a struct
//!   declared elsewhere.
//! - [`assert_layout!`](crate::assert_layout): size and offset asserts
//!   against the values the author writes as literals (rule 6), and
//!   optionally that the struct has no implicit padding (rule 10).

use core::mem::size_of;

use super::BuffPtr;

/// A value with a fixed little-endian byte layout of [`SIZE`](Self::SIZE)
/// bytes: an integer, a float, a [`BuffPtr`], an array of them, or a
/// `#[repr(C)]` struct of them (see [`plain_impl!`](crate::plain_impl)).
/// Any bytes of that length are a value.
pub trait Plain: Copy {
    /// The bytes the value occupies (`size_of::<Self>()` for every impl
    /// here).
    const SIZE: usize;

    /// Write the value's [`SIZE`](Self::SIZE) bytes at the start of `out`:
    /// each field little-endian at its offset, and zero in every byte no
    /// field covers (implicit padding). Panics if `out` is shorter.
    fn write_to(&self, out: &mut [u8]);

    /// The value in the first [`SIZE`](Self::SIZE) bytes of `bytes`;
    /// `None` if there are fewer. Padding bytes are ignored.
    fn read_from(bytes: &[u8]) -> Option<Self>;
}

macro_rules! plain_primitive {
    ($($t:ty),* $(,)?) => { $(
        impl Plain for $t {
            const SIZE: usize = size_of::<$t>();

            fn write_to(&self, out: &mut [u8]) {
                out[..Self::SIZE].copy_from_slice(&self.to_le_bytes());
            }

            fn read_from(bytes: &[u8]) -> Option<Self> {
                Some(<$t>::from_le_bytes(bytes.get(..Self::SIZE)?.try_into().ok()?))
            }
        }
    )* };
}

plain_primitive!(u8, u16, u32, u64, u128, i8, i16, i32, i64, i128, f32, f64);

impl<T: Plain, const N: usize> Plain for [T; N] {
    const SIZE: usize = N * T::SIZE;

    fn write_to(&self, out: &mut [u8]) {
        let out = &mut out[..Self::SIZE];
        for (i, v) in self.iter().enumerate() {
            v.write_to(&mut out[i * T::SIZE..]);
        }
    }

    fn read_from(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.get(..Self::SIZE)?;
        Some(core::array::from_fn(|i| T::read_from(&bytes[i * T::SIZE..]).expect("the length is checked above")))
    }
}

impl<T> Plain for BuffPtr<T> {
    const SIZE: usize = size_of::<crate::Ptr>();

    fn write_to(&self, out: &mut [u8]) {
        crate::narrow(self.addr()).write_to(out);
    }

    fn read_from(bytes: &[u8]) -> Option<Self> {
        crate::Ptr::read_from(bytes).map(|a| BuffPtr::new(crate::wide(a)))
    }
}

/// Byte equality of two strings in a constant (`x86_offset`, D1111).
pub const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The size of the field `field` returns, for
/// [`assert_layout!`](crate::assert_layout)'s padding check: the closure is
/// never called, it only names the field's type.
#[doc(hidden)]
pub const fn field_size<T, F>(_field: fn(T) -> F) -> usize {
    size_of::<F>()
}

/// `plain_impl!(Struct { field, ... })`: implements [`Plain`] for a
/// `#[repr(C)]` or packed struct of [`Plain`] fields declared elsewhere,
/// each field at its `offset_of!`. Every field must be listed (a missing
/// one fails to build); padding is written as zero.
#[macro_export]
macro_rules! plain_impl {
    ($s:ty { $($f:ident),+ $(,)? }) => {
        impl $crate::abi::Plain for $s {
            const SIZE: usize = ::core::mem::size_of::<$s>();

            fn write_to(&self, out: &mut [u8]) {
                let out = &mut out[..<Self as $crate::abi::Plain>::SIZE];
                out.fill(0);
                // `{ self.f }` copies the field out: no reference to a
                // field of a packed struct is formed.
                $( $crate::abi::Plain::write_to(&{ self.$f }, &mut out[::core::mem::offset_of!($s, $f)..]); )+
            }

            fn read_from(bytes: &[u8]) -> ::core::option::Option<Self> {
                let bytes = bytes.get(..<Self as $crate::abi::Plain>::SIZE)?;
                ::core::option::Option::Some(Self {
                    $( $f: $crate::abi::Plain::read_from(&bytes[::core::mem::offset_of!($s, $f)..])?, )+
                })
            }
        }
    };
}

/// `assert_layout!(Struct, size = N, { field: offset, ... })`: compile-time
/// asserts of the struct's size and of each listed field's offset, against
/// the literals the author writes from the SDK header or from today's
/// constants (D688 rule 6), so a wrong `repr` or pack fails the build.
///
/// `assert_layout!(Struct, size = N, no_padding, { ... })` also asserts that
/// the listed fields' sizes add up to `N`: list every field, and the
/// struct has no implicit padding (rule 10, for structs written whole into
/// memory a program reads).
///
/// ```
/// nt_types::abi_struct! {
///     #[layout(size = 6, no_padding)]
///     #[repr(C, packed)]
///     #[derive(Clone, Copy)]
///     struct Packed { a: u16 = 0, b: u32 = 2 }
/// }
/// ```
///
/// Without the pack, `b` moves to 4 and the size to 8, and the build fails:
///
/// ```compile_fail
/// nt_types::abi_struct! {
///     #[layout(size = 6)]
///     #[repr(C)]
///     #[derive(Clone, Copy)]
///     struct Unpacked { a: u16 = 0, b: u32 = 2 }
/// }
/// ```
///
/// A hole fails the padding check:
///
/// ```compile_fail
/// nt_types::abi_struct! {
///     #[layout(size = 8, no_padding)]
///     #[repr(C)]
///     #[derive(Clone, Copy)]
///     struct Holey { a: u16 = 0, b: u32 = 4 }
/// }
/// ```
#[macro_export]
macro_rules! assert_layout {
    // The x64 layout: checked in 64-bit builds. An i686 build checks only the
    // `x86:` form, which a structure gets when it is ported (D1109); until
    // then nt-types does not re-export it there.
    ($s:ty, size = $size:literal, { $($f:ident: $off:literal),+ $(,)? }) => {
        #[cfg(target_pointer_width = "64")]
        $crate::assert_layout!(@check $s, size = $size, { $($f: $off),+ });
    };
    ($s:ty, size = $size:literal, no_padding, { $($f:ident: $off:literal),+ $(,)? }) => {
        #[cfg(target_pointer_width = "64")]
        $crate::assert_layout!(@check $s, size = $size, no_padding, { $($f: $off),+ });
    };
    // The i686 layout (D1109), from clang's record layout of the same SDK
    // structure for i686.
    (x86: $s:ty, size = $size:literal, { $($f:ident: $off:literal),+ $(,)? }) => {
        #[cfg(target_pointer_width = "32")]
        $crate::assert_layout!(@check $s, size = $size, { $($f: $off),+ });
    };
    (x86: $s:ty, size = $size:literal, no_padding, { $($f:ident: $off:literal),+ $(,)? }) => {
        #[cfg(target_pointer_width = "32")]
        $crate::assert_layout!(@check $s, size = $size, no_padding, { $($f: $off),+ });
    };
    (@check $s:ty, size = $size:literal, { $($f:ident: $off:literal),+ }) => {
        const _: () = {
            assert!(::core::mem::size_of::<$s>() == $size, concat!("the size of ", stringify!($s)));
            $(
                assert!(
                    ::core::mem::offset_of!($s, $f) == $off,
                    concat!("the offset of ", stringify!($s), ".", stringify!($f)),
                );
            )+
        };
    };
    (@check $s:ty, size = $size:literal, no_padding, { $($f:ident: $off:literal),+ }) => {
        $crate::assert_layout!(@check $s, size = $size, { $($f: $off),+ });
        const _: () = assert!(
            0 $(+ $crate::abi::field_size(|s: $s| s.$f))+ == $size,
            concat!(stringify!($s), " has implicit padding, or a field is not listed"),
        );
    };
}

/// Declares a struct with a fixed layout once (D688 rule 5): the struct as
/// written and its layout asserts ([`assert_layout!`](crate::assert_layout))
/// against the size in `#[layout(size = N)]` and the offset after each
/// field, all literals written from the SDK header or, for a layout private
/// to minwine, from today's offsets. Options follow the size, in this order:
///
/// - `no_padding` adds the padding check (rule 10);
/// - `plain` also implements [`Plain`] ([`plain_impl!`](crate::plain_impl)),
///   for a struct host code reads or writes as bytes. Every field must then
///   be [`Plain`].
///
/// An SDK structure that host code encodes takes `plain`:
///
/// ```
/// use nt_types::abi::Plain;
///
/// nt_types::abi_struct! {
///     #[layout(size = 18, no_padding, plain)]
///     /// `WAVEFORMATEX` (`mmreg.h`, `#pragma pack(1)`).
///     #[repr(C, packed)]
///     #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
///     pub struct WaveFormatEx {
///         pub format_tag: u16 = 0,
///         pub channels: u16 = 2,
///         pub samples_per_sec: u32 = 4,
///         pub avg_bytes_per_sec: u32 = 8,
///         pub block_align: u16 = 12,
///         pub bits_per_sample: u16 = 14,
///         pub cb_size: u16 = 16,
///     }
/// }
///
/// assert_eq!(WaveFormatEx::SIZE, 18);
/// ```
///
/// A private guest block that no host code reads as bytes leaves it out,
/// so its fields may be atomics, pointers or anything else with a fixed
/// layout:
///
/// ```
/// use core::sync::atomic::AtomicU64;
///
/// nt_types::abi_struct! {
///     #[layout(size = 24, no_padding)]
///     /// A lock and the count it guards, reached by address only.
///     #[repr(C)]
///     pub struct Guarded {
///         pub owner: AtomicU64 = 0,
///         pub count: u32 = 8,
///         pub _pad: u32 = 12,
///         pub next: *mut Guarded = 16,
///     }
/// }
/// ```
#[macro_export]
macro_rules! abi_struct {
    // A structure ported to i686 (D1109): `#[layout(size = X64, x86 = X86,
    // options)]` and each field `= x64_offset | x86_offset`, the i686
    // values from clang's record layout of the same SDK structure. A
    // length that differs comes from `crate::pick(x64, x86)`.
    (
        #[layout(size = $size:literal, x86 = $size86:literal $(, $opt:ident)*)]
        $(#[$m:meta])*
        $vis:vis struct $s:ident {
            $( $(#[$fm:meta])* $fvis:vis $f:ident: $t:ty = $off:literal | $off86:literal ),+ $(,)?
        }
    ) => {
        $(#[$m])*
        $vis struct $s {
            $( $(#[$fm])* $fvis $f: $t, )+
        }

        $crate::abi_struct!(@impls $s, $size, { $($f: $off),+ }, $($opt)*);
        $crate::abi_struct!(@x86 $s, $size86, { $($f: $off86),+ }, $($opt)*);

        impl $s {
            /// The size of the i686 layout (D1109), for 64-bit host code that
            /// writes the 32-bit structure of a WoW64 process (D1111).
            pub const X86_SIZE: usize = $size86;

            /// The offset of field `name` in the i686 layout (D1109, D1111).
            /// Used in a constant, a name that is not a field fails to
            /// compile.
            pub const fn x86_offset(name: &str) -> usize {
                $( if $crate::abi::plain::str_eq(name, stringify!($f)) { return $off86; } )+
                panic!("not a field of the structure")
            }
        }
    };
    (
        #[layout(size = $size:literal $(, $opt:ident)*)]
        $(#[$m:meta])*
        $vis:vis struct $s:ident {
            $( $(#[$fm:meta])* $fvis:vis $f:ident: $t:ty = $off:literal ),+ $(,)?
        }
    ) => {
        $(#[$m])*
        $vis struct $s {
            $( $(#[$fm])* $fvis $f: $t, )+
        }

        $crate::abi_struct!(@impls $s, $size, { $($f: $off),+ }, $($opt)*);
    };
    (@impls $s:ident, $size:literal, { $($f:ident: $off:literal),+ }, ) => {
        $crate::assert_layout!($s, size = $size, { $($f: $off),+ });
    };
    (@impls $s:ident, $size:literal, { $($f:ident: $off:literal),+ }, no_padding) => {
        $crate::assert_layout!($s, size = $size, no_padding, { $($f: $off),+ });
    };
    (@impls $s:ident, $size:literal, { $($f:ident: $off:literal),+ }, plain) => {
        $crate::plain_impl!($s { $($f),+ });
        $crate::assert_layout!($s, size = $size, { $($f: $off),+ });
    };
    (@impls $s:ident, $size:literal, { $($f:ident: $off:literal),+ }, no_padding plain) => {
        $crate::plain_impl!($s { $($f),+ });
        $crate::assert_layout!($s, size = $size, no_padding, { $($f: $off),+ });
    };
    (@x86 $s:ident, $size:literal, { $($f:ident: $off:literal),+ }, $(plain)?) => {
        $crate::assert_layout!(x86: $s, size = $size, { $($f: $off),+ });
    };
    (@x86 $s:ident, $size:literal, { $($f:ident: $off:literal),+ }, no_padding $(plain)?) => {
        $crate::assert_layout!(x86: $s, size = $size, no_padding, { $($f: $off),+ });
    };
    (@impls $s:ident, $size:literal, $fields:tt, $($opt:ident)*) => {
        ::core::compile_error!(concat!(
            "abi_struct! ", stringify!($s), ": the options are `no_padding` and `plain`, in that order; got `",
            stringify!($($opt),*), "`",
        ));
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::abi_struct! {
        #[layout(size = 18, no_padding, plain)]
        /// `WAVEFORMATEX`'s shape (`mmreg.h`, pack 1): `cbSize` at 16.
        #[repr(C, packed)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        struct WaveFormatEx {
            format_tag: u16 = 0,
            channels: u16 = 2,
            samples_per_sec: u32 = 4,
            avg_bytes_per_sec: u32 = 8,
            block_align: u16 = 12,
            bits_per_sample: u16 = 14,
            cb_size: u16 = 16,
        }
    }

    crate::abi_struct! {
        #[layout(size = 16, plain)]
        /// A 4-byte hole after `a`.
        #[repr(C)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        struct Holey {
            a: u32 = 0,
            b: u64 = 8,
        }
    }

    const PCM: WaveFormatEx = WaveFormatEx {
        format_tag: 1,
        channels: 2,
        samples_per_sec: 48_000,
        avg_bytes_per_sec: 192_000,
        block_align: 4,
        bits_per_sample: 16,
        cb_size: 0x1234,
    };

    #[test]
    fn primitives_are_little_endian_and_short_input_is_none() {
        let mut b = [0u8; 8];
        0x1122_3344u32.write_to(&mut b);
        assert_eq!(b, [0x44, 0x33, 0x22, 0x11, 0, 0, 0, 0]);
        assert_eq!(u32::read_from(&b), Some(0x1122_3344));
        assert_eq!(u64::read_from(&b[..7]), None);
        (-1.5f32).write_to(&mut b);
        assert_eq!(f32::read_from(&b), Some(-1.5));
    }

    #[test]
    fn arrays_and_buffer_pointers_round_trip() {
        let a = [0x0102u16, 0x0304, 0x0506];
        let mut b = [0u8; 6];
        a.write_to(&mut b);
        assert_eq!(b, [2, 1, 4, 3, 6, 5]);
        assert_eq!(<[u16; 3]>::read_from(&b), Some(a));
        assert_eq!(<[u16; 3]>::read_from(&b[..5]), None);
        let p = BuffPtr::<u16>::new(0x1122_3344_5566_7788);
        let mut b = [0u8; 8];
        p.write_to(&mut b);
        assert_eq!(BuffPtr::<u16>::read_from(&b), Some(p));
    }

    #[test]
    fn a_packed_struct_keeps_its_sdk_offsets() {
        assert_eq!(WaveFormatEx::SIZE, 18);
        let mut b = [0xAAu8; 20];
        PCM.write_to(&mut b);
        assert_eq!(&b[16..18], &[0x34, 0x12], "cbSize at 16");
        assert_eq!(
            &b[4..8],
            &48_000u32.to_le_bytes(),
            "nSamplesPerSec at 4, unaligned for a u32 field's natural place"
        );
        assert_eq!(&b[18..], &[0xAA, 0xAA], "nothing written past SIZE");
        assert_eq!(WaveFormatEx::read_from(&b), Some(PCM));
        assert_eq!(WaveFormatEx::read_from(&b[..17]), None);
    }

    #[test]
    fn implicit_padding_is_written_as_zero_and_ignored_on_read() {
        let mut b = [0xAAu8; 16];
        Holey { a: 0x1122_3344, b: 0x0102_0304_0506_0708 }.write_to(&mut b);
        assert_eq!(b, [0x44, 0x33, 0x22, 0x11, 0, 0, 0, 0, 8, 7, 6, 5, 4, 3, 2, 1]);
        b[4..8].fill(0xEE);
        assert_eq!(Holey::read_from(&b), Some(Holey { a: 0x1122_3344, b: 0x0102_0304_0506_0708 }));
    }

    #[test]
    fn the_existing_abi_structs_encode_at_their_layout_offsets() {
        use crate::abi::{IoStatusBlock, UnicodeString};
        let mut b = [0xAAu8; 16];
        UnicodeString::terminated(BuffPtr::new(0x1000), 3).write_to(&mut b);
        assert_eq!(b, [6, 0, 8, 0, 0, 0, 0, 0, 0, 0x10, 0, 0, 0, 0, 0, 0]);
        let iosb = IoStatusBlock { status: 0xC000_0005, information: 7 };
        iosb.write_to(&mut b);
        assert_eq!(b, [5, 0, 0, 0xC0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(IoStatusBlock::read_from(&b), Some(iosb));
    }
}
