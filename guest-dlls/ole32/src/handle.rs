//! The handles that ole32 takes, hands out and owns (D1482).

guest_common::handle_types! {
    /// An `HGLOBAL`: moveable global memory.
    HGlobal;
}
