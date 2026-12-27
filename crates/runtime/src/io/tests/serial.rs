//! Serial ports (D1305) over the reactor: the port is a pseudoterminal the
//! test makes, and the test is the device at its other end. No real port is
//! opened.

use std::fs::File;
use std::os::fd::AsFd;

use nt_types::serial::{SerialLineControl, SerialStatus, SerialTimeouts, event as ev, ioctl, purge};

use super::*;

const INPUT: u64 = OUT + 0x600;
const RESULT: u64 = OUT + 0x700;
/// The slot of requests that never pend.
const NOW: u64 = N - 2;

struct Port {
    p: P,
    h: Handle,
    device: File,
    /// The settings outlive the port's handle with it.
    slave: OwnedFd,
}

/// The guest path of a pseudoterminal's slave.
fn path_of(slave: &OwnedFd) -> String {
    use std::os::fd::AsRawFd;
    let host = std::fs::read_link(format!("/proc/self/fd/{}", slave.as_raw_fd())).unwrap();
    format!(r"\??\Z:{}", host.to_str().unwrap().replace('/', "\\"))
}

impl P {
    /// `NtCreateFile` of an existing `path`, with `options`.
    fn open_path(&self, path: &str, options: u64) -> (NtStatus, Handle) {
        self.set_oa(Handle::NULL, path);
        let access = acc::GENERIC_READ | acc::GENERIC_WRITE | acc::SYNCHRONIZE;
        let s = self.call(Sysno::NtCreateFile, &[OUT, access as u64, OA, iosb(NOW), 0, 0x80, 0, 1, options, 0, 0]);
        (s, Handle(self.mem.read_u64(OUT).unwrap()))
    }
}

impl Port {
    /// `None` on a host without a ring.
    fn new(name: &str, options: u64) -> Option<Port> {
        if !ring_available() {
            return None;
        }
        let p = P::new(name);
        let pty = sys::tty::open_pty().unwrap();
        let (s, h) = p.open_path(&path_of(&pty.slave), options);
        assert_eq!(s, NtStatus::SUCCESS);
        Some(Port { p, h, device: File::from(pty.master), slave: pty.slave })
    }

    /// A code that does not wait.
    fn code(&self, code: u32, input: &[u8], out: u64) -> NtStatus {
        self.p.mem.write(INPUT, input).unwrap();
        let to = if out == 0 { 0 } else { RESULT };
        let args = [self.h.0, 0, 0, 0, iosb(NOW), code.into(), INPUT, input.len() as u64, to, out];
        self.p.call(Sysno::NtDeviceIoControlFile, &args)
    }

    fn set<T: Plain>(&self, code: u32, v: &T) {
        let mut b = vec![0; T::SIZE];
        v.write_to(&mut b);
        assert_eq!(self.code(code, &b, 0), NtStatus::SUCCESS);
    }

    fn get<T: Plain>(&self, code: u32) -> T {
        assert_eq!(self.code(code, &[], T::SIZE as u64), NtStatus::SUCCESS);
        T::read_from(&self.p.mem.read_vec(RESULT, T::SIZE).unwrap()).unwrap()
    }

    /// `WaitCommEvent` as request `i`.
    fn wait_event(&self, e: Handle, i: u64) -> NtStatus {
        let args = [self.h.0, e.0, 0, 0, iosb(i), ioctl::WAIT_ON_MASK.into(), 0, 0, buf(i), 4];
        self.p.call(Sysno::NtDeviceIoControlFile, &args)
    }

    fn read(&self, e: Handle, i: u64, len: u64) -> NtStatus {
        self.p.io(Sysno::NtReadFile, self.h, e, i, len, 0)
    }

    fn write(&self, e: Handle, i: u64, len: u64) -> NtStatus {
        self.p.io(Sysno::NtWriteFile, self.h, e, i, len, 0)
    }

    /// The result of request `i` once `e` is set.
    fn ends(&self, e: Handle, i: u64) -> (NtStatus, u64) {
        assert_eq!(self.p.wait(e), NtStatus::SUCCESS);
        self.p.iosb(i)
    }

    fn events(&self, i: u64) -> u32 {
        self.p.mem.read_u32(buf(i)).unwrap()
    }

    /// Nothing ends it while nothing happens.
    fn stays(&self, live: usize) {
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(self.p.gw.with_nt_layer(|nt| nt.requests().len()), live);
    }

    fn device_gets(&mut self, want: &[u8]) {
        let mut got = vec![0; want.len()];
        self.device.read_exact(&mut got).unwrap();
        assert_eq!(got, want);
    }
}

#[test]
fn a_wait_and_a_read_pend_while_the_same_thread_writes() {
    let Some(mut t) = Port::new("serial-pend", 0x40) else { return };
    let (wait, read, write) = (t.p.event(), t.p.event(), t.p.event());
    t.set(ioctl::SET_WAIT_MASK, &(ev::RXCHAR | ev::TXEMPTY));
    assert_eq!(t.wait_event(wait, 0), NtStatus::PENDING);
    assert_eq!(t.read(read, 1, 5), NtStatus::PENDING);
    t.stays(2);
    t.p.mem.write(buf(2), b"to it").unwrap();
    let s = t.write(write, 2, 5);
    assert!(matches!(s, NtStatus::SUCCESS | NtStatus::PENDING), "{s:?}");
    assert_eq!(t.ends(write, 2), (NtStatus::SUCCESS, 5));
    t.device_gets(b"to it");
    // The wait ends when all is sent, and the next one with the answer.
    assert_eq!(t.ends(wait, 0), (NtStatus::SUCCESS, 4));
    assert_eq!(t.events(0), ev::TXEMPTY);
    t.set(ioctl::SET_WAIT_MASK, &ev::RXCHAR);
    assert_eq!(t.wait_event(wait, 0), NtStatus::PENDING);
    t.device.write_all(b"back\n").unwrap();
    assert_eq!(t.ends(wait, 0), (NtStatus::SUCCESS, 4));
    assert_eq!(t.events(0), ev::RXCHAR);
    assert_eq!(t.ends(read, 1), (NtStatus::SUCCESS, 5));
    // Raw: nothing was turned into anything else, and nothing echoed.
    assert_eq!(t.p.mem.read_vec(buf(1), 5).unwrap(), b"back\n");
    let status: SerialStatus = t.get(ioctl::GET_COMMSTATUS);
    assert_eq!((status.in_queue, status.out_queue, status.errors), (0, 0, 0));
    t.p.until("retirement", || t.p.idle());
}

#[test]
fn a_new_mask_a_purge_a_cancel_and_the_close_end_what_waits() {
    let Some(t) = Port::new("serial-end", 0x40) else { return };
    let (a, b) = (t.p.event(), t.p.event());
    // No events to wait for, and a second wait (Learn).
    assert_eq!(t.wait_event(a, 0), NtStatus::INVALID_PARAMETER);
    t.set(ioctl::SET_WAIT_MASK, &ev::RXCHAR);
    assert_eq!(t.wait_event(a, 0), NtStatus::PENDING);
    assert_eq!(t.wait_event(b, 1), NtStatus::INVALID_PARAMETER);
    t.p.mem.write(buf(0), &[0xEE; 4]).unwrap();
    t.set(ioctl::SET_WAIT_MASK, &ev::RXCHAR);
    assert_eq!(t.ends(a, 0), (NtStatus::SUCCESS, 4));
    assert_eq!(t.events(0), 0);

    assert_eq!(t.read(a, 0, 8), NtStatus::PENDING);
    assert_eq!(t.read(b, 1, 8), NtStatus::PENDING);
    // What clears the queue ends nothing.
    t.set(ioctl::PURGE, &(purge::RXCLEAR | purge::TXCLEAR | purge::TXABORT));
    t.stays(2);
    t.set(ioctl::PURGE, &purge::RXABORT);
    assert_eq!(t.ends(a, 0), (NtStatus::CANCELLED, 0));
    assert_eq!(t.ends(b, 1), (NtStatus::CANCELLED, 0));

    assert_eq!(t.wait_event(a, 0), NtStatus::PENDING);
    assert_eq!(t.read(b, 1, 8), NtStatus::PENDING);
    assert_eq!(t.p.cancel(t.h, iosb(0)), NtStatus::SUCCESS);
    assert_eq!(t.ends(a, 0).0, NtStatus::CANCELLED);
    t.stays(1);
    // The cancelled wait is out of the next one's way.
    assert_eq!(t.wait_event(a, 0), NtStatus::PENDING);
    assert_eq!(t.p.call(Sysno::NtClose, &[t.h.0]), NtStatus::SUCCESS);
    assert_eq!(t.ends(a, 0).0, NtStatus::CANCELLED);
    assert_eq!(t.ends(b, 1).0, NtStatus::CANCELLED);
    t.p.until("retirement", || t.p.idle());
}

#[test]
fn reads_end_by_the_timeouts() {
    let Some(mut t) = Port::new("serial-timeouts", 0x40) else { return };
    let e = t.p.event();
    let max = u32::MAX;
    let set = |t: &Port, read_interval, read_multiplier, read_constant| {
        let v = SerialTimeouts { read_interval, read_multiplier, read_constant, ..Default::default() };
        t.set(ioctl::SET_TIMEOUTS, &v);
        assert_eq!(t.get::<SerialTimeouts>(ioctl::GET_TIMEOUTS), v);
    };
    let run = |t: &Port| {
        let from = Instant::now();
        let s = t.read(e, 0, 8);
        assert!(matches!(s, NtStatus::SUCCESS | NtStatus::PENDING | NtStatus::TIMEOUT), "{s:?}");
        (t.ends(e, 0), from.elapsed())
    };
    // The total: 8 * 5 + 20 ms.
    set(&t, 0, 5, 20);
    let (r, took) = run(&t);
    assert_eq!(r, (NtStatus::TIMEOUT, 0));
    assert!(took >= Duration::from_millis(60), "{took:?}");
    t.device.write_all(b"abc").unwrap();
    assert_eq!(run(&t).0, (NtStatus::TIMEOUT, 3));
    // Between two characters only: from the first on.
    set(&t, 30, 0, 0);
    assert_eq!(t.read(e, 0, 8), NtStatus::PENDING);
    t.stays(1);
    t.device.write_all(b"xy").unwrap();
    assert_eq!(t.ends(e, 0), (NtStatus::TIMEOUT, 2));
    // What is there, at once.
    set(&t, max, 0, 0);
    assert_eq!(run(&t).0, (NtStatus::SUCCESS, 0));
    // The first characters there are, or none in time.
    set(&t, max, max, 40);
    let (r, took) = run(&t);
    assert_eq!(r, (NtStatus::TIMEOUT, 0));
    assert!(took >= Duration::from_millis(40), "{took:?}");
    set(&t, max, max, 4000);
    assert_eq!(t.read(e, 0, 8), NtStatus::PENDING);
    t.device.write_all(b"z").unwrap();
    assert_eq!(t.ends(e, 0), (NtStatus::SUCCESS, 1));
    t.p.until("retirement", || t.p.idle());
}

#[test]
fn a_write_the_device_does_not_take_ends_by_time_or_a_purge() {
    const LONG: u64 = 300_000;
    let Some(t) = Port::new("serial-write", 0x40) else { return };
    let (a, b, r) = (t.p.event(), t.p.event(), t.p.event());
    t.set(ioctl::SET_TIMEOUTS, &SerialTimeouts { write_constant: 80, ..Default::default() });
    assert_eq!(t.write(a, 0, LONG), NtStatus::PENDING);
    let (status, sent) = t.ends(a, 0);
    assert_eq!(status, NtStatus::TIMEOUT);
    assert!(sent > 0 && sent < LONG, "{sent}");
    t.set(ioctl::SET_TIMEOUTS, &SerialTimeouts::default());
    assert_eq!(t.write(a, 0, LONG), NtStatus::PENDING);
    assert_eq!(t.write(b, 1, 5), NtStatus::PENDING, "in its turn");
    assert_eq!(t.read(r, 9_000, 1), NtStatus::PENDING, "reads do not wait for writes");
    t.stays(3);
    assert!(t.get::<SerialStatus>(ioctl::GET_COMMSTATUS).out_queue >= 5);
    t.set(ioctl::PURGE, &(purge::TXABORT | purge::TXCLEAR));
    assert_eq!(t.ends(a, 0).0, NtStatus::CANCELLED);
    assert_eq!(t.ends(b, 1), (NtStatus::CANCELLED, 0));
    t.stays(1);
}

#[test]
fn a_device_that_goes_ends_what_waits() {
    let Some(mut t) = Port::new("serial-gone", 0x40) else { return };
    let (a, b) = (t.p.event(), t.p.event());
    t.set(ioctl::SET_WAIT_MASK, &ev::RXCHAR);
    assert_eq!(t.read(a, 0, 8), NtStatus::PENDING);
    assert_eq!(t.wait_event(b, 1), NtStatus::PENDING);
    t.device = File::open("/dev/null").unwrap();
    assert_eq!(t.ends(a, 0), (NtStatus::DEVICE_NOT_CONNECTED, 0));
    assert_eq!(t.ends(b, 1).0, NtStatus::DEVICE_NOT_CONNECTED);
    t.p.until("retirement", || t.p.idle());
}

/// Also when what it waits for is no input.
#[test]
fn a_device_that_goes_ends_a_wait_for_any_event() {
    for mask in [ev::TXEMPTY, ev::CTS, ev::BREAK | ev::ERR] {
        let Some(mut t) = Port::new("serial-gone-mask", 0x40) else { return };
        let e = t.p.event();
        t.set(ioctl::SET_WAIT_MASK, &mask);
        assert_eq!(t.wait_event(e, 0), NtStatus::PENDING);
        // What it did not ask for is kept for a read.
        t.device.write_all(b"kept").unwrap();
        t.stays(1);
        assert_eq!(t.read(t.p.event(), 1, 4), NtStatus::PENDING);
        t.p.until("the read", || t.p.gw.with_nt_layer(|nt| nt.requests().len()) == 1);
        assert_eq!(t.p.iosb(1), (NtStatus::SUCCESS, 4));
        t.device = File::open("/dev/null").unwrap();
        t.p.until("the wait to end", || t.p.idle());
        assert_eq!(t.ends(e, 0).0, NtStatus::DEVICE_NOT_CONNECTED);
    }
}

/// A read that gets its bytes one by one, and reads that end long before their
/// time, leave no timers.
#[test]
fn a_request_has_one_timer_at_most() {
    let Some(mut t) = Port::new("serial-timers", 0x40) else { return };
    let e = t.p.event();
    let far = SerialTimeouts { read_interval: 3_000_000, read_constant: 3_000_000, ..Default::default() };
    t.set(ioctl::SET_TIMEOUTS, &far);
    assert_eq!(t.read(e, 0, 200), NtStatus::PENDING);
    for _ in 0..200 {
        t.device.write_all(b"x").unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(t.ends(e, 0), (NtStatus::SUCCESS, 200));
    for _ in 0..50 {
        assert_eq!(t.read(e, 0, 1), NtStatus::PENDING);
        t.device.write_all(b"y").unwrap();
        assert_eq!(t.ends(e, 0), (NtStatus::SUCCESS, 1));
    }
    let most = t.p.reactor().stats().most_timers.load(Ordering::Relaxed);
    assert!(most <= 2, "{most}");
}

#[test]
fn a_synchronous_port_waits_on_the_calling_thread() {
    // FILE_SYNCHRONOUS_IO_NONALERT.
    let Some(mut t) = Port::new("serial-sync", 0x60) else { return };
    t.set(ioctl::SET_WAIT_MASK, &ev::RXCHAR);
    let mut device = t.device.try_clone().unwrap();
    let sender = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        device.write_all(b"hello").unwrap();
    });
    assert_eq!(t.wait_event(Handle::NULL, 0), NtStatus::SUCCESS);
    assert_eq!(t.events(0), ev::RXCHAR);
    assert_eq!(t.read(Handle::NULL, 1, 5), NtStatus::SUCCESS);
    assert_eq!(t.p.iosb(1), (NtStatus::SUCCESS, 5));
    sender.join().unwrap();
    t.p.mem.write(buf(2), b"yes").unwrap();
    assert_eq!(t.write(Handle::NULL, 2, 3), NtStatus::SUCCESS);
    t.device_gets(b"yes");
    assert_eq!(t.p.call(Sysno::NtFlushBuffersFile, &[t.h.0, iosb(NOW)]), NtStatus::SUCCESS);
    t.set(ioctl::SET_TIMEOUTS, &SerialTimeouts { read_constant: 30, ..Default::default() });
    assert_eq!(t.read(Handle::NULL, 1, 5), NtStatus::TIMEOUT);
    assert_eq!(t.p.iosb(1), (NtStatus::TIMEOUT, 0));
}

#[test]
fn the_last_close_puts_the_settings_back() {
    let Some(t) = Port::new("serial-restore", 0x40) else { return };
    let opened = sys::tty::tcgetattr(t.slave.as_fd()).unwrap();
    t.set(ioctl::SET_BAUD_RATE, &19_200u32);
    t.set(ioctl::SET_LINE_CONTROL, &SerialLineControl { stop_bits: 2, parity: 0, word_length: 8 });
    assert_eq!(t.get::<u32>(ioctl::GET_BAUD_RATE), 19_200);
    assert_ne!(sys::tty::tcgetattr(t.slave.as_fd()).unwrap(), opened);
    // A request that waits does not keep them.
    let e = t.p.event();
    assert_eq!(t.read(e, 0, 1), NtStatus::PENDING);
    // While it is open, nobody else has it.
    let path = path_of(&t.slave);
    assert_eq!(t.p.open_path(&path, 0x40).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.p.call(Sysno::NtClose, &[t.h.0]), NtStatus::SUCCESS);
    let fresh = sys::tty::tcgetattr(sys::tty::open_pty().unwrap().slave.as_fd()).unwrap();
    t.p.until("the settings", || sys::tty::tcgetattr(t.slave.as_fd()).unwrap() == fresh);
    let (s, h) = t.p.open_path(&path, 0x40);
    assert_eq!(s, NtStatus::SUCCESS, "free again");
    assert_eq!(t.p.call(Sysno::NtClose, &[h.0]), NtStatus::SUCCESS);
}
