//! Functions imported from our ntdll.dll, kernelbase.dll, combase.dll and user32.dll, through the import libraries
//! guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtQueryKey(
        key: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<crate::KeyName>), len: u32,
        result: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn NtAllocateVirtualMemory(process: SPtr, base: Ptr, zero_bits: Ptr, size: Ptr, kind: u32, protect: u32) -> u32;
    fn NtFreeVirtualMemory(process: SPtr, base: Ptr, size: Ptr, kind: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn RegOpenKeyExW(
        key: (crate::handle::Handle), sub: (crate::ptr::GuestPtr<u16>), options: u32, sam: u32,
        out: (crate::ptr::GuestPtr<crate::handle::Handle>),
    ) -> u32;
    fn RegCreateKeyExW(
        key: (crate::handle::Handle), sub: (crate::ptr::GuestPtr<u16>), reserved: u32,
        class: (crate::ptr::GuestPtr<u16>), options: u32, sam: u32, sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        out: (crate::ptr::GuestPtr<crate::handle::Handle>), disposition: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn CreateWellKnownSid(
        ty: u32, domain: (crate::ptr::GuestPtr<crate::Sid>), sid: (crate::ptr::GuestPtr<crate::Sid>),
        size: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn CheckTokenMembership(
        token: (crate::handle::Handle), sid: (crate::ptr::GuestPtr<crate::Sid>), member: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegOpenCurrentUser(sam: u32, out: (crate::ptr::GuestPtr<crate::handle::Handle>)) -> u32;
    fn RegCloseKey(key: (crate::handle::Handle)) -> u32;
    fn RegGetValueW(
        key: (crate::handle::Handle), sub: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), flags: u32,
        ty: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), size: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegSetValueExW(
        key: (crate::handle::Handle), name: (crate::ptr::GuestPtr<u16>), reserved: u32, ty: u32,
        data: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> u32;
    fn ExpandEnvironmentStringsW(src: (crate::ptr::GuestPtr<u16>), dst: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetEnvironmentVariableW(name: (crate::ptr::GuestPtr<u16>), buf: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetFileAttributesW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn SetFileAttributesW(name: (crate::ptr::GuestPtr<u16>), attributes: u32) -> u32;
    fn RemoveDirectoryW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn MoveFileExW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), flags: u32) -> u32;
    fn CopyFileW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), fail_if_exists: u32) -> u32;
    fn CreateDirectoryW(
        name: (crate::ptr::GuestPtr<u16>), sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
    ) -> u32;
    fn GetWindowsDirectoryW(buf: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn FindFirstFileW(
        name: (crate::ptr::GuestPtr<u16>), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> crate::handle::Handle;
    fn FindFirstFileA(
        name: (crate::ptr::GuestPtr<u8>), data: (crate::ptr::GuestPtr<crate::link::FindDataA>),
    ) -> crate::handle::Handle;
    fn FindNextFileW(
        search: (crate::handle::Handle), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> u32;
    fn FindClose(search: (crate::handle::Handle)) -> u32;
    fn GetFileAttributesExW(
        name: (crate::ptr::GuestPtr<u16>), level: u32,
        info: (crate::ptr::GuestPtr<nt_types::abi::Win32FileAttributeData>),
    ) -> u32;
    fn GetFullPathNameW(
        name: (crate::ptr::GuestPtr<u16>), len: u32, buf: (crate::ptr::GuestPtr<u16>),
        file_part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), disposition: u32, flags: u32,
        template: (crate::handle::Handle),
    ) -> crate::handle::Handle;
    fn WriteFile(
        file: (crate::handle::Handle), buf: (crate::ptr::GuestPtr<u8>), len: u32, done: (crate::ptr::GuestPtr<u32>),
        overlapped: Ptr,
    ) -> u32;
    fn ReadFile(
        file: (crate::handle::Handle), buf: (crate::ptr::GuestPtr<u8>), len: u32, done: (crate::ptr::GuestPtr<u32>),
        overlapped: Ptr,
    ) -> u32;
    fn CloseHandle(handle: (crate::handle::Handle)) -> u32;
    fn DeleteFileW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetDriveTypeW(root: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetCurrentDirectoryW(size: u32, buf: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn SearchPathW(
        path: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), ext: (crate::ptr::GuestPtr<u16>),
        size: u32, buf: (crate::ptr::GuestPtr<u16>), file_part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn CreateProcessW(
        app: (crate::ptr::GuestPtr<u16>), line: (crate::ptr::GuestPtr<u16>),
        process: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        thread: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), inherit: u32, flags: u32,
        env: (crate::ptr::GuestPtr<u16>), dir: (crate::ptr::GuestPtr<u16>),
        si: (crate::ptr::GuestPtr<nt_types::abi::StartupInfoExW>),
        pi: (crate::ptr::GuestPtr<nt_types::abi::ProcessInformation>),
    ) -> u32;
    fn InitializeProcThreadAttributeList(
        list: (crate::ptr::GuestPtr<crate::execute::AttributeList>), count: u32, flags: u32,
        size: (crate::ptr::GuestPtr<nt_types::Ptr>),
    ) -> u32;
    // `attribute` and `size` are numbers.
    fn UpdateProcThreadAttribute(
        list: (crate::ptr::GuestPtr<crate::execute::AttributeList>), flags: u32, attribute: Ptr,
        value: (crate::ptr::GuestPtr<u32>), size: Ptr, previous: (crate::ptr::GuestPtr<u32>),
        ret: (crate::ptr::GuestPtr<nt_types::Ptr>),
    ) -> u32;
    fn GetVolumeInformationW(
        root: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), name_size: u32,
        serial: (crate::ptr::GuestPtr<u32>), max_comp: (crate::ptr::GuestPtr<u32>), flags: (crate::ptr::GuestPtr<u32>),
        fs: (crate::ptr::GuestPtr<u16>), fs_size: u32,
    ) -> u32;
    fn GetACP() -> u32;
    fn LoadLibraryExW(name: (crate::ptr::GuestPtr<u16>), file: (crate::handle::Handle), flags: u32) -> crate::handle::HModule;
    fn GetProcAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> Ptr as wide;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
    fn WideCharToMultiByte(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), len: i32, dst: (crate::ptr::GuestPtr<u8>), cap: i32,
        default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), len: i32, dst: (crate::ptr::GuestPtr<u16>), cap: i32,
    ) -> i32;
    fn GlobalLock(mem: (crate::handle::HDrop)) -> crate::ptr::GuestPtr<nt_types::abi::DropFiles>;
    fn GlobalUnlock(mem: (crate::handle::HDrop)) -> u32;
    fn GlobalSize(mem: (crate::handle::HDrop)) -> Ptr as wide;
    fn GlobalFree(mem: Ptr) -> Ptr as wide;
    fn LocalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn LocalFree(mem: Ptr) -> Ptr as wide;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: Ptr) -> Ptr as wide;
    fn CoTaskMemFree(p: Ptr) -> ();
    fn PropVariantCopy(
        dst: (crate::ptr::GuestPtr<nt_types::abi::PropVariant>), src: (crate::ptr::GuestPtr<nt_types::abi::PropVariant>),
    ) -> u32;
    fn PropVariantClear(v: (crate::ptr::GuestPtr<nt_types::abi::PropVariant>)) -> u32;
    fn CoGetMalloc(context: u32, out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<crate::com::IMalloc>>)) -> u32;
    fn CoGetApartmentType(ty: (crate::ptr::GuestPtr<u32>), qualifier: (crate::ptr::GuestPtr<u32>)) -> u32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn IsWindow(hwnd: (crate::handle::Hwnd)) -> u32;
    fn MessageBoxW(
        owner: (crate::handle::Hwnd), text: (crate::ptr::GuestPtr<u16>), caption: (crate::ptr::GuestPtr<u16>), kind: u32,
    ) -> i32;
    fn PrivateExtractIconsW(
        file: (crate::ptr::GuestPtr<u16>), index: i32, cx: i32, cy: i32,
        icons: (crate::ptr::GuestPtr<crate::handle::HIcon>), ids: (crate::ptr::GuestPtr<u32>), count: u32, flags: u32,
    ) -> u32;
}

// The `LongPtr` forms are exports of the 64-bit user32 only; the 32-bit one's
// `Long` forms move a pointer (D1127).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32) -> SPtr as wide_s;
    fn SetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32, value: u64) -> SPtr as wide_s;
}

#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32) -> u32;
    fn SetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32, value: u32) -> u32;
}

#[cfg(target_arch = "x86")]
pub fn GetWindowLongPtrW(hwnd: crate::handle::Hwnd, index: i32) -> u64 {
    u64::from(GetWindowLongW(hwnd, index))
}

#[cfg(target_arch = "x86")]
pub fn SetWindowLongPtrW(hwnd: crate::handle::Hwnd, index: i32, value: u64) -> u64 {
    u64::from(SetWindowLongW(hwnd, index, value as u32))
}

// shell32.dll's owners for the blocks it hands out or takes back (D682
// item 1): ID lists, items and strings in COM task memory, the HDROP
// (GlobalFree), and a LocalAlloc scratch.
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
guest_common::local_mem!(LocalAlloc, LocalFree);
guest_common::global_mem!(free: GlobalFree);
// SHAddToRecentDocs' scratch: the path in the code page and the link's
// bytes, written as Rust slices before they reach the file (D748).
guest_common::virtual_memory!(NtAllocateVirtualMemory, NtFreeVirtualMemory);
