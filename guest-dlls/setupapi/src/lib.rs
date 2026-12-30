//! Our setupapi.dll (M10 slice 4, D764; D825): the device-interface
//! enumeration DXVK 3.2.1 imports. DXVK lists `GUID_DEVINTERFACE_MONITOR`
//! interfaces to find a monitor's `EDID` registry value.
//!
//! D825: the monitors are devices. A set of monitor interfaces
//! (`GUID_DEVINTERFACE_MONITOR` with `DIGCF_DEVICEINTERFACE`), of the
//! monitor setup class (`GUID_DEVCLASS_MONITOR`) or of all classes holds
//! one device per monitor, in display device order, from user32's monitor
//! device operation (`MONITOR_DEVICE`); any other set is empty, as before.
//!
//! D942 (M11): the host's HID collections are devices too. A set of HID
//! interfaces (`GUID_DEVINTERFACE_HID` with `DIGCF_DEVICEINTERFACE`), of the
//! HID setup class (`GUID_DEVCLASS_HIDCLASS`) or of all classes holds one
//! device per collection, from the NT layer's `MinwineHidDevice` records,
//! after the monitors in a set of all classes. Their interface path,
//! instance id and hardware ids are the record's (Windows' forms, inferred
//! from published device listings); their description follows the
//! collection's usage, their class is `HIDClass` and their manufacturer
//! `(Standard system devices)` (inferred likewise); they have no
//! compatible ids and no hardware key here. `CM_Get_Device_IDW` gives their
//! instance ids; cfgmgr32's id lists and `CM_Locate_DevNodeW` still list
//! the monitors only (D909).
//!
//! - `SetupDiEnumDeviceInterfaces` and `SetupDiEnumDeviceInfo` list them,
//!   then end with `ERROR_NO_MORE_ITEMS` (Learn);
//! - `SetupDiGetDeviceInterfaceDetailW` gives the interface's device path
//!   (`\\?\DISPLAY#ABC1234#<instance>#{e6f07b5f-...}`, the form Learn
//!   gives `EnumDisplayDevices`' `EDD_GET_DEVICE_INTERFACE_NAME`) and the
//!   device; a short buffer is `ERROR_INSUFFICIENT_BUFFER` with the size;
//! - `SetupDiOpenDevRegKey` opens the device's hardware key (`DIREG_DEV`),
//!   `Enum\<instance id>\Device Parameters`, which holds the monitor's
//!   `EDID` in memory (the NT layer's device keys); a monitor without an
//!   EDID has none (`ERROR_KEY_DOES_NOT_EXIST`, inferred), nor has any
//!   device a software key here;
//! - `SetupDiGetDeviceInstanceIdW` gives `DISPLAY\<model>\<instance>`;
//! - `SetupDiGetDeviceRegistryPropertyA/W` gives the description, hardware
//!   and compatible ids, class, class GUID and manufacturer that Windows'
//!   `monitor.inf` gives a monitor (inferred from published device
//!   listings); another property is `ERROR_INVALID_DATA`.
//!
//! - `SetupDiDestroyDeviceInfoList` frees the set.
//!
//! A set has the devices there were when it was made (D1359): one that is
//! plugged in or out later changes no set, only the next one. A device keeps its
//! number (`DevInst`) while the process runs.
//!
//! A handle that is no set of this DLL's is `ERROR_INVALID_HANDLE`
//! (inferred); so are the errors of a device or interface the set does not
//! have (`ERROR_INVALID_PARAMETER`).
//!
//! M11 (D800): a target program lists `GUID_DEVINTERFACE_MONITOR`
//! devices through the ANSI `SetupDiGetClassDevsA` (flags `DIGCF_PRESENT |
//! DIGCF_DEVICEINTERFACE`) and `SetupDiEnumDeviceInfo`, then asks each
//! device for registry properties and its instance id: the same devices.

//!
//! - [`di`]: the `SetupDi*` functions and `SetupGetInfDriverStoreLocationW`;
//!   [`cm`]: the `CM_*` functions; [`classes`]: the setup classes' names;
//! - [`set`]: the sets and their handles; [`device`]: the devices and their
//!   properties; [`node`]: their numbers;
//! - [`text`], [`error`], [`ptr`]: the program's strings, what the functions
//!   answer, and the program's memory.
//!
//! D1629 (M11): INF files and cabinets, for installers.
//!
//! - [`inffile`]: open INFs and their lines; [`install`]: an install section
//!   carried out, with [`queue`] for its files and [`registry`] for its keys;
//!   [`cabinet`]: `SetupIterateCabinet`;
//! - [`table`]: their handles; [`units`]: text; [`files`]: the files themselves.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod cabinet;
mod classes;
mod cm;
mod device;
mod di;
mod error;
mod files;
mod imports;
mod inffile;
mod install;
mod node;
mod ptr;
mod queue;
mod registry;
mod set;
mod table;
mod text;
mod units;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();
