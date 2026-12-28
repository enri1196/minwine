//! Functions imported from our kernelbase.dll, user32.dll and riched20.dll,
//! through the import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetModuleHandleW(name: Ptr) -> Ptr as wide;
    fn GetProcAddress(module: Ptr, name: Ptr) -> Ptr as wide;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn RegisterClassExW(class: Ptr) -> u16;
    fn UnregisterClassW(name: Ptr, instance: Ptr) -> u32;
    fn LoadCursorW(instance: Ptr, name: Ptr) -> SPtr as wide_s;
}

// What the entry `re_RichEditANSIWndProc` jumps to.
guest_common::imports! { "minwine_riched20", raw_riched20;
    fn RichEditANSIWndProc(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> SPtr as wide_s;
}
