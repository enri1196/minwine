//! NT waits through the gateway (M9 Task 06, D243): forced close, atomic
//! signal-and-wait and shutdown, with the NT-layer lock released while a
//! wait blocks.
use super::*;
use std::time::Duration;

nt_types::abi_struct! {
    #[layout(size = 0x28, no_padding)]
    /// What these tests keep at `OA` (their own layout): up to three
    /// handle outputs, then a timeout.
    #[repr(C)]
    struct Slots {
        first: u64 = 0,
        second: u64 = 8,
        third: u64 = 0x10,
        _hole: u64 = 0x18,
        timeout: i64 = 0x20,
    }
}

const SLOTS: GuestPtr<Slots> = GuestPtr::new(OA);
const FIRST: u64 = field!(SLOTS, Slots.first).addr();
const SECOND: GuestPtr<u64> = field!(SLOTS, Slots.second);
const THIRD: GuestPtr<u64> = field!(SLOTS, Slots.third);
const TIMEOUT: GuestPtr<i64> = field!(SLOTS, Slots.timeout);

const EVENT_ALL: u64 = 0x1F_0003;
const NOTIFICATION: u64 = 0;
const SYNCHRONIZATION: u64 = 1;
const DUPLICATE_SAME_ACCESS: u64 = 2;

fn create_event(gw: &InProcessGateway, mem: &VecMemory, out: u64, kind: u64) -> u64 {
    let c = RawCall::new(Sysno::NtCreateEvent, &[out, EVENT_ALL, 0, kind, 0]);
    assert_eq!(gw.call(CTX, &c), Completion::Return(NtStatus::SUCCESS));
    mem.read_u64(out).unwrap()
}

fn other_thread(gw: &InProcessGateway) -> CallCtx {
    let r = gw.with_nt_layer(|nt| nt.register_thread(0x1F_FFFF, 0, 0, 0)).unwrap();
    let ctx = CallCtx { pid: 8, tid: r.tid };
    assert_eq!(gw.start_thread(ctx, 0x7000), Completion::Return(NtStatus::SUCCESS));
    ctx
}

fn wait_until_queued(gw: &InProcessGateway, n: usize) {
    for _ in 0..5000 {
        if gw.with_nt_layer(|nt| nt.engine().waiters()) == n {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("{n} waiters never queued");
}

/// Closing the handle a wait was made through does not end the wait: the
/// wait holds the object, and a duplicate still signals it.
#[test]
fn a_closed_handle_does_not_end_a_wait_in_progress() {
    let (gw, mem, _, dir) = setup("forced-close");
    let gw = Arc::new(gw);
    let e = create_event(&gw, &mem, FIRST, NOTIFICATION);
    let dup =
        RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, e, u64::MAX, SECOND.addr(), 0, 0, DUPLICATE_SAME_ACCESS]);
    assert_eq!(gw.call(CTX, &dup), Completion::Return(NtStatus::SUCCESS));
    let d = mem.read_pod(SECOND).unwrap();
    let other = other_thread(&gw);
    let g = gw.clone();
    let waiter = std::thread::spawn(move || g.call(other, &RawCall::new(Sysno::NtWaitForSingleObject, &[e, 0, 0])));
    wait_until_queued(&gw, 1);
    assert_eq!(gw.call(CTX, &RawCall::new(Sysno::NtClose, &[e])), Completion::Return(NtStatus::SUCCESS));
    assert_eq!(
        gw.call(CTX, &RawCall::new(Sysno::NtSetEvent, &[e, 0])),
        Completion::Return(NtStatus::INVALID_HANDLE),
        "the handle is gone"
    );
    std::thread::sleep(Duration::from_millis(20));
    assert!(!waiter.is_finished(), "the wait goes on");
    assert_eq!(gw.call(CTX, &RawCall::new(Sysno::NtSetEvent, &[d, 0])), Completion::Return(NtStatus::SUCCESS));
    assert_eq!(waiter.join().unwrap(), Completion::Return(NtStatus(0)));
    std::fs::remove_dir_all(dir).unwrap();
}

/// `NtSignalAndWaitForSingleObject` queues its wait in the same engine
/// step as the signal: the woken thread's immediate `NtPulseEvent` of the
/// event it waits for is never lost.
#[test]
fn signal_and_wait_cannot_miss_a_pulse_it_causes() {
    const ROUNDS: usize = 300;
    let (gw, mem, _, dir) = setup("signal-and-wait");
    let gw = Arc::new(gw);
    let ping = create_event(&gw, &mem, FIRST, SYNCHRONIZATION);
    let pong = create_event(&gw, &mem, SECOND.addr(), NOTIFICATION);
    // A 5 s relative timeout, so that a lost pulse fails instead of hanging.
    mem.write_pod(TIMEOUT, &-50_000_000).unwrap();
    let limit = TIMEOUT.addr();
    let other = other_thread(&gw);
    let g = gw.clone();
    let partner = std::thread::spawn(move || {
        for _ in 0..ROUNDS {
            let w = RawCall::new(Sysno::NtWaitForSingleObject, &[ping, 0, limit]);
            assert_eq!(g.call(other, &w), Completion::Return(NtStatus(0)));
            assert_eq!(g.call(other, &RawCall::new(Sysno::NtPulseEvent, &[pong, 0])), Completion::Return(NtStatus(0)));
        }
    });
    for round in 0..ROUNDS {
        let sw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[ping, pong, 0, limit]);
        assert_eq!(gw.call(CTX, &sw), Completion::Return(NtStatus(0)), "round {round}");
    }
    partner.join().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

/// The signal's own errors end the call before any wait; nothing blocks.
#[test]
fn signal_and_wait_reports_signal_errors_without_waiting() {
    let (gw, mem, _, dir) = setup("signal-errors");
    let e = create_event(&gw, &mem, FIRST, NOTIFICATION);
    let create = RawCall::new(Sysno::NtCreateMutant, &[SECOND.addr(), 0x1F_0001, 0, 0]);
    assert_eq!(gw.call(CTX, &create), Completion::Return(NtStatus::SUCCESS));
    let m = mem.read_pod(SECOND).unwrap();
    let sw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[m, e, 0, 0]);
    assert_eq!(gw.call(CTX, &sw), Completion::Return(NtStatus::MUTANT_NOT_OWNED));
    let create = RawCall::new(Sysno::NtCreateSemaphore, &[THIRD.addr(), 0x1F_0003, 0, 1, 1]);
    assert_eq!(gw.call(CTX, &create), Completion::Return(NtStatus::SUCCESS));
    let s = mem.read_pod(THIRD).unwrap();
    let sw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[s, e, 0, 0]);
    assert_eq!(gw.call(CTX, &sw), Completion::Return(NtStatus::SEMAPHORE_LIMIT_EXCEEDED));
    assert_eq!(gw.with_nt_layer(|nt| nt.engine().waiters()), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

/// At `NtTerminateProcess(NULL)` a thread blocked on a mutex is dequeued at
/// once: a release by the exiting thread cannot hand the mutex to it.
#[test]
fn shutdown_dequeues_waiters_before_the_exiting_thread_releases() {
    let (gw, mem, _, dir) = setup("shutdown-mutex");
    let gw = Arc::new(gw);
    let create = RawCall::new(Sysno::NtCreateMutant, &[OA, 0x1F_0001, 0, 1]);
    assert_eq!(gw.call(CTX, &create), Completion::Return(NtStatus::SUCCESS));
    let m = mem.read_u64(OA).unwrap();
    let other = other_thread(&gw);
    let g = gw.clone();
    let waiter = std::thread::spawn(move || g.call(other, &RawCall::new(Sysno::NtWaitForSingleObject, &[m, 0, 0])));
    wait_until_queued(&gw, 1);
    assert_eq!(gw.call(CTX, &RawCall::new(Sysno::NtTerminateProcess, &[0, 1])), Completion::Return(NtStatus::SUCCESS));
    assert_eq!(gw.with_nt_layer(|nt| nt.engine().waiters()), 0, "dequeued by the cancellation itself");
    let release = RawCall::new(Sysno::NtReleaseMutant, &[m, 0]);
    assert_eq!(gw.call(CTX, &release), Completion::Return(NtStatus::SUCCESS));
    assert_eq!(waiter.join().unwrap(), Completion::Park);
    // The exiting thread can take the mutex again: nobody else owns it.
    mem.write_pod(TIMEOUT, &-50_000_000).unwrap();
    let w = RawCall::new(Sysno::NtWaitForSingleObject, &[m, 0, TIMEOUT.addr()]);
    assert_eq!(gw.call(CTX, &w), Completion::Return(NtStatus(0)));
    std::fs::remove_dir_all(dir).unwrap();
}
