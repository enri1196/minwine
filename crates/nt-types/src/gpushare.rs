//! `MinwineGpuShare(Operation, Block)` (D1661): gdi32's D3DKMT calls on the
//! shared GPU objects of the handle table (D938): resources, the
//! synchronization objects (a D3D fence's semaphore) and keyed mutexes.
//!
//! `Block` is [`SLOTS`] 64-bit values of one layout in both widths: the
//! arguments in, the results out. An object is named by an NT handle of the
//! process ([`by::HANDLE`]) or by its global number ([`by::GLOBAL`]), what
//! D3DKMT calls a global share handle.

pub const SLOTS: usize = 8;

/// The most bytes of a description, the "private runtime data" a resource's
/// creator leaves for its openers (minwine's limit: DXVK and vkd3d-proton write at
/// most 0x108).
pub const MAX_INFO: usize = 4096;

/// How an operation names an object.
pub mod by {
    pub const HANDLE: u64 = 0;
    pub const GLOBAL: u64 = 1;
}

/// What an object must be.
pub mod kind {
    pub const RESOURCE: u64 = 0;
    pub const SYNC: u64 = 1;
    pub const KEYED_MUTEX: u64 = 2;
}

pub mod op {
    /// `[by, value, kind]` -> `[handle, mutex, sync]`: a new handle to the
    /// object, and to the keyed mutex and the synchronization object that were shared
    /// with a resource (0 for none).
    pub const OPEN: u32 = 0;
    /// `[by, value, buffer, length]` -> `[size]`: a resource's description. NULL
    /// asks for the size alone; a length below it is
    /// `STATUS_BUFFER_TOO_SMALL`, with the size.
    pub const INFO: u32 = 1;
    /// `[handle, data, length]`: a resource's description from now on.
    pub const SET_INFO: u32 = 2;
    /// `[objects, count, root, name, name bytes, attributes, access]` ->
    /// `[handle]`: a handle to one object, or to a resource with its keyed
    /// mutex and synchronization object. `objects` is the address of `count`
    /// 64-bit handles; the next four are `OBJECT_ATTRIBUTES`' members.
    pub const SHARE: u32 = 3;
    /// `[handle, kind]`: close a handle to an object of that kind.
    pub const CLOSE: u32 = 4;
    /// `[key]` -> `[handle, global]`: a keyed mutex released with `key`.
    pub const CREATE_KEYED_MUTEX: u32 = 5;
    /// `[handle, key, event]` -> `[fence value]`: the keyed mutex is the
    /// caller's, or `STATUS_PENDING` while it is held or was released with
    /// another key. `event` (0 for none) is then set at its next release.
    pub const ACQUIRE: u32 = 6;
    /// `[handle, key, fence value]`: the keyed mutex is released with `key`.
    pub const RELEASE: u32 = 7;
}
