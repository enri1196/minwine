//! Structured storage, property sets and what can be made persistent (D1482):
//! `objidl.h` and `propidlbase.h`. The order of the methods, their arguments
//! and the IIDs are those of Microsoft's `windows` crate 0.62.2.

use nt_types::abi::{FileTime, PropSpec, PropVariant, StatPropSetStg, StatPropStg, StatStg};

use super::{Guid, IStream, IUnknown, enumerators, iid, interface};
use crate::ptr::GuestPtr;

interface! {
    /// `ILockBytes` (`objidl.h`): the bytes under a compound file.
    ILockBytes(ILockBytesVtbl): IUnknown = iid::IID_ILOCKBYTES {
        3 => read_at(at: u64, data: GuestPtr<u8>, len: u32, read: GuestPtr<u32>);
        4 => write_at(at: u64, data: GuestPtr<u8>, len: u32, written: GuestPtr<u32>);
        5 => flush();
        6 => set_size(size: u64);
        7 => lock_region(at: u64, len: u64, kind: u32);
        8 => unlock_region(at: u64, len: u64, kind: u32);
        9 => stat(out: GuestPtr<StatStg>, flag: u32);
    }

    /// `IStorage` (`objidl.h`). An `SNB` is an array of names with a NULL at
    /// its end.
    IStorage(IStorageVtbl): IUnknown = iid::IID_ISTORAGE {
        3 => create_stream(name: GuestPtr<u16>, mode: u32, r1: u32, r2: u32, out: GuestPtr<GuestPtr<IStream>>);
        4 => open_stream(
            name: GuestPtr<u16>, r1: GuestPtr<u8>, mode: u32, r2: u32, out: GuestPtr<GuestPtr<IStream>>,
        );
        5 => create_storage(name: GuestPtr<u16>, mode: u32, r1: u32, r2: u32, out: GuestPtr<GuestPtr<IStorage>>);
        6 => open_storage(
            name: GuestPtr<u16>, priority: GuestPtr<IStorage>, mode: u32, exclude: GuestPtr<GuestPtr<u16>>, r1: u32,
            out: GuestPtr<GuestPtr<IStorage>>,
        );
        7 => copy_to(
            count: u32, exclude_iids: GuestPtr<Guid>, exclude: GuestPtr<GuestPtr<u16>>, to: GuestPtr<IStorage>,
        );
        8 => move_element_to(name: GuestPtr<u16>, to: GuestPtr<IStorage>, new_name: GuestPtr<u16>, flags: u32);
        9 => commit(flags: u32);
        10 => revert();
        11 => enum_elements(r1: u32, r2: GuestPtr<u8>, r3: u32, out: GuestPtr<GuestPtr<IEnumSTATSTG>>);
        12 => destroy_element(name: GuestPtr<u16>);
        13 => rename_element(name: GuestPtr<u16>, new_name: GuestPtr<u16>);
        14 => set_element_times(
            name: GuestPtr<u16>, created: GuestPtr<FileTime>, accessed: GuestPtr<FileTime>,
            modified: GuestPtr<FileTime>,
        );
        15 => set_class(clsid: GuestPtr<Guid>);
        16 => set_state_bits(bits: u32, mask: u32);
        17 => stat(out: GuestPtr<StatStg>, flag: u32);
    }

    /// `IRootStorage` (`objidl.h`).
    IRootStorage(IRootStorageVtbl): IUnknown = iid::IID_IROOTSTORAGE {
        3 => switch_to_file(file: GuestPtr<u16>);
    }

    /// `IPropertyStorage` (`propidlbase.h`).
    IPropertyStorage(IPropertyStorageVtbl): IUnknown = iid::IID_IPROPERTYSTORAGE {
        3 => read_multiple(count: u32, specs: GuestPtr<PropSpec>, out: GuestPtr<PropVariant>);
        4 => write_multiple(count: u32, specs: GuestPtr<PropSpec>, values: GuestPtr<PropVariant>, first_name: u32);
        5 => delete_multiple(count: u32, specs: GuestPtr<PropSpec>);
        6 => read_property_names(count: u32, ids: GuestPtr<u32>, out: GuestPtr<GuestPtr<u16>>);
        7 => write_property_names(count: u32, ids: GuestPtr<u32>, names: GuestPtr<GuestPtr<u16>>);
        8 => delete_property_names(count: u32, ids: GuestPtr<u32>);
        9 => commit(flags: u32);
        10 => revert();
        11 => enumerate(out: GuestPtr<GuestPtr<IEnumSTATPROPSTG>>);
        12 => set_times(created: GuestPtr<FileTime>, accessed: GuestPtr<FileTime>, modified: GuestPtr<FileTime>);
        13 => set_class(clsid: GuestPtr<Guid>);
        14 => stat(out: GuestPtr<StatPropSetStg>);
    }

    /// `IPropertySetStorage` (`propidlbase.h`).
    IPropertySetStorage(IPropertySetStorageVtbl): IUnknown = iid::IID_IPROPERTYSETSTORAGE {
        3 => create(
            fmtid: GuestPtr<Guid>, clsid: GuestPtr<Guid>, flags: u32, mode: u32,
            out: GuestPtr<GuestPtr<IPropertyStorage>>,
        );
        4 => open(fmtid: GuestPtr<Guid>, mode: u32, out: GuestPtr<GuestPtr<IPropertyStorage>>);
        5 => delete(fmtid: GuestPtr<Guid>);
        6 => enumerate(out: GuestPtr<GuestPtr<IEnumSTATPROPSETSTG>>);
    }

    /// `IPersist` (`objidl.h`).
    IPersist(IPersistVtbl): IUnknown = iid::IID_IPERSIST {
        3 => get_class_id(out: GuestPtr<Guid>);
    }

    /// `IPersistStream` (`objidl.h`). `IsDirty` answers `S_OK` for yes; `Load`
    /// is `load_from`, as an atomic's pointer has a `load` of its own.
    IPersistStream(IPersistStreamVtbl): IPersist = iid::IID_IPERSISTSTREAM {
        4 => is_dirty();
        5 => load_from(stream: GuestPtr<IStream>);
        6 => save(stream: GuestPtr<IStream>, clear_dirty: u32);
        7 => get_size_max(out: GuestPtr<u64>);
    }

    /// `IPersistStorage` (`objidl.h`).
    IPersistStorage(IPersistStorageVtbl): IPersist = iid::IID_IPERSISTSTORAGE {
        4 => is_dirty();
        5 => init_new(storage: GuestPtr<IStorage>);
        6 => load_from(storage: GuestPtr<IStorage>);
        7 => save(storage: GuestPtr<IStorage>, same_as_load: u32);
        8 => save_completed(storage: GuestPtr<IStorage>);
        9 => hands_off_storage();
    }

    /// `IPersistFile` (`objidl.h`).
    IPersistFile(IPersistFileVtbl): IPersist = iid::IID_IPERSISTFILE {
        4 => is_dirty();
        5 => load_from(file: GuestPtr<u16>, mode: u32);
        6 => save(file: GuestPtr<u16>, remember: u32);
        7 => save_completed(file: GuestPtr<u16>);
        8 => get_cur_file(out: GuestPtr<GuestPtr<u16>>);
    }
}

enumerators! {
    /// `IEnumSTATSTG` (`objidl.h`): the elements of a storage.
    IEnumSTATSTG(IEnumSTATSTGVtbl) of StatStg = iid::IID_IENUMSTATSTG;
    /// `IEnumSTATPROPSTG` (`propidlbase.h`): the properties of a set.
    IEnumSTATPROPSTG(IEnumSTATPROPSTGVtbl) of StatPropStg = iid::IID_IENUMSTATPROPSTG;
    /// `IEnumSTATPROPSETSTG` (`propidlbase.h`): the property sets of a storage.
    IEnumSTATPROPSETSTG(IEnumSTATPROPSETSTGVtbl) of StatPropSetStg = iid::IID_IENUMSTATPROPSETSTG;
}
