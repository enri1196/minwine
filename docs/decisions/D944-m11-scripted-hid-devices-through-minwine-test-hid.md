# D944. M11: scripted HID devices through MINWINE_TEST_HID

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1359
- **Superseded by:** —

When minwine's host environment sets `MINWINE_TEST_HID` to a text file,
the NT layer's HID backend is that file's devices
(`nt_layer::hid::Scripted`) instead of the host's hidraw nodes. No real
device is listed or opened then. The file format is in `docs/abi.md` ("HID
test script"). It gives each device a bus, vendor, product, version, USB
interface, strings, a physical path (the instance hash's identity), a
report descriptor, feature reports, queued input reports, indexed strings
and an unplug flag. A bad line is logged as
`hid-test FAIL script: line N: ...`, and the conformance case refuses that
line.

## How a scripted device behaves

Each open makes a `SOCK_DGRAM` socket pair, which keeps report boundaries
as hidraw does. The script's input reports are queued on it. Reads use the
same reactor path as a hidraw node. Writes and output reports are
accepted. `SET_FEATURE` replaces the stored feature report. An unknown
feature ID fails as a stalled request (`EPIPE`). An unplugged device reads
its queue and then reports itself gone (`STATUS_DEVICE_NOT_CONNECTED`).

## Why

Case `m11_hid_scripted` and the nt-layer unit tests need devices with
known descriptors and reports on any host, and must never reach the user's
own devices. This is the same rule as D454's scripted gamepads
(`MINWINE_TEST_GAMEPADS`). The case uses both, to check D943.
