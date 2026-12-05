//! Windows ABI structures as `#[repr(C)]` types (D682 item 5, the plan's
//! §2.3): what a guest DLL builds on its own stack and passes by address,
//! in place of a copy of the struct in each DLL. Each layout is checked at
//! compile time against the offsets in [`crate::layout`], the phnt/SDK
//! values the rest of minwine reads guest memory with.
//!
//! Addresses are `u64`, as everywhere in the guest DLLs: these types
//! describe memory, they do not own or borrow it. Who owns a string's
//! buffer is the API's contract (the caller's literal for
//! `RtlInitUnicodeString`, the process heap for `RtlCreateUnicodeString`,
//! the process parameters for `CurrentDirectory`), so an owner is a type
//! of the code that holds one, around these.
//!
//! [`Plain`] is their byte codec for host code (D688 rule 9), and
//! [`abi_struct!`](crate::abi_struct) declares a new one with its layout
//! asserts and, with `plain`, its [`Plain`] impl. Every struct here takes
//! `plain`; minwine's private guest blocks use the same macro without it.
//!
//! The Win32 structures several DLL groups share (D688 rule 5) are in
//! files by header, re-exported here: the window ones (`RECT`, `MSG`,
//! ...), the GDI ones (`LOGFONTW`, `TEXTMETRICW`) and the kernel32 and COM
//! ones (`STARTUPINFOW`, `OVERLAPPED`, `WIN32_FIND_DATAW`, `GUID`, ...).
//! Their users still spell the layouts by hand; each copy is removed in
//! the commit that types its user, not before.

use core::fmt;
use core::marker::PhantomData;
use core::mem::{offset_of, size_of};

use crate::layout::{ansi_string, io_status_block, object_attributes, unicode_string};

mod actctx;
mod commctrl;
mod console;
mod delayload;
mod dinput;
mod except;
mod file;
mod gdi;
mod imm;
mod info;
mod ldr;
mod ole;
mod plain;
mod pool;
mod process;
mod rawinput;
mod registry;
mod rtl;
mod shell;
mod user;
mod uxtheme;
mod win32;
mod xinput;

pub use actctx::{
    ActCtxA, ActCtxSectionKeyedData, ActCtxSectionKeyedDataAssemblyMetadata, ActCtxW,
    ActivationContextAssemblyDetailedInformation, ActivationContextBasicInformation,
    ActivationContextCompatibilityInformation, ActivationContextDetailedInformation,
    ActivationContextRunLevelInformation, ActivationContextStack, PsAttribute, PsAttributeList,
    RtlActivationContextStackFrame, frame_flags,
};
pub use commctrl::{
    DllVersionInfo, DllVersionInfo2, ImageInfo, InitCommonControlsEx, NmCustomDraw, NmMouse, NmRebar, NmRebarChevron,
    NmTbCustomDraw, NmTbDispInfoW, NmTbGetInfoTipW, NmTbHotItem, NmToolTipsCreated, NmToolbarW, NmTtDispInfoA,
    NmTtDispInfoW, PropSheetPageW, RbHitTestInfo, RebarBandInfoW, RebarInfo, TaskDialogButton, TaskDialogConfig,
    TbAddBitmap, TbButton, TbButtonInfoW, TbInsertMark, TbMetrics, TcHitTestInfo, TcItemW, TtGetTitle, TtHitTestInfoW,
    TtToolInfoW,
};
pub use console::{
    CharInfo, ConsoleCursorInfo, ConsoleReadConsoleControl, ConsoleScreenBufferInfo, ConsoleScreenBufferInfoEx, Coord,
    InputRecord, KeyEventRecord, SmallRect,
};
pub use delayload::{DelayloadInfo, DelayloadProcDescriptor, ImageDelayloadDescriptor};
pub use dinput::{
    DiDataFormat, DiDevCaps, DiDeviceInstanceA, DiDeviceInstanceW, DiDeviceObjectData, DiDeviceObjectInstanceA,
    DiDeviceObjectInstanceW, DiObjectDataFormat, DiPropDword, DiPropGuidAndPath, DiPropHeader, DiPropPointer,
    DiPropRange, DiPropString,
};
pub use except::{
    Context, DispatcherContext, ExceptionFrame, ExceptionRecord, JumpBuffer, KnonvolatileContextPointers, M128A,
    MachineFrame, RuntimeFunction, ScopeTable, ScopeTableEntry, SetjmpFloat128, TebActiveFrame, TebActiveFrameContext,
    UnwindInfoHeader, XmmSaveArea32, disposition,
};
pub use file::{
    DuplicateExtentsData, FileAllInformation, FileAllocatedRangeBuffer, FileAttributeTagInformation,
    FileBasicInformation, FileBothDirInformation, FileCompletionInformation, FileDirectoryInformation,
    FileFsAttributeInformation, FileFsDeviceInformation, FileFsFullSizeInformation, FileFsSizeInformation,
    FileFsVolumeInformation, FileFullDirInformation, FileIdBothDirInformation, FileIdFullDirInformation,
    FileIdInformation, FileNameInformation, FileNamesInformation, FileNetworkOpenInformation,
    FileNotifyExtendedInformation, FileNotifyInformation, FilePipeInformation, FilePipeLocalInformation,
    FilePipePeekBuffer, FilePipeWaitForBuffer, FileRenameInformation, FileStandardInformation, FileStreamInformation,
    FileZeroDataInformation,
};
pub use gdi::{
    EnumLogFontExA, EnumLogFontExW, Fixed, FontSignature, LogBrush, LogFontA, LogFontW, Mat2, NewTextMetricA,
    NewTextMetricExA, NewTextMetricExW, NewTextMetricW, TextMetricA, TextMetricW,
};
pub use imm::{CandidateForm, CompositionForm, InputContext};
pub use info::{
    EventBasicInformation, FileIoCompletionInformation, IoCompletionBasicInformation, KernelUserTimes,
    MutantBasicInformation, MutantOwnerInformation, ObjectBasicInformation, ObjectHandleFlagInformation,
    ObjectTypeInformation, ProcessBasicInformation, SectionBasicInformation, SectionImageInformation,
    SemaphoreBasicInformation, Sid, SidAndAttributes, TokenMandatoryLabel,
};
pub use ldr::{LdrDataTableEntry, LdrEnumResourceEntry, LdrResourceInfo, PebLdrData};
pub use ole::{
    ClipData, IClassFactoryVtbl, IClientSecurityVtbl, IDataObjectVtbl, IDropSourceVtbl, IDropTargetVtbl,
    IRunnableObjectVtbl, ISequentialStreamVtbl, IShellItemVtbl, IStreamVtbl, IUnknownVtbl, MultiQi, PropVariant,
    SafeArray, SafeArrayBound, SafeArrayPrefix, StatStg, StgMedium, Variant, VersionedStream,
};
pub use plain::Plain;
#[doc(hidden)]
pub use plain::field_size;
pub use pool::{TpCallbackEnvironV3, TpPoolStackInformation};
pub use process::{
    Curdir, KSystemTime, KuserSharedData, KuserSharedDataPage, MinwineQpc, Peb, RtlUserProcessParameters, Teb, TebBlock,
};
pub use rawinput::{
    RawInputDevice, RawInputDeviceList, RawInputHeader, RawKeyboard, RawMouse, RidDeviceInfo, RidDeviceInfoKeyboard,
    RidDeviceInfoMouse,
};
pub use registry::{
    KeyBasicInformation, KeyFullInformation, KeyNameInformation, KeyNodeInformation, KeyValueBasicInformation,
    KeyValueEntry, KeyValueFullInformation, KeyValuePartialInformation, ValentA, ValentW,
};
pub use rtl::{
    ContextChunk, ContextEx, DynamicFunctionTable, InvertedFunctionTable, InvertedFunctionTableEntry, ListEntry,
    OsVersionInfoExW, RtlBalancedNode, RtlBitmap, RtlCriticalSection, SlistHeader, function_table_type,
};
pub use shell::{DropFiles, ShItemId};
pub use user::{
    Accel, CbtActivateStruct, CbtCreateWnd, ComboBoxInfo, CompareItemStruct, CreateStructW, CwpRetStruct, CwpStruct,
    DeleteItemStruct, DrawItemStruct, DrawTextParams, FlashWInfo, HelpInfo, MeasureItemStruct, MinMaxInfo,
    MouseHookStruct, Msg, MsgBoxParamsW, NcCalcSizeParams, NmHdr, NonClientMetricsW, PaintStruct, Point, Rect,
    ScrollBarInfo, ScrollInfo, Size, TrackMouseEvent, WindowInfo, WindowPlacement, WindowPos, WndClassExW, WndClassW,
};
pub use uxtheme::{BpAnimationParams, BpPaintParams};
pub use win32::{
    ByHandleFileInformation, ClientId, Copyfile2ChunkFinished, Copyfile2ChunkStarted, Copyfile2ExtendedParameters,
    Copyfile2Message, Copyfile2StreamFinished, Copyfile2StreamStarted, CpInfo, CpInfoExA, CpInfoExW,
    Createfile2ExtendedParameters, DynamicTimeZoneInformation, ExceptionPointers, FileMuiInfo, FileTime, Guid,
    MemoryBasicInformation, MemoryStatus, MemoryStatusEx, OsVersionInfoExA, Overlapped, ProcessInformation,
    ProcessorNumber, SecurityAttributes, StartupInfoExW, StartupInfoW, SystemBasicInformation, SystemInfo,
    SystemProcessorInformation, SystemTime, ThreadBasicInformation, TimeZoneInformation, Win32FileAttributeData,
    Win32FindDataW, Win32FindStreamData,
};
pub use xinput::{
    XInputBatteryInformation, XInputCapabilities, XInputCapabilitiesEx, XInputGamepad, XInputKeystroke, XInputState,
    XInputVibration,
};

/// The address of a buffer of `T`s, as a counted string's `Buffer` holds
/// it: a run of elements whose length is kept elsewhere (the string's
/// `Length`), where guest-common's `GuestPtr<T>` addresses one value. A
/// `u64` with the element type; it neither owns nor borrows the buffer,
/// and may be NULL.
#[repr(transparent)]
pub struct BuffPtr<T> {
    addr: u64,
    // `fn() -> T`: no `T` owned or borrowed, `Send`/`Sync` as a `u64`.
    _t: PhantomData<fn() -> T>,
}

impl<T> BuffPtr<T> {
    /// The buffer at `addr`.
    pub const fn new(addr: u64) -> BuffPtr<T> {
        BuffPtr { addr, _t: PhantomData }
    }

    /// NULL: no buffer.
    pub const fn null() -> BuffPtr<T> {
        BuffPtr::new(0)
    }

    /// The buffer that holds `elems` (its first element's address).
    pub fn of(elems: &[T]) -> BuffPtr<T> {
        BuffPtr::new(elems.as_ptr() as u64)
    }

    pub const fn addr(self) -> u64 {
        self.addr
    }

    pub const fn is_null(self) -> bool {
        self.addr == 0
    }

    /// The buffer from element `n` on (`Buffer + n` in C).
    pub const fn add(self, n: usize) -> BuffPtr<T> {
        BuffPtr::new(self.addr.wrapping_add((n * size_of::<T>()) as u64))
    }
}

impl<T> Clone for BuffPtr<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for BuffPtr<T> {}

impl<T> PartialEq for BuffPtr<T> {
    fn eq(&self, other: &Self) -> bool {
        self.addr == other.addr
    }
}

impl<T> Eq for BuffPtr<T> {}

impl<T> Default for BuffPtr<T> {
    fn default() -> Self {
        BuffPtr::null()
    }
}

impl<T> fmt::Debug for BuffPtr<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BuffPtr({:#x})", self.addr)
    }
}

/// `UNICODE_STRING`: a counted UTF-16 string, its lengths in bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnicodeString {
    pub length: u16,
    pub maximum_length: u16,
    pub buffer: BuffPtr<u16>,
}

/// The most bytes a `UNICODE_STRING` built here counts: the even maximum
/// below `u16::MAX`, leaving room for a NUL.
const MAX_BYTES: usize = 0xFFFC;

impl UnicodeString {
    /// Over `units` UTF-16 units at `buffer`, with no NUL after them (both
    /// lengths the same).
    pub const fn counted(buffer: BuffPtr<u16>, units: usize) -> UnicodeString {
        let n = min_bytes(units);
        UnicodeString { length: n, maximum_length: n, buffer }
    }

    /// Over the NUL-terminated string of `units` units (the NUL not
    /// counted) at `buffer`: `MaximumLength` counts the NUL.
    pub const fn terminated(buffer: BuffPtr<u16>, units: usize) -> UnicodeString {
        let n = min_bytes(units);
        UnicodeString { length: n, maximum_length: n + 2, buffer }
    }
}

/// `2 * units` bytes, at most [`MAX_BYTES`].
const fn min_bytes(units: usize) -> u16 {
    let n = units.saturating_mul(2);
    (if n < MAX_BYTES { n } else { MAX_BYTES }) as u16
}

/// `ANSI_STRING` (`STRING`): `UNICODE_STRING`'s layout over bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnsiString {
    pub length: u16,
    pub maximum_length: u16,
    pub buffer: BuffPtr<u8>,
}

/// `OBJECT_ATTRIBUTES` (x64).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectAttributes {
    pub length: u32,
    pub root_directory: u64,
    pub object_name: u64,
    pub attributes: u32,
    pub security_descriptor: u64,
    pub security_quality_of_service: u64,
}

impl ObjectAttributes {
    /// The object named by the `UNICODE_STRING` at `object_name`, with
    /// `attributes` (`OBJ_*`): no root directory, no security.
    pub const fn new(object_name: u64, attributes: u32) -> ObjectAttributes {
        ObjectAttributes {
            length: size_of::<ObjectAttributes>() as u32,
            root_directory: 0,
            object_name,
            attributes,
            security_descriptor: 0,
            security_quality_of_service: 0,
        }
    }
}

/// `IO_STATUS_BLOCK`: the status (or pointer) word, then the information.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IoStatusBlock {
    pub status: u64,
    pub information: u64,
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `TIME_FIELDS` (`wdm.h`): eight `CSHORT`s, at 0 to 14.
    /// Today: ntdll `time.rs`'s `RtlTimeToTimeFields` and
    /// `RtlTimeFieldsToTime`, which read and wrote unit `i` at `p + 2 * i`
    /// in this order. The fields are `u16`, as minwine has always read
    /// them (`rtl::time`'s range checks take a negative `CSHORT` as a large
    /// one); the layout is the same. `rtl::time` uses this struct for its
    /// calendar fields, `SYSTEMTIME`'s members included (another order in
    /// memory, written by kernelbase).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TimeFields {
        pub year: u16 = 0,
        pub month: u16 = 2,
        pub day: u16 = 4,
        pub hour: u16 = 6,
        pub minute: u16 = 8,
        pub second: u16 = 10,
        pub milliseconds: u16 = 12,
        /// 0 is Sunday.
        pub weekday: u16 = 14,
    }
}

crate::plain_impl!(UnicodeString { length, maximum_length, buffer });
crate::plain_impl!(AnsiString { length, maximum_length, buffer });
crate::plain_impl!(ObjectAttributes {
    length,
    root_directory,
    object_name,
    attributes,
    security_descriptor,
    security_quality_of_service,
});
crate::plain_impl!(IoStatusBlock { status, information });

// The layouts, against the offsets the rest of minwine uses.
const _: () = {
    assert!(size_of::<BuffPtr<u16>>() == 8);

    assert!(size_of::<UnicodeString>() == unicode_string::SIZE);
    assert!(offset_of!(UnicodeString, length) == unicode_string::LENGTH);
    assert!(offset_of!(UnicodeString, maximum_length) == unicode_string::MAXIMUM_LENGTH);
    assert!(offset_of!(UnicodeString, buffer) == unicode_string::BUFFER);

    assert!(size_of::<AnsiString>() == ansi_string::SIZE);
    assert!(offset_of!(AnsiString, length) == ansi_string::LENGTH);
    assert!(offset_of!(AnsiString, maximum_length) == ansi_string::MAXIMUM_LENGTH);
    assert!(offset_of!(AnsiString, buffer) == ansi_string::BUFFER);

    assert!(size_of::<ObjectAttributes>() == object_attributes::SIZE);
    assert!(offset_of!(ObjectAttributes, length) == object_attributes::LENGTH);
    assert!(offset_of!(ObjectAttributes, root_directory) == object_attributes::ROOT_DIRECTORY);
    assert!(offset_of!(ObjectAttributes, object_name) == object_attributes::OBJECT_NAME);
    assert!(offset_of!(ObjectAttributes, attributes) == object_attributes::ATTRIBUTES);
    assert!(offset_of!(ObjectAttributes, security_descriptor) == object_attributes::SECURITY_DESCRIPTOR);
    assert!(
        offset_of!(ObjectAttributes, security_quality_of_service) == object_attributes::SECURITY_QUALITY_OF_SERVICE
    );

    assert!(size_of::<IoStatusBlock>() == io_status_block::SIZE);
    assert!(offset_of!(IoStatusBlock, status) == io_status_block::STATUS);
    assert!(offset_of!(IoStatusBlock, information) == io_status_block::INFORMATION);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_string_lengths_count_bytes_and_cap() {
        let b = BuffPtr::new(0x1000);
        assert_eq!(UnicodeString::counted(b, 5), UnicodeString { length: 10, maximum_length: 10, buffer: b });
        assert_eq!(UnicodeString::terminated(b, 5), UnicodeString { length: 10, maximum_length: 12, buffer: b });
        assert_eq!(UnicodeString::counted(BuffPtr::null(), 0x10000).length, 0xFFFC);
        assert_eq!(UnicodeString::terminated(BuffPtr::null(), usize::MAX).maximum_length, 0xFFFE);
    }

    #[test]
    fn buff_ptr_steps_by_element() {
        let b = BuffPtr::<u16>::new(0x1000);
        assert_eq!(b.add(3).addr(), 0x1006);
        assert!(BuffPtr::<u8>::default().is_null());
        let units = [1u16, 2, 3];
        assert_eq!(BuffPtr::of(&units).addr(), units.as_ptr() as u64);
    }

    #[test]
    fn object_attributes_name_an_object_without_root_or_security() {
        let oa = ObjectAttributes::new(0x2000, 0x40);
        assert_eq!(oa.length, 48);
        assert_eq!((oa.root_directory, oa.object_name, oa.attributes), (0, 0x2000, 0x40));
        assert_eq!((oa.security_descriptor, oa.security_quality_of_service), (0, 0));
    }

    #[test]
    fn timer_queue_environment_has_the_bytes_tqueue_wrote() {
        // ntdll `tqueue.rs` wrote a zeroed 72-byte block with version 3 at
        // 0 and the pool at 8.
        let env = TpCallbackEnvironV3 { version: 3, pool: 0x1122_3344_5566_7788, ..Default::default() };
        let mut bytes = [0xAAu8; 72];
        env.write_to(&mut bytes);
        let mut want = [0u8; 72];
        want[0] = 3;
        want[8..16].copy_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(bytes, want);
    }
}
