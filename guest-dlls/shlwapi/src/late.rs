//! Functions of DLLs that shlwapi loads at the first call which needs them, as
//! Windows' delay-loaded imports do (M11, D1324): a console program that only wants a
//! path split gets no user32.

guest_common::late! { "combase.dll";
    fn CoTaskMemAlloc(size: Ptr) -> Ptr;
    fn CoTaskMemFree(p: Ptr) -> ();
}

guest_common::late! { "gdi32.dll";
    fn GetTextExtentPoint32W(
        dc: (crate::handle::HDc), text: (crate::ptr::GuestPtr<u16>), n: i32,
        size: (crate::ptr::GuestPtr<nt_types::abi::Size>),
    ) -> u32;
    fn SelectObject(dc: (crate::handle::HDc), object: (crate::handle::HGdiObj)) -> (crate::handle::HGdiObj);
}

guest_common::late! { "shcore.dll";
    fn IStream_Read(
        stream: (crate::ptr::GuestPtr<guest_common::com::IStream>), to: (crate::ptr::GuestPtr<u8>), count: u32,
    ) -> u32;
    fn IStream_Write(
        stream: (crate::ptr::GuestPtr<guest_common::com::IStream>), from: (crate::ptr::GuestPtr<u8>), count: u32,
    ) -> u32;
    fn SHDeleteEmptyKeyA(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u8>)) -> (crate::handle::Win32);
    fn SHDeleteEmptyKeyW(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>)) -> (crate::handle::Win32);
}

guest_common::late! { "user32.dll";
    fn AdjustWindowRectEx(
        rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), style: u32, menu: u32, extended: u32,
    ) -> u32;
    fn DialogBoxIndirectParamW(
        module: (crate::handle::HModule), template: (crate::ptr::GuestPtr<u16>), owner: (guest_common::hwnd::Hwnd),
        procedure: (crate::ptr::FnPtr<crate::ui::DialogProc>), param: (crate::ptr::GuestPtr<crate::ui::Asked>),
    ) -> (guest_common::message::LResult);
    fn DrawTextW(
        dc: (crate::handle::HDc), text: (crate::ptr::GuestPtr<u16>), n: i32,
        rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), format: u32,
    ) -> i32;
    fn EndDialog(dialog: (guest_common::hwnd::Hwnd), result: (guest_common::message::LResult)) -> u32;
    fn GetClientRect(window: (guest_common::hwnd::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn GetDC(window: (guest_common::hwnd::Hwnd)) -> (crate::handle::HDc);
    fn GetDlgItem(dialog: (guest_common::hwnd::Hwnd), id: i32) -> (guest_common::hwnd::Hwnd);
    fn GetDpiForSystem() -> u32;
    fn GetMenuItemCount(menu: (crate::handle::HMenu)) -> i32;
    fn GetMenuItemInfoW(
        menu: (crate::handle::HMenu), item: u32, by_position: u32,
        info: (crate::ptr::GuestPtr<nt_types::abi::MenuItemInfoW>),
    ) -> u32;
    fn GetTopWindow(parent: (guest_common::hwnd::Hwnd)) -> (guest_common::hwnd::Hwnd);
    fn GetWindow(window: (guest_common::hwnd::Hwnd), which: u32) -> (guest_common::hwnd::Hwnd);
    fn GetWindowLongW(window: (guest_common::hwnd::Hwnd), index: i32) -> i32;
    fn GetWindowTextW(window: (guest_common::hwnd::Hwnd), text: (crate::ptr::GuestPtr<u16>), cch: i32) -> i32;
    fn IsChild(parent: (guest_common::hwnd::Hwnd), window: (guest_common::hwnd::Hwnd)) -> u32;
    fn IsDlgButtonChecked(dialog: (guest_common::hwnd::Hwnd), id: i32) -> u32;
    fn LoadIconW(module: (crate::handle::HModule), name: (crate::ui::IconId)) -> (crate::handle::HIcon);
    fn MessageBoxW(
        owner: (guest_common::hwnd::Hwnd), text: (crate::ptr::GuestPtr<u16>), title: (crate::ptr::GuestPtr<u16>),
        style: u32,
    ) -> i32;
    fn ReleaseDC(window: (guest_common::hwnd::Hwnd), dc: (crate::handle::HDc)) -> i32;
    fn SendMessageTimeoutA(
        window: (guest_common::hwnd::Hwnd), message: u32, w: (guest_common::message::WParam),
        l: (guest_common::message::LParam), flags: u32, ms: u32, result: (crate::ptr::GuestPtr<usize>),
    ) -> (guest_common::message::LResult);
    fn SendMessageTimeoutW(
        window: (guest_common::hwnd::Hwnd), message: u32, w: (guest_common::message::WParam),
        l: (guest_common::message::LParam), flags: u32, ms: u32, result: (crate::ptr::GuestPtr<usize>),
    ) -> (guest_common::message::LResult);
    fn SendMessageW(
        window: (guest_common::hwnd::Hwnd), message: u32, w: (guest_common::message::WParam),
        l: (guest_common::message::LParam),
    ) -> (guest_common::message::LResult);
    fn SetWindowPos(
        window: (guest_common::hwnd::Hwnd), after: (guest_common::hwnd::Hwnd), x: i32, y: i32, w: i32, h: i32,
        flags: u32,
    ) -> u32;
    fn SetWindowTextW(window: (guest_common::hwnd::Hwnd), text: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn SystemParametersInfoW(
        action: u32, param: u32, data: (crate::ptr::GuestPtr<nt_types::abi::Rect>), flags: u32,
    ) -> u32;
}
