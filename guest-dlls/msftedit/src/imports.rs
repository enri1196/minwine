//! Functions imported from our kernelbase.dll, user32.dll and riched20.dll,
//! through the import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetModuleHandleW(name: (crate::GuestPtr<u16>)) -> crate::HModule;
    fn GetProcAddress(module: (crate::HModule), name: (crate::GuestPtr<u8>)) -> crate::FnPtr<crate::WindowProc>;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn RegisterClassExW(class: (crate::GuestPtr<crate::WndClassExW>)) -> u16;
    fn UnregisterClassW(name: (crate::GuestPtr<u16>), instance: (crate::HModule)) -> u32;
    fn LoadCursorW(instance: (crate::HModule), name: (crate::GuestPtr<u16>)) -> crate::HCursor;
}

// What the entry `re_RichEditANSIWndProc` jumps to.
guest_common::imports! { "minwine_riched20", raw_riched20;
    fn RichEditANSIWndProc(
        window: (crate::Hwnd), message: u32, wparam: (crate::WParam), lparam: (crate::LParam),
    ) -> crate::LResult;
}
