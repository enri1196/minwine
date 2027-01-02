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
mod assembly;
mod audioclient;
mod automation;
mod cabinet;
mod comboex;
mod commctrl;
mod commdlg;
mod console;
mod context32;
mod d3dcompiler;
mod delayload;
mod dinput;
mod dsound;
mod except;
mod file;
mod firmware;
mod folder;
mod gdi;
mod gdi_ext;
mod gdiplus;
mod imm;
mod inet;
mod info;
mod ldr;
mod legacy;
mod listview;
mod mmdeviceapi;
mod mmreg;
mod mmsystem;
mod nls;
mod ole;
mod ole_vtbl;
#[doc(hidden)]
pub mod plain;
mod pool;
mod process;
mod rawinput;
mod registry;
mod richedit;
mod rtl;
mod service;
mod setupinf;
mod shell;
mod symbols;
mod user;
mod usp10;
mod uxtheme;
mod win32;
mod wincrypt;
mod winsock;
mod wow64;
mod x3daudio;
mod xaudio2;
mod xinput;

#[cfg(target_pointer_width = "64")]
pub use actctx::{
    ActCtxA, ActCtxDataDllRedirection, ActCtxDataDllRedirectionPathSegment, ActCtxDataWindowClassRedirection,
    ActCtxSectionKeyedData, ActCtxSectionKeyedDataAssemblyMetadata, ActCtxW,
    ActivationContextAssemblyDetailedInformation, ActivationContextBasicInformation,
    ActivationContextCompatibilityInformation, ActivationContextDetailedInformation,
    ActivationContextRunLevelInformation, ActivationContextStack, CompatibilityContextElement, PsAttribute,
    PsAttributeList, RtlActivationContextStackFrame, frame_flags,
};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use actctx::{
    ActCtxA, ActCtxDataDllRedirection, ActCtxDataDllRedirectionPathSegment, ActCtxDataWindowClassRedirection,
    ActCtxSectionKeyedData, ActCtxSectionKeyedDataAssemblyMetadata, ActCtxW,
    ActivationContextAssemblyDetailedInformation, ActivationContextBasicInformation,
    ActivationContextCompatibilityInformation, ActivationContextDetailedInformation,
    ActivationContextRunLevelInformation, ActivationContextStack, CompatibilityContextElement, PsAttribute,
    PsAttributeList, RtlActivationContextStackFrame, frame_flags,
};
pub use assembly::AssemblyInfo;
pub use audioclient::{
    AudioClientActivationParams, AudioClientProperties, IAudioClientVtbl, IAudioRenderClientVtbl,
    IChannelAudioVolumeVtbl, ISimpleAudioVolumeVtbl,
};
pub use cabinet::{CabErf, FdiCabinetInfo, FdiContext, FdiNotification};
pub use comboex::{
    CBE_MAX_STR_LEN, ComboBoxExItemW, NmCbeDragBeginA, NmCbeDragBeginW, NmCbeEndEditA, NmCbeEndEditW, NmComboBoxExW,
    NmUpDown, UdAccel,
};
#[cfg(target_pointer_width = "64")]
pub use commctrl::{
    DllVersionInfo, DllVersionInfo2, ImageInfo, InitCommonControlsEx, NmCustomDraw, NmMouse, NmRebar, NmRebarChevron,
    NmTbCustomDraw, NmTbDispInfoW, NmTbGetInfoTipW, NmTbHotItem, NmTcKeyDown, NmToolTipsCreated, NmToolbarW,
    NmTrbThumbPosChanging, NmTtDispInfoA, NmTtDispInfoW, PropSheetPageW, RbHitTestInfo, RebarBandInfoW, RebarInfo,
    TaskDialogButton, TaskDialogConfig, TbAddBitmap, TbButton, TbButtonInfoW, TbInsertMark, TbMetrics, TcHitTestInfo,
    TcItemW, TtGetTitle, TtHitTestInfoW, TtToolInfoW,
};
pub use folder::{IEnumIdListVtbl, IShellFolderVtbl, StrRetWstr};
pub use legacy::{NOTIFY_ICON_DATA_A_SIZES, NOTIFY_ICON_DATA_W_SIZES, OfStruct};
pub use listview::{
    HdHitTestInfo, HdItemW, HdLayout, LvColumnW, LvFindInfoW, LvHitTestInfo, LvItemW, NmHeaderW, NmItemActivate,
    NmListView, NmLvCacheHint, NmLvCustomDraw, NmLvDispInfoW, NmLvFindItemW, NmLvKeyDown, NmTreeViewW, NmTvCustomDraw,
    NmTvDispInfoW, PbRange, TvHitTestInfo, TvInsertStructW, TvItemExW, TvItemW, TvSortCb,
};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use commctrl::{
    DllVersionInfo, DllVersionInfo2, ImageInfo, InitCommonControlsEx, NmCustomDraw, NmMouse, NmRebar, NmRebarChevron,
    NmTbCustomDraw, NmTbDispInfoW, NmTbGetInfoTipW, NmTbHotItem, NmTcKeyDown, NmToolTipsCreated, NmToolbarW,
    NmTrbThumbPosChanging, NmTtDispInfoA, NmTtDispInfoW, PropSheetPageW, RbHitTestInfo, RebarBandInfoW, RebarInfo,
    TaskDialogButton, TaskDialogConfig, TbAddBitmap, TbButton, TbButtonInfoW, TbInsertMark, TbMetrics, TcHitTestInfo,
    TcItemW, TtGetTitle, TtHitTestInfoW, TtToolInfoW,
};
#[cfg(target_pointer_width = "64")]
pub use commdlg::{
    BrowseInfoW, ChooseColorW, ChooseFontW, ComdlgFilterSpec, IEnumShellItemsVtbl, IFileDialogControlEventsVtbl,
    IFileDialogCustomizeVtbl, IFileDialogEventsVtbl, IFileOpenDialogVtbl, IFileSaveDialogVtbl, IOleWindowVtbl,
    IShellItemArrayVtbl, OfNotifyW, OpenFileNameW, PrintDlgExW, PrintDlgW,
};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use commdlg::{
    BrowseInfoW, ChooseColorW, ChooseFontW, ComdlgFilterSpec, IEnumShellItemsVtbl, IFileDialogControlEventsVtbl,
    IFileDialogCustomizeVtbl, IFileDialogEventsVtbl, IFileOpenDialogVtbl, IFileSaveDialogVtbl, IOleWindowVtbl,
    IShellItemArrayVtbl, OfNotifyW, OpenFileNameW, PrintDlgExW, PrintDlgW,
};
#[cfg(target_pointer_width = "64")]
pub use console::{
    CharInfo, ConsoleCursorInfo, ConsoleReadConsoleControl, ConsoleScreenBufferInfo, ConsoleScreenBufferInfoEx, Coord,
    InputRecord, KeyEventRecord, SmallRect,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use console::KeyEventRecord;
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use console::{
    CharInfo, ConsoleCursorInfo, ConsoleReadConsoleControl, ConsoleScreenBufferInfo, ConsoleScreenBufferInfoEx, Coord,
    InputRecord, SmallRect,
};
pub use d3dcompiler::{
    D3d11ShaderBufferDesc, D3d11ShaderDesc, D3d11ShaderInputBindDesc, D3d11ShaderTypeDesc, D3d11ShaderVariableDesc,
    D3d11SignatureParameterDesc, DxbcChunk, DxbcHeader, Rd11, RdefBinding, RdefConstantBuffer, RdefHeader, RdefMember,
    RdefType, RdefType5, RdefVariable, RdefVariable5, SignatureElement, SignatureHeader, StatChunk, StatChunk5,
};
#[cfg(target_pointer_width = "64")]
pub use delayload::{DelayloadInfo, DelayloadProcDescriptor, ImageDelayloadDescriptor};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use delayload::{DelayloadInfo, DelayloadProcDescriptor, ImageDelayloadDescriptor};
pub use dinput::{
    DiDataFormat, DiDevCaps, DiDeviceInstanceA, DiDeviceInstanceW, DiDeviceObjectData, DiDeviceObjectInstanceA,
    DiDeviceObjectInstanceW, DiObjectDataFormat, DiPropDword, DiPropGuidAndPath, DiPropHeader, DiPropPointer,
    DiPropRange, DiPropString,
};
pub use dsound::{DSBUFFERDESC1_SIZE, DsBufferDesc, DsCaps, DsbCaps, IDirectSound8Vtbl, IDirectSoundBuffer8Vtbl};
#[cfg(target_pointer_width = "64")]
pub use except::{
    Address64, Context, DispatcherContext, ExceptionFrame, ExceptionRecord, JumpBuffer, KnonvolatileContextPointers,
    M128A, MachineFrame, RuntimeFunction, ScopeTable, ScopeTableEntry, SetjmpFloat128, StackFrame64, SymbolInfo,
    TebActiveFrame, TebActiveFrameContext, UnwindInfoHeader, XmmSaveArea32, disposition,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
#[allow(unused_imports)]
pub(crate) use except::{
    Context, DispatcherContext, ExceptionFrame, JumpBuffer, KnonvolatileContextPointers, M128A, MachineFrame,
    RuntimeFunction, ScopeTable, ScopeTableEntry, SetjmpFloat128, TebActiveFrameContext, UnwindInfoHeader,
};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use except::{Address64, ExceptionRecord, StackFrame64, SymbolInfo, TebActiveFrame, XmmSaveArea32, disposition};
#[cfg(target_pointer_width = "64")]
pub use file::{
    DuplicateExtentsData, FileAllInformation, FileAllocatedRangeBuffer, FileAttributeTagInformation,
    FileBasicInformation, FileBothDirInformation, FileCompletionInformation, FileDirectoryInformation,
    FileFsAttributeInformation, FileFsDeviceInformation, FileFsFullSizeInformation, FileFsSizeInformation,
    FileFsVolumeInformation, FileFullDirInformation, FileIdBothDirInformation, FileIdFullDirInformation,
    FileIdInformation, FileMailslotQueryInformation, FileNameInformation, FileNamesInformation,
    FileNetworkOpenInformation, FileNotifyExtendedInformation, FileNotifyInformation, FilePipeInformation,
    FilePipeLocalInformation, FilePipePeekBuffer, FilePipeWaitForBuffer, FileRenameInformation,
    FileStandardInformation, FileStreamInformation, FileZeroDataInformation, SymlinkReparseHeader,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use file::{
    FileAllInformation, FileAllocatedRangeBuffer, FileAttributeTagInformation, FileFsAttributeInformation,
    FileFsDeviceInformation, FileFsFullSizeInformation, FileFsSizeInformation, FileFsVolumeInformation,
    FileIdBothDirInformation, FileIdFullDirInformation, FileIdInformation, FileNameInformation, FileNamesInformation,
    FileNotifyExtendedInformation, FileNotifyInformation, FileStandardInformation, FileZeroDataInformation,
};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use file::{
    DuplicateExtentsData, FileBasicInformation, FileBothDirInformation, FileCompletionInformation,
    FileDirectoryInformation, FileFullDirInformation, FileMailslotQueryInformation, FileNetworkOpenInformation,
    FilePipeInformation, FilePipeLocalInformation, FilePipePeekBuffer, FilePipeWaitForBuffer, FileRenameInformation,
    FileStreamInformation, SymlinkReparseHeader,
};
#[cfg(target_pointer_width = "64")]
pub use firmware::{
    RawSmbiosData, SmbiosBiosInformation, SmbiosHeader, SmbiosSystemBoot, SmbiosSystemEnclosure,
    SmbiosSystemInformation, SystemFirmwareTableInformation,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use firmware::{
    RawSmbiosData, SmbiosBiosInformation, SmbiosHeader, SmbiosSystemBoot, SmbiosSystemEnclosure,
    SmbiosSystemInformation,
};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use firmware::SystemFirmwareTableInformation;
#[cfg(target_pointer_width = "64")]
pub use gdi::{
    AmdUmdPrivateIds, Bitmap, BitmapCoreHeader, BitmapInfo2, BitmapInfoHeader, CharsetInfo, D3dkmtAcquireKeyedMutex,
    D3dkmtAdapterAddress, D3dkmtAdapterInfo, D3dkmtAdapterRegistryInfo, D3dkmtCreateDevice, D3dkmtCreateKeyedMutex2,
    D3dkmtDestroyAllocation, D3dkmtEnumAdapters, D3dkmtEnumAdapters2, D3dkmtEscape, D3dkmtOpenAdapterFromLuid,
    D3dkmtOpenByGlobal, D3dkmtOpenResource, D3dkmtOpenResourceFromNtHandle, D3dkmtOpenSyncObjectFromNtHandle,
    D3dkmtQueryAdapterInfo, D3dkmtQueryDeviceIds, D3dkmtQueryResourceInfo, D3dkmtQueryResourceInfoFromNtHandle,
    D3dkmtReleaseKeyedMutex, D3dkmtSegmentGroupSizeInfo, D3dkmtSegmentSizeInfo, DevModeA, DevModeW, DibSection,
    DisplayDeviceA, DisplayDeviceW, EnumLogFontExA, EnumLogFontExW, ExtLogPen, Fixed, FontSignature, GcpResults,
    GlyphMetrics, GradientRect, GradientTriangle, LogBrush, LogFontA, LogFontW, LogPalette, LogPen, Mat2,
    NewTextMetricA, NewTextMetricExA, NewTextMetricExW, NewTextMetricW, OutlineTextMetricA, OutlineTextMetricW,
    PaletteEntry, Panose, PointFx, TextMetricA, TextMetricW, TriVertex, TtPolyCurveHead, TtPolygonHeader, XForm,
};
pub use gdi_ext::{AbcFloat, ColorAdjustment, GlyphSetHead, KerningPair, PolyText, RasterizerStatus, RgnDataHeader};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use gdi::{
    DevModeA, DibSection, DisplayDeviceA, ExtLogPen, Fixed, GradientRect, GradientTriangle, NewTextMetricW, PointFx,
    TriVertex, TtPolyCurveHead, TtPolygonHeader,
};
// GDI+'s regions use it (D1623).
#[cfg(target_pointer_width = "32")]
pub use gdi::XForm;
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use gdi::{
    AmdUmdPrivateIds, Bitmap, BitmapCoreHeader, BitmapInfo2, BitmapInfoHeader, CharsetInfo, D3dkmtAcquireKeyedMutex,
    D3dkmtAdapterAddress, D3dkmtAdapterInfo, D3dkmtAdapterRegistryInfo, D3dkmtCreateDevice, D3dkmtCreateKeyedMutex2,
    D3dkmtDestroyAllocation, D3dkmtEnumAdapters, D3dkmtEnumAdapters2, D3dkmtEscape, D3dkmtOpenAdapterFromLuid,
    D3dkmtOpenByGlobal, D3dkmtOpenResource, D3dkmtOpenResourceFromNtHandle, D3dkmtOpenSyncObjectFromNtHandle,
    D3dkmtQueryAdapterInfo, D3dkmtQueryDeviceIds, D3dkmtQueryResourceInfo, D3dkmtQueryResourceInfoFromNtHandle,
    D3dkmtReleaseKeyedMutex, D3dkmtSegmentGroupSizeInfo, D3dkmtSegmentSizeInfo, DevModeW, DisplayDeviceW,
    EnumLogFontExA, EnumLogFontExW, FontSignature, GcpResults, GlyphMetrics, LogBrush, LogFontA, LogFontW, LogPalette,
    LogPen, Mat2, NewTextMetricA, NewTextMetricExA, NewTextMetricExW, OutlineTextMetricA, OutlineTextMetricW,
    PaletteEntry, Panose, TextMetricA, TextMetricW,
};
pub use gdiplus::{
    BitmapData, ColorPaletteHead, GdiplusStartupInput, GdiplusStartupOutput, GpRect, ImageCodecInfo, PointF, RectF,
};
pub use imm::{CandidateForm, CompositionForm, InputContext};
pub use inet::UrlComponents;
#[cfg(target_pointer_width = "64")]
pub use info::{
    AccessAllowedAce, AceHeader, Acl, CountedReasonContextHead, EventBasicInformation, ExplicitAccess,
    FileIoCompletionInformation, InheritedFrom, IoCompletionBasicInformation, KernelUserTimes, MutantBasicInformation,
    MutantOwnerInformation, ObjectBasicInformation, ObjectHandleFlagInformation, ObjectTypeInformation, ObjectsAndName,
    ObjectsAndSid, ProcessBasicInformation, SectionBasicInformation, SectionImageInformation, SecurityDescriptor,
    SecurityDescriptorRelative, SemaphoreBasicInformation, Sid, SidAndAttributes, TimerBasicInformation,
    TimerSetCoalescableTimerInfo, TokenDefaultDacl, TokenMandatoryLabel, TokenOwner, TokenPrimaryGroup, Trustee,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use info::{
    CountedReasonContextHead, FileIoCompletionInformation, IoCompletionBasicInformation, MutantBasicInformation,
    MutantOwnerInformation, ObjectTypeInformation, SectionBasicInformation, SemaphoreBasicInformation, Sid,
    SidAndAttributes, TimerBasicInformation, TimerSetCoalescableTimerInfo, TokenDefaultDacl, TokenMandatoryLabel,
    TokenOwner, TokenPrimaryGroup,
};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use info::{
    AccessAllowedAce, AceHeader, Acl, EventBasicInformation, ExplicitAccess, InheritedFrom, KernelUserTimes,
    ObjectBasicInformation, ObjectHandleFlagInformation, ObjectsAndName, ObjectsAndSid, ProcessBasicInformation,
    SectionImageInformation, SecurityDescriptor, SecurityDescriptorRelative, Trustee,
};
#[cfg(target_pointer_width = "64")]
pub use ldr::{LdrDataTableEntry, LdrEnumResourceEntry, LdrResourceInfo, PebLdrData};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use ldr::{LdrDataTableEntry, LdrEnumResourceEntry, LdrResourceInfo, PebLdrData};
pub use mmdeviceapi::{
    IActivateAudioInterfaceAsyncOperationVtbl, IActivateAudioInterfaceCompletionHandlerVtbl, IMMDeviceCollectionVtbl,
    IMMDeviceEnumeratorVtbl, IMMDeviceVtbl,
};
pub use mmreg::{WaveFormatEx, WaveFormatExtensible};
pub use mmsystem::{
    AcmStreamHeader, MciOpenParms, MciSysinfoParms, MidiHdr, MmCkInfo, MmTime, MmioInfo, TimeCaps, WaveHdr,
    WaveOutCapsA, WaveOutCapsW,
};
#[cfg(target_pointer_width = "64")]
pub use ole::{
    ClipData, FormatEtc, IClassFactoryVtbl, IClientSecurityVtbl, IDataObjectVtbl, IDropSourceVtbl, IDropTargetVtbl,
    IGameExplorer2Vtbl, IGameExplorerVtbl, IPersistFileVtbl, IPropertyStoreVtbl, IRunnableObjectVtbl,
    ISequentialStreamVtbl, IShellItemVtbl, IShellLinkVtbl, IStreamVtbl, IUnknownVtbl, MultiQi, PropVariant,
    PropertyKey, SafeArray, SafeArrayBound, SafeArrayPrefix, SafeArrayRecordPrefix, StatStg, StgMedium, Variant,
    VersionedStream,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use ole::{
    ClipData, FormatEtc, IClassFactoryVtbl, IClientSecurityVtbl, IDataObjectVtbl, IDropSourceVtbl, IDropTargetVtbl,
    IGameExplorer2Vtbl, IGameExplorerVtbl, IPersistFileVtbl, IRunnableObjectVtbl, ISequentialStreamVtbl,
    IShellItemVtbl, IShellLinkVtbl, IStreamVtbl, IUnknownVtbl, MultiQi, SafeArray, SafeArrayBound, SafeArrayPrefix,
    SafeArrayRecordPrefix, StatStg, StgMedium, VersionedStream,
};
// Ported to i686 (D1127): their own x86 definitions (D1133).
pub use automation::{
    ArrayDesc, ConnectData, CustData, CustDataItem, Decimal, DispParams, ElemDesc, ExcepInfo, FontDesc, FuncDesc,
    IConnectionPointContainerVtbl, IConnectionPointVtbl, ICreateTypeInfo2Vtbl, ICreateTypeLib2Vtbl, IDispatchVtbl,
    IErrorInfoVtbl, IFontVtbl, IPerPropertyBrowsingVtbl, IPictureVtbl, IPropertyNotifySinkVtbl, IPropertyPage2Vtbl,
    IPropertyPageSiteVtbl, IRecordInfoVtbl, ITypeCompVtbl, ITypeInfo2Vtbl, ITypeLib2Vtbl, InterfaceData, MethodData,
    NumParse, OcpfiParams, ParamData, ParamDesc, ParamDescEx, PictDesc, PropPageInfo, TlibAttr, TypeAttr, TypeDesc,
    Udate, VarDesc,
};
#[cfg(target_pointer_width = "32")]
pub use ole::{IPropertyStoreVtbl, PropVariant, PropertyKey, Variant};
pub use ole_vtbl::{
    BindOpts, CallInterfaceInfo, DvTargetDevice, IAdviseSinkVtbl, IBindCtxVtbl, ICancelMethodCallsVtbl,
    IClassActivatorVtbl, IComThreadingInfoVtbl, IContextCallbackVtbl, IDataAdviseHolderVtbl, IEnumVtbl,
    IExternalConnectionVtbl, IForegroundTransferVtbl, ILockBytesVtbl, IMarshalVtbl, IMessageFilterVtbl, IMonikerVtbl,
    IOleAdviseHolderVtbl, IOleCache2Vtbl, IOleCacheControlVtbl, IOleClientSiteVtbl, IOleContainerVtbl,
    IOleInPlaceActiveObjectVtbl, IOleInPlaceFrameVtbl, IOleItemContainerVtbl, IOleLinkVtbl, IOleObjectVtbl,
    IParseDisplayNameVtbl, IPersistStorageVtbl, IPersistStreamVtbl, IPersistVtbl, IPropertySetStorageVtbl,
    IPropertyStorageVtbl, IRootStorageVtbl, IRotDataVtbl, IRunningObjectTableVtbl, IServerSecurityVtbl, IStorageVtbl,
    IViewObject2Vtbl, MetafilePict, ObjectDescriptor, OleInPlaceFrameInfo, OleMenuGroupWidths, OleVerb, PropSpec,
    ServerInformation, SoleAuthenticationService, StatData, StatPropSetStg, StatPropStg, StgOptions,
};
pub use plain::Plain;
#[doc(hidden)]
pub use plain::field_size;
#[cfg(target_pointer_width = "64")]
pub use plain::{Wow64Convert, Wow64Struct};
#[cfg(target_pointer_width = "64")]
pub use pool::{TpCallbackEnvironV3, TpPoolStackInformation};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use pool::{TpCallbackEnvironV3, TpPoolStackInformation};
#[cfg(target_pointer_width = "64")]
pub use process::{
    Curdir, IoCounters, JobObjectBasicLimitInformation, JobObjectExtendedLimitInformation, KSystemTime,
    KuserSharedData, KuserSharedDataPage, MinwineQpc, Peb, RtlUserProcessParameters, Teb, TebBlock, UserApcRecord,
    WaitNode,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use process::{IoCounters, JobObjectBasicLimitInformation, JobObjectExtendedLimitInformation};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use process::{
    Curdir, KSystemTime, KuserSharedData, KuserSharedDataPage, MinwineQpc, Peb, RtlUserProcessParameters, Teb,
    TebBlock, UserApcRecord, WaitNode,
};
#[cfg(target_pointer_width = "64")]
pub use rawinput::{
    RawInputDevice, RawInputDeviceList, RawInputHeader, RawKeyboard, RawMouse, RidDeviceInfo, RidDeviceInfoKeyboard,
    RidDeviceInfoMouse,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use rawinput::{
    RawInputDevice, RawInputDeviceList, RawInputHeader, RawKeyboard, RawMouse, RidDeviceInfo, RidDeviceInfoKeyboard,
    RidDeviceInfoMouse,
};
#[cfg(target_pointer_width = "64")]
pub use registry::{
    KeyBasicInformation, KeyFullInformation, KeyNameInformation, KeyNodeInformation, KeyOpenSubkeysInformation,
    KeyPidArray, KeyValueBasicInformation, KeyValueEntry, KeyValueFullInformation, KeyValuePartialInformation, ValentA,
    ValentW,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use registry::{KeyOpenSubkeysInformation, KeyPidArray};
// Ported to i686 (D1127).
pub use nls::{CalDateTime, NlsVersionInfoEx};
#[cfg(target_pointer_width = "32")]
pub use registry::{
    KeyBasicInformation, KeyFullInformation, KeyNameInformation, KeyNodeInformation, KeyValueBasicInformation,
    KeyValueEntry, KeyValueFullInformation, KeyValuePartialInformation, ValentA, ValentW,
};
pub use richedit::{
    CharFormat, CharRange, EditStream, FindTextEx, GetTextEx, MsgFilter, ParaFormat, ReqResize, SelChange, TextEx,
    TextRange,
};
#[cfg(target_pointer_width = "64")]
pub use rtl::{
    ContextChunk, ContextEx, DynamicFunctionTable, InvertedFunctionTable, InvertedFunctionTableEntry, ListEntry,
    OsVersionInfoExW, RtlBalancedNode, RtlBitmap, RtlCriticalSection, RtlHeapUsage, RtlHeapWalkEntry, SlistHeader,
    function_table_type,
};
pub use service::{
    Credential, CredentialAttribute, CredentialTargetInformation, EventTraceLogfileStart, EventTraceProperties,
    HmacInfo, ServiceControlStatusReasonParams, ServiceFailureActions, ServiceNotify,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use rtl::{
    DynamicFunctionTable, InvertedFunctionTable, InvertedFunctionTableEntry, RtlBalancedNode, SlistHeader,
    function_table_type,
};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use rtl::{
    ContextChunk, ContextEx, ListEntry, OsVersionInfoExW, RtlBitmap, RtlCriticalSection, RtlHeapUsage, RtlHeapWalkEntry,
};
pub use setupinf::{CabinetInfo, FileInCabinet, FilePaths, InfContext};
#[cfg(target_pointer_width = "64")]
pub use shell::{DropFiles, LinkInfoHeader, ShItemId, ShardAppIdInfo, ShellLinkHeader, VolumeIdHeader};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use shell::{DropFiles, LinkInfoHeader, ShItemId, ShardAppIdInfo, ShellLinkHeader, VolumeIdHeader};
#[cfg(target_pointer_width = "64")]
pub use user::{
    Accel, CbtActivateStruct, CbtCreateWnd, ChangeFilterStruct, ComboBoxInfo, CompareItemStruct, CopyDataStruct,
    CreateStructW, CursorInfo, CwpRetStruct, CwpStruct, DeleteItemStruct, DisplayConfigDeviceInfoHeader,
    DlgItemTemplate, DlgItemTemplateEx, DlgTemplate, DlgTemplateEx, DrawItemStruct, DrawTextParams, FlashWInfo,
    HelpInfo, IconInfo, IconMetricsA, IconMetricsW, InputKeyboard, InputMouse, KbdLlHookStruct, KeybdInput,
    LastInputInfo, MeasureItemStruct, MenuBarInfo, MenuInfo, MenuItemInfoW, MinMaxInfo, MonitorInfo, MonitorInfoExA,
    MonitorInfoExW, MouseHookStruct, MouseInput, MsLlHookStruct, Msg, MsgBoxParamsW, NcCalcSizeParams, NmHdr,
    NonClientMetricsA, NonClientMetricsW, PaintStruct, Point, Rect, ScrollBarInfo, ScrollInfo, Size, TrackMouseEvent,
    WindowInfo, WindowPlacement, WindowPos, WndClassExW, WndClassW,
};
pub use user::{BsmInfo, GuiThreadInfo, IconInfoExW, TitleBarInfo, UpdateLayeredWindowInfo};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
pub(crate) use user::{
    ChangeFilterStruct, IconMetricsA, IconMetricsW, KbdLlHookStruct, MonitorInfoExA, MonitorInfoExW, MsLlHookStruct,
    NonClientMetricsA,
};
// Ported to i686 (D1127).
pub use symbols::{ImagehlpModule64, ImagehlpSymbol64};
#[cfg(target_pointer_width = "32")]
pub use user::{
    Accel, CbtActivateStruct, CbtCreateWnd, ComboBoxInfo, CompareItemStruct, CopyDataStruct, CreateStructW, CursorInfo,
    CwpRetStruct, CwpStruct, DeleteItemStruct, DisplayConfigDeviceInfoHeader, DlgItemTemplate, DlgItemTemplateEx,
    DlgTemplate, DlgTemplateEx, DrawItemStruct, DrawTextParams, FlashWInfo, HelpInfo, IconInfo, InputKeyboard,
    InputMouse, KeybdInput, LastInputInfo, MeasureItemStruct, MenuBarInfo, MenuInfo, MenuItemInfoW, MinMaxInfo,
    MonitorInfo, MouseHookStruct, MouseInput, Msg, MsgBoxParamsW, NcCalcSizeParams, NmHdr, NonClientMetricsW,
    PaintStruct, Point, Rect, ScrollBarInfo, ScrollInfo, Size, TrackMouseEvent, WindowInfo, WindowPlacement, WindowPos,
    WndClassExW, WndClassW,
};
pub use usp10::{
    Abc, GOffset, ScriptAnalysis, ScriptControl, ScriptItem, ScriptLogAttr, ScriptState, ScriptVisAttr, usp,
};
#[cfg(target_pointer_width = "64")]
pub use uxtheme::{BpAnimationParams, BpPaintParams};
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use uxtheme::{BpAnimationParams, BpPaintParams};
#[cfg(target_pointer_width = "64")]
pub use win32::{
    ByHandleFileInformation, CacheRelationship, ClientId, Copyfile2ChunkFinished, Copyfile2ChunkStarted,
    Copyfile2ExtendedParameters, Copyfile2Message, Copyfile2StreamFinished, Copyfile2StreamStarted, CpInfo, CpInfoExA,
    CpInfoExW, Createfile2ExtendedParameters, CurrencyFmtW, DynamicTimeZoneInformation, ExceptionPointers, FileMuiInfo,
    FileTime, GroupAffinity, GroupRelationship, Guid, HeapEntry32, HeapList32, LogicalProcessorCacheInformation,
    LogicalProcessorCoreInformation, LogicalProcessorNumaInformation, Luid, MemAddressRequirements,
    MemExtendedParameter, MemoryBasicInformation, MemoryRegionInformation, MemoryStatus, MemoryStatusEx,
    ModuleEntry32A, ModuleEntry32W, ModuleInfo, NumaNodeRelationship, NumberFmtW, OsVersionInfoExA, Overlapped,
    PerformanceInformation, ProcessEntry32A, ProcessEntry32W, ProcessHeapEntry, ProcessInformation,
    ProcessMemoryCountersEx, ProcessorNumber, ProcessorPowerInformation, ProcessorRelationship, RegTziFormat,
    SecurityAttributes, SecurityFunctionTable, StartupInfoExW, StartupInfoW, SystemBasicInformation,
    SystemCpuSetInformation, SystemInfo, SystemLogicalProcessorInformation, SystemPowerStatus,
    SystemProcessInformation, SystemProcessorInformation, SystemThreadInformation, SystemTime, ThreadBasicInformation,
    ThreadEntry32, TimeZoneInformation, VsFixedFileInfo, Win32FileAttributeData, Win32FindDataW, Win32FindStreamData,
    Win32MemoryRegionInformation,
};
// Not yet ported to i686 (D1127): visible inside nt-types only.
#[cfg(target_pointer_width = "32")]
#[allow(unused_imports)]
pub(crate) use win32::{GroupRelationship, MemAddressRequirements, MemExtendedParameter, ProcessorPowerInformation};
// Ported to i686 (D1193).
#[cfg(target_pointer_width = "32")]
pub use win32::ExceptionPointers;
// Ported to i686 (D1127).
#[cfg(target_pointer_width = "32")]
pub use win32::{
    ByHandleFileInformation, CacheRelationship, ClientId, Copyfile2ChunkFinished, Copyfile2ChunkStarted,
    Copyfile2ExtendedParameters, Copyfile2Message, Copyfile2StreamFinished, Copyfile2StreamStarted, CpInfo, CpInfoExA,
    CpInfoExW, Createfile2ExtendedParameters, CurrencyFmtW, DynamicTimeZoneInformation, FileMuiInfo, FileTime,
    GroupAffinity, Guid, HeapEntry32, HeapList32, LogicalProcessorCacheInformation, LogicalProcessorCoreInformation,
    LogicalProcessorNumaInformation, Luid, MemoryBasicInformation, MemoryStatus, MemoryStatusEx, ModuleEntry32A,
    ModuleEntry32W, ModuleInfo, NumaNodeRelationship, NumberFmtW, OsVersionInfoExA, Overlapped, PerformanceInformation,
    ProcessEntry32A, ProcessEntry32W, ProcessHeapEntry, ProcessInformation, ProcessMemoryCountersEx, ProcessorNumber,
    ProcessorRelationship, RegTziFormat, SecurityAttributes, SecurityFunctionTable, StartupInfoExW, StartupInfoW,
    SystemBasicInformation, SystemCpuSetInformation, SystemInfo, SystemLogicalProcessorInformation, SystemPowerStatus,
    SystemProcessInformation, SystemProcessorInformation, SystemThreadInformation, SystemTime, ThreadBasicInformation,
    ThreadEntry32, TimeZoneInformation, VsFixedFileInfo, Win32FileAttributeData, Win32FindDataW, Win32FindStreamData,
};
pub use wincrypt::{
    BcryptEccKeyBlob, BcryptRsaKeyBlob, CertContext, CertExtension, CertInfo, CertPublicKeyInfo, CertStrongSignPara,
    CmsgSignerInfo, CryptAlgorithmIdentifier, CryptAttribute, CryptAttributes, CryptBitBlob, CryptBlob,
    CryptDecodePara, WinCertificate, WintrustData, WintrustFileInfo, WintrustSignatureSettings,
};
pub use winsock::{
    AddrInfo, AddrInfoEx, CsAddrInfo, FD_SETSIZE, FdSet, HostEnt, InterfaceInfo, IpMreq, Ipv6Mreq, Linger, ProtoEnt,
    ServEnt, SockAddrIn, SockAddrIn6, SocketAddress, SocketAddressList, TimeVal, TransmitFileBuffers, WsaBuf, WsaData,
    WsaMsg, WsaNamespaceInfo, WsaNamespaceInfoEx, WsaNetworkEvents, WsaPollFd, WsaProtocolInfoW, WsaQuerySet,
};
pub use wow64::{
    ClientId32, Context32, EbpFrame32, ExceptionRecord32, FileIoCompletionInformation32, FloatingSaveArea,
    IoStatusBlock32, KeyValueEntry32, ObjectAttributes32, SectionBasicInformation32, SidAndAttributes32,
    UnicodeString32,
};
pub use x3daudio::{
    X3dAudioCone, X3dAudioDistanceCurve, X3dAudioDistanceCurvePoint, X3dAudioDspSettings, X3dAudioEmitter,
    X3dAudioHandle, X3dAudioListener, X3dAudioVector,
};
pub use xaudio2::{
    EchoInitData, EchoParameters, EffectChain, EffectDescriptor, FilterParameters, PerformanceData, ReverbParameters,
    ReverbParameters28, SendDescriptor, VoiceDetails, VoiceSends, VoiceState, VolumeMeterLevels, XapoLockBuffer,
    XapoProcessBuffer, XapoRegistrationProperties, Xaudio2Buffer, Xaudio2BufferWma,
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
    // Pointer-width (D1127): 4 bytes in an i686 build.
    addr: crate::Ptr,
    // `fn() -> T`: no `T` owned or borrowed, `Send`/`Sync` as a `u64`.
    _t: PhantomData<fn() -> T>,
}

impl<T> BuffPtr<T> {
    /// The buffer at `addr`.
    pub const fn new(addr: u64) -> BuffPtr<T> {
        BuffPtr { addr: crate::narrow(addr), _t: PhantomData }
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
        crate::wide(self.addr)
    }

    pub const fn is_null(self) -> bool {
        self.addr == 0
    }

    /// The buffer from element `n` on (`Buffer + n` in C).
    pub const fn add(self, n: usize) -> BuffPtr<T> {
        BuffPtr::new(self.addr().wrapping_add((n * size_of::<T>()) as u64))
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

/// The strings within the structures 32-bit code passes (D1222): without it
/// a nested one would keep its lengths and lose its buffer.
#[cfg(target_pointer_width = "64")]
impl Wow64Struct for UnicodeString {
    const X86_SIZE: usize = UnicodeString32::SIZE;

    fn convert(widen: bool, from: &[u8], to: &mut [u8], map: &mut dyn FnMut(u64) -> u64) {
        if widen {
            let Some(UnicodeString32 { length, maximum_length, buffer }) = UnicodeString32::read_from(from) else {
                return;
            };
            UnicodeString { length, maximum_length, buffer: BuffPtr::new(u64::from(buffer)) }.write_to(to);
        } else if let Some(UnicodeString { length, maximum_length, buffer }) = UnicodeString::read_from(from) {
            UnicodeString32 { length, maximum_length, buffer: map(buffer.addr()) as u32 }.write_to(to);
        }
    }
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
    pub root_directory: crate::SPtr,
    pub object_name: crate::Ptr,
    pub attributes: u32,
    pub security_descriptor: crate::Ptr,
    pub security_quality_of_service: crate::Ptr,
}

impl ObjectAttributes {
    /// The object named by the `UNICODE_STRING` at `object_name`, with
    /// `attributes` (`OBJ_*`): no root directory, no security.
    pub const fn new(object_name: u64, attributes: u32) -> ObjectAttributes {
        ObjectAttributes {
            length: size_of::<ObjectAttributes>() as u32,
            root_directory: 0,
            object_name: crate::narrow(object_name),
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
    pub status: crate::Ptr,
    pub information: crate::Ptr,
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
#[cfg(target_pointer_width = "64")]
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

// The i686 layouts (D1127), from clang's record layouts of the same phnt
// structures for i686.
#[cfg(target_pointer_width = "32")]
const _: () = assert!(size_of::<BuffPtr<u16>>() == 4);
crate::assert_layout!(x86: UnicodeString, size = 8, { length: 0, maximum_length: 2, buffer: 4 });
crate::assert_layout!(x86: AnsiString, size = 8, { length: 0, maximum_length: 2, buffer: 4 });
crate::assert_layout!(x86: ObjectAttributes, size = 24, {
    length: 0,
    root_directory: 4,
    object_name: 8,
    attributes: 12,
    security_descriptor: 16,
    security_quality_of_service: 20,
});
crate::assert_layout!(x86: IoStatusBlock, size = 8, no_padding, { status: 0, information: 4 });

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
