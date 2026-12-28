//! Functions of DLLs that shcore loads at the first call which needs them, as
//! Windows' delay-loaded imports do (M11, D1324).

guest_common::late! { "combase.dll";
    fn CoInitializeEx(reserved: (crate::ptr::GuestPtr<u8>), how: u32) -> u32;
    fn CoTaskMemAlloc(size: Ptr) -> Ptr;
    fn CoTaskMemFree(p: Ptr) -> ();
    fn CoUninitialize() -> ();
    fn CoWaitForMultipleHandles(
        flags: u32, ms: u32, count: u32, handles: (crate::ptr::GuestPtr<crate::handle::Handle>),
        index: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
}

guest_common::late! { "ole32.dll";
    fn OleInitialize(reserved: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn OleUninitialize() -> ();
}

guest_common::late! { "user32.dll";
    fn ActivateKeyboardLayout(layout: (crate::handle::Hkl), flags: u32) -> (crate::handle::Hkl);
    fn DispatchMessageW(message: (crate::ptr::GuestPtr<nt_types::abi::Msg>)) -> (guest_common::message::LResult);
    fn GetKeyboardLayout(thread: u32) -> (crate::handle::Hkl);
    fn MsgWaitForMultipleObjectsEx(
        count: u32, handles: (crate::ptr::GuestPtr<crate::handle::Handle>), ms: u32, wake: u32, flags: u32,
    ) -> u32;
    fn PeekMessageW(
        message: (crate::ptr::GuestPtr<nt_types::abi::Msg>), window: (guest_common::hwnd::Hwnd), first: u32, last: u32,
        remove: u32,
    ) -> u32;
    fn PostThreadMessageW(
        thread: u32, message: u32, w: (guest_common::message::WParam), l: (guest_common::message::LParam),
    ) -> u32;
    fn TranslateMessage(message: (crate::ptr::GuestPtr<nt_types::abi::Msg>)) -> u32;
}
