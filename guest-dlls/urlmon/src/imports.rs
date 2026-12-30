//! Functions imported from our ntdll.dll, kernelbase.dll and wininet.dll, through
//! the import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CloseHandle(handle: (crate::Handle)) -> u32;
    fn CreateFileW(
        name: (crate::GuestPtr<u16>), access: u32, share: u32, security: (crate::GuestPtr<u8>), disposition: u32,
        flags: u32, template: (crate::Handle),
    ) -> crate::FileHandle;
    fn DeleteFileW(name: (crate::GuestPtr<u16>)) -> u32;
    fn MultiByteToWideChar(
        page: u32, flags: u32, from: (crate::GuestPtr<u8>), len: i32, to: (crate::GuestPtr<u16>), room: i32,
    ) -> i32;
    fn WriteFile(
        file: (crate::FileHandle), from: (crate::GuestPtr<u8>), len: u32, written: (crate::GuestPtr<u32>),
        overlapped: (crate::GuestPtr<u8>),
    ) -> u32;
}

guest_common::imports! { "minwine_wininet", raw_wininet;
    fn HttpOpenRequestW(
        connect: (crate::HInternet), verb: (crate::GuestPtr<u16>), object: (crate::GuestPtr<u16>),
        version: (crate::GuestPtr<u16>), referrer: (crate::GuestPtr<u16>), accept: (crate::GuestPtr<u8>), flags: u32,
        context: Ptr,
    ) -> crate::HInternet;
    fn HttpQueryInfoW(
        request: (crate::HInternet), what: u32, to: (crate::GuestPtr<u32>), len: (crate::GuestPtr<u32>),
        index: (crate::GuestPtr<u32>),
    ) -> u32;
    fn HttpSendRequestW(
        request: (crate::HInternet), headers: (crate::GuestPtr<u16>), headers_len: u32, body: (crate::GuestPtr<u8>),
        body_len: u32,
    ) -> u32;
    fn InternetCloseHandle(handle: (crate::HInternet)) -> u32;
    fn InternetConnectW(
        session: (crate::HInternet), server: (crate::GuestPtr<u16>), port: u32, user: (crate::GuestPtr<u16>),
        password: (crate::GuestPtr<u16>), service: u32, flags: u32, context: Ptr,
    ) -> crate::HInternet;
    fn InternetCrackUrlW(
        url: (crate::GuestPtr<u16>), len: u32, flags: u32, parts: (crate::GuestPtr<nt_types::abi::UrlComponents>),
    ) -> u32;
    fn InternetOpenW(
        agent: (crate::GuestPtr<u16>), access: u32, proxy: (crate::GuestPtr<u16>), bypass: (crate::GuestPtr<u16>),
        flags: u32,
    ) -> crate::HInternet;
    fn InternetReadFile(
        request: (crate::HInternet), to: (crate::GuestPtr<u8>), len: u32, count: (crate::GuestPtr<u32>),
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
