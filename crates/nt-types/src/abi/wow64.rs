//! The x86 forms of the small structs the host writes for, or reads from,
//! a WoW64 (i386) process's 32-bit code (D1130). The host is x64, where
//! [`super::UnicodeString`] and [`super::IoStatusBlock`] have their 64-bit
//! layouts, so the 32-bit ones are separate structs with `u32` pointers.
//! Offsets are the SDK's for x86 (`winternl.h`, `ntdef.h`).

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `UNICODE_STRING` in 32-bit code: written by loader
    /// `process::x86::process_parameters` for each string of the 32-bit
    /// process parameters.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UnicodeString32 {
        pub length: u16 = 0,
        pub maximum_length: u16 = 2,
        pub buffer: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `CLIENT_ID` in 32-bit code: written by loader `process::x86::teb`
    /// at the TEB32's `ClientId`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ClientId32 {
        pub unique_process: u32 = 0,
        pub unique_thread: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `IO_STATUS_BLOCK` in 32-bit code: written by nt-abi `wow64::finish`
    /// from the x64 block the handler filled in.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IoStatusBlock32 {
        pub status: u32 = 0,
        pub information: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 112, no_padding, plain)]
    /// `FLOATING_SAVE_AREA` (`winnt.h`, x86): the x87 state in an x86
    /// `CONTEXT` ([`Context32`]), FNSAVE's 108 bytes and `Cr0NpxState`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FloatingSaveArea {
        pub control_word: u32 = 0,
        pub status_word: u32 = 4,
        pub tag_word: u32 = 8,
        pub error_offset: u32 = 12,
        pub error_selector: u32 = 16,
        pub data_offset: u32 = 20,
        pub data_selector: u32 = 24,
        pub register_area: [[u8; 10]; 8] = 28,
        pub cr0_npx_state: u32 = 108,
    }
}

crate::abi_struct! {
    #[layout(size = 0x2CC, no_padding, plain)]
    /// `CONTEXT` (`winnt.h`, x86): a 32-bit thread's registers. Written by
    /// the host for a fault in 32-bit code (sys `signals`, D1131) and by the
    /// 32-bit ntdll's `RtlCaptureContext`; read by its `NtContinue`.
    /// `ExtendedRegisters` is the FXSAVE image.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Context32 {
        pub context_flags: u32 = 0,
        pub dr0: u32 = 0x04,
        pub dr1: u32 = 0x08,
        pub dr2: u32 = 0x0C,
        pub dr3: u32 = 0x10,
        pub dr6: u32 = 0x14,
        pub dr7: u32 = 0x18,
        pub float_save: FloatingSaveArea = 0x1C,
        pub seg_gs: u32 = 0x8C,
        pub seg_fs: u32 = 0x90,
        pub seg_es: u32 = 0x94,
        pub seg_ds: u32 = 0x98,
        pub edi: u32 = 0x9C,
        pub esi: u32 = 0xA0,
        pub ebx: u32 = 0xA4,
        pub edx: u32 = 0xA8,
        pub ecx: u32 = 0xAC,
        pub eax: u32 = 0xB0,
        pub ebp: u32 = 0xB4,
        pub eip: u32 = 0xB8,
        pub seg_cs: u32 = 0xBC,
        pub eflags: u32 = 0xC0,
        pub esp: u32 = 0xC4,
        pub seg_ss: u32 = 0xC8,
        pub extended_registers: [[u8; 32]; 16] = 0xCC,
    }
}

impl Context32 {
    /// `CONTEXT_i386`.
    pub const I386: u32 = 0x0001_0000;
    /// `CONTEXT_CONTROL`: EBP, EIP, CS, EFLAGS, ESP, SS.
    pub const CONTROL: u32 = Self::I386 | 1;
    /// `CONTEXT_INTEGER`: EDI, ESI, EBX, EDX, ECX, EAX.
    pub const INTEGER: u32 = Self::I386 | 2;
    /// `CONTEXT_SEGMENTS`: GS, FS, ES, DS.
    pub const SEGMENTS: u32 = Self::I386 | 4;
    /// `CONTEXT_FLOATING_POINT`: `FloatSave`.
    pub const FLOATING_POINT: u32 = Self::I386 | 8;
    /// `CONTEXT_DEBUG_REGISTERS`.
    pub const DEBUG_REGISTERS: u32 = Self::I386 | 0x10;
    /// `CONTEXT_EXTENDED_REGISTERS`: the FXSAVE image.
    pub const EXTENDED_REGISTERS: u32 = Self::I386 | 0x20;
    /// `CONTEXT_FULL`.
    pub const FULL: u32 = Self::CONTROL | Self::INTEGER | Self::SEGMENTS;
    /// `CONTEXT_ALL`.
    pub const ALL: u32 = Self::FULL | Self::FLOATING_POINT | Self::DEBUG_REGISTERS | Self::EXTENDED_REGISTERS;
    /// The 32-bit user code selector (D1125).
    pub const USER_CS: u32 = 0x23;
    /// The user data and stack selector, shared with 64-bit code.
    pub const USER_DS: u32 = 0x2B;
    /// The x86 `CONTEXT`'s FS: the TEB32's selector as Windows numbers it;
    /// minwine's FS is the thread's LDT selector (D1125), which code reads
    /// only through FS-relative loads.
    pub const USER_FS: u32 = 0x53;
}

crate::abi_struct! {
    #[layout(size = 0x50, no_padding, plain)]
    /// `EXCEPTION_RECORD` (`winnt.h`) in 32-bit code: written by the host
    /// for a fault in 32-bit code (sys `signals`, D1131).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExceptionRecord32 {
        pub exception_code: u32 = 0,
        pub exception_flags: u32 = 4,
        pub exception_record: u32 = 8,
        pub exception_address: u32 = 12,
        pub number_parameters: u32 = 16,
        pub exception_information: [u32; 15] = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `OBJECT_ATTRIBUTES` in 32-bit code: read by nt-abi `wow64` and
    /// widened to [`super::ObjectAttributes`] for the 64-bit decoder (D1132).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectAttributes32 {
        pub length: u32 = 0,
        /// `HANDLE RootDirectory`: sign-extended when widened.
        pub root_directory: u32 = 4,
        pub object_name: u32 = 8,
        pub attributes: u32 = 12,
        pub security_descriptor: u32 = 16,
        pub security_quality_of_service: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `SECTION_BASIC_INFORMATION` in 32-bit code: narrowed by nt-abi
    /// `wow64` from [`super::SectionBasicInformation`] (D1132).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SectionBasicInformation32 {
        pub base_address: u32 = 0,
        pub allocation_attributes: u32 = 4,
        /// `LARGE_INTEGER MaximumSize`.
        pub maximum_size: i64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `FILE_IO_COMPLETION_INFORMATION` (and `OVERLAPPED_ENTRY`) in 32-bit
    /// code: narrowed by nt-abi `wow64` from
    /// [`super::FileIoCompletionInformation`] (D1132).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileIoCompletionInformation32 {
        pub key_context: u32 = 0,
        pub apc_context: u32 = 4,
        pub io_status_block: IoStatusBlock32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `KEY_VALUE_ENTRY` in 32-bit code: widened by nt-abi `wow64` to
    /// [`super::KeyValueEntry`], whose outputs it brings back (D1143).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyValueEntry32 {
        pub value_name: u32 = 0,
        pub data_length: u32 = 4,
        pub data_offset: u32 = 8,
        pub type_: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// What an x86 function that sets EBP up keeps at it: its caller's EBP and
    /// its return address (D1143).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EbpFrame32 {
        pub ebp: u32 = 0,
        pub return_address: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `SID_AND_ATTRIBUTES` in 32-bit code: narrowed by nt-abi `wow64` from
    /// [`super::SidAndAttributes`] for the token classes (D1132).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SidAndAttributes32 {
        pub sid: u32 = 0,
        pub attributes: u32 = 4,
    }
}
