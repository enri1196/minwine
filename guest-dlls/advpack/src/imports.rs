//! Functions imported from our ntdll.dll, kernelbase.dll and setupapi.dll, through
//! the import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CheckTokenMembership(token: (crate::Handle), sid: (crate::GuestPtr<u8>), is: (crate::GuestPtr<u32>)) -> u32;
    fn CloseHandle(handle: (crate::Handle)) -> u32;
    fn CreateProcessW(
        image: (crate::GuestPtr<u16>), command: (crate::GuestPtr<u16>), process: (crate::GuestPtr<u8>),
        thread: (crate::GuestPtr<u8>), inherit: u32, flags: u32, environment: (crate::GuestPtr<u8>),
        folder: (crate::GuestPtr<u16>), startup: (crate::GuestPtr<nt_types::abi::StartupInfoW>),
        made: (crate::GuestPtr<nt_types::abi::ProcessInformation>),
    ) -> u32;
    fn DeleteFileW(name: (crate::GuestPtr<u16>)) -> u32;
    fn FindClose(find: (crate::Handle)) -> u32;
    fn FindFirstFileW(
        name: (crate::GuestPtr<u16>), to: (crate::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> crate::Handle;
    fn FindNextFileW(find: (crate::Handle), to: (crate::GuestPtr<nt_types::abi::Win32FindDataW>)) -> u32;
    fn GetExitCodeProcess(process: (crate::Handle), code: (crate::GuestPtr<u32>)) -> u32;
    fn GetFileAttributesW(name: (crate::GuestPtr<u16>)) -> u32;
    fn MultiByteToWideChar(
        page: u32, flags: u32, from: (crate::GuestPtr<u8>), len: i32, to: (crate::GuestPtr<u16>), room: i32,
    ) -> i32;
    fn RemoveDirectoryW(name: (crate::GuestPtr<u16>)) -> u32;
    fn SetFileAttributesW(name: (crate::GuestPtr<u16>), attributes: u32) -> u32;
    fn WaitForSingleObject(handle: (crate::Handle), ms: u32) -> u32;
}

guest_common::imports! { "minwine_setupapi", raw_setupapi;
    fn SetupCloseInfFile(inf: (crate::HInf)) -> ();
    fn SetupDefaultQueueCallbackW(context: Ptr, what: u32, one: Ptr, two: Ptr) -> u32;
    fn SetupFindFirstLineW(
        inf: (crate::HInf), section: (crate::GuestPtr<u16>), key: (crate::GuestPtr<u16>),
        to: (crate::GuestPtr<nt_types::abi::InfContext>),
    ) -> u32;
    fn SetupInstallFromInfSectionW(
        owner: (guest_common::hwnd::Hwnd), inf: (crate::HInf), section: (crate::GuestPtr<u16>), parts: u32,
        relative: (crate::Handle), root: (crate::GuestPtr<u16>), style: u32,
        callback: (crate::FnPtr<crate::Callback>), context: Ptr, devices: Ptr, device: Ptr,
    ) -> u32;
    fn SetupOpenInfFileW(
        name: (crate::GuestPtr<u16>), class: (crate::GuestPtr<u16>), style: u32, line: (crate::GuestPtr<u32>),
    ) -> crate::HInf;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
