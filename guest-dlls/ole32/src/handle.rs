//! The handles that ole32 takes, hands out and owns (D1482, D1483).

guest_common::handle_types! {
    /// An `HGLOBAL`: moveable global memory.
    HGlobal;
    /// An `HKEY`: an open key of the registry, or one of the predefined ones.
    HKey;
}
