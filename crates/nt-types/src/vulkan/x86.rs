//! What a 32-bit Windows program's Vulkan data looks like next to x86-64's
//! (M11, D1160): the types of the generated tables and their lookups.
//!
//! The tables ([`LAYOUTS`], [`UNIONS`], [`PLANS`]) are written by `cargo xtask
//! vk-gen` (`xtask/src/vkgen/layouts.rs`) into `layouts.rs`. They hold only
//! what has two layouts: a structure that is not there, and is not in
//! [`UNCONVERTED`], is the same bytes in both. Every structure with an `sType`
//! has two, because of its `pNext`.
//!
//! In both layouts a 64-bit integer, a device address and a non-dispatchable
//! handle take 8 bytes on an 8-byte boundary. A pointer, a `size_t`, a Win32
//! handle and a dispatchable handle take 4 bytes on x86 and 8 on x86-64.

use super::layouts;
use super::{COMMANDS, Dispatch, Ret};

pub use layouts::{BY_STYPE, LAYOUTS, PLANS, UNCONVERTED, UNIONS};

/// A structure with two layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub name: &'static str,
    /// Its size for a 32-bit program, and on x86-64.
    pub size32: u32,
    pub size64: u32,
    /// Everything but padding, by offset. Embedded structures are part of
    /// their parent's list.
    pub fields: &'static [Field],
}

/// A part of a structure, or an argument of a command (then the offsets are
/// 8 times the parameter's number in both).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub at32: u16,
    pub at64: u16,
    pub kind: Kind,
}

impl Field {
    pub const fn new(at32: u16, at64: u16, kind: Kind) -> Field {
        Field { at32, at64, kind }
    }
}

/// How a field differs. Offsets inside a kind are from the same base as the
/// field's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// That many bytes, the same in both.
    Same(u16),
    /// A `size_t`.
    Size,
    /// A Win32 handle: a sign-extended 32-bit value.
    Handle,
    /// A dispatchable handle.
    Dispatchable(Dispatch),
    /// An array of `max` dispatchable handles of which a `u32` says how many
    /// count (`VkPhysicalDeviceGroupProperties`).
    Dispatchables { kind: Dispatch, max: u16, count32: u16, count64: u16 },
    /// A `uint64_t` that holds any object's handle, whose `VkObjectType` (or
    /// `VkDebugReportObjectTypeEXT`) is at `type_at` in the program's layout.
    Object { type_at: u16 },
    /// A pointer to something that is the same in both, or that nobody reads
    /// (`void`): the address passes.
    Address,
    /// A string the driver answers with, which may be NULL.
    Name,
    /// A pointer to something with two layouts.
    Pointer {
        to: To,
        len: Len,
        /// The driver writes through it.
        out: bool,
        /// The specification says in words when this is a valid pointer
        /// (`noautovalidity`): it may be anything where it is ignored.
        loose: bool,
    },
    /// `pNext`.
    Next,
    /// A `VkBaseOutStructure*`: a chain of any of the registry's structures,
    /// which the driver writes.
    Chain,
    /// The `VkDeferredOperationKHR` a command may be deferred on. The driver
    /// would read the converted data after the call, so it gets none.
    Deferred,
    /// [`UNIONS`]`[index]`, whose member the enumerant at the selector picks.
    Union { index: u16, selector32: u16, selector64: u16 },
    /// `VkDeviceOrHostAddress[Const]KHR`: a device address, or a pointer in a
    /// command that builds on the host ([`Side`]).
    HostAddress,
    /// Not converted: the call fails when the program set it.
    Refused,
}

/// What a [`Kind::Pointer`] points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// [`LAYOUTS`]`[index]`.
    Struct(u16),
    /// Pointers to [`LAYOUTS`]`[index]`.
    Structs(u16),
    /// Pointers to something that is the same in both.
    Address,
    Size,
    Handle,
    Dispatchable(Dispatch),
}

/// How many a [`Kind::Pointer`] points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Len {
    One,
    /// The 32-bit value at this offset of the program's layout.
    At(u16),
    /// The `u32` behind the pointer at this offset.
    Behind(u16),
    /// The `u32` at offset `field` of the structure behind the pointer at
    /// `pointer`.
    Within {
        pointer: u16,
        field: u16,
    },
}

/// A union whose members differ in layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Union {
    pub name: &'static str,
    pub size32: u32,
    pub size64: u32,
    pub variants: &'static [Variant],
}

/// The member of a union for some values of its selector; for every other one
/// when `when` is empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variant {
    pub when: &'static [u32],
    pub fields: &'static [Field],
}

/// How a command's arguments reach the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// As they are, but for the dispatchable handle the command starts with
    /// and a `pAllocator`, which is always NULL.
    Passes,
    /// Converted field by field.
    Converts(&'static [Field], Side),
    /// Not at all: [`UNCONVERTED`] says why.
    Unconverted,
}

/// Which member of [`Kind::HostAddress`] a command reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The device address, or the command has none.
    Device,
    /// The pointer.
    Host,
    /// As the `VkAccelerationStructureBuildTypeKHR` in this argument says.
    Asked(u8),
}

/// A command or structure that is not converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unconverted {
    pub name: &'static str,
    pub why: Why,
    /// The extensions that bring it; empty for core.
    pub extensions: &'static [&'static str],
}

/// Why something is not converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It belongs to another platform's extension, which no Windows program
    /// sees (D754 "Filtering").
    Platform,
    /// It points to `StdVideo` structures, which are in `video.xml`, a
    /// registry minwine does not pin.
    Video,
    /// It has a dispatchable handle that minwine does not map; the extension
    /// is hidden (D763).
    Unmapped,
    /// It gives the driver a function of the program's to call; the extension
    /// is hidden (D754 "Filtering").
    Callback,
    /// AMD's work graphs: arrays with a stride of the program's own whose
    /// elements hold host pointers, in a provisional extension.
    WorkGraph,
}

/// True when command `index` needs no conversion but that of the dispatchable
/// handle it starts with, and returns no pointer: a 32-bit caller's arguments,
/// each zero-extended to its slot, are a 64-bit caller's. A `pAllocator`
/// (`Command::allocator`) still has to be NULL for a call that does not go
/// through the engine.
pub const fn passes(index: u16) -> bool {
    let i = index as usize;
    i < PLANS.len() && matches!(PLANS[i], Plan::Passes) && !matches!(COMMANDS[i].ret, Ret::Ptr)
}

/// The layout of the structure whose `sType` is `stype`.
pub fn by_stype(stype: u32) -> Option<&'static Layout> {
    let at = BY_STYPE.binary_search_by_key(&stype, |e| e.0).ok()?;
    Some(&LAYOUTS[usize::from(BY_STYPE[at].1)])
}

/// The layout of the structure named `name`.
pub fn by_name(name: &str) -> Option<&'static Layout> {
    LAYOUTS.iter().find(|l| l.name == name)
}
