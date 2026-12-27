//! `HINTERNET` and the program's context value, each as a type of its own
//! (D1352).

guest_common::handle_types! {
    /// An `HINTERNET`: the address of an [`Inet`](crate::object::Inet), which
    /// says whether it is a session, a connection or a request.
    HInternet;
    /// `dwContext`: the program's own value for a handle, which it can ask
    /// for again.
    Context;
}
