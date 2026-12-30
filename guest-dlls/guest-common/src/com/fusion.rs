//! The global assembly cache's interfaces (`fusion.h`, D1634): Learn's "Fusion
//! Interfaces" has their methods and arguments.

use nt_types::abi::AssemblyInfo;

use super::{Guid, IUnknown, iid, interface};
use crate::ptr::GuestPtr;

/// `FUSION_INSTALL_REFERENCE`, as an argument.
pub enum InstallReference {}

interface! {
    /// `IAssemblyCache`.
    IAssemblyCache(IAssemblyCacheVtbl): IUnknown = iid::IID_IASSEMBLYCACHE {
        3 => uninstall_assembly(
            flags: u32, name: GuestPtr<u16>, reference: GuestPtr<InstallReference>, disposition: GuestPtr<u32>,
        );
        4 => query_assembly_info(flags: u32, name: GuestPtr<u16>, info: GuestPtr<AssemblyInfo>);
        5 => create_assembly_cache_item(
            flags: u32, reserved: GuestPtr<u8>, item: GuestPtr<GuestPtr<IUnknown>>, name: GuestPtr<u16>,
        );
        6 => create_assembly_scavenger(out: GuestPtr<GuestPtr<IUnknown>>);
        7 => install_assembly(flags: u32, file: GuestPtr<u16>, reference: GuestPtr<InstallReference>);
    }

    /// `IAssemblyName`.
    IAssemblyName(IAssemblyNameVtbl): IUnknown = iid::IID_IASSEMBLYNAME {
        3 => set_property(id: u32, from: GuestPtr<u8>, bytes: u32);
        4 => get_property(id: u32, to: GuestPtr<u8>, bytes: GuestPtr<u32>);
        5 => finalize();
        6 => get_display_name(to: GuestPtr<u16>, units: GuestPtr<u32>, parts: u32);
        7 => reserved(
            iid: GuestPtr<Guid>, a: GuestPtr<IUnknown>, b: GuestPtr<IUnknown>, text: GuestPtr<u16>, flags: i64,
            c: GuestPtr<u8>, d: u32, out: GuestPtr<GuestPtr<u8>>,
        );
        8 => get_name(units: GuestPtr<u32>, to: GuestPtr<u16>);
        9 => get_version(high: GuestPtr<u32>, low: GuestPtr<u32>);
        10 => is_equal(other: GuestPtr<IAssemblyName>, parts: u32);
        11 => clone(out: GuestPtr<GuestPtr<IAssemblyName>>);
    }

    /// `IAssemblyEnum`.
    IAssemblyEnum(IAssemblyEnumVtbl): IUnknown = iid::IID_IASSEMBLYENUM {
        3 => get_next_assembly(reserved: GuestPtr<u8>, out: GuestPtr<GuestPtr<IAssemblyName>>, flags: u32);
        4 => reset();
        5 => clone(out: GuestPtr<GuestPtr<IAssemblyEnum>>);
    }
}
