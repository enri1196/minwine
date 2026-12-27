//! The OLE and OLE Automation structures (D688 rule 5): `oaidl.h`
//! (`SAFEARRAY`, `SAFEARRAYBOUND`, `VARIANT`), `objidl.h` (`FORMATETC`,
//! `STGMEDIUM`, `MULTI_QI`, `STATSTG`, the `IDataObject`, `IRunnableObject`,
//! `ISequentialStream`, `IStream` and `IClientSecurity` vtables),
//! `propidlbase.h` (`PROPVARIANT`, `CLIPDATA`,
//! `VERSIONEDSTREAM`), `wtypes.h` (`PROPERTYKEY`), `propsys.h` (the
//! `IPropertyStore` vtable), `oleidl.h` (the `IDropSource` and `IDropTarget`
//! vtables) and `unknwn.h` (the `IUnknown` and `IClassFactory` vtables),
//! on x64, and the 16 bytes oleaut32 keeps before a
//! SAFEARRAY descriptor, which no header declares (D693).
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets minwine's code read and wrote by hand before (named
//! at each struct); those of the step 7 audit's §B units 3 and 5 were
//! also checked with `offsetof` against mingw-w64's headers.
//!
//! Padding (rule 10): an x64 hole is a named field (`_pad*`), and each
//! struct asserts that its fields add up to its size.
//!
//! A COM vtable is a struct of method addresses in slot order, the
//! interface it derives from first (`unknown`): code reads a method's
//! address by its name, through guest-common's `vtbl` and `field!`, never
//! by a slot number.

use super::{FileTime, Guid};

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `SAFEARRAYBOUND` (`oaidl.h`): one dimension's element count and lower
    /// bound. Before: oleaut32 `safearray.rs` `bound()` and `descriptor`
    /// (`b`, `b + 4`), `SafeArrayCreate`'s reads of the caller's array.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SafeArrayBound {
        /// `cElements`.
        pub elements: u32 = 0 | 0x0,
        /// `lLbound`.
        pub lbound: i32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `SAFEARRAY` (`oaidl.h`) with its first bound: the descriptor holds
    /// `cDims` bounds from `rgsabound` on, the last dimension first (D321),
    /// so its size is 24 + 8 * `cDims` (`descriptor_size`). Before: oleaut32
    /// `safearray.rs`'s `DIMS` 0, `FEATURES` 2, `ELEMSIZE` 4, `LOCKS` 8,
    /// `DATA` 16 and `BOUNDS` 24.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SafeArray {
        /// `cDims`.
        pub dims: u16 = 0 | 0x0,
        /// `fFeatures` (`FADF_*`).
        pub features: u16 = 2 | 0x2,
        /// `cbElements`: one element's size.
        pub element_size: u32 = 4 | 0x4,
        /// `cLocks`.
        pub locks: u32 = 8 | 0x8,
        /// The hole before `pvData`; zero in what oleaut32 makes (its
        /// block is allocated zeroed).
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        /// `pvData`.
        pub data: crate::Ptr = 16 | 0xC,
        /// `rgsabound`: the first of `cDims` bounds.
        pub bounds: [SafeArrayBound; 1] = 24 | 0x10,
    }
}

impl SafeArray {
    /// The bytes of a descriptor of `dims` dimensions: the struct up to
    /// `rgsabound`, then one `SAFEARRAYBOUND` each.
    pub const fn descriptor_size(dims: u32) -> u64 {
        core::mem::offset_of!(SafeArray, bounds) as u64 + dims as u64 * core::mem::size_of::<SafeArrayBound>() as u64
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 16, no_padding, plain)]
    /// The 16 bytes oleaut32 keeps right before a SAFEARRAY descriptor, in
    /// the same heap block (D321, D693). No SDK header declares it; its
    /// layout is Windows' as run r5 shows it, and programs read it at
    /// `psa - 4`. Which arm it holds follows the descriptor's `fFeatures`:
    /// - `FADF_HAVEVARTYPE`: `vartype`, the `VARTYPE` as a `DWORD` at
    ///   `psa - 4` (r5 `safearray-vector-i4 ... vt-before=3`), with the 12
    ///   bytes before it zero;
    /// - `FADF_HAVEIID`: the interface's IID in all 16 bytes, from
    ///   `psa - 16` ([`of_iid`](Self::of_iid)), so `vartype` holds the IID's
    ///   last four bytes.
    ///
    /// Before: oleaut32 `safearray.rs`'s `PRE` (16), the IID's 16 byte
    /// writes at the block and the `VARTYPE` at `psa - 4`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SafeArrayPrefix {
        /// Zero, or the IID's first 12 bytes.
        pub iid_head: [u8; 12] = 0 | 0,
        /// The `VARTYPE`, or the IID's last 4 bytes.
        pub vartype: u32 = 12 | 12,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 16, no_padding, plain)]
    /// The same 16 bytes before the descriptor of an array of records
    /// (`FADF_RECORD`): the `IRecordInfo` is "immediately before the safe
    /// array descriptor (at negative offset sizeof(IRecordInfo*))" (Learn's
    /// `SAFEARRAY`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SafeArrayRecordPrefix {
        pub _pad0: [u8; crate::pick(8, 12)] = 0 | 0,
        pub info: crate::Ptr = 8 | 12,
    }
}

impl SafeArrayPrefix {
    /// The `FADF_HAVEIID` arm: the IID's 16 bytes in order.
    pub fn of_iid(iid: [u8; 16]) -> SafeArrayPrefix {
        let mut iid_head = [0u8; 12];
        iid_head.copy_from_slice(&iid[..12]);
        let vartype = u32::from_le_bytes([iid[12], iid[13], iid[14], iid[15]]); // byte-offset: the IID's last 4 bytes
        SafeArrayPrefix { iid_head, vartype }
    }

    /// The IID the `FADF_HAVEIID` arm holds.
    pub fn iid(&self) -> [u8; 16] {
        let mut iid = [0u8; 16];
        iid[..12].copy_from_slice(&self.iid_head);
        iid[12..].copy_from_slice(&self.vartype.to_le_bytes()); // byte-offset: the IID's last 4 bytes
        iid
    }
}

#[cfg(target_pointer_width = "64")]
crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `VARIANT` (`oaidl.h`): `vt`, three reserved words, then the 16-byte
    /// union, as its two quadwords. `value` is every arm that fits in 8
    /// bytes (the scalars, `bstrVal`, `punkVal`, `pdispVal`, `parray`,
    /// `byref` and `BRECORD.pvRecord`); `record_info` is
    /// `BRECORD.pRecInfo`. `DECIMAL` (`decVal`) covers the whole 24 bytes,
    /// `vt` included, and is not read here. 8-aligned as the SDK's (the
    /// union holds pointers and `LONGLONG`). Before: oleaut32 `variant.rs`'s
    /// `VALUE` (8), `SIZE` (24) and the `pRecInfo` literal 16.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Variant {
        pub vt: u16 = 0,
        /// `wReserved1` to `wReserved3`, kept as the program wrote them.
        pub reserved: [u16; 3] = 2,
        /// The union's first 8 bytes: the value or the pointer.
        pub value: u64 = 8,
        /// The union's last 8 bytes: `BRECORD.pRecInfo`.
        pub record_info: u64 = 16,
    }
}

#[cfg(target_pointer_width = "32")]
crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `VARIANT` (`oaidl.h`) in x86 (D1127, D1133): `vt`, three reserved
    /// words, then the 8-byte union. `value` is the whole union: an 8-byte
    /// scalar, or a pointer in its low dword; `BRECORD.pRecInfo` is its
    /// high dword. The union overlaps in x86, so it is not the x64
    /// structure with x86 offsets, and there is no `record_info` field.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Variant {
        pub vt: u16 = 0,
        /// `wReserved1` to `wReserved3`, kept as the program wrote them.
        pub reserved: [u16; 3] = 2,
        /// The union's 8 bytes.
        pub value: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xc, no_padding, plain)]
    /// `IUnknownVtbl` (`unknwn.h`): the three methods every COM interface's
    /// vtable starts with. Before: `read_u64(vtable + 8 * slot)` with slots
    /// 0 to 2 (oleaut32 `variant.rs` `add_ref`/`release`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IUnknownVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
    }
}

#[cfg(target_pointer_width = "64")]
crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `PROPVARIANT` (`propidlbase.h`): `vt`, three reserved words, then
    /// the 16-byte union, as its two quadwords, as [`Variant`]. `value` is
    /// every arm that is one pointer or fits in 8 bytes (`pwszVal`,
    /// `bstrVal`, `puuid`, `punkVal`, `pclipdata`, `pVersionedStream`,
    /// `parray`, the scalars); its low `DWORD` is also the count of the
    /// counted arms (`blob.cbSize`, `ca*.cElems`), whose pointer
    /// (`blob.pBlobData`, `ca*.pElems`) is `data`. Before: combase
    /// `propvariant.rs`'s `VALUE` (8) and `POINTER2` (16), and
    /// `com::propvariant::SIZE` (24), the vector plan's element stride,
    /// now this struct's size.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PropVariant {
        pub vt: u16 = 0,
        /// `wReserved1` to `wReserved3`.
        pub reserved: [u16; 3] = 2,
        /// The union's first 8 bytes: the value, the pointer or the count.
        pub value: u64 = 8,
        /// The union's last 8 bytes: a counted arm's pointer.
        pub data: u64 = 16,
    }
}

#[cfg(target_pointer_width = "32")]
crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `PROPVARIANT` (`propidlbase.h`) in x86 (D1127, D1133): `vt`, three
    /// reserved words, then the 8-byte union as two dwords. `value` is the
    /// first: every pointer arm, a scalar of 4 bytes or fewer, and the
    /// count of the counted arms; `data` is the second: the counted arms'
    /// pointer, and the high half of an 8-byte scalar (`hVal`, `dblVal`,
    /// `filetime`). The union overlaps in x86, so it is not the x64
    /// structure with x86 offsets: code that copies a whole variant copies
    /// [`PropVariant::SIZE`](crate::abi::Plain::SIZE) bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PropVariant {
        pub vt: u16 = 0,
        /// `wReserved1` to `wReserved3`.
        pub reserved: [u16; 3] = 2,
        /// The union's first dword: the pointer, the scalar or the count.
        pub value: u32 = 8,
        /// The union's second dword: a counted arm's pointer.
        pub data: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `PROPERTYKEY` (`wtypes.h`): a property's format id and id. Before:
    /// wasapi `props.rs` `key` (the GUID's 16 bytes, then `pid` at 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PropertyKey {
        pub fmtid: Guid = 0,
        pub pid: u32 = 16,
    }
}

impl PropertyKey {
    /// The 20 bytes of the key in memory ([`Plain`](crate::abi::Plain)'s
    /// bytes, as a `const fn` for the keys programs pass and get).
    pub const fn to_bytes(self) -> [u8; 20] {
        let (g, p) = (self.fmtid.to_bytes(), self.pid.to_le_bytes());
        let mut b = [0u8; 20];
        let mut i = 0;
        while i < 16 {
            b[i] = g[i];
            i += 1;
        }
        b[16] = p[0];
        b[17] = p[1];
        b[18] = p[2];
        b[19] = p[3];
        b
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0xC, no_padding, plain)]
    /// `CLIPDATA` (`propidlbase.h`). Before: combase `propvariant.rs`
    /// `free_clip_data`'s `pClipData` at 8, and the 16-byte stride of a
    /// `VT_VECTOR | VT_CF` in `com::propvariant`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ClipData {
        /// `cbSize`.
        pub size: u32 = 0 | 0x0,
        /// `ulClipFmt`.
        pub clip_fmt: i32 = 4 | 0x4,
        /// `pClipData`.
        pub clip_data: crate::Ptr = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x14, no_padding, plain)]
    /// `VERSIONEDSTREAM` (`propidlbase.h`). Before: combase
    /// `propvariant.rs`'s `pStream` at 16.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VersionedStream {
        /// `guidVersion`.
        pub guid_version: Guid = 0 | 0x0,
        /// `pStream`.
        pub stream: crate::Ptr = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xC, no_padding, plain)]
    /// `MULTI_QI` (`objidl.h`): one interface `CoCreateInstanceEx` asks
    /// for. Before: combase `activate.rs` `CoCreateInstanceEx`'s 24-byte
    /// stride, `pIID` at 0, `pItf` at 8 and `hr` at 16.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MultiQi {
        /// `pIID`.
        pub iid: crate::Ptr = 0 | 0x0,
        /// `pItf`.
        pub itf: crate::Ptr = 8 | 0x4,
        /// `hr`.
        pub hr: u32 = 16 | 0x8,
        /// The tail padding, as the program left it (never written).
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x48, no_padding, plain)]
    /// `STATSTG` (`objidl.h`). Before: combase `stream.rs` `stat`, which
    /// zeroed 80 bytes and wrote `type` at 8 and `cbSize` at 16.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StatStg {
        /// `pwcsName`.
        pub name: crate::Ptr = 0 | 0x0,
        /// `type` (`STGTY_*`).
        pub kind: u32 = 8 | 0x4,
        /// The hole before `cbSize`.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0x8,
        /// `cbSize`.
        pub size: u64 = 16 | 0x8,
        pub mtime: FileTime = 24 | 0x10,
        pub ctime: FileTime = 32 | 0x18,
        pub atime: FileTime = 40 | 0x20,
        /// `grfMode`.
        pub mode: u32 = 48 | 0x28,
        /// `grfLocksSupported`.
        pub locks_supported: u32 = 52 | 0x2C,
        pub clsid: Guid = 56 | 0x30,
        /// `grfStateBits`.
        pub state_bits: u32 = 72 | 0x40,
        pub reserved: u32 = 76 | 0x44,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `IClassFactoryVtbl` (`unknwn.h`). Before: combase `activate.rs`
    /// `create_here`'s slot 3 (`CreateInstance`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IClassFactoryVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub create_instance: crate::Ptr = 24 | 0xc,
        pub lock_server: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `ISequentialStreamVtbl` (`objidlbase.h`). Before: combase
    /// `marshal.rs`'s slots 3 (`Read`: `read_objref`, the dispatcher) and
    /// 4 (`Write`: `stream_write`, `s_copyto`, the dispatcher) and
    /// `stream.rs` `copy_to`'s 4.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ISequentialStreamVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub read: crate::Ptr = 24 | 0xc,
        pub write: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `IShellItemVtbl` (`shobjidl.h`): shell32's shell items' vtable,
    /// which shell32 `idl.rs` builds once. Before: a `[u64; 8]` written at
    /// `8 * i`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IShellItemVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub bind_to_handler: crate::Ptr = 24 | 0xc,
        pub get_parent: crate::Ptr = 32 | 0x10,
        pub get_display_name: crate::Ptr = 40 | 0x14,
        pub get_attributes: crate::Ptr = 48 | 0x18,
        pub compare: crate::Ptr = 56 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 168, x86 = 0x54, no_padding, plain)]
    /// `IShellLinkVtbl` (`shobjidl_core.h`): of `IShellLinkW` and
    /// `IShellLinkA`, which differ in their strings only (D1139).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IShellLinkVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_path: crate::Ptr = 24 | 0xc,
        pub get_id_list: crate::Ptr = 32 | 0x10,
        pub set_id_list: crate::Ptr = 40 | 0x14,
        pub get_description: crate::Ptr = 48 | 0x18,
        pub set_description: crate::Ptr = 56 | 0x1c,
        pub get_working_directory: crate::Ptr = 64 | 0x20,
        pub set_working_directory: crate::Ptr = 72 | 0x24,
        pub get_arguments: crate::Ptr = 80 | 0x28,
        pub set_arguments: crate::Ptr = 88 | 0x2c,
        pub get_hotkey: crate::Ptr = 96 | 0x30,
        pub set_hotkey: crate::Ptr = 104 | 0x34,
        pub get_show_cmd: crate::Ptr = 112 | 0x38,
        pub set_show_cmd: crate::Ptr = 120 | 0x3c,
        pub get_icon_location: crate::Ptr = 128 | 0x40,
        pub set_icon_location: crate::Ptr = 136 | 0x44,
        pub set_relative_path: crate::Ptr = 144 | 0x48,
        pub resolve: crate::Ptr = 152 | 0x4c,
        pub set_path: crate::Ptr = 160 | 0x50,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x24, no_padding, plain)]
    /// `IPersistFileVtbl` (`objidl.h`) with `IPersist`'s method (D1139).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPersistFileVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_class_id: crate::Ptr = 24 | 0xc,
        pub is_dirty: crate::Ptr = 32 | 0x10,
        pub load: crate::Ptr = 40 | 0x14,
        pub save: crate::Ptr = 48 | 0x18,
        pub save_completed: crate::Ptr = 56 | 0x1c,
        pub get_cur_file: crate::Ptr = 64 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IGameExplorerVtbl` (`gameux.h`) (D1209).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IGameExplorerVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub add_game: crate::Ptr = 24 | 0xc,
        pub remove_game: crate::Ptr = 32 | 0x10,
        pub update_game: crate::Ptr = 40 | 0x14,
        pub verify_access: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x18, no_padding, plain)]
    /// `IGameExplorer2Vtbl` (`gameux.h`), which derives from `IUnknown`
    /// (D1209).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IGameExplorer2Vtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub install_game: crate::Ptr = 24 | 0xc,
        pub uninstall_game: crate::Ptr = 32 | 0x10,
        pub check_access: crate::Ptr = 40 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 112, x86 = 0x38, no_padding, plain)]
    /// `IStreamVtbl` (`objidlbase.h`). Before: combase `stream.rs`
    /// `rewind`'s slot 5 (`Seek`) and `marshal.rs` `dispatch`'s 5, 6, 8 to
    /// 13.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IStreamVtbl {
        pub sequential: ISequentialStreamVtbl = 0 | 0x0,
        pub seek: crate::Ptr = 40 | 0x14,
        pub set_size: crate::Ptr = 48 | 0x18,
        pub copy_to: crate::Ptr = 56 | 0x1c,
        pub commit: crate::Ptr = 64 | 0x20,
        pub revert: crate::Ptr = 72 | 0x24,
        pub lock_region: crate::Ptr = 80 | 0x28,
        pub unlock_region: crate::Ptr = 88 | 0x2c,
        pub stat: crate::Ptr = 96 | 0x30,
        pub clone: crate::Ptr = 104 | 0x34,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x18, no_padding, plain)]
    /// `IClientSecurityVtbl` (`objidl.h`). Before: combase `marshal.rs`
    /// `CoQueryProxyBlanket`'s slot 3 (`QueryBlanket`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IClientSecurityVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub query_blanket: crate::Ptr = 24 | 0xc,
        pub set_blanket: crate::Ptr = 32 | 0x10,
        pub copy_proxy: crate::Ptr = 40 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `IPropertyStoreVtbl` (`propsys.h`). Before: winmm `com.rs`
    /// `friendly_name`'s `method(store, 5)` (`GetValue`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPropertyStoreVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_count: crate::Ptr = 24 | 0xc,
        pub get_at: crate::Ptr = 32 | 0x10,
        pub get_value: crate::Ptr = 40 | 0x14,
        pub set_value: crate::Ptr = 48 | 0x18,
        pub commit: crate::Ptr = 56 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `FORMATETC` (`objidl.h`): a clipboard format, its target device, its
    /// aspect, its page and the media it may come in. Before: ole32
    /// `dragdrop.rs` `ask_formats`, a zeroed `[u8; 32]` (`cfFormat` at 0,
    /// `dwAspect` 16, `lindex` 20, `tymed` 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FormatEtc {
        /// `CLIPFORMAT cfFormat`.
        pub cf_format: u16 = 0 | 0x0,
        /// The hole before `ptd`; zero.
        pub _pad0: u16 = 2 | 0x2,
        pub _pad1: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `DVTARGETDEVICE *ptd`.
        pub ptd: crate::Ptr = 8 | 0x4,
        /// `DVASPECT_*`.
        pub aspect: u32 = 16 | 0x8,
        pub lindex: i32 = 20 | 0xC,
        /// `TYMED_*`.
        pub tymed: u32 = 24 | 0x10,
        /// The tail padding; zero.
        pub _pad2: [u8; crate::pick(4, 0)] = 28 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xC, no_padding, plain)]
    /// `STGMEDIUM` (`objidl.h`): the medium's type, the union of its
    /// handles, and the object to release in its place. Before: ole32
    /// `lib.rs` `ReleaseStgMedium` (`tymed` at 0, the handle at 8,
    /// `pUnkForRelease` at 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StgMedium {
        /// `TYMED_*`.
        pub tymed: u32 = 0 | 0x0,
        /// The hole before the union, as the program wrote it.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// The union: `hGlobal`, `lpszFileName`, `pstm`, `pstg` or a GDI
        /// handle, as `tymed` says.
        pub handle: crate::Ptr = 8 | 0x4,
        /// `pUnkForRelease`.
        pub unk_for_release: crate::Ptr = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `IDropSourceVtbl` (`oleidl.h`). Before: ole32 `dragdrop.rs`'s
    /// `QUERY_CONTINUE_DRAG` (3) and `GIVE_FEEDBACK` (4) slots.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IDropSourceVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub query_continue_drag: crate::Ptr = 24 | 0xc,
        pub give_feedback: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IDropTargetVtbl` (`oleidl.h`). Before: ole32 `dragdrop.rs`'s
    /// `DRAG_ENTER` (3), `DRAG_OVER` (4), `DRAG_LEAVE` (5) and `DROP` (6)
    /// slots.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IDropTargetVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub drag_enter: crate::Ptr = 24 | 0xc,
        pub drag_over: crate::Ptr = 32 | 0x10,
        pub drag_leave: crate::Ptr = 40 | 0x14,
        pub drop: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 96, x86 = 0x30, no_padding, plain)]
    /// `IDataObjectVtbl` (`objidl.h`). Before: ole32 `dragdrop.rs`'s
    /// `QUERY_GET_DATA` (5) and `ENUM_FORMAT_ETC` (8) slots.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IDataObjectVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_data: crate::Ptr = 24 | 0xc,
        pub get_data_here: crate::Ptr = 32 | 0x10,
        pub query_get_data: crate::Ptr = 40 | 0x14,
        pub get_canonical_format_etc: crate::Ptr = 48 | 0x18,
        pub set_data: crate::Ptr = 56 | 0x1c,
        pub enum_format_etc: crate::Ptr = 64 | 0x20,
        pub d_advise: crate::Ptr = 72 | 0x24,
        pub d_unadvise: crate::Ptr = 80 | 0x28,
        pub enum_d_advise: crate::Ptr = 88 | 0x2c,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `IRunnableObjectVtbl` (`objidl.h`). Before: ole32 `lib.rs`
    /// `OleRun`'s slot 4 (`Run`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IRunnableObjectVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_running_class: crate::Ptr = 24 | 0xc,
        pub run: crate::Ptr = 32 | 0x10,
        pub is_running: crate::Ptr = 40 | 0x14,
        pub lock_running: crate::Ptr = 48 | 0x18,
        pub set_contained_object: crate::Ptr = 56 | 0x1c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn a_descriptor_has_one_bound_per_dimension() {
        assert_eq!(SafeArray::descriptor_size(1), 32);
        assert_eq!(SafeArray::descriptor_size(2), 40);
        assert_eq!(SafeArray::descriptor_size(64), 24 + 8 * 64);
    }

    #[test]
    fn the_prefix_keeps_the_vartype_in_its_last_dword_and_the_iid_in_order() {
        let mut b = [0xAAu8; 16];
        SafeArrayPrefix { vartype: 3, ..Default::default() }.write_to(&mut b);
        assert_eq!(b, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0]);
        let iid: [u8; 16] = core::array::from_fn(|i| i as u8 + 1);
        let p = SafeArrayPrefix::of_iid(iid);
        p.write_to(&mut b);
        assert_eq!(b, iid);
        assert_eq!(p.iid(), iid);
    }

    #[test]
    fn a_variant_keeps_its_value_and_record_info_at_8_and_16() {
        let v = Variant { vt: 36, value: 0x1122, record_info: 0x3344, ..Default::default() };
        let mut b = [0u8; 24];
        v.write_to(&mut b);
        assert_eq!(&b[..2], &[36, 0]);
        assert_eq!(&b[8..10], &[0x22, 0x11]);
        assert_eq!(&b[16..18], &[0x44, 0x33]);
    }

    #[test]
    fn vtable_slots_are_eight_bytes_apart_from_iunknown_s_three() {
        // The slot numbers ole32 used before: IDropSource 3 and 4,
        // IDropTarget 3 to 6, IDataObject 5 and 8, IRunnableObject 4.
        let slot = |off: usize| off / 8;
        assert_eq!(slot(core::mem::offset_of!(IDropSourceVtbl, query_continue_drag)), 3);
        assert_eq!(slot(core::mem::offset_of!(IDropSourceVtbl, give_feedback)), 4);
        assert_eq!(slot(core::mem::offset_of!(IDropTargetVtbl, drop)), 6);
        assert_eq!(slot(core::mem::offset_of!(IDataObjectVtbl, query_get_data)), 5);
        assert_eq!(slot(core::mem::offset_of!(IDataObjectVtbl, enum_format_etc)), 8);
        assert_eq!(slot(core::mem::offset_of!(IRunnableObjectVtbl, run)), 4);
        // combase: IClassFactory 3 and 4, ISequentialStream 3 and 4,
        // IStream 5, 6 and 8 to 13, IClientSecurity 3.
        assert_eq!(slot(core::mem::offset_of!(IClassFactoryVtbl, create_instance)), 3);
        assert_eq!(slot(core::mem::offset_of!(IClassFactoryVtbl, lock_server)), 4);
        assert_eq!(slot(core::mem::offset_of!(ISequentialStreamVtbl, read)), 3);
        assert_eq!(slot(core::mem::offset_of!(ISequentialStreamVtbl, write)), 4);
        assert_eq!(slot(core::mem::offset_of!(IStreamVtbl, seek)), 5);
        assert_eq!(slot(core::mem::offset_of!(IStreamVtbl, set_size)), 6);
        assert_eq!(slot(core::mem::offset_of!(IStreamVtbl, commit)), 8);
        assert_eq!(slot(core::mem::offset_of!(IStreamVtbl, revert)), 9);
        assert_eq!(slot(core::mem::offset_of!(IStreamVtbl, lock_region)), 10);
        assert_eq!(slot(core::mem::offset_of!(IStreamVtbl, unlock_region)), 11);
        assert_eq!(slot(core::mem::offset_of!(IStreamVtbl, stat)), 12);
        assert_eq!(slot(core::mem::offset_of!(IStreamVtbl, clone)), 13);
        assert_eq!(slot(core::mem::offset_of!(IClientSecurityVtbl, query_blanket)), 3);
        // winmm: IPropertyStore 5.
        assert_eq!(slot(core::mem::offset_of!(IPropertyStoreVtbl, get_value)), 5);
    }

    #[test]
    fn a_property_key_has_one_byte_form() {
        let k = PropertyKey {
            fmtid: Guid {
                data1: 0xA45C_254E,
                data2: 0xDF1C,
                data3: 0x4EFD,
                data4: [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
            },
            pid: 14,
        };
        let mut b = [0u8; 20];
        k.write_to(&mut b);
        assert_eq!(k.to_bytes(), b, "the same bytes as Plain");
        assert_eq!(&b[..4], &[0x4E, 0x25, 0x5C, 0xA4]);
        assert_eq!(&b[16..], &[14, 0, 0, 0]);
        assert_eq!(PropertyKey::read_from(&b), Some(k));
    }

    #[test]
    fn a_propvariant_keeps_its_count_in_the_value_s_low_dword() {
        let v = PropVariant { vt: 0x1013, value: 3, data: 0x5566, ..Default::default() };
        let mut b = [0u8; 24];
        v.write_to(&mut b);
        assert_eq!(&b[..2], &[0x13, 0x10]);
        assert_eq!(&b[8..12], &[3, 0, 0, 0]);
        assert_eq!(&b[16..18], &[0x66, 0x55]);
    }
}
