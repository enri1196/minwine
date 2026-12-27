//! The serial port of a `serial = loopback` case (D1305): a pseudoterminal
//! whose other end sends back what it gets. No real port is ever opened.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Mode, OFlags};
use rustix::termios::{QueueSelector, Termios, tcflush, tcgetattr};

use crate::util::Result;

pub struct Loopback {
    /// The program's name of the port: its host path on drive Z.
    pub path: String,
    /// Held, so the settings outlive the program's handle.
    slave: OwnedFd,
    before: Termios,
    stop: Arc<AtomicBool>,
    echo: Option<JoinHandle<()>>,
}

impl Loopback {
    pub fn new() -> Result<Self> {
        Self::make().map_err(|e| format!("a pseudoterminal: {e}"))
    }

    fn make() -> std::io::Result<Self> {
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
        let master = rustix::fs::open(c"/dev/ptmx", flags, Mode::empty())?;
        rustix::pty::grantpt(&master)?;
        rustix::pty::unlockpt(&master)?;
        let name = rustix::pty::ptsname(&master, Vec::new())?;
        let slave = rustix::fs::open(name.as_c_str(), flags, Mode::empty())?;
        let before = tcgetattr(&slave)?;
        let stop = Arc::new(AtomicBool::new(false));
        let (mut device, stopped) = (File::from(master), stop.clone());
        let echo = std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while !stopped.load(Ordering::Relaxed) {
                let tick = Timespec { tv_sec: 0, tv_nsec: 50_000_000 };
                if poll(&mut [PollFd::new(&device, PollFlags::IN)], Some(&tick)).unwrap_or(0) == 0 {
                    continue;
                }
                let sent = device.read(&mut buf).and_then(|n| device.write_all(&buf[..n]));
                if sent.is_err() {
                    return;
                }
            }
        });
        let path = format!(r"\\.\Z:{}", name.to_string_lossy().replace('/', "\\"));
        Ok(Self { path, slave, before, stop, echo: Some(echo) })
    }

    /// The program ended: its port has to be as it was before.
    pub fn check(&self) -> Result<()> {
        let now = tcgetattr(&self.slave).map_err(|e| format!("the port's settings: {e}"))?;
        let all = |t: &Termios| {
            let modes = (t.input_modes, t.output_modes, t.control_modes, t.local_modes);
            (modes, format!("{:?}", t.special_codes), t.input_speed(), t.output_speed())
        };
        if all(&now) == all(&self.before) { Ok(()) } else { Err("the port's settings were not put back".into()) }
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.echo.take() {
            // What the program did not read holds the echo's write.
            while !t.is_finished() {
                let _ = tcflush(&self.slave, QueueSelector::IFlush);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::termios::{OptionalActions, tcsetattr};

    #[test]
    fn it_sends_back_what_it_gets_and_sees_changed_settings() {
        let l = Loopback::new().unwrap();
        assert!(l.path.starts_with(r"\\.\Z:\dev\pts\"), "{}", l.path);
        l.check().unwrap();
        let mut raw = l.before.clone();
        raw.make_raw();
        tcsetattr(&l.slave, OptionalActions::Now, &raw).unwrap();
        let mut port = File::from(l.slave.try_clone().unwrap());
        port.write_all(b"a\r\n").unwrap();
        let mut got = [0u8; 3];
        port.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"a\r\n");
        assert!(l.check().is_err());
        tcsetattr(&l.slave, OptionalActions::Now, &l.before).unwrap();
        l.check().unwrap();
    }

    #[test]
    fn it_ends_when_nobody_reads_what_it_sends_back() {
        let l = Loopback::new().unwrap();
        let mut raw = l.before.clone();
        raw.make_raw();
        tcsetattr(&l.slave, OptionalActions::Now, &raw).unwrap();
        let mut port = File::from(l.slave.try_clone().unwrap());
        rustix::io::ioctl_fionbio(&port, true).unwrap();
        // Until nothing goes in any more: the echo is in its write then.
        let mut full = 0;
        while full < 20 {
            match port.write(&[7; 1024]) {
                Ok(_) => full = 0,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    full += 1;
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
        }
        drop(l);
    }
}
