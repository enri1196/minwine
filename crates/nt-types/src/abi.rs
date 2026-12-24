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
use core::mem::size_of;

mod actctx;
mod audioclient;
mod commctrl;
mod commdlg;
mod console;
mod d3dcompiler;
mod delayload;
mod dinput;
mod dsound;
mod except;
mod file;
mod firmware;
mod gdi;
mod gdiplus;
mod imm;
mod inet;
mod info;
mod ldr;
mod mmdeviceapi;
mod mmreg;
mod mmsystem;
mod ole;
mod plain;
mod pool;
mod process;
mod rawinput;
mod registry;
mod rtl;
mod shell;
mod user;
mod usp10;
mod uxtheme;
mod win32;
mod wincrypt;
mod winsock;
mod x3daudio;
mod xaudio2;
mod xinput;

pub use actctx::{
    ActCtxA, ActCtxDataDllRedirection, ActCtxDataDllRedirectionPathSegment, ActCtxDataWindowClassRedirection,
    ActCtxSectionKeyedData, ActCtxSectionKeyedDataAssemblyMetadata, ActCtxW,
    ActivationContextAssemblyDetailedInformation, ActivationContextBasicInformation,
    ActivationContextCompatibilityInformation, ActivationContextDetailedInformation,
    ActivationContextRunLevelInformation, ActivationContextStack, CompatibilityContextElement, PsAttribute,
    PsAttributeList, RtlActivationContextStackFrame, frame_flags,
};
pub use audioclient::{
    AudioClientActivationParams, AudioClientProperties, IAudioClientVtbl, IAudioRenderClientVtbl,
    IChannelAudioVolumeVtbl, ISimpleAudioVolumeVtbl,
};
pub use commctrl::{
    DllVersionInfo, DllVersionInfo2, ImageInfo, InitCommonControlsEx, NmCustomDraw, NmMouse, NmRebar, NmRebarChevron,
    NmTbCustomDraw, NmTbDispInfoW, NmTbGetInfoTipW, NmTbHotItem, NmTcKeyDown, NmToolTipsCreated, NmToolbarW,
    NmTrbThumbPosChanging, NmTtDispInfoA, NmTtDispInfoW, PropSheetPageW, RbHitTestInfo, RebarBandInfoW, RebarInfo,
    TaskDialogButton, TaskDialogConfig, TbAddBitmap, TbButton, TbButtonInfoW, TbInsertMark, TbMetrics, TcHitTestInfo,
    TcItemW, TtGetTitle, TtHitTestInfoW, TtToolInfoW,
};
pub use commdlg::{
    ChooseColorW, ChooseFontW, ComdlgFilterSpec, IEnumShellItemsVtbl, IFileDialogControlEventsVtbl,
    IFileDialogCustomizeVtbl, IFileDialogEventsVtbl, IFileOpenDialogVtbl, IFileSaveDialogVtbl, IOleWindowVtbl,
    IShellItemArrayVtbl, OfNotifyW, OpenFileNameW, PrintDlgExW, PrintDlgW,
};
pub use console::{
    CharInfo, ConsoleCursorInfo, ConsoleReadConsoleControl, ConsoleScreenBufferInfo, ConsoleScreenBufferInfoEx, Coord,
    InputRecord, KeyEventRecord, SmallRect,
};
pub use d3dcompiler::{
    D3d11ShaderBufferDesc, D3d11ShaderDesc, D3d11ShaderInputBindDesc, D3d11ShaderTypeDesc, D3d11ShaderVariableDesc,
    D3d11SignatureParameterDesc, DxbcChunk, DxbcHeader, Rd11, RdefBinding, RdefConstantBuffer, RdefHeader, RdefMember,
    RdefType, RdefVariable, RdefVariable5, SignatureElement, SignatureHeader, StatChunk, StatChunk5,
};
pub use delayload::{DelayloadInfo, DelayloadProcDescriptor, ImageDelayloadDescriptor};
pub use dinput::{
    DiDataFormat, DiDevCaps, DiDeviceInstanceA, DiDeviceInstanceW, DiDeviceObjectData, DiDeviceObjectInstanceA,
    DiDeviceObjectInstanceW, DiObjectDataFormat, DiPropDword, DiPropGuidAndPath, DiPropHeader, DiPropPointer,
    DiPropRange, DiPropString,
};
pub use dsound::{DSBUFFERDESC1_SIZE, DsBufferDesc, DsCaps, DsbCaps, IDirectSound8Vtbl, IDirectSoundBuffer8Vtbl};
pub use except::{
    Address64, Context, DispatcherContext, ExceptionFrame, ExceptionRecord, JumpBuffer, KnonvolatileContextPointers,
    M128A, MachineFrame, RuntimeFunction, ScopeTable, ScopeTableEntry, SetjmpFloat128, StackFrame64, SymbolInfo,
    TebActiveFrame, TebActiveFrameContext, UnwindInfoHeader, XmmSaveArea32, disposition,
};
pub use file::{
    DuplicateExtentsData, FileAllInformation, FileAllocatedRangeBuffer, FileAttributeTagInformation,
    FileBasicInformation, FileBothDirInformation, FileCompletionInformation, FileDirectoryInformation,
    FileFsAttributeInformation, FileFsDeviceInformation, FileFsFullSizeInformation, FileFsSizeInformation,
    FileFsVolumeInformation, FileFullDirInformation, FileIdBothDirInformation, FileIdFullDirInformation,
    FileIdInformation, FileNameInformation, FileNamesInformation, FileNetworkOpenInformation,
    FileNotifyExtendedInformation, FileNotifyInformation, FilePipeInformation, FilePipeLocalInformation,
    FilePipePeekBuffer, FilePipeWaitForBuffer, FileRenameInformation, FileStandardInformation, FileStreamInformation,
    FileZeroDataInformation, SymlinkReparseHeader,
};
pub use firmware::{
    RawSmbiosData, SmbiosBiosInformation, SmbiosHeader, SmbiosSystemBoot, SmbiosSystemEnclosure,
    SmbiosSystemInformation, SystemFirmwareTableInformation,
};
pub use gdi::{
    AmdUmdPrivateIds, Bitmap, BitmapCoreHeader, BitmapInfo2, BitmapInfoHeader, D3dkmtAdapterAddress, D3dkmtAdapterInfo,
    D3dkmtAdapterRegistryInfo, D3dkmtCreateDevice, D3dkmtEnumAdapters, D3dkmtEnumAdapters2, D3dkmtOpenAdapterFromLuid,
    D3dkmtQueryAdapterInfo, D3dkmtQueryDeviceIds, D3dkmtSegmentGroupSizeInfo, D3dkmtSegmentSizeInfo, DevModeA,
    DevModeW, DibSection, DisplayDeviceA, DisplayDeviceW, EnumLogFontExA, EnumLogFontExW, ExtLogPen, Fixed,
    FontSignature, GlyphMetrics, GradientRect, GradientTriangle, LogBrush, LogFontA, LogFontW, LogPalette, LogPen,
    Mat2, NewTextMetricA, NewTextMetricExA, NewTextMetricExW, NewTextMetricW, OutlineTextMetricW, PaletteEntry, Panose,
    PointFx, TextMetricA, TextMetricW, TriVertex, TtPolyCurveHead, TtPolygonHeader, XForm,
};
pub use gdiplus::{GdiplusStartupInput, GdiplusStartupOutput, ImageCodecInfo, RectF};
pub use imm::{CandidateForm, CompositionForm, InputContext};
pub use inet::UrlComponents;
pub use info::{
    AccessAllowedAce, AceHeader, Acl, CountedReasonContextHead, EventBasicInformation, ExplicitAccess,
    FileIoCompletionInformation, IoCompletionBasicInformation, KernelUserTimes, MutantBasicInformation,
    MutantOwnerInformation, ObjectBasicInformation, ObjectHandleFlagInformation, ObjectTypeInformation,
    ProcessBasicInformation, SectionBasicInformation, SectionImageInformation, SecurityDescriptor,
    SecurityDescriptorRelative, SemaphoreBasicInformation, Sid, SidAndAttributes, TimerBasicInformation,
    TimerSetCoalescableTimerInfo, TokenDefaultDacl, TokenMandatoryLabel, TokenOwner, TokenPrimaryGroup, Trustee,
};
pub use ldr::{LdrDataTableEntry, LdrEnumResourceEntry, LdrResourceInfo, PebLdrData};
pub use mmdeviceapi::{
    IActivateAudioInterfaceAsyncOperationVtbl, IActivateAudioInterfaceCompletionHandlerVtbl, IMMDeviceCollectionVtbl,
    IMMDeviceEnumeratorVtbl, IMMDeviceVtbl,
};
pub use mmreg::{WaveFormatEx, WaveFormatExtensible};
pub use mmsystem::{MidiHdr, MmTime, TimeCaps, WaveHdr, WaveOutCapsA, WaveOutCapsW};
pub use ole::{
    ClipData, FormatEtc, IClassFactoryVtbl, IClientSecurityVtbl, IDataObjectVtbl, IDropSourceVtbl, IDropTargetVtbl,
    IPropertyStoreVtbl, IRunnableObjectVtbl, ISequentialStreamVtbl, IShellItemVtbl, IStreamVtbl, IUnknownVtbl, MultiQi,
    PropVariant, PropertyKey, SafeArray, SafeArrayBound, SafeArrayPrefix, StatStg, StgMedium, Variant, VersionedStream,
};
pub use plain::Plain;
#[doc(hidden)]
pub use plain::field_size;
pub use pool::{TpCallbackEnvironV3, TpPoolStackInformation};
pub use process::{
    Curdir, IoCounters, JobObjectBasicLimitInformation, JobObjectExtendedLimitInformation, KSystemTime,
    KuserSharedData, KuserSharedDataPage, MinwineQpc, Peb, RtlUserProcessParameters, Teb, TebBlock, UserApcRecord,
};
pub use rawinput::{
    RawInputDevice, RawInputDeviceList, RawInputHeader, RawKeyboard, RawMouse, RidDeviceInfo, RidDeviceInfoKeyboard,
    RidDeviceInfoMouse,
};
pub use registry::{
    KeyBasicInformation, KeyFullInformation, KeyNameInformation, KeyNodeInformation, KeyOpenSubkeysInformation,
    KeyPidArray, KeyValueBasicInformation, KeyValueEntry, KeyValueFullInformation, KeyValuePartialInformation, ValentA,
    ValentW,
};
pub use rtl::{
    ContextChunk, ContextEx, DynamicFunctionTable, InvertedFunctionTable, InvertedFunctionTableEntry, ListEntry,
    OsVersionInfoExW, RtlBalancedNode, RtlBitmap, RtlCriticalSection, RtlHeapWalkEntry, SlistHeader,
    function_table_type,
};
pub use shell::{DropFiles, LinkInfoHeader, ShItemId, ShardAppIdInfo, ShellLinkHeader, VolumeIdHeader};
pub use user::{
    Accel, CbtActivateStruct, CbtCreateWnd, ChangeFilterStruct, ComboBoxInfo, CompareItemStruct, CopyDataStruct,
    CreateStructW, CursorInfo, CwpRetStruct, CwpStruct, DeleteItemStruct, DisplayConfigDeviceInfoHeader,
    DlgItemTemplate, DlgItemTemplateEx, DlgTemplate, DlgTemplateEx, DrawItemStruct, DrawTextParams, FlashWInfo,
    HelpInfo, IconInfo, IconMetricsA, IconMetricsW, KbdLlHookStruct, LastInputInfo, MeasureItemStruct, MenuBarInfo,
    MenuInfo, MenuItemInfoW, MinMaxInfo, MonitorInfo, MonitorInfoExA, MonitorInfoExW, MouseHookStruct, MsLlHookStruct,
    Msg, MsgBoxParamsW, NcCalcSizeParams, NmHdr, NonClientMetricsA, NonClientMetricsW, PaintStruct, Point, Rect,
    ScrollBarInfo, ScrollInfo, Size, TrackMouseEvent, WindowInfo, WindowPlacement, WindowPos, WndClassExW, WndClassW,
};
pub use usp10::{
    Abc, GOffset, ScriptAnalysis, ScriptControl, ScriptItem, ScriptLogAttr, ScriptState, ScriptVisAttr, usp,
};
pub use uxtheme::{BpAnimationParams, BpPaintParams};
pub use win32::{
    ByHandleFileInformation, CacheRelationship, ClientId, Copyfile2ChunkFinished, Copyfile2ChunkStarted,
    Copyfile2ExtendedParameters, Copyfile2Message, Copyfile2StreamFinished, Copyfile2StreamStarted, CpInfo, CpInfoExA,
    CpInfoExW, Createfile2ExtendedParameters, CurrencyFmtW, DynamicTimeZoneInformation, ExceptionPointers, FileMuiInfo,
    FileTime, GroupAffinity, GroupRelationship, Guid, HeapEntry32, HeapList32, LogicalProcessorCacheInformation,
    LogicalProcessorCoreInformation, LogicalProcessorNumaInformation, Luid, MemAddressRequirements,
    MemExtendedParameter, MemoryBasicInformation, MemoryRegionInformation, MemoryStatus, MemoryStatusEx,
    ModuleEntry32A, ModuleEntry32W, ModuleInfo, NumaNodeRelationship, NumberFmtW, OsVersionInfoExA, Overlapped,
    PerformanceInformation, ProcessEntry32A, ProcessEntry32W, ProcessHeapEntry, ProcessInformation,
    ProcessMemoryCountersEx, ProcessorNumber, ProcessorPowerInformation, ProcessorRelationship, SecurityAttributes,
    SecurityFunctionTable, StartupInfoExW, StartupInfoW, SystemBasicInformation, SystemCpuSetInformation, SystemInfo,
    SystemLogicalProcessorInformation, SystemPowerStatus, SystemProcessInformation, SystemProcessorInformation,
    SystemThreadInformation, SystemTime, ThreadBasicInformation, ThreadEntry32, TimeZoneInformation, VsFixedFileInfo,
    Win32FileAttributeData, Win32FindDataW, Win32FindStreamData,
};
pub use wincrypt::{
    BcryptEccKeyBlob, BcryptRsaKeyBlob, CertContext, CertExtension, CertInfo, CertPublicKeyInfo, CertStrongSignPara,
    CmsgSignerInfo, CryptAlgorithmIdentifier, CryptAttribute, CryptAttributes, CryptBitBlob, CryptBlob,
    CryptDecodePara, WinCertificate, WintrustData, WintrustFileInfo, WintrustSignatureSettings,
};
pub use winsock::{
    AddrInfo, FD_SETSIZE, FdSet, HostEnt, InterfaceInfo, IpMreq, Ipv6Mreq, Linger, ProtoEnt, ServEnt, SockAddrIn,
    SockAddrIn6, TimeVal, WsaData, WsaNetworkEvents, WsaPollFd, WsaProtocolInfoW,
};
pub use x3daudio::{
    X3dAudioCone, X3dAudioDistanceCurve, X3dAudioDistanceCurvePoint, X3dAudioDspSettings, X3dAudioEmitter,
    X3dAudioHandle, X3dAudioListener, X3dAudioVector,
};
pub use xaudio2::{
    EchoInitData, EchoParameters, EffectChain, EffectDescriptor, FilterParameters, PerformanceData, ReverbParameters,
    ReverbParameters28, SendDescriptor, VoiceDetails, VoiceSends, VoiceState, VolumeMeterLevels,
    XapoRegistrationProperties, Xaudio2Buffer, Xaudio2BufferWma,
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

// The layouts, as literals from phnt (`ntdef.h`, `ntioapi.h`; x64), the
// values `layout::unicode_string`, `ansi_string`, `object_attributes` and
// `io_status_block` held until §I unit 2 retired them (D688 rule 6).
const _: () = assert!(size_of::<BuffPtr<u16>>() == 8);
crate::assert_layout!(UnicodeString, size = 16, { length: 0, maximum_length: 2, buffer: 8 });
crate::assert_layout!(AnsiString, size = 16, { length: 0, maximum_length: 2, buffer: 8 });
crate::assert_layout!(ObjectAttributes, size = 48, {
    length: 0,
    root_directory: 8,
    object_name: 16,
    attributes: 24,
    security_descriptor: 32,
    security_quality_of_service: 40,
});
crate::assert_layout!(IoStatusBlock, size = 16, no_padding, { status: 0, information: 8 });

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
