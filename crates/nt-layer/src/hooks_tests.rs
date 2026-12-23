//! The hook chains and held low-level input (D442) against Learn's rules
//! (SetWindowsHookEx, CallNextHookEx, UnhookWindowsHookEx,
//! LowLevelKeyboardProc).
use super::*;
use crate::messages::{Filter, Message, Next};
use crate::sync::Engine;

const A: u32 = 11;
const B: u32 = 12;

#[test]
fn install_checks_in_order() {
    let mut h = Hooks::default();
    assert_eq!(h.install(15, 1, 1, A, 0, true), Err(INVALID_HOOK_FILTER));
    assert_eq!(h.install(-2, 1, 1, A, 0, true), Err(INVALID_HOOK_FILTER));
    assert_eq!(h.install(wh::HARDWARE, 1, 1, A, 0, true), Err(INVALID_HOOK_FILTER));
    assert_eq!(h.install(wh::CBT, 0, 1, A, A, true), Err(INVALID_FILTER_PROC));
    assert_eq!(h.install(wh::JOURNALRECORD, 1, 1, A, 0, true), Err(ACCESS_DENIED));
    assert_eq!(h.install(wh::JOURNALPLAYBACK, 1, 0, A, A, true), Err(ACCESS_DENIED));
    assert_eq!(h.install(wh::KEYBOARD_LL, 1, 1, A, A, true), Err(GLOBAL_ONLY_HOOK));
    assert_eq!(h.install(wh::SYSMSGFILTER, 1, 1, A, B, true), Err(GLOBAL_ONLY_HOOK));
    assert_eq!(h.install(wh::CBT, 1, 0, A, 0, true), Err(HOOK_NEEDS_HMOD));
    assert_eq!(h.install(wh::CBT, 1, 0, A, 999, false), Err(INVALID_PARAMETER));
    // Low-level hooks need no module; a thread hook needs none either.
    let ll = h.install(wh::MOUSE_LL, 1, 0, A, 0, false).unwrap();
    let t = h.install(wh::CALLWNDPROC, 2, 0, A, A, true).unwrap();
    assert_ne!(ll, t);
    assert!(ll != 0 && ll <= u64::from(u32::MAX));
    assert!(h.any(wh::MOUSE_LL) && h.any(wh::CALLWNDPROC) && !h.any(wh::CBT));
    assert_eq!(h.remove(t).map(|x| x.proc), Ok(2));
    assert_eq!(h.remove(t), Err(INVALID_HOOK_HANDLE));
    assert_eq!(h.remove(0), Err(INVALID_HOOK_HANDLE));
}

#[test]
fn chains_are_thread_hooks_then_global_newest_first() {
    let mut h = Hooks::default();
    let g1 = h.install(wh::CBT, 0x10, 1, B, 0, true).unwrap();
    let t1 = h.install(wh::CBT, 0x20, 0, A, A, true).unwrap();
    let g2 = h.install(wh::CBT, 0x30, 1, B, 0, true).unwrap();
    let t2 = h.install(wh::CBT, 0x40, 0, B, A, true).unwrap();
    let _other = h.install(wh::CBT, 0x50, 0, B, B, true).unwrap();
    let mut seen = Vec::new();
    let mut s = h.begin(A, wh::CBT);
    while let Some(step) = s {
        assert!(step.pushed);
        seen.push(step.hook.handle);
        s = h.next(A);
    }
    assert_eq!(seen, vec![t2, t1, g2, g1]);
    for _ in 0..4 {
        h.end(A);
    }
    // No frame: CallNextHookEx outside a hook finds nothing.
    assert_eq!(h.next(A), None);
    // Thread B's chain: its own hook, then the global ones.
    assert_eq!(h.begin(B, wh::CBT).map(|s| s.hook.proc), Some(0x50));
    assert_eq!(h.next(B).map(|s| s.hook.proc), Some(0x30));
}

#[test]
fn a_hook_removed_while_called_still_leads_to_the_next() {
    let mut h = Hooks::default();
    let first = h.install(wh::GETMESSAGE, 1, 1, A, 0, true).unwrap();
    let second = h.install(wh::GETMESSAGE, 2, 1, A, 0, true).unwrap();
    let s = h.begin(A, wh::GETMESSAGE).unwrap();
    assert_eq!(s.hook.handle, second);
    h.remove(second).unwrap();
    // Installed while the chain runs: not reached by it.
    let _late = h.install(wh::GETMESSAGE, 3, 1, A, 0, true).unwrap();
    assert_eq!(h.next(A).map(|s| s.hook.handle), Some(first));
    h.end(A);
    h.end(A);
}

/// D1085: a chain step says whether the hook takes ANSI text and whether the
/// hook that calls CallNextHookEx does, even one removed while it runs.
#[test]
fn steps_carry_the_character_sets() {
    let mut h = Hooks::default();
    let last = h.install(wh::CBT, 1, 1, A, 0, true).unwrap();
    let ansi = h.install(wh::CBT, 2, 0, A, A, true).unwrap();
    h.set_ansi(ansi);
    let first = h.install(wh::CBT, 3, 0, A, A, true).unwrap();
    h.set_ansi(0); // no hook: nothing changes
    let sets = |s: Option<Step>| s.map(|s| (s.hook.proc, s.hook.ansi, s.from_ansi));
    assert_eq!(sets(h.begin(A, wh::CBT)), Some((3, false, false)));
    assert_eq!(sets(h.next(A)), Some((2, true, false)));
    assert_eq!(h.remove(ansi).map(|x| x.ansi), Ok(true));
    assert_eq!(sets(h.next(A)), Some((1, false, true)));
    assert_eq!(h.next(A), None);
    for _ in 0..3 {
        h.end(A);
    }
    h.remove(first).unwrap();
    h.set_ansi(last);
    assert_eq!(sets(h.begin(A, wh::CBT)), Some((1, true, false)), "a chain's first step comes from no hook");
}

#[test]
fn low_level_hooks_run_in_their_thread() {
    let mut h = Hooks::default();
    let a = h.install(wh::KEYBOARD_LL, 1, 0, A, 0, false).unwrap();
    let b = h.install(wh::KEYBOARD_LL, 2, 0, B, 0, false).unwrap();
    // On A, the newest is B's: forwarded, no frame.
    let s = h.begin(A, wh::KEYBOARD_LL).unwrap();
    assert_eq!((s.hook.handle, s.pushed), (b, false));
    assert_eq!(h.next(A), None);
    // On B it is called; B's CallNextHookEx finds A's, to forward.
    let s = h.begin(B, wh::KEYBOARD_LL).unwrap();
    assert!(s.pushed);
    let n = h.next(B).unwrap();
    assert_eq!((n.hook.handle, n.pushed), (a, false));
    // A takes the forwarded call at A's own hook.
    let at = h.begin_at(A, wh::KEYBOARD_LL, n.hook.seq, true).unwrap();
    assert_eq!((at.hook.handle, at.pushed), (a, true));
    assert_eq!(h.next(A), None);
}

#[test]
fn a_threads_hooks_end_with_it() {
    let mut h = Hooks::default();
    h.install(wh::CBT, 1, 0, A, A, true).unwrap();
    h.install(wh::CBT, 2, 0, B, A, true).unwrap();
    h.install(wh::CBT, 3, 1, A, 0, true).unwrap();
    let keep = h.install(wh::CBT, 4, 1, B, 0, true).unwrap();
    assert!(h.begin(A, wh::CBT).is_some());
    assert_eq!(h.end_thread(A).len(), 3);
    assert_eq!(h.begin(B, wh::CBT).map(|s| s.hook.handle), Some(keep));
    assert_eq!(h.next(A), None);
}

fn low(id: i32) -> LowLevel {
    LowLevel { id, message: 0x100, data: [0; 32], len: 24 }
}

fn serve(q: &mut Queues, tid: u32, result: u64) -> u64 {
    match q.next(tid, Filter::default(), true, u32::MAX, 0, &(), &|_| false) {
        Next::Sent(id, e) => {
            assert_eq!((e.hwnd, e.message), (0, nt_types::window::private::HOOK_LL));
            q.received(tid, id, result, 0);
            e.wparam
        }
        other => panic!("no hook call: {other:?}"),
    }
}

#[test]
fn held_input_waits_for_the_hooks_in_order() {
    let engine = Engine::new();
    let mut q = Queues::default();
    q.create(A, engine.ready_source());
    let mut h = Hooks::default();
    // Nothing to hold for: an event with no low-level event is ready.
    h.hold(Box::new(1u32), Vec::new());
    let r = h.advance(&mut q, 0, LOW_LEVEL_TIMEOUT);
    assert_eq!(r.ready.len(), 1);
    assert!(!h.holding());
    let hook = h.install(wh::KEYBOARD_LL, 7, 0, A, 0, false).unwrap();
    let first = h.hold(Box::new(2u32), vec![low(wh::KEYBOARD_LL)]);
    h.hold(Box::new(3u32), Vec::new());
    let blocked = h.hold(Box::new(4u32), vec![low(wh::KEYBOARD_LL)]);
    assert!(h.advance(&mut q, 0, LOW_LEVEL_TIMEOUT).ready.is_empty());
    assert_eq!(h.deadline(), Some(LOW_LEVEL_TIMEOUT));
    assert_eq!(h.low_level_event(first).map(|l| l.len), Some(24));
    // The hook passes the first; the second follows; the third is blocked.
    assert_eq!(serve(&mut q, A, 0), first);
    let r = h.advance(&mut q, 1, LOW_LEVEL_TIMEOUT);
    let got: Vec<u32> = r.ready.into_iter().map(|e| *e.downcast::<u32>().unwrap()).collect();
    assert_eq!(got, vec![2, 3]);
    assert_eq!(serve(&mut q, A, 1), blocked);
    assert!(h.advance(&mut q, 2, LOW_LEVEL_TIMEOUT).ready.is_empty());
    assert!(!h.holding());
    // A hook that does not answer in time is removed and the input goes on.
    h.hold(Box::new(5u32), vec![low(wh::KEYBOARD_LL)]);
    assert!(h.advance(&mut q, 10, LOW_LEVEL_TIMEOUT).ready.is_empty());
    let r = h.advance(&mut q, 10 + LOW_LEVEL_TIMEOUT, LOW_LEVEL_TIMEOUT);
    assert_eq!(r.ready.len(), 1);
    assert_eq!(r.timed_out.iter().map(|x| x.handle).collect::<Vec<_>>(), vec![hook]);
    assert!(!h.any(wh::KEYBOARD_LL));
    // The withdrawn call never runs.
    assert_eq!(q.next(A, Filter::default(), true, u32::MAX, 0, &(), &|_| false), Next::Empty);
}

#[test]
fn a_hook_threads_end_answers_its_held_input() {
    let engine = Engine::new();
    let mut q = Queues::default();
    q.create(A, engine.ready_source());
    let mut h = Hooks::default();
    h.install(wh::MOUSE_LL, 7, 0, A, 0, false).unwrap();
    h.hold(Box::new(1u32), vec![low(wh::MOUSE_LL), low(wh::MOUSE_LL)]);
    assert!(h.advance(&mut q, 0, LOW_LEVEL_TIMEOUT).ready.is_empty());
    q.end_thread(A, 0);
    h.end_thread(A);
    assert_eq!(h.advance(&mut q, 0, LOW_LEVEL_TIMEOUT).ready.len(), 1);
}

#[test]
fn a_blocked_input_message_is_skipped() {
    let engine = Engine::new();
    let mut q = Queues::default();
    q.create(A, engine.ready_source());
    let m = Message { hwnd: 5, message: 0x100, wparam: 0x41, lparam: 1, ..Message::default() };
    q.input(A, m.clone(), 0).unwrap();
    assert!(!q.remove_input(A, &Message { wparam: 0x42, ..m.clone() }));
    assert!(q.remove_input(A, &m));
    assert_eq!(q.next(A, Filter::default(), true, u32::MAX, 0, &(), &|_| true), Next::Empty);
}
