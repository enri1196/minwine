# D942. M11: HID collections in the NT layer, their names, records, codes and setupapi sets (amends D770, D778, D825)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D946, D1359
- **Superseded by:** —

The NT layer owns the HID collections of D940 (`crates/nt-layer/src/hid.rs`,
over `sys::hidraw`). A collection is a file object opened from
`\??\<interface path>`. Its reads and writes behave as a pipe end's: no
offsets, and a read waits for a report on the io_uring reactor, where a
cancel reaches it. `NtDeviceIoControlFile` serves `hidclass.h`'s
`IOCTL_HID_*` codes. A new Broker syscall, 182 `MinwineHidDevice(Index,
Record, Length)`, gives setupapi a record per collection. setupapi lists
the collections as `GUID_DEVINTERFACE_HID` interfaces and
`GUID_DEVCLASS_HIDCLASS` devices; under `DIGCF_ALLCLASSES` they come after
the monitors. hid.dll's `HidD_` functions send the codes. The layouts are
in `docs/abi.md` ("M11 HID collections").

## Documented (Learn, public headers)

- The interface class GUID `{4D1E55B2-F16F-11CF-88CB-001111000030}`, the
  setup class `HIDClass` `{745a17a0-74d3-11d0-b6fe-00a0c90f57da}`, the
  `IOCTL_HID_*` code values, `HID_COLLECTION_INFORMATION` (12 bytes) and
  `HIDD_ATTRIBUTES`.
- A read returns one input report with its report ID first (0 for a
  device without IDs). The buffer must hold `InputReportByteLength`. A
  feature or output report carries its ID in byte 0.
- The input buffer count is 2 to 512, 32 by default
  (`HidD_SetNumInputBuffers`).
- The system opens keyboard and mouse collections exclusively, so an
  application's read or write open of one fails with access denied, and an
  open with access 0 works ("HID Clients Supported in Windows").

## Inferred (not observed yet)

- **Names.** The interface path
  `hid#vid_vvvv&pid_pppp[&mi_ii][&colnn]#7&<hash>&0&<nnnn>#{guid}`, the
  Bluetooth form `{00001124-0000-1000-8000-00805f9b34fb}_vid&0002vvvv_pid&pppp`
  with level 9, the instance id `HID\<base>\7&<hash>&0&<nnnn>`, and the
  hardware id list. They follow the forms of published Windows device
  listings. `<hash>` is minwine's: an FNV-1a hash of the device's physical
  path and unique id, stable across runs. `&mi_ii` appears only when the
  USB interface number is not 0. A device has no compatible ids
  (`SPDRP_COMPATIBLEIDS` is `ERROR_INVALID_DATA`).
- **Properties.** The descriptions by usage ("HID-compliant game
  controller", "HID Keyboard Device", "HID-compliant mouse",
  "HID-compliant consumer control device", "HID-compliant system
  controller", "HID-compliant vendor-defined device", else
  "HID-compliant device") and the manufacturer "(Standard system
  devices)".
- **Statuses.** A buffer shorter than the report is
  `STATUS_INVALID_BUFFER_SIZE` (`ERROR_INVALID_USER_BUFFER`; the mapping
  is added to `RtlNtStatusToDosError`'s table). A collection without
  reports of that kind, an unserved code, or a string the device lacks is
  `STATUS_INVALID_DEVICE_REQUEST`. An unknown report ID or an input buffer
  count outside the range is `STATUS_INVALID_PARAMETER`. A device that is
  gone is `STATUS_DEVICE_NOT_CONNECTED`.
- **Reads and strings.** A report shorter than `InputReportByteLength` is
  padded with zeros. A string longer than the buffer is cut to it, with
  success.
- **hid.dll.** Every refusal of `IOCTL_HID_GET_COLLECTION_INFORMATION`
  gives `ERROR_INVALID_PARAMETER` (D778 observed it for a file's handle;
  the other non-HID handles are inferred). `HidD_FreePreparsedData` of
  anything but a blob is FALSE.
- **Device node numbers.** In setupapi they start at `0x20000` (opaque on
  Windows).

## Consequences

- `files::fast_io`, the lock-free path for synchronous transfers, skips HID
  file objects as it skips pipe ends. Its `pread` cannot read a socket or a
  hidraw node.
- A HID handle is not inherited by a child (`inherit::export_file`
  refuses it, as it refuses a completion port's file).
- hid.dll imports ntdll (`xtask`'s import direction for it is now
  `ntdll.dll`).
- setupapi's monitor answers (D825, D800, D907, D909) are unchanged. The
  device id lists and `CM_Locate_DevNodeW` still give the monitors only.
  `CM_Get_Device_IDW` gives a HID collection's instance id.

## Limits

- Indexed strings come from the scripted devices only: Linux's hidraw has
  no request for a string descriptor by index.
- The input buffer count is stored, not applied: the host queue is the
  kernel's. `IOCTL_HID_FLUSH_QUEUE` drains the descriptor.
- A device with several top-level collections shares one descriptor. A
  read skips the other collections' reports, so readiness can wake a
  reader for a report that is not its own; it then waits again.
- The list is taken again at setupapi's first record (index 0). A hotplug
  during an enumeration can shift indices.
