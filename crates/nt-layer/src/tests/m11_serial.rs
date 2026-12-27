//! M11 (D1305): serial ports. The port is a pseudoterminal the test makes, so
//! no real one is opened. Covers which files are ports, every code with its bad
//! arguments, and what a pseudoterminal has not; the reactor's tests
//! (`runtime`, `io/tests/serial.rs`) cover requests that wait.

use std::fs::File;
use std::io::Read;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};

use nt_types::serial::{
    CommProp, SerialChars, SerialHandflow, SerialLineControl, SerialQueueSize, SerialStatus, SerialTimeouts, event,
    handflow, ioctl, prop, purge,
};

use super::*;

const IN: u64 = BUF + 0xA000;
const RESULT: u64 = BUF + 0xB000;

/// The guest's name of a host path.
fn dos(host: &std::path::Path) -> String {
    format!(r"\??\Z:{}", host.to_str().unwrap().replace('/', "\\"))
}

fn slave_path(slave: &OwnedFd) -> PathBuf {
    std::fs::read_link(format!("/proc/self/fd/{}", slave.as_raw_fd())).unwrap()
}

/// A port opened for the program, its other end and its slave.
fn port(name: &str) -> (T, Handle, File, OwnedFd) {
    let mut t = T::new(name);
    let pty = sys::tty::open_pty().unwrap();
    let (s, h) = t.create(0, &dos(&slave_path(&pty.slave)), RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    (t, h, pty.master.into(), pty.slave)
}

impl T {
    fn serial(&mut self, h: Handle, code: u32, input: &[u8], out: u64) -> NtStatus {
        self.m.write(IN, input).unwrap();
        let (from, to) = (if input.is_empty() { 0 } else { IN }, if out == 0 { 0 } else { RESULT });
        let args = [h.0, 0, 0, 0, IOSB, code.into(), from, input.len() as u64, to, out];
        self.call(RawCall::new(Sysno::NtDeviceIoControlFile, &args))
    }

    fn serial_set<P: Plain>(&mut self, h: Handle, code: u32, v: &P) -> NtStatus {
        let mut b = vec![0; P::SIZE];
        v.write_to(&mut b);
        self.serial(h, code, &b, 0)
    }

    fn serial_get<P: Plain>(&mut self, h: Handle, code: u32) -> P {
        assert_eq!(self.serial(h, code, &[], P::SIZE as u64), NtStatus::SUCCESS, "{code:#x}");
        assert_eq!(self.info(), P::SIZE as u64);
        P::read_from(&self.m.read_vec(RESULT, P::SIZE).unwrap()).unwrap()
    }
}

#[test]
fn only_a_free_terminal_is_a_port_and_the_rest_is_refused_as_before() {
    let mut t = T::new("serial-open");
    let pty = sys::tty::open_pty().unwrap();
    let port = dos(&slave_path(&pty.slave));
    let fifo = t._dirs.path("work/fifo");
    assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let socket = std::os::unix::net::UnixListener::bind(t._dirs.path("work/socket")).unwrap();
    for name in [r"\??\Z:\dev\null", r"\??\Z:\dev\zero", r"\??\C:\work\fifo", r"\??\C:\work\socket"] {
        for d in [disp::FILE_OPEN, disp::FILE_OPEN_IF, disp::FILE_OVERWRITE, disp::FILE_OVERWRITE_IF] {
            assert_eq!(t.create(0, name, RW, d, SYNC).0, NtStatus::ACCESS_DENIED, "{name} {d}");
        }
    }
    drop(socket);
    // A port has nothing to cut off, and is no directory.
    assert_eq!(t.create(0, &port, RW, disp::FILE_OVERWRITE, SYNC).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.create(0, &port, RW, disp::FILE_OPEN, SYNC | opt::FILE_DIRECTORY_FILE).0, NtStatus::ACCESS_DENIED);
    // Every other open of the file system refuses it still.
    let vfs = t._dirs.vfs();
    let path = vfs::NtPath::File {
        root: vfs::Root::Z,
        components: slave_path(&pty.slave).to_str().unwrap()[1..].split('/').map(Into::into).collect(),
        trailing_separator: false,
    };
    let mode = vfs::OpenMode {
        read: true,
        write: false,
        disposition: disp::FILE_OPEN,
        directory: false,
        non_directory: true,
        keep_name: false,
    };
    assert_eq!(vfs.open(&path, &mode).map(|_| ()), Err(NtStatus::ACCESS_DENIED));
    // It is one, once.
    let (s, h) = t.create(0, &port, RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.create(0, &port, RW, disp::FILE_OPEN, SYNC).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    let (s, h) = t.create(0, &port, RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.close(h), NtStatus::SUCCESS);
}

impl T {
    /// What the user does to give the prefix a port (D1412).
    fn configure(&mut self, name: &str, host: &std::path::Path) {
        use ::registry::{HiveKind, ROOT, utf16};
        let hive = crate::registry::HiveRef::Store(HiveKind::Machine);
        let data: Vec<u8> = host.to_str().unwrap().encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        self.b
            .registry
            .write(hive, |t| {
                let mut key = ROOT;
                for part in ["SOFTWARE", "minwine", "SerialPorts"] {
                    key = t.create_key(key, &utf16(part), None, 0)?.0;
                }
                t.set_value(key, &utf16(name), 1, &data)
            })
            .unwrap();
    }
}

/// D1412. `/dev/full` stands for a real port: no hardware is behind it and
/// nothing else opens it, so the host can say whether it was opened.
#[test]
fn a_device_the_user_did_not_give_the_prefix_is_refused_and_not_even_opened() {
    let mut t = T::new("serial-closed");
    std::os::unix::fs::symlink("/dev/full", t._dirs.path("work/link")).unwrap();
    std::os::unix::fs::symlink("/dev", t._dirs.path("work/devices")).unwrap();
    const IN_OPEN: u32 = 0x20;
    let opens = sys::notify::inotify_nonblocking().unwrap();
    sys::notify::watch(&opens, std::path::Path::new("/dev/full"), IN_OPEN).unwrap();
    for name in [r"\??\Z:\dev\full", r"\??\Z:\DEV\Full", r"\??\C:\work\link", r"\??\C:\work\devices\full"] {
        for d in [disp::FILE_OPEN, disp::FILE_OPEN_IF, disp::FILE_OVERWRITE_IF] {
            assert_eq!(t.create(0, name, RW, d, SYNC).0, NtStatus::ACCESS_DENIED, "{name} {d}");
        }
    }
    let mut seen = Vec::new();
    sys::notify::read_events(&opens, &mut seen).unwrap();
    assert_eq!(seen, []);
}

/// D1415. A FIFO and a socket stand for the nodes of devices that somebody
/// made outside `/dev`: what they are is known without opening them.
#[test]
fn what_is_no_file_is_refused_unopened_wherever_it_is() {
    let mut t = T::new("nodes-closed");
    let dir = t._dirs.path("work");
    std::fs::create_dir(dir.join("deep")).unwrap();
    let nodes = [dir.join("fifo"), dir.join("deep/fifo"), dir.join("deep/socket")];
    for fifo in &nodes[..2] {
        assert!(std::process::Command::new("mkfifo").arg(fifo).status().unwrap().success());
    }
    let _socket = std::os::unix::net::UnixListener::bind(&nodes[2]).unwrap();
    std::os::unix::fs::symlink(&nodes[1], dir.join("link")).unwrap();
    const IN_OPEN: u32 = 0x20;
    let opens = sys::notify::inotify_nonblocking().unwrap();
    for n in &nodes {
        sys::notify::watch(&opens, n, IN_OPEN).unwrap();
    }
    for name in ["fifo", r"deep\fifo", r"deep\FIFO", r"deep\socket", "link"] {
        for d in [disp::FILE_OPEN, disp::FILE_OPEN_IF, disp::FILE_OVERWRITE_IF] {
            let name = format!(r"\??\C:\work\{name}");
            assert_eq!(t.create(0, &name, RW, d, SYNC).0, NtStatus::ACCESS_DENIED, "{name} {d}");
        }
    }
    let mut seen = Vec::new();
    sys::notify::read_events(&opens, &mut seen).unwrap();
    assert_eq!(seen, []);
}

#[test]
fn only_a_port_of_the_prefix_and_a_pseudoterminal_may_be_opened() {
    use std::os::unix::fs::MetadataExt;
    let mut t = T::new("serial-given");
    // The other tests share the store beside their directories.
    t.b.registry = crate::registry::Registry::new(Some(t._dirs.path("prefix")));
    let full = std::fs::metadata("/dev/full").unwrap().rdev();
    let pty = sys::tty::open_pty().unwrap();
    let slave = slave_path(&pty.slave);
    let r = &mut t.b.registry;
    assert!(!serial::may_open(r, full));
    assert!(serial::may_open(r, std::fs::metadata(&slave).unwrap().rdev()));
    // Its name is nobody's yet.
    assert_eq!(t.create(0, r"\??\COM7", RW, disp::FILE_OPEN, SYNC).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    t.configure("COM3", std::path::Path::new("/dev/full"));
    t.configure("COM7", &slave);
    t.configure("COM8", std::path::Path::new("/dev/../dev/full"));
    t.configure("COM9", std::path::Path::new("/dev/minwine-no-such-port"));
    t.configure("NOPORT", &slave);
    assert!(serial::may_open(&mut t.b.registry, full));
    for name in [r"\??\COM8", r"\??\COM9", r"\??\COM70"] {
        assert_eq!(t.create(0, name, RW, disp::FILE_OPEN, SYNC).0, NtStatus::OBJECT_NAME_NOT_FOUND, "{name}");
    }
    assert_ne!(t.create(0, r"\??\NOPORT", RW, disp::FILE_OPEN, SYNC).0, NtStatus::SUCCESS);
    for name in [r"\??\COM7", r"\DosDevices\com7", r"\GLOBAL??\Com7"] {
        let (s, h) = t.create(0, name, RW, disp::FILE_OPEN, SYNC);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        assert_eq!(t.serial(h, ioctl::GET_BAUD_RATE, &[], 4), NtStatus::SUCCESS);
        assert_eq!(t.close(h), NtStatus::SUCCESS);
    }
}

#[test]
fn settings_read_back_and_bad_ones_change_nothing() {
    let (mut t, h, _device, _slave) = port("serial-settings");
    assert_eq!(t.serial_set(h, ioctl::SET_BAUD_RATE, &57_600u32), NtStatus::SUCCESS);
    assert_eq!(t.serial_set(h, ioctl::SET_BAUD_RATE, &0u32), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.serial_get::<u32>(h, ioctl::GET_BAUD_RATE), 57_600);

    let line = |stop_bits, parity, word_length| SerialLineControl { stop_bits, parity, word_length };
    assert_eq!(t.serial_set(h, ioctl::SET_LINE_CONTROL, &line(2, 0, 8)), NtStatus::SUCCESS);
    for bad in [line(3, 0, 8), line(0, 5, 8), line(0, 0, 4), line(0, 0, 9), line(1, 0, 8), line(2, 0, 5)] {
        assert_eq!(t.serial_set(h, ioctl::SET_LINE_CONTROL, &bad), NtStatus::INVALID_PARAMETER, "{bad:?}");
    }
    assert_eq!(t.serial_get::<SerialLineControl>(h, ioctl::GET_LINE_CONTROL), line(2, 0, 8));

    let chars = SerialChars { eof: 1, error: 2, break_char: 3, event: 4, xon: 5, xoff: 6 };
    assert_eq!(t.serial_set(h, ioctl::SET_CHARS, &chars), NtStatus::SUCCESS);
    assert_eq!(t.serial_set(h, ioctl::SET_CHARS, &SerialChars { xoff: 5, ..chars }), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.serial_get::<SerialChars>(h, ioctl::GET_CHARS), chars);

    let flow = SerialHandflow {
        control: handflow::DTR_CONTROL | handflow::CTS_HANDSHAKE,
        replace: handflow::RTS_HANDSHAKE | handflow::AUTO_TRANSMIT | handflow::AUTO_RECEIVE | handflow::NULL_STRIPPING,
        xon_limit: 100,
        xoff_limit: 200,
    };
    assert_eq!(t.serial_set(h, ioctl::SET_HANDFLOW, &flow), NtStatus::SUCCESS);
    let bad = [
        SerialHandflow { control: handflow::DTR_MASK, ..flow },
        SerialHandflow { control: 4, ..flow },
        SerialHandflow { replace: 0x20, ..flow },
        SerialHandflow { xon_limit: -1, ..flow },
        SerialHandflow { xoff_limit: 1 << 24, ..flow },
    ];
    for f in bad {
        assert_eq!(t.serial_set(h, ioctl::SET_HANDFLOW, &f), NtStatus::INVALID_PARAMETER, "{f:?}");
    }
    // What the host's ports cannot do.
    let not = [
        SerialHandflow { control: handflow::DSR_HANDSHAKE, ..flow },
        SerialHandflow { control: handflow::DCD_HANDSHAKE, ..flow },
        SerialHandflow { control: handflow::DSR_SENSITIVITY, ..flow },
        SerialHandflow { control: handflow::ERROR_ABORT, ..flow },
        SerialHandflow { control: handflow::DTR_HANDSHAKE, ..flow },
        SerialHandflow { control: handflow::DTR_CONTROL, ..flow },
        SerialHandflow { replace: handflow::ERROR_CHAR, ..flow },
        SerialHandflow { replace: handflow::TRANSMIT_TOGGLE, ..flow },
    ];
    for f in not {
        assert_eq!(t.serial_set(h, ioctl::SET_HANDFLOW, &f), NtStatus::NOT_SUPPORTED, "{f:?}");
    }
    assert_eq!(t.serial_get::<SerialHandflow>(h, ioctl::GET_HANDFLOW), flow);

    let times = SerialTimeouts { read_interval: 1, read_multiplier: 2, read_constant: 3, ..Default::default() };
    assert_eq!(t.serial_set(h, ioctl::SET_TIMEOUTS, &times), NtStatus::SUCCESS);
    let all = SerialTimeouts {
        read_interval: u32::MAX,
        read_multiplier: u32::MAX,
        read_constant: u32::MAX,
        ..Default::default()
    };
    assert_eq!(t.serial_set(h, ioctl::SET_TIMEOUTS, &all), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.serial_get::<SerialTimeouts>(h, ioctl::GET_TIMEOUTS), times);

    assert_eq!(t.serial_set(h, ioctl::SET_WAIT_MASK, &event::RXFLAG), NtStatus::SUCCESS);
    assert_eq!(t.serial_set(h, ioctl::SET_WAIT_MASK, &0x2000u32), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.serial_get::<u32>(h, ioctl::GET_WAIT_MASK), event::RXFLAG);

    let queue = |input| SerialQueueSize { input, output: 0 };
    assert_eq!(t.serial_set(h, ioctl::SET_QUEUE_SIZE, &queue(10_000)), NtStatus::SUCCESS);
    assert_eq!(t.serial_set(h, ioctl::SET_QUEUE_SIZE, &queue(u32::MAX)), NtStatus::INSUFFICIENT_RESOURCES);
    let p: CommProp = t.serial_get(h, ioctl::GET_PROPERTIES);
    assert_eq!((p.packet_length, p.rx_queue, p.subtype), (64, 10_000, prop::RS232));
    assert_eq!(p.capabilities & (prop::DTRDSR | prop::RTSCTS | prop::CD), 0, "no modem lines");
}

#[test]
fn short_buffers_unknown_codes_and_missing_lines_are_refused() {
    let (mut t, h, _device, _slave) = port("serial-bad");
    let outputs = [
        (ioctl::GET_BAUD_RATE, 4),
        (ioctl::GET_LINE_CONTROL, 3),
        (ioctl::GET_TIMEOUTS, 20),
        (ioctl::GET_CHARS, 6),
        (ioctl::GET_HANDFLOW, 16),
        (ioctl::GET_WAIT_MASK, 4),
        (ioctl::GET_PROPERTIES, 64),
        (ioctl::GET_COMMSTATUS, 20),
    ];
    for (code, size) in outputs {
        for short in [0, 1, size - 1] {
            assert_eq!(t.serial(h, code, &[], short), NtStatus::BUFFER_TOO_SMALL, "{code:#x} {short}");
        }
        assert_eq!(t.serial(h, code, &[], size + 9), NtStatus::SUCCESS, "{code:#x}");
        assert_eq!(t.info(), size);
        // A length without a buffer.
        let args = [h.0, 0, 0, 0, IOSB, code.into(), 0, 0, 0, size];
        assert_eq!(t.call(RawCall::new(Sysno::NtDeviceIoControlFile, &args)), NtStatus::INVALID_PARAMETER);
    }
    let inputs = [
        (ioctl::SET_BAUD_RATE, 4),
        (ioctl::SET_LINE_CONTROL, 3),
        (ioctl::SET_TIMEOUTS, 20),
        (ioctl::SET_CHARS, 6),
        (ioctl::SET_HANDFLOW, 16),
        (ioctl::SET_WAIT_MASK, 4),
        (ioctl::SET_QUEUE_SIZE, 8),
        (ioctl::PURGE, 4),
        (ioctl::IMMEDIATE_CHAR, 1),
    ];
    for (code, size) in inputs {
        assert_eq!(t.serial(h, code, &vec![0; size - 1], 0), NtStatus::BUFFER_TOO_SMALL, "{code:#x}");
    }
    assert_eq!(t.serial_set(h, ioctl::PURGE, &0u32), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.serial_set(h, ioctl::PURGE, &0x10u32), NtStatus::INVALID_PARAMETER);
    // A pseudoterminal has no modem lines and no break.
    for code in [ioctl::GET_MODEMSTATUS, ioctl::GET_DTRRTS] {
        assert_eq!(t.serial(h, code, &[], 4), NtStatus::INVALID_DEVICE_REQUEST, "{code:#x}");
    }
    let lines = [ioctl::SET_DTR, ioctl::CLR_DTR, ioctl::SET_RTS, ioctl::CLR_RTS];
    for code in lines.into_iter().chain([ioctl::SET_BREAK_ON, ioctl::SET_BREAK_OFF, ioctl::RESET_DEVICE, 0x1B_0190]) {
        assert_eq!(t.serial(h, code, &[], 0), NtStatus::INVALID_DEVICE_REQUEST, "{code:#x}");
    }
    // A wait: a short buffer, no mask.
    assert_eq!(t.serial(h, ioctl::WAIT_ON_MASK, &[], 3), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.serial(h, ioctl::WAIT_ON_MASK, &[], 4), NtStatus::INVALID_PARAMETER);
    // Bad handles, and one that is no port.
    let f = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    assert_ne!(t.serial(f, ioctl::GET_BAUD_RATE, &[], 4), NtStatus::SUCCESS);
    assert_eq!(t.serial(Handle(0x7FFC), ioctl::GET_BAUD_RATE, &[], 4), NtStatus::INVALID_HANDLE);
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.serial(h, ioctl::GET_BAUD_RATE, &[], 4), NtStatus::INVALID_HANDLE);
}

#[test]
fn data_goes_both_ways_without_an_executor() {
    let (mut t, h, mut device, slave) = port("serial-data");
    assert_eq!(t.write(h, b"at\r\n", None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 4);
    let mut got = [0u8; 4];
    device.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"at\r\n", "no byte is changed");
    // An immediate character goes out too.
    assert_eq!(t.serial(h, ioctl::IMMEDIATE_CHAR, b"!", 0), NtStatus::SUCCESS);
    device.read_exact(&mut got[..1]).unwrap();
    assert_eq!(got[0], b'!');

    let chars = SerialChars { event: b'\n', xon: 0x11, xoff: 0x13, ..Default::default() };
    assert_eq!(t.serial_set(h, ioctl::SET_CHARS, &chars), NtStatus::SUCCESS);
    assert_eq!(t.serial_set(h, ioctl::SET_WAIT_MASK, &(event::RXCHAR | event::RXFLAG)), NtStatus::SUCCESS);
    device.write_all(b"ok\r\n\x03\x1a").unwrap();
    assert_eq!(t.serial(h, ioctl::WAIT_ON_MASK, &[], 4), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(RESULT).unwrap(), event::RXCHAR | event::RXFLAG);
    let s: SerialStatus = t.serial_get(h, ioctl::GET_COMMSTATUS);
    assert_eq!(s.in_queue, 6);
    assert_eq!(t.read(h, 4, None), (NtStatus::SUCCESS, b"ok\r\n".to_vec()));
    assert_eq!(t.read(h, 2, None), (NtStatus::SUCCESS, b"\x03\x1a".to_vec()));
    assert_eq!(t.read(h, 0, None), (NtStatus::SUCCESS, Vec::new()));

    // Cleared input is not read, and a read without any ends in time.
    device.write_all(b"lost").unwrap();
    assert_eq!(t.serial_set(h, ioctl::PURGE, &purge::RXCLEAR), NtStatus::SUCCESS);
    let times = SerialTimeouts { read_constant: 20, ..Default::default() };
    assert_eq!(t.serial_set(h, ioctl::SET_TIMEOUTS, &times), NtStatus::SUCCESS);
    assert_eq!(t.read(h, 4, None).0, NtStatus::TIMEOUT);
    assert_eq!(t.info(), 0);

    // It is a device, with no size to tell, and its settings go back.
    let ran = sys::tty::tcgetattr(slave.as_fd()).unwrap();
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_ne!(sys::tty::tcgetattr(slave.as_fd()).unwrap(), ran);
    assert!(sys::tty::tcgetattr(slave.as_fd()).unwrap().canonical());
}
