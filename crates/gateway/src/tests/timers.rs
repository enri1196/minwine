//! Waitable timers through the gateway (M9 Task 08, D253): the Broker
//! calls (`NtCreateTimer`, `NtOpenTimer`, the waits) through `call`; set,
//! cancel and expiry through the NT layer's typed API, as the runtime and
//! its scheduler make them, with explicit clock readings.
use super::*;
use nt_layer::timers::{Fired, SetTimer};

const TIMER_ALL: u64 = 0x1F_0003;
const MS: u64 = 10_000;

fn status(gw: &InProcessGateway, c: RawCall) -> NtStatus {
    match gw.call(CTX, &c) {
        Completion::Return(s) => s,
        other => panic!("{other:?}"),
    }
}

#[test]
fn create_set_fire_cancel_and_wait_end_to_end() {
    let (gw, mem, _, dir) = setup("timers");
    let gw = Arc::new(gw);
    // NtCreateTimer: a bad type is refused, then a notification timer.
    assert_eq!(status(&gw, RawCall::new(Sysno::NtCreateTimer, &[OA, TIMER_ALL, 0, 5])), NtStatus::INVALID_PARAMETER);
    assert_eq!(status(&gw, RawCall::new(Sysno::NtCreateTimer, &[OA, TIMER_ALL, 0, 0])), NtStatus::SUCCESS);
    let h = Handle(mem.read_u64(OA).unwrap());
    // NtSetTimer and NtCancelTimer are Local calls: the gateway refuses them.
    let local = RawCall::new(Sysno::NtCancelTimer, &[h.0, 0]);
    assert_eq!(status(&gw, local), NtStatus::NOT_IMPLEMENTED);
    let wait = RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, 0]);
    let zero = OA + 0x80;
    mem.write_u64(zero, 0).unwrap();
    let poll = RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, zero]);
    assert_eq!(status(&gw, poll), NtStatus::TIMEOUT);
    // Set 5 ms out at monotonic 1000; a waiter blocks outside the lock and
    // the expiry releases it.
    let req = SetTimer { due: -5 * MS as i64, routine: 0, context: 0, resume: false, period: 0 };
    assert_eq!(gw.with_nt_layer(|nt| nt.set_timer(&CTX, h, req, 1000)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(gw.with_nt_layer(|nt| nt.timer_deadlines()), (Some(1000 + 5 * MS), None));
    let g = gw.clone();
    let waiter = std::thread::spawn(move || g.call(CTX, &wait));
    while gw.with_nt_layer(|nt| nt.engine().waiters()) == 0 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let fired = gw.with_nt_layer(|nt| nt.fire_due(1000 + 5 * MS, 0));
    assert_eq!(fired, Fired { signalled: 1, apcs: 0, cancelled: 0, sinks: 0 });
    assert_eq!(waiter.join().unwrap(), Completion::Return(NtStatus(0)));
    // A cancelled timer keeps its state and never fires its old due time.
    assert_eq!(gw.with_nt_layer(|nt| nt.set_timer(&CTX, h, req, 2000)), Ok((true, NtStatus::SUCCESS)));
    assert_eq!(gw.with_nt_layer(|nt| nt.cancel_timer(h)), Ok(false));
    assert_eq!(gw.with_nt_layer(|nt| nt.fire_due(u64::MAX, u64::MAX)), Fired::default());
    assert_eq!(status(&gw, poll), NtStatus::TIMEOUT);
    // A timer is not an event to NtSetEvent.
    assert_eq!(status(&gw, RawCall::new(Sysno::NtSetEvent, &[h.0, 0])), NtStatus::OBJECT_TYPE_MISMATCH);
    // NtClose: the closed timer never fires.
    assert_eq!(gw.with_nt_layer(|nt| nt.set_timer(&CTX, h, req, 3000)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(status(&gw, RawCall::new(Sysno::NtClose, &[h.0])), NtStatus::SUCCESS);
    assert_eq!(gw.with_nt_layer(|nt| nt.timer_deadlines()), (None, None));
    std::fs::remove_dir_all(dir).unwrap();
}
