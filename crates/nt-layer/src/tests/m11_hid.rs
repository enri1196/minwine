//! M11 (D942-D944): HID collections over a scripted device and a fake
//! backend: names, the enumeration record, opens, reads, writes, the
//! `IOCTL_HID_*` codes with their bad arguments, an unplugged device, and
//! the XInput twin rule. Calls go through the real decoder over mock memory.

use std::sync::{Arc, Mutex};

use nt_types::hid::{ioctl, record};

use super::*;
use crate::hid::{Backend, Device, Port, ScriptFile, Scripted, TwinKey, Twins};

/// A game pad (report 1: X, Y, 8 buttons; output 2: 3 bytes; feature 3:
/// 4 bytes) and a keyboard (report 4) as two top-level collections.
const PAD: &str = "05 01 09 05 A1 01 85 01 09 30 09 31 15 00 26 FF 00 75 08 95 02 81 02 \
                   05 09 19 01 29 08 15 00 25 01 75 01 95 08 81 02 \
                   85 02 06 00 FF 09 01 15 00 26 FF 00 75 08 95 03 91 02 \
                   85 03 09 02 95 04 B1 02 C0";
const KEYBOARD: &str = "05 01 09 06 A1 01 85 04 05 07 19 E0 29 E7 15 00 25 01 75 01 95 08 81 02 C0";
/// A joystick without report IDs: X, Y (input 2 bytes), output 1 byte.
const PLAIN: &str = "05 01 09 04 A1 01 09 30 09 31 15 00 26 FF 00 75 08 95 02 81 02 \
                     06 00 FF 09 01 95 01 91 02 C0";

fn script(extra: &str) -> String {
    format!(
        "device\nbus 3\nvendor 054c\nproduct 0ce6\nversion 0100\ninterface 3\nmanufacturer Maker\n\
         product-string Pad\nserial AB12\nphys usb-1/input3\ndescriptor {PAD}\ndescriptor {KEYBOARD}\n\
         feature 03 0a 0b 0c 0d\ninput 04 aa\ninput 01 10 20 ff\nstring 7 Seven\n{extra}\
         device\nbus 5\nvendor 054c\nproduct 0ce6\nphys bt-adapter|bt-device\ndescriptor {PLAIN}\ninput 33 44\n"
    )
}

fn hid_t(name: &str, extra: &str) -> T {
    let mut t = T::new(name);
    t.b.set_hid_backend(Arc::new(Scripted::parse(&script(extra)).unwrap()));
    t
}

const PAD_PATH: &str = r"\??\hid#vid_054c&pid_0ce6&mi_03&col01#7&{h}&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
const READ: u32 = acc::GENERIC_READ | acc::SYNCHRONIZE;

impl T {
    /// Record `index` at `BUF`.
    fn hid_record(&mut self, index: u32, len: u32) -> NtStatus {
        self.call(RawCall::new(Sysno::MinwineHidDevice, &[index as u64, BUF, len as u64]))
    }

    fn record_text(&self, at: usize, units: usize) -> Vec<String> {
        let raw = self.m.read_vec(BUF + at as u64, 2 * units).unwrap();
        let u: Vec<u16> = raw.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let end = u.windows(2).position(|w| w == [0, 0]).unwrap_or(u.len());
        u[..end].split(|&x| x == 0).map(String::from_utf16_lossy).filter(|s| !s.is_empty()).collect()
    }

    /// The `\??\` name of collection `index`.
    fn hid_name(&mut self, index: u32) -> String {
        assert_eq!(self.hid_record(index, record::SIZE as u32), NtStatus::SUCCESS);
        let path = self.record_text(record::PATH, record::PATH_UNITS).remove(0);
        format!(r"\??\{}", path.strip_prefix(r"\\?\").unwrap())
    }

    fn hid_open(&mut self, index: u32, access: u32) -> (NtStatus, Handle) {
        let name = self.hid_name(index);
        self.create(0, &name, access, disp::FILE_OPEN, SYNC)
    }

    /// `NtDeviceIoControlFile(h, code, input at BUF+0xA000, output at
    /// BUF+0xB000)`, the output first filled with `out`.
    fn hid_ioctl(&mut self, h: Handle, code: u32, input: &[u8], out: &[u8], out_len: u64) -> NtStatus {
        let (inp, outp) = (BUF + 0xA000, BUF + 0xB000);
        self.m.write(inp, input).unwrap();
        self.m.write(outp, &[0xEE; 64]).unwrap();
        self.m.write(outp, out).unwrap();
        let input_ptr = if input.is_empty() { 0 } else { inp };
        let out_ptr = if out_len == 0 { 0 } else { outp };
        self.call(RawCall::new(
            Sysno::NtDeviceIoControlFile,
            &[h.0, 0, 0, 0, IOSB, code as u64, input_ptr, input.len() as u64, out_ptr, out_len],
        ))
    }

    fn hid_out(&self) -> Vec<u8> {
        self.m.read_vec(BUF + 0xB000, self.info() as usize).unwrap()
    }
}

#[test]
fn collections_are_listed_with_windows_shaped_names() {
    let mut t = hid_t("hid-names", "");
    assert_eq!(t.hid_record(0, record::SIZE as u32), NtStatus::SUCCESS);
    let path = t.record_text(record::PATH, record::PATH_UNITS).remove(0);
    let hash = path.split('#').nth(2).unwrap().split('&').nth(1).unwrap().to_string();
    assert_eq!(hash.len(), 8);
    assert_eq!(path, format!(r"\\?\{}", &PAD_PATH[4..]).replace("{h}", &hash));
    let instance = t.record_text(record::INSTANCE, record::INSTANCE_UNITS).remove(0);
    assert_eq!(instance, format!(r"HID\VID_054C&PID_0CE6&MI_03&COL01\7&{}&0&0000", hash.to_uppercase()));
    assert_eq!(
        t.record_text(record::HARDWARE_IDS, record::HARDWARE_IDS_UNITS),
        [
            r"HID\VID_054C&PID_0CE6&REV_0100&MI_03&Col01",
            r"HID\VID_054C&PID_0CE6&MI_03&Col01",
            r"HID\VID_054C&UP:0001_U:0005",
            "HID_DEVICE_SYSTEM_GAME",
            "HID_DEVICE_UP:0001_U:0005",
            "HID_DEVICE",
        ]
    );
    let word = |t: &T, at: usize| t.m.read_pod::<u16>(GuestPtr::new(BUF + at as u64)).unwrap();
    assert_eq!(
        [
            record::VENDOR,
            record::PRODUCT,
            record::VERSION,
            record::USAGE_PAGE,
            record::USAGE,
            record::BUS,
            record::COLLECTION
        ]
        .map(|a| word(&t, a)),
        [0x054C, 0x0CE6, 0x0100, 1, 5, 3, 1]
    );
    // The keyboard is the second collection; the Bluetooth joystick has one.
    assert_eq!(t.hid_record(1, record::SIZE as u32), NtStatus::SUCCESS);
    assert!(t.record_text(record::PATH, record::PATH_UNITS)[0].contains("&mi_03&col02#7&"));
    assert_eq!(t.hid_record(2, record::SIZE as u32), NtStatus::SUCCESS);
    let bt = t.record_text(record::PATH, record::PATH_UNITS).remove(0);
    assert!(bt.starts_with(r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&0ce6#9&"), "{bt}");
    assert!(bt.ends_with("&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"));
    assert_eq!(word(&t, record::COLLECTION), 0);
    // Past the end, a short record, a NULL record.
    assert_eq!(t.hid_record(3, record::SIZE as u32), NtStatus::NO_MORE_ENTRIES);
    assert_eq!(t.hid_record(0, record::SIZE as u32 - 1), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.call(RawCall::new(Sysno::MinwineHidDevice, &[0, 0, record::SIZE as u64])), NtStatus::ACCESS_VIOLATION);
    // The instance is stable: another layer names it alike.
    let mut u = hid_t("hid-names-2", "");
    assert_eq!(u.hid_record(0, record::SIZE as u32), NtStatus::SUCCESS);
    assert_eq!(u.record_text(record::PATH, record::PATH_UNITS)[0], path);
}

#[test]
fn no_backend_lists_nothing() {
    let mut t = T::new("hid-none");
    assert_eq!(t.hid_record(0, record::SIZE as u32), NtStatus::NO_MORE_ENTRIES);
    let (s, _) = t.create(0, &PAD_PATH.replace("{h}", "00000000"), READ, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn opens_take_any_case_and_access_zero_and_refuse_system_collections() {
    let mut t = hid_t("hid-open", "");
    let name = t.hid_name(0);
    for n in [name.clone(), name.to_uppercase()] {
        let (s, h) = t.create(0, &n, READ, disp::FILE_OPEN, SYNC);
        assert_eq!((s, t.info()), (NtStatus::SUCCESS, created::FILE_OPENED), "{n}");
        t.close(h);
    }
    let (s, h) = t.hid_open(0, acc::SYNCHRONIZE);
    assert_eq!(s, NtStatus::SUCCESS, "access 0");
    // An access-0 handle reads nothing but answers the information codes.
    assert_eq!(t.read(h, 4, None).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_COLLECTION_INFORMATION, &[], &[], 12), NtStatus::SUCCESS);
    // No directory holds it (D1284).
    let work = t.attributes_handle(r"\??\C:\work", SYNC).0.to_le_bytes();
    let own_name = nt_types::file::fsctl::MINWINE_OWN_NAME;
    assert_eq!(t.reparse_ctl(h, own_name, &work, 4), NtStatus::INVALID_DEVICE_REQUEST);
    t.close(h);
    // The keyboard: access 0 only (Learn: the system opens it).
    assert_eq!(t.hid_open(1, READ).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.hid_open(1, acc::GENERIC_WRITE | acc::SYNCHRONIZE).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.hid_open(1, acc::SYNCHRONIZE).0, NtStatus::SUCCESS);
    // An unknown collection, a sub-path.
    let (s, _) = t.create(0, &PAD_PATH.replace("{h}", "00000000"), READ, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND);
    let (s, _) = t.create(0, &format!(r"{name}\x"), READ, disp::FILE_OPEN, SYNC);
    assert_ne!(s, NtStatus::SUCCESS);
}

#[test]
fn a_read_is_one_report_of_the_collection_padded_to_its_length() {
    let mut t = hid_t("hid-read", "");
    let (s, h) = t.hid_open(0, READ);
    assert_eq!(s, NtStatus::SUCCESS);
    // InputReportByteLength is 4: a shorter buffer fails at once.
    assert_eq!(t.read(h, 3, None).0, NtStatus::INVALID_BUFFER_SIZE);
    // The keyboard's report 4 is skipped; report 1 comes, ID first.
    assert_eq!(t.read(h, 64, None), (NtStatus::SUCCESS, vec![1, 0x10, 0x20, 0xFF]));
    // An unnumbered collection's report gets the 0 ID.
    let (s, j) = t.hid_open(2, READ);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.read(j, 3, None), (NtStatus::SUCCESS, vec![0, 0x33, 0x44]));
    // A bad handle, a buffer past the mapping.
    assert_eq!(t.read(Handle(0x7FFC), 4, None).0, NtStatus::INVALID_HANDLE);
    let (s, k) = t.hid_open(0, READ);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(
        t.call(RawCall::new(Sysno::NtReadFile, &[k.0, 0, 0, 0, IOSB, 0x7000_0000, 4, 0, 0])),
        NtStatus::ACCESS_VIOLATION
    );
}

#[test]
fn writes_and_report_requests_check_their_lengths_and_ids() {
    let mut t = hid_t("hid-write", "");
    let (s, h) = t.hid_open(0, RW);
    assert_eq!(s, NtStatus::SUCCESS);
    // OutputReportByteLength is 4.
    assert_eq!(t.write(h, &[2, 1, 2], None), NtStatus::INVALID_BUFFER_SIZE);
    assert_eq!(t.write(h, &[2, 1, 2, 3], None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 4);
    assert_eq!(t.write(h, &[9, 1, 2, 3], None), NtStatus::INVALID_PARAMETER, "not this collection's report");
    // Feature 3 (5 bytes): GET names it in the output's first byte.
    assert_eq!(t.hid_ioctl(h, ioctl::GET_FEATURE, &[], &[3], 5), NtStatus::SUCCESS);
    assert_eq!(t.hid_out(), [3, 0x0A, 0x0B, 0x0C, 0x0D]);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_FEATURE, &[], &[3], 4), NtStatus::INVALID_BUFFER_SIZE);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_FEATURE, &[], &[8], 5), NtStatus::INVALID_PARAMETER);
    // SET replaces it; the input buffer form works too.
    assert_eq!(t.hid_ioctl(h, ioctl::SET_FEATURE, &[], &[3, 1, 2, 3, 4], 5), NtStatus::SUCCESS);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_FEATURE, &[], &[3], 5), NtStatus::SUCCESS);
    assert_eq!(t.hid_out(), [3, 1, 2, 3, 4]);
    assert_eq!(t.hid_ioctl(h, ioctl::SET_FEATURE, &[3, 9, 9, 9, 9], &[], 0), NtStatus::SUCCESS);
    assert_eq!(t.hid_ioctl(h, ioctl::SET_FEATURE, &[], &[3, 1], 2), NtStatus::INVALID_BUFFER_SIZE);
    // Input report 1 on request; output report 2.
    assert_eq!(t.hid_ioctl(h, ioctl::GET_INPUT_REPORT, &[], &[1], 4), NtStatus::SUCCESS);
    assert_eq!(t.hid_out(), [1, 0x10, 0x20, 0xFF]);
    assert_eq!(t.hid_ioctl(h, ioctl::SET_OUTPUT_REPORT, &[], &[2, 7, 7, 7], 4), NtStatus::SUCCESS);
    assert_eq!(t.hid_ioctl(h, ioctl::SET_OUTPUT_REPORT, &[], &[3, 7, 7, 7], 4), NtStatus::INVALID_PARAMETER);
}

#[test]
fn a_write_needs_only_the_length_of_the_report_it_names() {
    // Output reports 5 (4 bytes with its ID) and 6 (9 bytes): the DualSense
    // over Bluetooth writes its 78-byte report 0x31 to a collection whose
    // longest output report is 547 bytes (D946).
    const TWO_OUTPUTS: &str = "05 01 09 05 A1 01 85 01 09 30 15 00 26 FF 00 75 08 95 01 81 02 \
                               85 05 06 00 FF 09 01 95 03 91 02 85 06 09 02 95 08 91 02 C0";
    let mut t = T::new("hid-write-short");
    let script = format!("device\nbus 5\nvendor 054c\nproduct 0ce6\ndescriptor {TWO_OUTPUTS}\n");
    t.b.set_hid_backend(Arc::new(Scripted::parse(&script).unwrap()));
    let (s, h) = t.hid_open(0, RW);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.write(h, &[5, 1, 2, 3], None), NtStatus::SUCCESS, "report 5 at its own length");
    assert_eq!(t.info(), 4);
    assert_eq!(t.write(h, &[5, 1, 2, 3, 0, 0, 0, 0, 0], None), NtStatus::SUCCESS, "at OutputReportByteLength");
    assert_eq!(t.write(h, &[5, 1, 2], None), NtStatus::INVALID_BUFFER_SIZE);
    assert_eq!(t.write(h, &[6, 1, 2, 3], None), NtStatus::INVALID_BUFFER_SIZE, "shorter than report 6");
    assert_eq!(t.write(h, &[6, 1, 2, 3, 4, 5, 6, 7, 8], None), NtStatus::SUCCESS);
    assert_eq!(t.write(h, &[7, 1, 2, 3, 4, 5, 6, 7, 8], None), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.write(h, &[], None), NtStatus::INVALID_BUFFER_SIZE);
}

#[test]
fn information_codes_answer_and_refuse_short_buffers() {
    let mut t = hid_t("hid-info", "");
    let (s, h) = t.hid_open(0, READ);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_COLLECTION_INFORMATION, &[], &[], 12), NtStatus::SUCCESS);
    let info = t.hid_out();
    let size = u32::from_le_bytes(info[..4].try_into().unwrap()) as usize;
    assert_eq!(info[4..], [0, 0, 0x4C, 0x05, 0xE6, 0x0C, 0x00, 0x01]);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_COLLECTION_INFORMATION, &[], &[], 11), NtStatus::INVALID_BUFFER_SIZE);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_COLLECTION_DESCRIPTOR, &[], &[], size as u64), NtStatus::SUCCESS);
    assert_eq!(&t.hid_out()[..8], &hid_descriptor::MAGIC);
    assert_eq!(t.hid_out().len(), size);
    assert_eq!(
        t.hid_ioctl(h, ioctl::GET_COLLECTION_DESCRIPTOR, &[], &[], size as u64 - 1),
        NtStatus::INVALID_BUFFER_SIZE
    );
    // Strings: UTF-16 with the NUL, cut to the buffer.
    let wide = |s: &str| s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    for (code, want) in [
        (ioctl::GET_MANUFACTURER_STRING, "Maker"),
        (ioctl::GET_PRODUCT_STRING, "Pad"),
        (ioctl::GET_SERIALNUMBER_STRING, "AB12"),
    ] {
        assert_eq!(t.hid_ioctl(h, code, &[], &[], 64), NtStatus::SUCCESS);
        assert_eq!(t.hid_out(), wide(want));
    }
    assert_eq!(t.hid_ioctl(h, ioctl::GET_PRODUCT_STRING, &[], &[], 3), NtStatus::SUCCESS);
    assert_eq!(t.hid_out(), wide("P")[..2]);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_INDEXED_STRING, &7u32.to_le_bytes(), &[], 64), NtStatus::SUCCESS);
    assert_eq!(t.hid_out(), wide("Seven"));
    assert_eq!(
        t.hid_ioctl(h, ioctl::GET_INDEXED_STRING, &8u32.to_le_bytes(), &[], 64),
        NtStatus::INVALID_DEVICE_REQUEST
    );
    assert_eq!(t.hid_ioctl(h, ioctl::GET_INDEXED_STRING, &[], &[], 64), NtStatus::INVALID_PARAMETER);
    // The input buffer count: 32 by default, 2 to 512.
    assert_eq!(t.hid_ioctl(h, ioctl::GET_NUM_DEVICE_INPUT_BUFFERS, &[], &[], 4), NtStatus::SUCCESS);
    assert_eq!(t.hid_out(), 32u32.to_le_bytes());
    assert_eq!(t.hid_ioctl(h, ioctl::GET_NUM_DEVICE_INPUT_BUFFERS, &[], &[], 3), NtStatus::INVALID_BUFFER_SIZE);
    for (v, s) in [(1u32, NtStatus::INVALID_PARAMETER), (513, NtStatus::INVALID_PARAMETER), (64, NtStatus::SUCCESS)] {
        assert_eq!(t.hid_ioctl(h, ioctl::SET_NUM_DEVICE_INPUT_BUFFERS, &v.to_le_bytes(), &[], 0), s, "{v}");
    }
    assert_eq!(t.hid_ioctl(h, ioctl::GET_NUM_DEVICE_INPUT_BUFFERS, &[], &[], 4), NtStatus::SUCCESS);
    assert_eq!(t.hid_out(), 64u32.to_le_bytes());
    // An unknown code, a NULL output with a length, an oversized output.
    assert_eq!(t.hid_ioctl(h, 0x000B_0FFC, &[], &[], 4), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.hid_ioctl(h, 0x0039_0004, &[], &[], 4), NtStatus::INVALID_DEVICE_REQUEST);
    let null = t.call(RawCall::new(
        Sysno::NtDeviceIoControlFile,
        &[h.0, 0, 0, 0, IOSB, ioctl::GET_COLLECTION_INFORMATION as u64, 0, 0, 0, 12],
    ));
    assert_eq!(null, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_COLLECTION_INFORMATION, &[], &[], 0x2_0000), NtStatus::INVALID_PARAMETER);
    // A device without strings.
    let (s, j) = t.hid_open(2, READ);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.hid_ioctl(j, ioctl::GET_SERIALNUMBER_STRING, &[], &[], 64), NtStatus::INVALID_DEVICE_REQUEST);
}

#[test]
fn an_unplugged_device_is_not_connected_once_its_queue_is_read() {
    let mut t = hid_t("hid-unplug", "unplug\n");
    let (s, h) = t.hid_open(0, RW);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.read(h, 4, None), (NtStatus::SUCCESS, vec![1, 0x10, 0x20, 0xFF]));
    assert_eq!(t.read(h, 4, None).0, NtStatus::DEVICE_NOT_CONNECTED);
    assert_eq!(t.hid_ioctl(h, ioctl::GET_FEATURE, &[], &[3], 5), NtStatus::DEVICE_NOT_CONNECTED);
    assert_eq!(t.write(h, &[2, 1, 2, 3], None), NtStatus::DEVICE_NOT_CONNECTED);
    // The information codes still answer.
    assert_eq!(t.hid_ioctl(h, ioctl::GET_PRODUCT_STRING, &[], &[], 64), NtStatus::SUCCESS);
}

/// A backend whose device refuses every open, and whose reads end.
#[derive(Debug)]
struct Fake(std::io::ErrorKind);

impl Backend for Fake {
    fn devices(&self) -> Vec<Device> {
        let s = Scripted::parse(&format!("device\nvendor 1234\nproduct 5678\ndescriptor {PLAIN}\n")).unwrap();
        s.devices()
    }

    fn open(&self, _: &Device, _: bool, _: bool) -> std::io::Result<(std::fs::File, Box<dyn Port>)> {
        Err(self.0.into())
    }
}

#[test]
fn a_refused_or_vanished_open_has_windows_statuses() {
    let mut t = T::new("hid-fake");
    t.b.set_hid_backend(Arc::new(Fake(std::io::ErrorKind::PermissionDenied)));
    assert_eq!(t.hid_open(0, READ).0, NtStatus::ACCESS_DENIED);
    t.b.set_hid_backend(Arc::new(Fake(std::io::ErrorKind::NotFound)));
    assert_eq!(t.hid_open(0, READ).0, NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn malformed_scripts_name_their_line() {
    assert_eq!(Scripted::parse("vendor 1").unwrap_err(), "line 1: no device line yet");
    assert!(Scripted::parse("device\nvendor xyz").unwrap_err().starts_with("line 2:"));
    assert!(Scripted::parse("device\nbogus 1").unwrap_err().contains("unknown key"));
    assert!(Scripted::parse("device\ninput 1g").is_err());
}

fn key(sysfs: Option<&str>, vendor: u16, product: u16, serial: Option<&str>) -> TwinKey {
    TwinKey { sysfs: sysfs.map(str::to_string), vendor, product, serial: serial.map(str::to_string) }
}

#[test]
fn twins_hide_a_pad_while_its_collection_is_open_for_reading() {
    let mut t = hid_t("hid-twins", "");
    let twins = t.b.hid_twins();
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let l = lines.clone();
    twins.set_log(Arc::new(move |m: &str| l.lock().unwrap().push(m.to_string())));
    // The scripted pad's identity: vendor, product, serial "AB12".
    twins.pad_added(7, key(None, 0x054C, 0x0CE6, Some("ab:12")));
    let (_, zero) = t.hid_open(0, acc::SYNCHRONIZE);
    assert!(!twins.hidden(7), "an access-0 open hides nothing");
    let (_, a) = t.hid_open(0, READ);
    let (_, b) = t.hid_open(0, READ);
    assert!(twins.hidden(7));
    t.close(a);
    assert!(twins.hidden(7), "until the last reading handle closes");
    t.close(b);
    assert!(!twins.hidden(7));
    t.close(zero);
    let lines = lines.lock().unwrap().clone();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("xinput: pad 054c:0ce6 hidden"));
    assert!(lines[1].starts_with("xinput: pad 054c:0ce6 returned"));
}

#[test]
fn twins_match_by_sysfs_then_serial_then_a_unique_model() {
    let t = Twins::default();
    t.pad_added(1, key(Some("/sys/x/0005:054C:0CE6.0001"), 0x054C, 0x0CE6, None));
    t.pad_added(2, key(Some("/sys/x/0005:054C:0CE6.0002"), 0x054C, 0x0CE6, None));
    let dev = key(Some("/sys/x/0005:054C:0CE6.0002"), 0x054C, 0x0CE6, Some("x"));
    t.opened(&dev);
    assert_eq!((t.hidden(1), t.hidden(2)), (false, true), "by sysfs directory");
    t.closed(&dev);
    // Without sysfs: the serial picks one of two same-model pads.
    let t = Twins::default();
    t.pad_added(1, key(None, 0x054C, 0x0CE6, Some("AA")));
    t.pad_added(2, key(None, 0x054C, 0x0CE6, Some("BB")));
    t.opened(&key(None, 0x054C, 0x0CE6, Some("bb")));
    assert_eq!((t.hidden(1), t.hidden(2)), (false, true), "by serial");
    // Without serials: only a unique model matches.
    let t = Twins::default();
    t.pad_added(1, key(None, 0x054C, 0x0CE6, None));
    t.pad_added(2, key(None, 0x054C, 0x0CE6, None));
    t.opened(&key(None, 0x054C, 0x0CE6, None));
    assert_eq!((t.hidden(1), t.hidden(2)), (false, false), "two of the model: neither");
    t.pad_removed(2);
    t.opened(&key(None, 0x054C, 0x0CE6, None));
    assert!(t.hidden(1), "one of the model");
    // Another model never matches.
    t.pad_added(3, key(None, 0x045E, 0x028E, None));
    assert!(!t.hidden(3));
}

#[test]
fn a_hidden_pad_reads_disconnected_in_xinput_only_while_hidden() {
    use crate::gamepad::{Gamepads, Input, Pad, Power};
    let twins = Arc::new(Twins::default());
    let mut g = Gamepads::default();
    g.set_twins(twins.clone());
    let pad = Pad {
        key: 5,
        name: "pad".into(),
        vendor: 0x054C,
        product: 0x0CE6,
        version: 0x100,
        wireless: true,
        rumble: true,
        power: Power::Wired,
    };
    g.added(pad, &Input::default());
    twins.pad_added(5, key(None, 0x054C, 0x0CE6, None));
    let m = VecMemory::new();
    m.map(OUT, 16);
    m.write(OUT, &[0x34, 0x12, 0x78, 0x56]).unwrap();
    assert_eq!(g.get_state(&m, 0, OUT, false).unwrap().code, 0);
    assert_eq!(g.set_state(&m, 0, OUT).unwrap().code, 0);
    assert_eq!(g.rumble(1).len(), 1, "the vibration is sent");
    let dev = key(None, 0x054C, 0x0CE6, None);
    twins.opened(&dev);
    // ERROR_DEVICE_NOT_CONNECTED; the vibration stops.
    assert_eq!(g.get_state(&m, 0, OUT, false).unwrap().code, 1167);
    assert_eq!(g.set_state(&m, 0, OUT).unwrap().code, 1167);
    assert_eq!(g.rumble(2).first().map(|r| (r.low, r.high)), Some((0, 0)));
    twins.closed(&dev);
    assert_eq!(g.get_state(&m, 0, OUT, false).unwrap().code, 0, "back once the last reader closed");
}

#[test]
fn a_script_file_that_changes_plugs_and_unplugs_its_devices() {
    let path = std::env::temp_dir().join(format!("minwine-hid-{}.txt", std::process::id()));
    let device = |product: u32| format!("device\nproduct {product}\ndescriptor {PLAIN}\n");
    std::fs::write(&path, device(1) + &device(2)).unwrap();
    let script = ScriptFile::open(path.clone()).unwrap();
    let products = || script.devices().iter().map(|d| d.product).collect::<Vec<_>>();
    assert_eq!(products(), [1, 2]);
    std::fs::write(&path, device(2)).unwrap();
    assert_eq!(products(), [2]);
    std::fs::write(&path, "no script").unwrap();
    assert_eq!(products(), [2], "what does not parse changes nothing");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(products(), [2], "nor does a file that is gone");
    assert!(ScriptFile::open(path).is_err());
}
