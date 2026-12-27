//! The handles that oleaut32 takes, hands out and passes on (D1489).

pub use guest_common::handle::{FileHandle, HKey, HModule, Handle};

guest_common::handle_types! {
    /// An `HGLOBAL`: moveable global memory.
    HGlobal;
    /// An `HRSRC`: where a resource of a module is.
    HRsrc;
    /// The `HGLOBAL` that `LoadResource` gives: a resource's data.
    HResData;
    /// An `HPALETTE`.
    HPalette;
    /// An `HICON`.
    HIcon;
    /// An `HCURSOR`.
    HCursor;
    /// What `CopyImage` copies: a bitmap, an icon or a cursor, as its second
    /// argument says.
    HImage;
}
