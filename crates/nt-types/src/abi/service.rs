//! advapi32's structures of the CryptoAPI, services and credentials that a
//! program gives (M11, D1308, D1309): `wincrypt.h`, `winsvc.h`,
//! `wincred.h`.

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
