//! `MinwineDosDevices` (D1304): the DOS device names programs define and the
//! mounted folders of the prefix's volumes, for kernelbase's
//! `DefineDosDevice`, `QueryDosDevice` and volume functions.

/// `(Operation, Name: PUNICODE_STRING, Target: PUNICODE_STRING, Buffer,
/// Length, ReturnLength)`. Lengths are in bytes; a list is strings each with
/// a NUL, and one more NUL.
pub mod op {
    /// Make `Target`, an NT path, the newest mapping of `Name`.
    pub const DEFINE: u32 = 0;
    /// Remove the newest mapping of `Name` that starts with `Target`; with
    /// no `Target`, the newest.
    pub const REMOVE: u32 = 1;
    /// Remove the newest mapping of `Name` that is `Target`.
    pub const REMOVE_EXACT: u32 = 2;
    /// The mappings of `Name`, the newest first, as a list.
    pub const QUERY: u32 = 3;
    /// The names there are definitions of, as a list.
    pub const NAMES: u32 = 4;
    /// The mounted folders: a list of pairs, the folder (`C:\mnt\`) and the
    /// letter of the drive mounted there (`Z`).
    pub const MOUNTS: u32 = 5;
}

/// The longest `Name`, in UTF-16 units (inferred: a file name's length).
pub const MAX_NAME: usize = 255;
/// The most units the mappings of one name take together, NULs included.
pub const MAX_MAPPINGS: usize = 0x7FFF;
/// The longest volume label NTFS takes, in units (Learn, `SetVolumeLabel`).
pub const MAX_LABEL: usize = 32;
