//! The queue model against native run r1 of `m9_msg_probe`
//! (`docs/m9-evidence/task23-msg-probe-r1-windows`); line names in comments.
use super::*;
use crate::sync::Engine;

const A: u32 = 1;
const B: u32 = 2;

fn queues(engine: &Engine) -> Queues {
    let mut q = Queues::default();
    q.create(A, engine.ready_source());
    q.create(B, engine.ready_source());
    q
}

fn post(q: &mut Queues, tid: u32, hwnd: u64, message: u32) {
    q.post(tid, Message { hwnd, message, ..Message::default() }, 0).unwrap();
}

fn any() -> Filter {
    Filter::default()
}

fn take(q: &mut Queues, tid: u32, f: Filter, remove: bool, now: u64) -> Next {
    q.next(tid, f, remove, u32::MAX, now, &(), &|_| true)
}

fn msg(n: Next) -> u32 {
    match n {
        Next::Message(m) => m.message,
        other => panic!("not a message: {other:?}"),
    }
}

#[test]
fn two_queues_thread_messages_filters_no_remove_and_quit() {
    let e = Engine::new();
    let mut q = queues(&e);
    post(&mut q, A, 42, 0x401);
    post(&mut q, A, 0, 0x402);
    q.quit(B, 77, 0);
    let m = take(&mut q, B, Filter { hwnd: 99, min: 999, max: 1000 }, true, 0);
    assert_eq!(m, Next::Message(Message { message: WM_QUIT, wparam: 77, ..Message::default() }));
    assert_eq!(take(&mut q, B, any(), true, 0), Next::Empty);
    assert_eq!(msg(take(&mut q, A, Filter { hwnd: u64::MAX, ..any() }, false, 0)), 0x402);
    assert_eq!(msg(take(&mut q, A, Filter { hwnd: u64::MAX, ..any() }, true, 0)), 0x402);
    assert_eq!(take(&mut q, A, Filter { hwnd: 42, min: 0x402, max: 0x403 }, true, 0), Next::Empty);
    q.quit(A, 9, 0);
    assert_eq!(msg(take(&mut q, A, any(), true, 0)), 0x401);
    assert_eq!(msg(take(&mut q, A, Filter { hwnd: 42, min: 100, max: 200 }, false, 0)), WM_QUIT);
    assert_eq!(msg(take(&mut q, A, Filter { hwnd: u64::MAX, min: 100, max: 200 }, true, 0)), WM_QUIT);
    assert_eq!(take(&mut q, A, any(), true, 0), Next::Empty);
}

#[test]
fn quit_waits_for_pending_messages() {
    let e = Engine::new();
    let mut q = queues(&e);
    // A pending message the filter does not take holds back the quit (D240).
    post(&mut q, A, 0, 0x60);
    q.quit(A, 37, 0);
    let f = Filter { hwnd: 0, min: 0x8063, max: 0x8063 };
    assert_eq!(take(&mut q, A, f, true, 0), Next::Empty);
    assert_eq!(msg(take(&mut q, A, any(), true, 0)), 0x60);
    assert_eq!(msg(take(&mut q, A, f, true, 0)), WM_QUIT);
    assert_eq!(take(&mut q, A, any(), true, 0), Next::Empty);
}

#[test]
fn status_bits_follow_run_r1() {
    let e = Engine::new();
    let mut q = queues(&e);
    let all = qs::ALLINPUT;
    assert_eq!(q.status(A, all, 0, false), 0); // queue-fresh
    post(&mut q, A, 0, 0x8000);
    assert_eq!(q.status(A, all, 0, false), 0x80008); // queue-post
    assert_eq!(q.status(A, all, 0, false), 0x80000); // queue-post-again
    let none = Filter { hwnd: 0, min: 0x805a, max: 0x805a };
    take(&mut q, A, none, false, 0);
    assert_eq!(q.status(A, all, 0, false), 0x80000); // queue-peek-nomatch
    post(&mut q, A, 0, 0x8000);
    assert_eq!(q.status(A, all, 0, false), 0x80008); // queue-post-second
    take(&mut q, A, none, false, 0);
    assert_eq!(q.status(A, all, 0, false), 0x80000); // queue-peek-nomatch-second
    take(&mut q, A, any(), false, 0);
    assert_eq!(q.status(A, all, 0, false), 0x80000); // queue-peek-noremove
    take(&mut q, A, any(), true, 0);
    assert_eq!(q.status(A, all, 0, false), 0x80000); // queue-peek-remove-one
    take(&mut q, A, any(), true, 0);
    assert_eq!(q.status(A, all, 0, false), 0); // queue-peek-remove-two
    post(&mut q, A, 0, 0x8000);
    assert_eq!(q.status(A, qs::POSTMESSAGE, 0, false), 0x80008); // queue-post-mask-post
    assert_eq!(q.status(A, qs::ALLPOSTMESSAGE, 0, false), 0x1000100); // queue-post-mask-allpost
    assert_eq!(q.status(A, qs::TIMER, 0, false), 0);
    take(&mut q, A, any(), true, 0);
    // The quit leaves QS_POSTMESSAGE present after its removal.
    q.quit(A, 3, 0);
    assert_eq!(q.status(A, all, 0, false), 0x80008); // queue-quit
    assert_eq!(msg(take(&mut q, A, any(), true, 0)), WM_QUIT);
    assert_eq!(q.status(A, all, 0, false), 0x80000); // queue-quit-removed
    q.set_timer(A, 0, 0, 10, 0, 0).unwrap();
    assert_eq!(q.status(A, all, 80, false), 0x180010); // queue-timer
    assert_eq!(msg(take(&mut q, A, any(), false, 80)), WM_TIMER);
    assert_eq!(q.status(A, all, 80, false), 0x80000); // queue-timer-peeked
    assert_eq!(msg(take(&mut q, A, any(), true, 80)), WM_TIMER);
    assert_eq!(q.status(A, all, 80, false), 0); // queue-timer-removed
}

#[test]
fn input_waits_see_new_or_present_input() {
    let e = Engine::new();
    let mut q = queues(&e);
    let mask = qs::ALLINPUT;
    let new = Wake::Input { mask, available: false };
    let present = Wake::Input { mask, available: true };
    assert!(!q.arm(A, new, 0, false)); // msgwait-empty
    post(&mut q, A, 0, 0x8000);
    assert!(q.source(A).unwrap().observe().ready(), "a post wakes the wait");
    assert!(q.arm(A, new, 0, false)); // msgwait-new-post
    assert!(q.arm(A, new, 0, false)); // msgwait-new-post-again: a wait marks nothing seen
    assert!(!q.arm(A, Wake::Input { mask: qs::TIMER, available: false }, 0, false));
    assert!(q.arm(A, Wake::Input { mask: qs::ALLPOSTMESSAGE, available: false }, 0, false));
    take(&mut q, A, any(), false, 0);
    assert!(!q.arm(A, new, 0, false)); // msgwait-old-post
    assert!(q.arm(A, present, 0, false)); // msgwait-old-post-inputavailable
    // A filtered peek that takes nothing leaves QS_ALLPOSTMESSAGE new.
    take(&mut q, A, any(), true, 0);
    post(&mut q, A, 0, 0x8000);
    take(&mut q, A, Filter { hwnd: 0, min: 0x805a, max: 0x805a }, false, 0);
    assert!(!q.arm(A, Wake::Input { mask: qs::POSTMESSAGE, available: false }, 0, false));
    assert!(q.arm(A, Wake::Input { mask: qs::ALLPOSTMESSAGE, available: false }, 0, false));
    // GetQueueStatus marks input seen.
    take(&mut q, A, any(), true, 0);
    post(&mut q, A, 0, 0x8000);
    q.status(A, mask, 0, false);
    assert!(!q.arm(A, new, 0, false)); // msgwait-after-getqueuestatus
    // A disarmed queue is not woken.
    q.disarm(A);
    let before = q.source(A).unwrap().observe().seq;
    post(&mut q, A, 0, 0x8000);
    assert_eq!(q.source(A).unwrap().observe().seq, before);
}

#[test]
fn sync_sends_reply_early_and_time_out() {
    let e = Engine::new();
    let mut q = queues(&e);
    let id = q.send(A, B, Envelope::new(7, 0x800a, 1, 2, false, SendKind::Sync), 0).unwrap();
    assert!(!q.arm(A, Wake::Reply { id, block: false }, 0, false));
    assert_eq!(q.status(B, qs::SENDMESSAGE, 0, false), 0x400040); // queue-sent
    let Next::Sent(got, env) = take(&mut q, B, Filter { hwnd: 0, min: 1, max: 1 }, false, 0) else { panic!() };
    assert_eq!((got, env.hwnd, env.sender), (id, 7, A));
    assert_eq!(q.in_send(B), ismex::SEND); // cross-flags
    assert_eq!(q.take_reply(id), None);
    assert!(q.reply(B, 0x1234, 0)); // cross-early-reply
    assert_eq!(q.in_send(B), ismex::SEND | ismex::REPLIED); // cross-early-flags-after
    assert!(!q.reply(B, 0x99, 0)); // cross-early-reply-again
    assert!(q.source(A).unwrap().observe().ready());
    assert_eq!(q.take_reply(id), Some(0x1234)); // cross-early-result
    q.received(B, id, 0x5555, 0);
    assert_eq!(q.in_send(B), 0);
    assert!(q.sends.is_empty());
    // Not yet received: withdrawn, it never runs (cross-timeout-later).
    let id = q.send(A, B, Envelope::new(7, 0x800e, 0, 0, false, SendKind::Sync), 0).unwrap();
    assert_eq!(q.abandon(id), None);
    assert_eq!(take(&mut q, B, any(), true, 0), Next::Empty);
    // Being received: the result goes nowhere.
    let id = q.send(A, B, Envelope::new(7, 0x800e, 0, 0, false, SendKind::Sync), 0).unwrap();
    assert!(matches!(take(&mut q, B, any(), true, 0), Next::Sent(..)));
    assert_eq!(q.abandon(id), None);
    q.received(B, id, 14, 0);
    assert!(q.sends.is_empty());
}

#[test]
fn notify_and_callback_sends() {
    let e = Engine::new();
    let mut q = queues(&e);
    let n = q.send(A, B, Envelope::new(7, 0x800c, 0, 0, false, SendKind::Notify), 0).unwrap();
    assert!(matches!(take(&mut q, B, any(), true, 0), Next::Sent(..)));
    assert_eq!(q.in_send(B), ismex::NOTIFY); // cross-notify-flags
    assert!(!q.reply(B, 1, 0));
    q.received(B, n, 0, 0);
    let kind = SendKind::Callback { proc: 0x5000, data: 0x77 };
    let c = q.send(A, B, Envelope::new(7, 0x800d, 5, 6, false, kind), 0).unwrap();
    assert!(matches!(take(&mut q, B, any(), true, 0), Next::Sent(..)));
    assert_eq!(q.in_send(B), ismex::CALLBACK); // cross-callback-flags
    q.received(B, c, 0x4242, 0);
    // The result comes to the sender with its sent work, before posted
    // messages, whatever the filter.
    post(&mut q, A, 0, 0x8000);
    let got = take(&mut q, A, Filter { hwnd: 0, min: 1, max: 1 }, false, 0);
    assert_eq!(got, Next::Callback(Completion { proc: 0x5000, hwnd: 7, message: 0x800d, data: 0x77, result: 0x4242 }));
    assert!(q.sends.is_empty());
}

/// The ring replies a [`ProxyReply`] receives: (record, sequence, result).
#[derive(Debug, Default)]
struct Replies(std::sync::Mutex<Vec<(u32, u64, u64)>>);
impl ProxyReply for Replies {
    fn reply(&self, record: u32, seq: u64, result: u64) {
        self.0.lock().unwrap().push((record, seq, result));
    }
}
impl Replies {
    fn take(&self) -> Vec<(u32, u64, u64)> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

#[test]
fn a_proxy_send_is_answered_by_its_receiver_and_frees_its_copy_after() {
    // A stands for the proxy queue (D540): its thread id is PROXY_TID.
    assert_eq!(A, PROXY_TID);
    let e = Engine::new();
    let mut q = queues(&e);
    let replies = std::sync::Arc::new(Replies::default());
    q.set_replier(replies.clone());
    let env = || Envelope::new(7, 0x4a, 0, 0, false, SendKind::Notify);
    let done = |copy| Next::Callback(Completion { proc: PROXY_DONE, hwnd: 7, message: 0x4a, data: copy, result: 0 });
    // Returned normally: the answer goes to the ring from the receiver
    // (D548); the copy comes back to the proxy queue to be freed.
    let id = q.send_proxy(B, env(), 3, 30, Some(0x1000), 0).unwrap();
    assert!(matches!(take(&mut q, B, any(), true, 0), Next::Sent(..)));
    assert_eq!(q.in_send(B), ismex::SEND);
    q.received(B, id, 1, 0);
    assert_eq!(replies.take(), [(3, 30, 1)]);
    assert_eq!(take(&mut q, A, any(), true, 0), done(0x1000));
    assert_eq!(take(&mut q, A, any(), true, 0), Next::Empty);
    assert!(q.sends.is_empty() && q.proxies.is_empty());
    // No copy: nothing comes back to the proxy queue.
    let id = q.send_proxy(B, env(), 4, 40, None, 0).unwrap();
    assert!(matches!(take(&mut q, B, any(), true, 0), Next::Sent(..)));
    q.received(B, id, 2, 0);
    assert_eq!(replies.take(), [(4, 40, 2)]);
    assert_eq!(take(&mut q, A, any(), true, 0), Next::Empty);
    // ReplyMessage: the answer at once, the copy only when the procedure
    // returns.
    let id = q.send_proxy(B, env(), 5, 50, Some(0x2000), 0).unwrap();
    assert!(matches!(take(&mut q, B, any(), true, 0), Next::Sent(..)));
    assert!(q.reply(B, 5, 0));
    assert_eq!(replies.take(), [(5, 50, 5)]);
    assert_eq!(take(&mut q, A, any(), true, 0), Next::Empty);
    q.received(B, id, 6, 0);
    assert_eq!(replies.take(), []);
    assert_eq!(take(&mut q, A, any(), true, 0), done(0x2000));
    // Withdrawn before it is received (its sender timed out): nothing runs,
    // the record is answered 0 and the copy is the caller's to free; once
    // received it cannot be withdrawn.
    q.send_proxy(B, env(), 6, 60, Some(0x3000), 0).unwrap();
    assert_eq!(q.withdraw_proxy(6, 60), Some(Some(0x3000)));
    assert_eq!(replies.take(), [(6, 60, 0)]);
    assert_eq!(take(&mut q, B, any(), true, 0), Next::Empty);
    assert_eq!(take(&mut q, A, any(), true, 0), Next::Empty);
    let id = q.send_proxy(B, env(), 7, 70, None, 0).unwrap();
    assert!(matches!(take(&mut q, B, any(), true, 0), Next::Sent(..)));
    assert_eq!(q.withdraw_proxy(7, 70), None);
    assert_eq!(q.withdraw_proxy(7, 71), None, "another sequence number");
    q.received(B, id, 3, 0);
    assert_eq!(replies.take(), [(7, 70, 3)]);
    // A destroyed window: 0, then the copy.
    q.send_proxy(B, env(), 8, 80, Some(0x4000), 0).unwrap();
    assert_eq!(q.next(B, any(), true, u32::MAX, 0, &(), &|h| h != 7), Next::Empty);
    assert_eq!(replies.take(), [(8, 80, 0)]);
    assert_eq!(take(&mut q, A, any(), true, 0), done(0x4000));
    // An ended receiver thread: 0.
    q.send_proxy(B, env(), 9, 90, None, 0).unwrap();
    q.end_thread(B, 0);
    assert_eq!(replies.take(), [(9, 90, 0)]);
    assert!(q.sends.is_empty() && q.proxies.is_empty());
}

#[test]
fn sent_work_comes_before_posted_messages() {
    let e = Engine::new();
    let mut q = queues(&e);
    post(&mut q, B, 7, 0x8014);
    let n1 = q.send(A, B, Envelope::new(7, 0x8015, 0, 0, false, SendKind::Notify), 0).unwrap();
    post(&mut q, B, 7, 0x8016);
    let n2 = q.send(A, B, Envelope::new(7, 0x8017, 0, 0, false, SendKind::Notify), 0).unwrap();
    let mut order = Vec::new();
    loop {
        match take(&mut q, B, any(), true, 0) {
            Next::Sent(id, env) => {
                order.push(env.message);
                q.received(B, id, 0, 0);
            }
            Next::Message(m) => order.push(m.message),
            _ => break,
        }
    }
    assert_eq!(order, [0x8015, 0x8017, 0x8014, 0x8016]); // cross-order
    let _ = (n1, n2);
}

#[test]
fn destroyed_windows_and_ended_threads_answer_zero() {
    let e = Engine::new();
    let mut q = queues(&e);
    let id = q.send(A, B, Envelope::new(9, 0x801f, 0, 0, false, SendKind::Sync), 0).unwrap();
    assert_eq!(q.next(B, any(), true, u32::MAX, 0, &(), &|h| h != 9), Next::Empty);
    assert_eq!(q.take_reply(id), Some(0)); // cross-destroyed: TRUE and 0
    let id = q.send(A, B, Envelope::new(7, 0x8021, 0, 0, false, SendKind::Sync), 0).unwrap();
    q.end_thread(B, 0);
    assert_eq!(q.take_reply(id), Some(0)); // cross-thread-ended
    assert!(q.source(B).is_none());
    assert!(q.sends.is_empty());
}

#[test]
fn reciprocal_sends_nest() {
    let e = Engine::new();
    let mut q = queues(&e);
    // A sends to B; B, receiving it, sends to A; A serves it while it waits.
    let ab = q.send(A, B, Envelope::new(20, 0x800f, 0, 0, false, SendKind::Sync), 0).unwrap();
    assert!(matches!(take(&mut q, B, any(), true, 0), Next::Sent(..)));
    let ba = q.send(B, A, Envelope::new(10, 0x8010, 0, 0, false, SendKind::Sync), 0).unwrap();
    assert!(q.arm(A, Wake::Reply { id: ab, block: false }, 0, false), "incoming work wakes the sender");
    assert!(!q.arm(A, Wake::Reply { id: ab, block: true }, 0, false), "SMTO_BLOCK: not for incoming work");
    assert!(matches!(take(&mut q, A, any(), true, 0), Next::Sent(..)));
    assert_eq!(q.in_send(A), ismex::SEND); // cross-reciprocal-flags
    q.received(A, ba, 117, 0);
    assert_eq!(q.take_reply(ba), Some(117));
    q.received(B, ab, 118, 0);
    assert_eq!(q.take_reply(ab), Some(118)); // cross-reciprocal-result
}

#[test]
fn timers_coalesce_rearm_and_follow_paint() {
    struct Paint(Vec<u64>);
    impl PaintSource for Paint {
        fn needs_paint(&self, _: u32) -> Vec<u64> {
            self.0.clone()
        }
    }
    let e = Engine::new();
    let mut q = queues(&e);
    assert_eq!(q.set_timer(A, 5, 8, 10, 0, 0), Some(8));
    // Many expirations, one WM_TIMER (timer-coalesced).
    let f = Filter { hwnd: 5, min: WM_TIMER, max: WM_TIMER };
    assert_eq!(msg(take(&mut q, A, f, true, 200)), WM_TIMER);
    assert_eq!(take(&mut q, A, f, true, 200), Next::Empty);
    assert_eq!(q.next_timer(A, 200), Some(10));
    // PM_NOREMOVE leaves it (timer-noremove-then-remove); KillTimer removes it.
    assert_eq!(msg(take(&mut q, A, f, false, 260)), WM_TIMER);
    assert_eq!(msg(take(&mut q, A, f, false, 260)), WM_TIMER);
    assert!(q.kill_timer(A, 5, 8));
    assert!(!q.kill_timer(A, 5, 8));
    assert_eq!(take(&mut q, A, f, true, 300), Next::Empty);
    // Posted, then WM_QUIT, then WM_PAINT, then WM_TIMER (paint-order,
    // paint-get-order).
    q.set_timer(A, 5, 1, 10, 0, 0);
    post(&mut q, A, 5, 0x8046);
    q.quit(A, 6, 0);
    let p = Paint(vec![5]);
    let mut order = Vec::new();
    for _ in 0..4 {
        match q.next(A, any(), true, u32::MAX, 60, &p, &|_| true) {
            Next::Message(m) => order.push(m.message),
            other => panic!("{other:?}"),
        }
        if order.last() == Some(&WM_TIMER) {
            break;
        }
    }
    assert_eq!(order[..3], [0x8046, WM_QUIT, WM_PAINT]);
    // A WM_TIMER filter skips the pending paint (paint-filter-timer).
    let t = Filter { hwnd: 0, min: WM_TIMER, max: WM_TIMER };
    assert_eq!(msg(q.next(A, t, true, u32::MAX, 60, &p, &|_| true)), WM_TIMER);
    // Thread timers: new ids; a -1 filter does not take them.
    let id = q.set_timer(A, 0, 0x1234, 10, 0, 0).unwrap();
    assert_ne!(id, 0x1234); // timer-thread-chosen
    assert_eq!(q.set_timer(A, 0, id, 60, 0, 0), Some(id)); // timer-thread-replace
    let minus = Filter { hwnd: u64::MAX, ..any() };
    assert_eq!(take(&mut q, A, minus, true, 100), Next::Empty);
    q.remove_window(5);
    assert!(!q.kill_timer(A, 5, 1));
}

fn key(hwnd: u64, message: u32, vk: u64, lparam: u64) -> Message {
    Message { hwnd, message, wparam: vk, lparam, ..Message::default() }
}

fn input_of(n: Next) -> Message {
    match n {
        Next::Input(m) => m,
        other => panic!("not input: {other:?}"),
    }
}

#[test]
fn input_comes_after_posted_messages_and_quit_and_before_paint_and_timers() {
    // M9 Task 27, D406: run r1 si-order, si-order-quit-first.
    struct Paint;
    impl PaintSource for Paint {
        fn needs_paint(&self, _: u32) -> Vec<u64> {
            vec![42]
        }
    }
    let e = Engine::new();
    let mut q = queues(&e);
    q.set_timer(A, 42, 1, 10, 0, 0);
    q.input(A, key(42, WM_KEYDOWN, 0x41, 0x001E_0001), 0).unwrap();
    post(&mut q, A, 42, 0x401);
    q.quit(A, 3, 0);
    let mut seen = Vec::new();
    for _ in 0..5 {
        let n = q.next(A, any(), true, u32::MAX, 20, &Paint, &|_| true);
        seen.push(match n {
            Next::Message(m) | Next::Input(m) => m.message,
            other => panic!("{other:?}"),
        });
    }
    assert_eq!(seen, [0x401, WM_QUIT, WM_KEYDOWN, WM_PAINT, WM_PAINT]);
    // Without the paint, the timer.
    assert_eq!(msg(take(&mut q, A, any(), true, 20)), WM_TIMER);
}

#[test]
fn key_input_sets_qs_key_at_once_and_peeks_filter_it() {
    let e = Engine::new();
    let mut q = queues(&e);
    // r1 si-status-at-once: 0x10001.
    q.input(A, key(42, WM_KEYDOWN, 0x41, 0x001E_0001), 0).unwrap();
    assert_eq!(q.status(A, qs::KEY, 0, false), 0x10001);
    assert_eq!(q.status(A, qs::KEY, 0, false), 0x10000);
    assert_eq!(q.new_bits(A, 0) & qs::KEY, 0);
    // A filter that does not take it (r1 si-peek-filter-b) and a type
    // selection without QS_KEY leave it.
    assert_eq!(take(&mut q, A, Filter { hwnd: 0, min: 0x102, max: 0x102 }, true, 0), Next::Empty);
    assert_eq!(take(&mut q, A, Filter { hwnd: 43, min: 0, max: 0 }, true, 0), Next::Empty);
    assert_eq!(q.next(A, any(), true, qs::POSTMESSAGE, 0, &(), &|_| true), Next::Empty);
    // PM_NOREMOVE leaves it; PM_REMOVE takes it.
    assert_eq!(input_of(take(&mut q, A, any(), false, 0)).wparam, 0x41);
    assert_eq!(input_of(take(&mut q, A, any(), true, 0)).wparam, 0x41);
    assert_eq!(take(&mut q, A, any(), true, 0), Next::Empty);
    assert_eq!(q.status(A, qs::KEY, 0, false), 0);
    // A destroyed window's input goes.
    q.input(A, key(42, WM_KEYDOWN, 0x41, 0x001E_0001), 0).unwrap();
    q.remove_window(42);
    assert_eq!(take(&mut q, A, any(), true, 0), Next::Empty);
}

#[test]
fn repeats_coalesce_into_the_newest_key_down() {
    let e = Engine::new();
    let mut q = queues(&e);
    // r1 si-repeat-b: three downs, one WM_KEYDOWN 0x00300003.
    q.input(A, key(42, WM_KEYDOWN, 0x42, 0x0030_0001), 0).unwrap();
    q.input(A, key(42, WM_KEYDOWN, 0x42, 0x4030_0001), 0).unwrap();
    q.input(A, key(42, WM_KEYDOWN, 0x42, 0x4030_0001), 0).unwrap();
    // Another key between: no coalescing across it.
    q.input(A, key(42, WM_KEYDOWN, 0x43, 0x002E_0001), 0).unwrap();
    q.input(A, key(42, WM_KEYDOWN, 0x42, 0x4030_0001), 0).unwrap();
    assert_eq!(input_of(take(&mut q, A, any(), true, 0)).lparam, 0x0030_0003);
    assert_eq!(input_of(take(&mut q, A, any(), true, 0)).wparam, 0x43);
    assert_eq!(input_of(take(&mut q, A, any(), true, 0)).lparam, 0x4030_0001);
    // A removed key-down is not added to.
    q.input(A, key(42, WM_KEYDOWN, 0x42, 0x4030_0001), 0).unwrap();
    assert_eq!(input_of(take(&mut q, A, any(), true, 0)).lparam, 0x4030_0001);
}

fn pointer(root: u64, kind: crate::mouse::Kind, x: i32) -> Message {
    let p = crate::mouse::Pointer { kind, root, captured: false, x, y: 0, buttons: 0, replay: false };
    Message { hwnd: root, message: p.base(), wparam: p.wparam(), x, pointer: Some(p), ..Message::default() }
}

#[test]
fn pointer_records_coalesce_set_their_bits_and_wait_for_completion() {
    // M9 Task 28, D429, D430: runs r1 `move-coalesced-count 1`,
    // `t-wheel-fractions-a`, `move-status`, `click-status-down`.
    use crate::mouse::Kind;
    let engine = Engine::new();
    let mut q = queues(&engine);
    q.pointer(A, pointer(7, Kind::Move, 1), 0).unwrap();
    q.pointer(A, pointer(7, Kind::Move, 2), 0).unwrap();
    q.pointer(A, pointer(7, Kind::Move, 3), 0).unwrap();
    assert_eq!(q.status(A, qs::MOUSEMOVE | qs::MOUSEBUTTON, 0, false), 0x20002);
    // One record, the newest point, handed out for completion and kept.
    let Next::Pointer(m) = take(&mut q, A, any(), true, 0) else { panic!("a pointer record") };
    assert_eq!(m.pointer.unwrap().x, 3);
    assert!(matches!(take(&mut q, A, any(), true, 0), Next::Pointer(_)));
    // A key-only retrieval leaves it alone.
    let keys = Filter { hwnd: 0, min: WM_KEYDOWN, max: WM_KEYUP };
    assert_eq!(take(&mut q, A, keys, true, 0), Next::Empty);
    // Completed: the message takes its place.
    let done = Message { hwnd: 8, message: 0x200, lparam: 0x0003_0002, ..Message::default() };
    assert!(q.complete(A, Some((A, done.clone())), 0));
    assert_eq!(input_of(take(&mut q, A, any(), true, 0)), done);
    assert_eq!(take(&mut q, A, any(), true, 0), Next::Empty);
    // Wheel turns add up; a press in between keeps them apart.
    q.pointer(A, pointer(7, Kind::Wheel(false, 30), 0), 0).unwrap();
    q.pointer(A, pointer(7, Kind::Wheel(false, 30), 0), 0).unwrap();
    q.pointer(A, pointer(7, Kind::Button(0, true), 0), 0).unwrap();
    q.pointer(A, pointer(7, Kind::Wheel(false, 120), 0), 0).unwrap();
    assert_eq!(q.status(A, qs::MOUSEBUTTON, 0, false) >> 16, qs::MOUSEBUTTON);
    let Next::Pointer(m) = take(&mut q, A, any(), true, 0) else { panic!("wheel") };
    assert_eq!(m.pointer.unwrap().kind, Kind::Wheel(false, 60));
    // Dropped (eaten): the next record comes.
    assert!(q.complete(A, None, 0));
    let Next::Pointer(m) = take(&mut q, A, any(), true, 0) else { panic!("button") };
    assert_eq!(m.pointer.unwrap().kind, Kind::Button(0, true));
    // Completed for another thread's window: queued there.
    let to_b = Message { hwnd: 9, message: 0x201, ..Message::default() };
    assert!(q.complete(A, Some((B, to_b.clone())), 0));
    assert_eq!(input_of(take(&mut q, B, any(), true, 0)), to_b);
    let Next::Pointer(m) = take(&mut q, A, any(), true, 0) else { panic!("last wheel") };
    assert_eq!(m.pointer.unwrap().kind, Kind::Wheel(false, 120));
}

#[test]
fn a_replayed_press_goes_ahead_of_other_input_and_merges_with_nothing() {
    // M9 Task 28, D446: the press that ended a menu comes back first.
    use crate::mouse::Kind;
    let engine = Engine::new();
    let mut q = queues(&engine);
    q.input(A, key(42, WM_KEYDOWN, 0x41, 0x001E_0001), 0).unwrap();
    q.pointer(A, pointer(7, Kind::Move, 1), 0).unwrap();
    q.pointer(A, pointer(7, Kind::Button(0, false), 1), 0).unwrap();
    let mut press = pointer(9, Kind::Button(0, true), 5);
    press.pointer.as_mut().unwrap().replay = true;
    q.pointer_front(A, press, 0).unwrap();
    // A move ahead of a move: not merged either.
    q.pointer_front(A, pointer(9, Kind::Move, 6), 0).unwrap();
    assert_eq!(q.status(A, qs::MOUSEBUTTON, 0, false) >> 16, qs::MOUSEBUTTON);
    let Next::Pointer(m) = take(&mut q, A, any(), true, 0) else { panic!("the front move") };
    assert_eq!((m.pointer.unwrap().kind, m.pointer.unwrap().root), (Kind::Move, 9));
    assert!(q.complete(A, None, 0));
    let Next::Pointer(m) = take(&mut q, A, any(), true, 0) else { panic!("the replayed press") };
    let p = m.pointer.unwrap();
    assert_eq!((p.kind, p.root, p.replay), (Kind::Button(0, true), 9, true));
    assert!(q.complete(A, None, 0));
    // Then the input that was there, in its order.
    assert!(matches!(take(&mut q, A, any(), true, 0), Next::Input(m) if m.message == WM_KEYDOWN));
    let Next::Pointer(m) = take(&mut q, A, any(), true, 0) else { panic!("the move") };
    assert_eq!(m.pointer.unwrap().x, 1);
    // Not a pointer record: refused.
    assert_eq!(q.pointer_front(A, Message::default(), 0), Err(87));
    // No queue: ERROR_INVALID_THREAD_ID.
    assert_eq!(q.pointer_front(99, pointer(9, Kind::Move, 0), 0), Err(1444));
}

/// SetMessageExtraInfo (Learn, D1314): the previous value; the next message
/// retrieved brings its own.
#[test]
fn extra_information_is_the_threads_until_the_next_message() {
    let e = Engine::new();
    let mut q = queues(&e);
    assert_eq!(q.set_extra(A, 7), 0);
    assert_eq!(q.set_extra(A, 8), 7);
    assert_eq!(q.queue(A).unwrap().last.extra, 8);
    assert_eq!(q.queue(B).unwrap().last.extra, 0);
    post(&mut q, A, 42, 0x401);
    take(&mut q, A, any(), true, 0);
    assert_eq!(q.set_extra(A, 9), 0);
    assert_eq!(q.set_extra(99, 9), 0, "a thread without a queue");
}

/// IsHungAppWindow (D1314): five seconds without looking for messages.
#[test]
fn a_thread_hangs_when_it_looks_for_no_messages() {
    let e = Engine::new();
    let mut q = queues(&e);
    assert!(!q.hung(99, 0));
    // Never looked: the clock starts with the first question.
    assert!(!q.hung(A, 1_000_000));
    assert!(!q.hung(A, 1_000_000 + HUNG_AFTER - 1));
    assert!(q.hung(A, 1_000_000 + HUNG_AFTER));
    take(&mut q, A, any(), true, 2_000_000);
    assert!(!q.hung(A, 2_000_000 + HUNG_AFTER - 1));
    assert!(q.hung(A, 2_000_000 + HUNG_AFTER));
}

/// GetCurrentInputMessageSource (D1314).
#[test]
fn the_source_of_the_current_message_is_told() {
    let e = Engine::new();
    let mut q = queues(&e);
    assert_eq!(q.input_source(99), (0, 0));
    assert_eq!(q.input_source(A), (0, 0));
    q.input(A, key(42, WM_KEYDOWN, 0x41, 1), 0).unwrap();
    q.input(A, Message { synthetic: true, ..key(42, 0x101, 0x41, 1) }, 0).unwrap();
    post(&mut q, A, 42, 0x401);
    assert_eq!(msg(take(&mut q, A, any(), true, 0)), 0x401);
    assert_eq!(q.input_source(A), (0, 0));
    assert_eq!(input_of(take(&mut q, A, any(), true, 0)).message, 0x100);
    assert_eq!(q.input_source(A), (1, 1));
    assert_eq!(input_of(take(&mut q, A, any(), true, 0)).message, 0x101);
    assert_eq!(q.input_source(A), (1, 2));
}

/// GetSendMessageReceiver (D1314): the innermost send that waits.
#[test]
fn the_receiver_of_a_waiting_send_is_told() {
    let e = Engine::new();
    let mut q = queues(&e);
    assert_eq!(q.send_receiver(A), 0);
    q.send(A, B, Envelope::new(7, 0x800a, 0, 0, false, SendKind::Notify), 0).unwrap();
    assert_eq!(q.send_receiver(A), 0);
    q.send(A, B, Envelope::new(8, 0x800a, 0, 0, false, SendKind::Sync), 0).unwrap();
    let id = q.send(A, B, Envelope::new(9, 0x800a, 0, 0, false, SendKind::Sync), 0).unwrap();
    assert_eq!((q.send_receiver(A), q.send_receiver(B)), (9, 0));
    q.abandon(id);
    assert_eq!(q.send_receiver(A), 8);
}
