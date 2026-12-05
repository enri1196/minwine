//! User APCs through the gateway (M9 Task 07, D245): the 1,000-repeat
//! enqueue, wait and exit race, with real host threads and no guest code.
//! The runtime's delivery is the target thread taking its own APCs after
//! its alertable wait ended, as here.
use super::*;
use nt_layer::threads::UserApc;
use std::sync::atomic::{AtomicBool, Ordering};

nt_types::abi_struct! {
    #[layout(size = 0x20, no_padding)]
    /// What the race keeps at `OA` (its own layout): the event's handle,
    /// then B's two timeouts.
    #[repr(C)]
    struct Slots {
        event: u64 = 0,
        _hole: u64 = 8,
        /// 5 s, for B's first wait.
        limit: i64 = 0x10,
        /// Zero, for B's later waits.
        poll: i64 = 0x18,
    }
}

/// Repeats; `APC_RACE_SEED=<n>` replays repeat `n` alone.
const REPEATS: u64 = 1000;
/// The most APCs thread B takes after one alerted wait.
const DRAIN: usize = 64;

/// A small deterministic generator, seeded with the repeat number.
fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *state >> 33
}

/// Thread B waits alertably (5 s limit, so a lost wake fails instead of
/// hanging), takes its APCs, maybe waits again, then exits, while the main
/// thread keeps queueing to it. Every APC B takes was queued successfully,
/// in queue order, and none is taken after B exited; queueing after the
/// exit fails, and nothing is left queued, pending or waiting.
#[test]
fn enqueue_wait_and_exit_race() {
    let (gw, mem, _, dir) = setup("apc-race");
    let gw = Arc::new(gw);
    let slots = GuestPtr::<Slots>::new(OA);
    let (event, limit, poll) = (field!(slots, Slots.event), field!(slots, Slots.limit), field!(slots, Slots.poll));
    let c = RawCall::new(Sysno::NtCreateEvent, &[event.addr(), 0x1F_0003, 0, 0, 0]);
    assert_eq!(gw.call(CTX, &c), Completion::Return(NtStatus::SUCCESS));
    let e = mem.read_pod(event).unwrap();
    mem.write_pod(limit, &-50_000_000).unwrap();
    mem.write_pod(poll, &0).unwrap();
    let (limit, poll) = (limit.addr(), poll.addr());
    let seeds: Vec<u64> = match std::env::var("APC_RACE_SEED") {
        Ok(s) => vec![s.parse().unwrap()],
        Err(_) => (1..=REPEATS).collect(),
    };
    let (mut delivered_total, mut dropped_total) = (0u64, 0u64);
    for seed in seeds {
        let mut rng = seed;
        let (rounds, spin) = (1 + next(&mut rng) % 3, next(&mut rng) % 4);
        let r = gw.with_nt_layer(|nt| nt.register_thread(0x1F_FFFF, 0, 0, 0)).unwrap();
        let b = CallCtx { pid: 8, tid: r.tid };
        assert_eq!(gw.start_thread(b, 0x7000), Completion::Return(NtStatus::SUCCESS));
        let exited = Arc::new(AtomicBool::new(false));
        let (g, done) = (gw.clone(), exited.clone());
        let thread_b = std::thread::spawn(move || {
            let mut taken = Vec::new();
            for round in 0..rounds {
                // The first wait must end with an APC; later ones may time out.
                let t = if round == 0 { limit } else { poll };
                let w = g.call(b, &RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, t]));
                if round == 0 {
                    assert_eq!(w, Completion::Return(NtStatus::ALERTED), "seed {seed}: a lost wake");
                }
                if w == Completion::Return(NtStatus::ALERTED) {
                    // At most DRAIN per round: the queuing thread refills as
                    // fast as B drains, so an unbounded drain could keep B from
                    // ever reaching its exit (a livelock of the test, not of
                    // the engine). What B leaves is the exit's to drop.
                    for _ in 0..DRAIN {
                        let Some(a) = g.with_nt_layer(|nt| nt.next_user_apc(&b)) else { break };
                        assert!(!done.load(Ordering::Acquire));
                        taken.push(a.context);
                    }
                }
            }
            let exit = RawCall::new(Sysno::NtTerminateThread, &[Handle::CURRENT_THREAD.0, 0]);
            assert_eq!(g.call(b, &exit), Completion::ExitThread(0));
            done.store(true, Ordering::Release);
            taken
        });
        // Queue until the exit refuses one: every repeat races the exit. The
        // bound is wall-clock, not a count of queued APCs: a loaded runner can
        // starve thread B for longer than any fixed number of queueings.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut queued = Vec::new();
        for n in 0.. {
            let apc = UserApc { routine: 0x1000, context: n, argument1: 0, argument2: 0 };
            match gw.with_nt_layer(|nt| nt.queue_user_apc(&CTX, r.handle, apc)) {
                Ok(()) => queued.push(n),
                Err(s) => {
                    assert_eq!(s, NtStatus::UNSUCCESSFUL, "seed {seed}");
                    break;
                }
            }
            assert!(std::time::Instant::now() < deadline, "seed {seed}: the thread never exited within 10 s");
            for _ in 0..spin {
                std::thread::yield_now();
            }
        }
        let taken = thread_b.join().unwrap();
        assert!(!queued.is_empty(), "seed {seed}: B cannot exit before its first APC");
        assert!(taken.windows(2).all(|w| w[0] < w[1]), "seed {seed}: FIFO {taken:?}");
        // `queued` is strictly increasing (pushed in order), so a binary search;
        // a linear `contains` made this check quadratic, and on a loaded host,
        // where thread B is starved and millions of APCs are queued before it
        // exits, it ran for minutes and looked like a hang.
        assert!(
            taken.iter().all(|t| queued.binary_search(t).is_ok()),
            "seed {seed}: {} taken vs {} queued",
            taken.len(),
            queued.len()
        );
        assert_eq!(taken.first(), Some(&0), "seed {seed}");
        let apc = UserApc { routine: 0x1000, context: 99, argument1: 0, argument2: 0 };
        assert_eq!(gw.with_nt_layer(|nt| nt.queue_user_apc(&CTX, r.handle, apc)), Err(NtStatus::UNSUCCESSFUL));
        assert_eq!(gw.with_nt_layer(|nt| nt.next_user_apc(&b)), None, "seed {seed}: released");
        assert!(!gw.with_nt_layer(|nt| nt.engine().take_alert(b.tid)), "seed {seed}: no pending alert");
        assert_eq!(gw.with_nt_layer(|nt| nt.engine().waiters()), 0);
        assert_eq!(gw.call(CTX, &RawCall::new(Sysno::NtClose, &[r.handle.0])), Completion::Return(NtStatus::SUCCESS));
        delivered_total += taken.len() as u64;
        dropped_total += (queued.len() - taken.len()) as u64;
    }
    println!("apc race: delivered {delivered_total}, dropped by the exit {dropped_total}");
    // Both outcomes of the race happened (on the full run).
    if std::env::var("APC_RACE_SEED").is_err() {
        assert!(delivered_total > 0 && dropped_total > 0, "delivered {delivered_total}, dropped {dropped_total}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Queued APCs win over a signalled object when an alertable wait starts
/// (D247, Windows' order): each alertable NT wait ends with
/// `STATUS_ALERTED` (the runtime then delivers and returns
/// `STATUS_USER_APC`) and takes nothing; a later wait takes the object.
/// Signal-and-wait keeps its signal.
#[test]
fn queued_apcs_win_over_signalled_objects_through_the_gateway() {
    let (gw, mem, _, dir) = setup("apc-first");
    let (out, list, zero) = (OA + 0x100, OA + 0x140, OA + 0x180);
    mem.write_u64(zero, 0).unwrap();
    let create = |nr: Sysno, args: &[u64]| {
        let mut a = vec![out];
        a.extend_from_slice(args);
        assert_eq!(gw.call(CTX, &RawCall::new(nr, &a)), Completion::Return(NtStatus::SUCCESS));
        mem.read_u64(out).unwrap()
    };
    let auto = create(Sysno::NtCreateEvent, &[0x1F_0003, 0, 1, 1]);
    let sem = create(Sysno::NtCreateSemaphore, &[0x1F_0003, 0, 1, 1]);
    let mutex = create(Sysno::NtCreateMutant, &[0x1F_0001, 0, 0]);
    let r = gw.with_nt_layer(|nt| nt.register_thread(0x1F_FFFF, 0, 0, 0)).unwrap();
    let b = CallCtx { pid: 8, tid: r.tid };
    assert_eq!(gw.start_thread(b, 0x7000), Completion::Return(NtStatus::SUCCESS));
    let mut n = 0;
    let mut queue = || {
        n += 1;
        let apc = UserApc { routine: 0x1000, context: n, argument1: 0, argument2: 0 };
        assert_eq!(gw.with_nt_layer(|nt| nt.queue_user_apc(&CTX, r.handle, apc)), Ok(()));
        n
    };
    let taken = |n: u64| {
        assert_eq!(gw.with_nt_layer(|nt| nt.next_user_apc(&b)).map(|a| a.context), Some(n));
    };
    let alerted = Completion::Return(NtStatus::ALERTED);
    for o in [auto, sem, mutex] {
        let k = queue();
        assert_eq!(gw.call(b, &RawCall::new(Sysno::NtWaitForSingleObject, &[o, 1, 0])), alerted, "single {o:#x}");
        taken(k);
        mem.write_u64(list, o).unwrap();
        for wait_type in [0, 1] {
            let k = queue();
            let many = RawCall::new(Sysno::NtWaitForMultipleObjects, &[1, list, wait_type, 1, 0]);
            assert_eq!(gw.call(b, &many), alerted, "wait type {wait_type} {o:#x}");
            taken(k);
        }
        // Nothing was taken: a non-alertable wait takes it now.
        let poll = RawCall::new(Sysno::NtWaitForSingleObject, &[o, 0, zero]);
        assert_eq!(gw.call(b, &poll), Completion::Return(NtStatus(0)), "not consumed {o:#x}");
    }
    // Signal-and-wait: the signal stays done, the waited object stays set.
    let s = create(Sysno::NtCreateEvent, &[0x1F_0003, 0, 0, 0]);
    let target = create(Sysno::NtCreateEvent, &[0x1F_0003, 0, 1, 1]);
    let k = queue();
    let saw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[s, target, 1, 0]);
    assert_eq!(gw.call(b, &saw), alerted);
    taken(k);
    for o in [s, target] {
        let poll = RawCall::new(Sysno::NtWaitForSingleObject, &[o, 0, zero]);
        assert_eq!(gw.call(CTX, &poll), Completion::Return(NtStatus(0)), "{o:#x} set");
    }
    // No APC left: an alertable wait takes the object.
    let set = RawCall::new(Sysno::NtSetEvent, &[auto, 0]);
    assert_eq!(gw.call(CTX, &set), Completion::Return(NtStatus::SUCCESS));
    assert_eq!(gw.call(b, &RawCall::new(Sysno::NtWaitForSingleObject, &[auto, 1, 0])), Completion::Return(NtStatus(0)));
    assert!(!gw.with_nt_layer(|nt| nt.engine().take_alert(b.tid)), "no stale alert");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A delivery that an exception interrupts (D249, D251): ntdll took one
/// APC, which raised. While the filter around the wait runs (the search
/// phase), the APCs still queued stay queued and pending: a non-alertable
/// wait neither ends for them nor takes them. Then the unwind passes ntdll's
/// APC dispatch frame, whose handler takes the rest, once each, oldest
/// first, before the handler around the wait runs; with the last one taken
/// no mark and no alert are left, the event the raising wait did not take is
/// still set, and the next alertable wait takes it.
#[test]
fn apcs_left_by_a_raising_apc_are_taken_while_it_unwinds() {
    let (gw, mem, _, dir) = setup("apc-unwind");
    let (out, zero) = (OA + 0x100, OA + 0x180);
    mem.write_u64(zero, 0).unwrap();
    let c = RawCall::new(Sysno::NtCreateEvent, &[out, 0x1F_0003, 0, 1, 1]);
    assert_eq!(gw.call(CTX, &c), Completion::Return(NtStatus::SUCCESS));
    let auto = mem.read_u64(out).unwrap();
    let r = gw.with_nt_layer(|nt| nt.register_thread(0x1F_FFFF, 0, 0, 0)).unwrap();
    let b = CallCtx { pid: 8, tid: r.tid };
    assert_eq!(gw.start_thread(b, 0x7000), Completion::Return(NtStatus::SUCCESS));
    for n in 1..=3 {
        let apc = UserApc { routine: 0x1000, context: n, argument1: 0, argument2: 0 };
        assert_eq!(gw.with_nt_layer(|nt| nt.queue_user_apc(&CTX, r.handle, apc)), Ok(()));
    }
    let alerted = Completion::Return(NtStatus::ALERTED);
    let infinite = RawCall::new(Sysno::NtWaitForSingleObject, &[auto, 1, 0]);
    let next = || gw.with_nt_layer(|nt| nt.next_user_apc(&b)).map(|a| a.context);
    // The delivery takes APC 1, which raises; the event stays set.
    assert_eq!(gw.call(b, &infinite), alerted);
    assert_eq!(next(), Some(1));
    // The search phase: a filter's non-alertable poll sees the event, not
    // the APCs, which stay pending.
    let poll = RawCall::new(Sysno::NtWaitForSingleObject, &[auto, 0, zero]);
    assert_eq!(gw.call(b, &poll), Completion::Return(NtStatus(0)), "takes the object");
    assert!(gw.with_nt_layer(|nt| nt.engine().has_user_apcs(b.tid)), "still pending");
    let set = RawCall::new(Sysno::NtSetEvent, &[auto, 0]);
    assert_eq!(gw.call(CTX, &set), Completion::Return(NtStatus::SUCCESS));
    // The unwind: the dispatch frame's handler takes APCs 2 and 3.
    assert_eq!(next(), Some(2));
    assert_eq!(next(), Some(3));
    assert_eq!(next(), None, "each once");
    assert!(!gw.with_nt_layer(|nt| nt.engine().has_user_apcs(b.tid)), "no APC mark left");
    // After the handler: an alertable poll finds nothing (SleepEx(0) returns
    // 0), and the alertable wait takes the object.
    let alertable_poll = RawCall::new(Sysno::NtWaitForSingleObject, &[auto, 1, zero]);
    assert_eq!(gw.call(b, &infinite), Completion::Return(NtStatus(0)));
    assert_eq!(gw.call(b, &alertable_poll), Completion::Return(NtStatus::TIMEOUT), "no stale alert");
    assert!(!gw.with_nt_layer(|nt| nt.engine().take_alert(b.tid)), "no pending alert");
    std::fs::remove_dir_all(dir).unwrap();
}
