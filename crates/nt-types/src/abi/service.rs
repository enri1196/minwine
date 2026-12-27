//! advapi32's structures of the CryptoAPI, services, credentials and event
//! tracing that a program gives (M11, D1308, D1309): `wincrypt.h`,
//! `winsvc.h`, `wincred.h`, `evntrace.h`.

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `HMAC_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HmacInfo {
        pub alg: u32 = 0 | 0x0,
        pub _pad: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub inner: crate::Ptr = 8 | 0x4,
        pub inner_len: u32 = 16 | 0x8,
        pub _pad2: [u8; crate::pick(4, 0)] = 20 | 0xC,
        pub outer: crate::Ptr = 24 | 0xC,
        pub outer_len: u32 = 32 | 0x10,
        pub _pad3: [u8; crate::pick(4, 0)] = 36 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `SERVICE_FAILURE_ACTIONSW` / `A`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ServiceFailureActions {
        pub reset_period: u32 = 0 | 0x0,
        pub _pad: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub reboot_message: crate::Ptr = 8 | 0x4,
        pub command: crate::Ptr = 16 | 0x8,
        pub count: u32 = 24 | 0xC,
        pub _pad2: [u8; crate::pick(4, 0)] = 28 | 0x10,
        /// `SC_ACTION *`: a type and a delay each.
        pub actions: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x3C, no_padding, plain)]
    /// `SERVICE_NOTIFY_2W` / `A`; version 1 ends before `triggered`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ServiceNotify {
        pub version: u32 = 0 | 0x0,
        pub _pad: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub callback: crate::Ptr = 8 | 0x4,
        pub context: crate::Ptr = 16 | 0x8,
        pub notification_status: u32 = 24 | 0xC,
        /// `SERVICE_STATUS_PROCESS`.
        pub service_status: [u32; 9] = 28 | 0x10,
        pub triggered: u32 = 64 | 0x34,
        pub _pad2: [u8; crate::pick(4, 0)] = 68 | 0x38,
        pub service_names: crate::Ptr = 72 | 0x38,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x2C, no_padding, plain)]
    /// `SERVICE_CONTROL_STATUS_REASON_PARAMSW` / `A`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ServiceControlStatusReasonParams {
        pub reason: u32 = 0 | 0x0,
        pub _pad: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub comment: crate::Ptr = 8 | 0x4,
        /// `SERVICE_STATUS_PROCESS`.
        pub service_status: [u32; 9] = 16 | 0x8,
        pub _pad2: [u8; crate::pick(4, 0)] = 52 | 0x2C,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x34, no_padding, plain)]
    /// `CREDENTIALW` / `A`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Credential {
        pub flags: u32 = 0 | 0x0,
        pub ty: u32 = 4 | 0x4,
        pub target_name: crate::Ptr = 8 | 0x8,
        pub comment: crate::Ptr = 16 | 0xC,
        /// `FILETIME`.
        pub last_written: [u32; 2] = 24 | 0x10,
        pub blob_size: u32 = 32 | 0x18,
        pub _pad: [u8; crate::pick(4, 0)] = 36 | 0x1C,
        pub blob: crate::Ptr = 40 | 0x1C,
        pub persist: u32 = 48 | 0x20,
        pub attribute_count: u32 = 52 | 0x24,
        pub attributes: crate::Ptr = 56 | 0x28,
        pub target_alias: crate::Ptr = 64 | 0x2C,
        pub user_name: crate::Ptr = 72 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `CREDENTIAL_ATTRIBUTEW` / `A`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CredentialAttribute {
        pub keyword: crate::Ptr = 0 | 0x0,
        pub flags: u32 = 8 | 0x4,
        pub value_size: u32 = 12 | 0x8,
        pub value: crate::Ptr = 16 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x28, no_padding, plain)]
    /// `CREDENTIAL_TARGET_INFORMATIONW` / `A`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CredentialTargetInformation {
        pub target_name: crate::Ptr = 0 | 0x0,
        pub netbios_server: crate::Ptr = 8 | 0x4,
        pub dns_server: crate::Ptr = 16 | 0x8,
        pub netbios_domain: crate::Ptr = 24 | 0xC,
        pub dns_domain: crate::Ptr = 32 | 0x10,
        pub dns_tree: crate::Ptr = 40 | 0x14,
        pub package: crate::Ptr = 48 | 0x18,
        pub flags: u32 = 56 | 0x1C,
        pub type_count: u32 = 60 | 0x20,
        pub types: crate::Ptr = 64 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 120, x86 = 0x78, no_padding, plain)]
    /// `EVENT_TRACE_PROPERTIES`, its `WNODE_HEADER` first (`evntrace.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EventTraceProperties {
        /// `Wnode.BufferSize`: of the structure and the names after it.
        pub size: u32 = 0 | 0x0,
        pub provider: u32 = 4 | 0x4,
        pub historical_context: u64 = 8 | 0x8,
        pub time_stamp: u64 = 16 | 0x10,
        pub guid: [u8; 16] = 24 | 0x18,
        pub client_context: u32 = 40 | 0x28,
        pub flags: u32 = 44 | 0x2C,
        /// `BufferSize`, `MinimumBuffers`, `MaximumBuffers` and
        /// `MaximumFileSize`.
        pub buffers: [u32; 4] = 48 | 0x30,
        pub log_file_mode: u32 = 64 | 0x40,
        /// `FlushTimer` to `RealTimeBuffersLost`.
        pub statistics: [u32; 9] = 68 | 0x44,
        pub logger_thread: crate::Ptr = 104 | 0x68,
        pub log_file_name: u32 = 112 | 0x6C,
        pub logger_name: u32 = 116 | 0x70,
        pub _pad: [u8; crate::pick(0, 4)] = 120 | 0x74,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// The start of `EVENT_TRACE_LOGFILEW` / `A`, up to its first event.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EventTraceLogfileStart {
        pub log_file_name: crate::Ptr = 0 | 0x0,
        pub logger_name: crate::Ptr = 8 | 0x4,
        pub current_time: u64 = 16 | 0x8,
        pub buffers_read: u32 = 24 | 0x10,
        /// `ProcessTraceMode`.
        pub mode: u32 = 28 | 0x14,
    }
}
