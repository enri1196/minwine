//! Functions of DLLs that shlwapi loads at the first call which needs them,
//! as Windows' delay-loaded imports do (M11, D1324): a console program that
//! only wants a path split gets no user32.

guest_common::late! { "combase.dll";
    fn CoTaskMemAlloc(size: Ptr) -> Ptr;
    fn CoTaskMemFree(p: Ptr) -> ();
}

guest_common::late! { "gdi32.dll";
    fn GetTextExtentPoint32W(dc: SPtr, text: Ptr, n: i32, size: Ptr) -> u32;
    fn SelectObject(dc: SPtr, object: SPtr) -> SPtr;
}

guest_common::late! { "shcore.dll";
    fn IStream_Read(stream: Ptr, to: Ptr, count: u32) -> u32;
    fn IStream_Write(stream: Ptr, from: Ptr, count: u32) -> u32;
    fn SHDeleteEmptyKeyA(key: SPtr, name: Ptr) -> u32;
    fn SHDeleteEmptyKeyW(key: SPtr, name: Ptr) -> u32;
}

guest_common::late! { "user32.dll";
    fn GetClientRect(window: SPtr, rect: Ptr) -> u32;
    fn GetDC(window: SPtr) -> SPtr;
    fn GetDlgItem(dialog: SPtr, id: i32) -> SPtr;
    fn ReleaseDC(window: SPtr, dc: SPtr) -> i32;
    fn SendMessageW(window: SPtr, message: u32, w: Ptr, l: Ptr) -> Ptr;
    fn SetWindowTextW(window: SPtr, text: Ptr) -> u32;
}
