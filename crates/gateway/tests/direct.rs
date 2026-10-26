//! Real-copy faults must retain the gateway's decode and handle-cleanup rules.
use gateway::{CallCtx, Completion, InProcessGateway, NtGateway};
use guest_mem::{DirectMemory, GuestMemoryExt};
use nt_abi::Limits;
use nt_layer::{AllowAll, NtLayer, Roots, Streams, SystemInfo, Vfs};
use nt_types::{NtStatus, RawCall, Sysno};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn direct_gateway_child() {
    if std::env::var_os("MINWINE_DIRECT_GATEWAY_TEST").is_none() {
        return;
    }
    sys::mm::claim_guest_range(nt_types::layout::GUEST_START, nt_types::layout::GUEST_END).unwrap();
    let _alt = sys::signals::install_fault_handlers().unwrap();
    let addr = 0x2500_0000_0000;
    sys::mm::map_fixed_noreplace(addr, 0x1000, sys::mm::Prot::R).unwrap();
    let dir = std::env::temp_dir().join(format!("minwine-direct-gateway-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let vfs = Vfs::new(&Roots { system32: &dir, app: &dir, work: &dir }).unwrap();
    let state = NtLayer::new(
        Box::new(AllowAll),
        Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink())),
        vfs,
        SystemInfo { number_of_processors: 1, physical_pages: 1 },
    );
    let mem = Arc::new(DirectMemory::new().unwrap());
    let gw = InProcessGateway::new(state, mem.clone(), Limits::default());
    let ctx = CallCtx { pid: 8, tid: 12 };
    let create = RawCall::new(Sysno::NtCreateEvent, &[addr, 0x1F_0003, 0, 0, 0]);
    assert_eq!(gw.call(ctx, &create), Completion::Return(NtStatus::ACCESS_VIOLATION));
    assert_eq!(gw.with_nt_layer(|b| b.handles().len()), 3, "undeliverable handle closed");
    let bad_input = RawCall::new(Sysno::NtCreateEvent, &[addr, 0x1F_0003, addr + 0x1000, 0, 0]);
    assert_eq!(gw.call(ctx, &bad_input), Completion::Return(NtStatus::ACCESS_VIOLATION));
    assert_eq!(gw.with_nt_layer(|b| b.handles().len()), 3, "decode failed before creating anything");
    sys::mm::protect(addr, 0x1000, sys::mm::Prot::RW).unwrap();
    assert_eq!(gw.call(ctx, &create), Completion::Return(NtStatus::SUCCESS));
    let handle = mem.read_u64(addr).unwrap();
    assert_eq!(gw.with_nt_layer(|b| b.handles().len()), 4);
    assert_eq!(gw.call(ctx, &RawCall::new(Sysno::NtClose, &[handle])), Completion::Return(NtStatus::SUCCESS));
    sys::mm::unmap(addr, 0x1000).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn direct_gateway_faults_preserve_nt_semantics() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "direct_gateway_child", "--nocapture"])
        .env("MINWINE_DIRECT_GATEWAY_TEST", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let output = child.wait_with_output().unwrap();
            assert!(status.success(), "{output:?}");
            break;
        }
        if start.elapsed() > Duration::from_secs(10) {
            child.kill().unwrap();
            let output = child.wait_with_output().unwrap();
            panic!("direct-gateway test timed out: {output:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
