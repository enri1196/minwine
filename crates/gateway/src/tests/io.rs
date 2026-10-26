//! Deterministically hold host I/O while other threads query and shut down.
use super::*;
use std::io::Read;
use std::sync::mpsc;
use std::time::Duration;

struct Blocker {
    entered: mpsc::SyncSender<()>,
    release: mpsc::Receiver<()>,
    on_flush: bool,
}

impl Blocker {
    fn block(&mut self) {
        self.entered.send(()).unwrap();
        self.release.recv_timeout(Duration::from_secs(10)).expect("test releases host I/O");
    }
}
impl Read for Blocker {
    fn read(&mut self, data: &mut [u8]) -> std::io::Result<usize> {
        self.block();
        data[0] = 0xAA;
        Ok(1)
    }
}
impl Write for Blocker {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if !self.on_flush {
            self.block();
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        if self.on_flush {
            self.block();
        }
        Ok(())
    }
}

#[test]
fn blocked_streams_flushes_and_diagnostics_allow_dispatch_and_shutdown() {
    for mode in ["stdin", "stdout", "stderr", "flush", "diagnostic"] {
        let dir = std::env::temp_dir().join(format!("minwine-blocking-{}-{mode}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (entered_tx, entered) = mpsc::sync_channel(1);
        let (release, release_rx) = mpsc::channel();
        let blocker = Blocker { entered: entered_tx, release: release_rx, on_flush: mode == "flush" };
        let mut streams =
            Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let mut diagnostics = None;
        match mode {
            "stdin" => streams.stdin = Arc::new(Mutex::new(Box::new(blocker))),
            "stdout" | "flush" => streams.stdout = Arc::new(Mutex::new(Box::new(blocker))),
            "stderr" => streams.stderr = Arc::new(Mutex::new(Box::new(blocker))),
            "diagnostic" => diagnostics = Some(nt_layer::Diagnostics::new(Box::new(blocker))),
            _ => unreachable!(),
        }
        let vfs = Vfs::new(&Roots { system32: &dir, app: &dir, work: &dir }).unwrap();
        let mut nt =
            NtLayer::new(Box::new(AllowAll), streams, vfs, SystemInfo { number_of_processors: 2, physical_pages: 1 });
        if let Some(diagnostics) = diagnostics {
            nt.set_diagnostics(diagnostics);
        }
        let thread = nt.register_thread(nt_types::sync::thread::ALL_ACCESS, 0, 0, 0).unwrap();
        let mem = Arc::new(VecMemory::new());
        mem.map_bytes(BUF, b"unchanged");
        mem.map_bytes(IOSB, &[0xCC; 16]);
        let gateway = Arc::new(InProcessGateway::new(nt, mem.clone(), Limits::default()));
        let call = match mode {
            "stdin" => RawCall::new(Sysno::NtReadFile, &[Handle::STD_INPUT.0, 0, 0, 0, IOSB, BUF, 1, 0, 0]),
            "stdout" | "stderr" => RawCall::new(
                Sysno::NtWriteFile,
                &[
                    if mode == "stdout" { Handle::STD_OUTPUT.0 } else { Handle::STD_ERROR.0 },
                    0,
                    0,
                    0,
                    IOSB,
                    BUF,
                    1,
                    0,
                    0,
                ],
            ),
            "flush" => RawCall::new(Sysno::NtFlushBuffersFile, &[Handle::STD_OUTPUT.0, IOSB]),
            "diagnostic" => RawCall::new(Sysno::MinwineLog, &[BUF, 1]),
            _ => unreachable!(),
        };
        let g = gateway.clone();
        let blocked = std::thread::spawn(move || g.call(CallCtx { pid: 8, tid: thread.tid }, &call));
        entered.recv_timeout(Duration::from_secs(5)).expect("host operation started");
        let (result_tx, result) = mpsc::channel();
        let g = gateway.clone();
        let other = std::thread::spawn(move || {
            let query = g.call(CTX, &RawCall::new(Sysno::NtClose, &[0]));
            let exit = g.call(CTX, &RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 0xDEAD_BEEF]));
            result_tx.send((query, exit)).unwrap();
        });
        let before_release = result.recv_timeout(Duration::from_secs(2));
        release.send(()).unwrap(); // Always release, including on regression.
        other.join().unwrap();
        assert_eq!(
            before_release.expect("NT dispatch must progress while I/O is blocked"),
            (Completion::Return(NtStatus::INVALID_HANDLE), Completion::ExitProcess(0xDEAD_BEEF)),
            "{mode}"
        );
        assert_eq!(blocked.join().unwrap(), Completion::Park, "late {mode} reply is suppressed");
        assert_eq!(mem.read_vec(IOSB, 16).unwrap(), [0xCC; 16]);
        assert_eq!(mem.read_vec(BUF, 9).unwrap(), b"unchanged");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
