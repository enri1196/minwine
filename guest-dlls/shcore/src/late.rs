//! Functions of DLLs that shcore loads at the first call which needs them, as
//! Windows' delay-loaded imports do (M11, D1324).

guest_common::late! { "combase.dll";
    fn CoInitializeEx(reserved: Ptr, how: u32) -> u32;
    fn CoTaskMemAlloc(size: Ptr) -> Ptr;
    fn CoTaskMemFree(p: Ptr) -> ();
    fn CoUninitialize() -> ();
    fn CoWaitForMultipleHandles(flags: u32, ms: u32, count: u32, handles: Ptr, index: Ptr) -> u32;
}

guest_common::late! { "ole32.dll";
    fn OleInitialize(reserved: Ptr) -> u32;
    fn OleUninitialize() -> ();
}

guest_common::late! { "user32.dll";
    fn ActivateKeyboardLayout(layout: SPtr, flags: u32) -> SPtr;
    fn DispatchMessageW(message: Ptr) -> Ptr;
    fn GetKeyboardLayout(thread: u32) -> SPtr;
    fn MsgWaitForMultipleObjectsEx(count: u32, handles: Ptr, ms: u32, wake: u32, flags: u32) -> u32;
    fn PeekMessageW(message: Ptr, window: SPtr, first: u32, last: u32, remove: u32) -> u32;
    fn PostThreadMessageW(thread: u32, message: u32, w: Ptr, l: Ptr) -> u32;
    fn TranslateMessage(message: Ptr) -> u32;
}
