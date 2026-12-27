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
    fn AdjustWindowRectEx(rect: Ptr, style: u32, menu: u32, extended: u32) -> u32;
    fn DialogBoxIndirectParamW(module: Ptr, template: Ptr, owner: SPtr, procedure: Ptr, param: SPtr) -> SPtr;
    fn DrawTextW(dc: SPtr, text: Ptr, n: i32, rect: Ptr, format: u32) -> i32;
    fn EndDialog(dialog: SPtr, result: SPtr) -> u32;
    fn GetClientRect(window: SPtr, rect: Ptr) -> u32;
    fn GetDC(window: SPtr) -> SPtr;
    fn GetDlgItem(dialog: SPtr, id: i32) -> SPtr;
    fn GetDpiForSystem() -> u32;
    fn GetMenuItemCount(menu: SPtr) -> i32;
    fn GetMenuItemInfoW(menu: SPtr, item: u32, by_position: u32, info: Ptr) -> u32;
    fn GetTopWindow(parent: SPtr) -> SPtr;
    fn GetWindow(window: SPtr, which: u32) -> SPtr;
    fn GetWindowLongW(window: SPtr, index: i32) -> i32;
    fn GetWindowTextW(window: SPtr, text: Ptr, cch: i32) -> i32;
    fn IsChild(parent: SPtr, window: SPtr) -> u32;
    fn IsDlgButtonChecked(dialog: SPtr, id: i32) -> u32;
    fn LoadIconW(module: Ptr, name: Ptr) -> SPtr;
    fn MessageBoxW(owner: SPtr, text: Ptr, title: Ptr, style: u32) -> i32;
    fn ReleaseDC(window: SPtr, dc: SPtr) -> i32;
    fn SendMessageTimeoutA(window: SPtr, message: u32, w: Ptr, l: SPtr, flags: u32, ms: u32, result: Ptr) -> Ptr;
    fn SendMessageTimeoutW(window: SPtr, message: u32, w: Ptr, l: SPtr, flags: u32, ms: u32, result: Ptr) -> Ptr;
    fn SendMessageW(window: SPtr, message: u32, w: Ptr, l: Ptr) -> Ptr;
    fn SetWindowPos(window: SPtr, after: SPtr, x: i32, y: i32, w: i32, h: i32, flags: u32) -> u32;
    fn SetWindowTextW(window: SPtr, text: Ptr) -> u32;
    fn SystemParametersInfoW(action: u32, param: u32, data: Ptr, flags: u32) -> u32;
}
