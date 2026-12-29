//! Host tests of the session table, the volume combination, the events and
//! registrations, and the identifiers (D489, D490).

extern crate std;

use std::string::String;
use std::vec::Vec;

use crate::device::Flow;
use crate::guid::Guid;
use crate::hr;
use crate::id;
use crate::session::{self, EventKind, Freed, Handle, Key, Ref, Table, Text, Volume};

const EP: Guid = [0x11; 16];
const OTHER_EP: Guid = [0x22; 16];
const S1: Guid = [0x33; 16];
const CTX: Guid = [0x44; 16];

fn key(session: Guid) -> Key {
    Key { flow: Flow::Render, endpoint: EP, session, cross: false }
}

fn drain(t: &mut Table) -> Vec<(EventKind, Option<Guid>, bool)> {
    let mut v = Vec::new();
    while let Some((e, d)) = t.pop() {
        v.push((e.kind, e.context, d));
    }
    v
}

#[test]
fn sessions_are_found_by_key_and_freed_when_unreferenced() {
    let mut t = Table::new();
    let a = t.open(&key([0; 16]), 2, Ref::Object).unwrap();
    assert_eq!(t.open(&key([0; 16]), 2, Ref::Control), Ok(a), "the same key, the same session");
    let b = t.open(&key(S1), 2, Ref::Object).unwrap();
    assert_ne!(a, b, "another session GUID");
    let cross = t.open(&Key { cross: true, ..key([0; 16]) }, 2, Ref::Object).unwrap();
    assert_ne!(a, cross, "cross-process is part of the key");
    let other = t.open(&Key { endpoint: OTHER_EP, ..key([0; 16]) }, 2, Ref::Object).unwrap();
    assert_ne!(a, other);
    let capture = t.open(&Key { flow: Flow::Capture, ..key([0; 16]) }, 2, Ref::Object).unwrap();
    assert_ne!(a, capture);
    assert_eq!(t.drop_ref(a, Ref::Object), Freed::default());
    assert!(t.key(a).is_some(), "the control still holds it");
    assert_eq!(t.drop_ref(a, Ref::Control), Freed::default());
    assert_eq!(t.key(a), None, "freed with its last reference");
    let again = t.open(&key([0; 16]), 2, Ref::Object).unwrap();
    assert_ne!(again, a, "a freed session's handle never names a new one");
    assert_eq!(t.check(a), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED), "a stale handle is refused");
    assert_eq!(t.add_ref(a, Ref::Object), Err(hr::E_FAIL));
    assert!(Handle::from_raw(0).is_none());
    assert_eq!(Handle::from_raw(again.to_raw()), Some(again));
}

#[test]
fn the_table_is_bounded() {
    let mut t = Table::new();
    for i in 0..session::MAX_SESSIONS as u8 {
        t.open(&key([i; 16]), 2, Ref::Object).unwrap();
    }
    assert_eq!(t.open(&key([0xEE; 16]), 2, Ref::Object), Err(hr::E_OUTOFMEMORY), "32 at most (D489 item 1)");
    assert_eq!(t.join(&key([0xEE; 16]), 2, 0x1000), Err(hr::E_OUTOFMEMORY));
    // An existing session can still be joined.
    assert!(t.join(&key([0; 16]), 2, 0x1000).is_ok());
    let mut t = Table::new();
    for i in 0..session::MAX_MEMBERS as u64 {
        t.join(&key([0; 16]), 2, 0x1000 + i).unwrap();
    }
    assert_eq!(t.join(&key(S1), 2, 0x9999), Err(hr::E_OUTOFMEMORY), "64 clients at most");
    assert!(t.open(&key(S1), 2, Ref::Object).is_ok(), "the refused join left no session behind");
}

#[test]
fn state_follows_clients_and_running_streams() {
    let mut t = Table::new();
    let c = t.open(&key([0; 16]), 2, Ref::Control).unwrap();
    assert_eq!(t.state(c), Ok(session::STATE_INACTIVE), "no stream yet (D517: r4 `sess-control-state 0`)");
    let h = t.join(&key([0; 16]), 2, 0xA).unwrap();
    assert_eq!(h, c);
    assert_eq!(t.state(h), Ok(session::STATE_INACTIVE));
    t.set_running(h, true);
    assert_eq!(t.state(h), Ok(session::STATE_ACTIVE));
    t.join(&key([0; 16]), 2, 0xB).unwrap();
    t.set_running(h, true);
    t.set_running(h, false);
    assert_eq!(t.state(h), Ok(session::STATE_ACTIVE), "one stream still runs");
    t.set_running(h, false);
    assert_eq!(t.state(h), Ok(session::STATE_INACTIVE));
    let _ = t.leave(h, 0xB, false);
    let _ = t.leave(h, 0xA, false);
    // D519: inactive, not expired, and no event (native run r5
    // `sess2-state-after-last-stream 0`, `-events-at-release 0`).
    assert_eq!(t.state(h), Ok(session::STATE_INACTIVE), "the last stream released");
    let states: Vec<u32> = drain(&mut t)
        .into_iter()
        .filter_map(|(k, _, _)| if let EventKind::State(s) = k { Some(s) } else { None })
        .collect();
    assert_eq!(states, [session::STATE_ACTIVE, session::STATE_INACTIVE], "one event per change");
    // A client that is released while running leaves as stopped: inactive,
    // with its event.
    t.join(&key([0; 16]), 2, 0xC).unwrap();
    t.set_running(h, true);
    let _ = t.leave(h, 0xC, true);
    assert_eq!(t.state(h), Ok(session::STATE_INACTIVE));
    let states: Vec<u32> = drain(&mut t)
        .into_iter()
        .filter_map(|(k, _, _)| if let EventKind::State(s) = k { Some(s) } else { None })
        .collect();
    assert_eq!(states, [session::STATE_ACTIVE, session::STATE_INACTIVE]);
}

#[test]
fn members_are_the_sessions_clients() {
    let mut t = Table::new();
    let h = t.join(&key([0; 16]), 2, 0xA).unwrap();
    t.join(&key([0; 16]), 2, 0xB).unwrap();
    let g = t.join(&key(S1), 2, 0xC).unwrap();
    let mut m: Vec<u64> = t.members(h).collect();
    m.sort();
    assert_eq!(m, [0xA, 0xB]);
    assert_eq!(t.members(g).collect::<Vec<_>>(), [0xC]);
    assert_eq!(t.leave(h, 0xA, false), Freed::default());
    assert_eq!(t.members(h).collect::<Vec<_>>(), [0xB]);
}

#[test]
fn simple_volume_checks_levels_and_signals_every_call() {
    let mut t = Table::new();
    let h = t.open(&key([0; 16]), 2, Ref::Control).unwrap();
    assert_eq!(t.get_volume(h), Ok(Volume::new(2)), "1.0, unmuted, channels 1.0");
    for bad in [-0.01, 1.01, f32::NAN, f32::INFINITY] {
        assert_eq!(t.set_master(h, bad, None), Err(hr::E_INVALIDARG), "{bad}");
    }
    assert_eq!(t.set_master(h, 0.5, Some(CTX)), Ok(true));
    assert_eq!(t.set_master(h, 0.5, Some(CTX)), Ok(false), "no change, an event all the same (D519)");
    assert_eq!(t.set_mute(h, true, None), Ok(true));
    assert_eq!(t.set_mute(h, true, None), Ok(false));
    assert_eq!(t.set_master(h, 0.0, None), Ok(true));
    assert_eq!(t.set_master(h, 1.0, None), Ok(true));
    let ev = drain(&mut t);
    assert_eq!(
        ev,
        [
            (EventKind::SimpleVolume { level: 0.5, mute: false }, Some(CTX), true),
            (EventKind::SimpleVolume { level: 0.5, mute: false }, Some(CTX), true),
            (EventKind::SimpleVolume { level: 0.5, mute: true }, None, true),
            (EventKind::SimpleVolume { level: 0.5, mute: true }, None, true),
            (EventKind::SimpleVolume { level: 0.0, mute: true }, None, true),
            (EventKind::SimpleVolume { level: 1.0, mute: true }, None, true),
        ]
    );
}

#[test]
fn channel_volumes_check_and_always_signal() {
    let mut t = Table::new();
    let h = t.open(&key([0; 16]), 2, Ref::Control).unwrap();
    assert_eq!(t.set_channel(h, 2, 0.5, None), Err(hr::E_INVALIDARG), "past the count");
    assert_eq!(t.set_channel(h, 0, 1.5, None), Err(hr::E_INVALIDARG));
    assert_eq!(t.set_channel(h, 1, 0.25, Some(CTX)), Ok(()));
    assert_eq!(t.set_channel(h, 1, 0.25, None), Ok(()), "the same level is an event too");
    assert_eq!(t.set_all(h, &[0.5], None), Err(hr::E_INVALIDARG), "wrong count");
    assert_eq!(t.set_all(h, &[0.5, 2.0], None), Err(hr::E_INVALIDARG));
    assert_eq!(t.get_volume(h).unwrap().levels[..2], [1.0, 0.25], "a refused SetAllVolumes changes nothing");
    assert_eq!(t.set_all(h, &[0.5, 0.75], None), Ok(()));
    let ev = drain(&mut t);
    let mut want = [1.0f32; 8];
    want[1] = 0.25;
    let mut all = [1.0f32; 8];
    all[0] = 0.5;
    all[1] = 0.75;
    assert_eq!(
        ev,
        [
            (EventKind::ChannelVolume { count: 2, levels: want, changed: 1 }, Some(CTX), true),
            (EventKind::ChannelVolume { count: 2, levels: want, changed: 1 }, None, true),
            (EventKind::ChannelVolume { count: 2, levels: all, changed: session::ALL_CHANNELS }, None, true),
        ]
    );
}

#[test]
fn render_gain_multiplies_the_stream_and_session_levels() {
    let mut v = Volume::new(2);
    let g = session::render_gain(&[1.0, 1.0], &v);
    assert_eq!((g.scalar, g.count, g.unmapped), (1.0, 0, false), "all 1.0: no factors");
    v.master = 0.5;
    v.levels[1] = 0.25;
    let g = session::render_gain(&[0.5, 1.0], &v);
    assert_eq!(g.scalar, 0.5, "the master is the stream's scalar gain");
    assert_eq!((g.count, g.factors[0], g.factors[1]), (2, 0.5, 0.25), "stream times session channel");
    v.mute = true;
    assert_eq!(session::render_gain(&[1.0, 1.0], &v).scalar, 0.0, "muted");
    // Another channel count: equal session levels fold into the scalar...
    let mut v = Volume::new(2);
    v.levels[0] = 0.5;
    v.levels[1] = 0.5;
    let g = session::render_gain(&[1.0], &v);
    assert_eq!((g.scalar, g.count, g.unmapped), (0.5, 0, false));
    // ...unequal ones are not applied, and say so.
    v.levels[1] = 0.25;
    let g = session::render_gain(&[1.0], &v);
    assert_eq!((g.scalar, g.count, g.unmapped), (1.0, 0, true));
    let (f, unmapped) = session::capture_factors(&[0.5, 1.0], &Volume { master: 0.5, ..Volume::new(2) });
    assert_eq!((f[0], f[1], unmapped), (0.25, 0.5, false), "capture: everything in the factors");
}

#[test]
fn texts_grouping_and_ducking() {
    let mut t = Table::new();
    let h = t.open(&key([0; 16]), 2, Ref::Control).unwrap();
    assert_eq!(t.text(h, Text::DisplayName), Ok(0), "empty until set");
    assert_eq!(t.set_text(h, Text::DisplayName, 0x500, 0x501, Some(CTX)), Ok(0));
    assert_eq!(t.set_text(h, Text::DisplayName, 0x600, 0x601, None), Ok(0x500), "the old one to free");
    assert_eq!(t.set_text(h, Text::IconPath, 0x700, 0x701, None), Ok(0));
    assert_eq!(t.grouping(h), Ok([0; 16]), "GUID_NULL by default");
    assert_eq!(t.set_grouping(h, &S1, None), Ok(true));
    assert_eq!(t.set_grouping(h, &S1, None), Ok(false));
    assert_eq!(t.grouping(h), Ok(S1));
    assert_eq!(t.set_duck_opt_out(h, true), Ok(()));
    let ev = drain(&mut t);
    assert_eq!(
        ev,
        [
            (EventKind::DisplayName { text: 0x501 }, Some(CTX), true),
            (EventKind::DisplayName { text: 0x601 }, None, true),
            (EventKind::IconPath { text: 0x701 }, None, true),
            (EventKind::Grouping { param: S1 }, None, true),
        ]
    );
    assert_eq!(ev[0].0.text(), Some(0x501));
    assert_eq!(EventKind::State(0).text(), None);
    // The session's strings come back when it goes.
    assert_eq!(t.drop_ref(h, Ref::Control), Freed { name: 0x600, icon: 0x700 });
}

#[test]
fn delivery_needs_a_control_or_a_manager_and_registrations_keep_the_session() {
    let mut t = Table::new();
    let h = t.open(&key([0; 16]), 2, Ref::Object).unwrap();
    t.set_master(h, 0.5, None).unwrap();
    assert!(!drain(&mut t)[0].2, "only a volume object: not delivered (D489 item 6)");
    t.manager_made(Flow::Render, &EP).unwrap();
    t.set_master(h, 0.25, None).unwrap();
    assert!(drain(&mut t)[0].2, "a manager of its endpoint");
    t.manager_made(Flow::Render, &OTHER_EP).unwrap();
    t.manager_freed(Flow::Render, &EP);
    t.set_master(h, 0.5, None).unwrap();
    assert!(!drain(&mut t)[0].2, "another endpoint's manager does not count");
    t.add_ref(h, Ref::Control).unwrap();
    t.set_master(h, 0.25, None).unwrap();
    assert!(drain(&mut t)[0].2);
    // A registration keeps the entry after its objects went.
    assert_eq!(t.registered(h, true), Freed::default());
    let _ = t.drop_ref(h, Ref::Control);
    let _ = t.drop_ref(h, Ref::Object);
    assert!(t.key(h).is_some(), "still registered");
    let _ = t.registered(h, false);
    assert_eq!(t.key(h), None);
    for _ in 0..session::MAX_MANAGERS - 1 {
        t.manager_made(Flow::Capture, &[0x55; 16]).unwrap();
    }
    for i in 0..session::MAX_MANAGERS as u8 - 2 {
        t.manager_made(Flow::Capture, &[i; 16]).unwrap();
    }
    assert_eq!(t.manager_made(Flow::Capture, &[0x66; 16]), Err(hr::E_OUTOFMEMORY), "16 endpoints at most");
}

#[test]
fn the_event_queue_is_bounded_and_frees_dropped_texts() {
    let mut t = Table::new();
    let h = t.open(&key([0; 16]), 2, Ref::Control).unwrap();
    t.set_text(h, Text::DisplayName, 0x10, 0x11, None).unwrap();
    for i in 0..session::MAX_EVENTS {
        t.set_channel(h, 0, (i % 2) as f32, None).unwrap();
    }
    assert!(t.take_lost(), "the oldest went");
    assert!(!t.take_lost(), "reported once");
    let (orphans, n) = t.take_orphans();
    assert_eq!(&orphans[..n], [0x11], "its text is for the DLL to free");
    assert_eq!(t.take_orphans().1, 0);
    assert_eq!(drain(&mut t).len(), session::MAX_EVENTS);
}

#[test]
fn a_removed_endpoint_disconnects_its_sessions_once() {
    let mut t = Table::new();
    let a = t.join(&key([0; 16]), 2, 0xA).unwrap();
    let b = t.open(&key(S1), 2, Ref::Control).unwrap();
    let c = t.open(&Key { endpoint: OTHER_EP, ..key([0; 16]) }, 2, Ref::Control).unwrap();
    drain(&mut t);
    assert_eq!(t.disconnect(Flow::Capture, &EP), 0, "the other flow's endpoint");
    assert_eq!(t.disconnect(Flow::Render, &EP), 2);
    assert_eq!(t.disconnect(Flow::Render, &EP), 0, "once");
    let ev = drain(&mut t);
    assert_eq!(ev.len(), 2);
    assert!(ev.iter().all(|e| e.0 == EventKind::Disconnected(session::DISCONNECT_DEVICE_REMOVAL) && e.1.is_none()));
    for h in [a, b] {
        assert_eq!(t.state(h), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED), "D489 item 10");
        assert_eq!(t.set_master(h, 0.5, None), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
        assert_eq!(t.get_volume(h), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
        assert_eq!(t.text(h, Text::IconPath), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
        assert!(t.volume(h).is_some(), "the samples still read it");
    }
    assert_eq!(t.state(c), Ok(session::STATE_INACTIVE), "another endpoint is untouched");
    // A new client on the returning endpoint opens a new session.
    let d = t.join(&key([0; 16]), 2, 0xB).unwrap();
    assert_ne!(d, a);
    // The disconnected session's client leaves without a state event.
    let _ = t.leave(a, 0xA, false);
    assert!(drain(&mut t).iter().all(|e| e.0 == EventKind::State(session::STATE_INACTIVE)), "only d's");
}

#[test]
fn registrations_find_by_session_and_pointer() {
    let mut s = [(0u64, 0u64); session::MAX_REGISTRATIONS];
    let mut t = Table::new();
    let a = t.open(&key([0; 16]), 2, Ref::Control).unwrap();
    let b = t.open(&key(S1), 2, Ref::Control).unwrap();
    assert_eq!(session::register(&mut s, a, 0), Err(hr::E_POINTER));
    assert_eq!(session::unregister(&mut s, a, 0), Err(hr::E_POINTER));
    assert_eq!(session::unregister(&mut s, a, 0x100), Err(hr::E_NOTFOUND));
    assert_eq!(session::register(&mut s, a, 0x100), Ok(0));
    assert_eq!(session::register(&mut s, a, 0x100), Ok(1), "twice: two entries");
    assert_eq!(session::unregister(&mut s, b, 0x100), Err(hr::E_NOTFOUND), "another session's");
    assert_eq!(session::unregister(&mut s, a, 0x100), Ok(0));
    assert_eq!(session::unregister(&mut s, a, 0x100), Ok(1));
    assert_eq!(session::unregister(&mut s, a, 0x100), Err(hr::E_NOTFOUND));
    for i in 0..session::MAX_REGISTRATIONS as u64 {
        session::register(&mut s, b, 0x1000 + i).unwrap();
    }
    assert_eq!(session::register(&mut s, a, 0x100), Err(hr::E_OUTOFMEMORY), "64 at most");
}

#[test]
fn identifiers_have_minwines_shape() {
    let k = key(S1);
    let image: Vec<u16> = "C:\\app\\x.exe".encode_utf16().collect();
    let mut out = [0u16; 256];
    let n = session::identifier(&mut out, &k, &image, None);
    let text = String::from_utf16(&out[..n]).unwrap();
    let ep = String::from_utf16(&id::format(Flow::Render, &EP)[..id::UNITS]).unwrap();
    let g = String::from_utf16(&id::guid_text(&S1)).unwrap();
    assert_eq!(text, std::format!("{ep}|C:\\app\\x.exe%b{g}"));
    let n = session::identifier(&mut out, &k, &image, Some(4321));
    assert_eq!(String::from_utf16(&out[..n]).unwrap(), std::format!("{text}|4321"), "the instance adds the pid");
    let n = session::identifier(&mut out, &k, &image, Some(0));
    assert!(String::from_utf16(&out[..n]).unwrap().ends_with("|0"));
    let cross = Key { cross: true, ..k };
    let n = session::identifier(&mut out, &cross, &image, None);
    assert_eq!(String::from_utf16(&out[..n]).unwrap(), std::format!("{ep}|%b{g}"), "no application for cross");
    let mut small = [0u16; 10];
    assert_eq!(session::identifier(&mut small, &k, &image, None), 10, "cut at the buffer");
    assert_eq!(&String::from_utf16(&small).unwrap(), &ep[..10]);
}

#[test]
fn a_new_session_starts_with_the_default_grouping_and_inactive() {
    // D517: r4's `m9_wasapi_session` read a grouping parameter other than
    // GUID_NULL, and a session without a stream answered inactive. D519:
    // each session made is reported, so the DLL gives the next one a new
    // grouping parameter (r5 `sess2-grouping-two-sessions other`).
    let mut t = Table::new();
    assert!(!t.take_made());
    let a = t.open(&key([1; 16]), 2, Ref::Control).unwrap();
    assert!(t.take_made(), "a session was made");
    assert!(!t.take_made(), "reported once");
    assert_eq!(t.grouping(a), Ok([0; 16]), "no default given yet");
    t.set_default_grouping(&[7; 16]);
    let b = t.open(&key([2; 16]), 2, Ref::Control).unwrap();
    assert!(t.take_made());
    t.open(&key([2; 16]), 2, Ref::Control).unwrap();
    assert!(!t.take_made(), "an existing session is no new one");
    assert_eq!(t.grouping(b), Ok([7; 16]));
    assert_eq!(t.grouping(a), Ok([0; 16]), "an existing session keeps its own");
    assert_eq!(t.set_grouping(b, &[7; 16], None), Ok(false), "unchanged: no event");
    assert_eq!(t.state(b), Ok(session::STATE_INACTIVE));
    let h = t.join(&key([2; 16]), 2, 0xA).unwrap();
    assert_eq!(t.state(h), Ok(session::STATE_INACTIVE));
    let _ = t.leave(h, 0xA, false);
    assert_eq!(t.state(h), Ok(session::STATE_INACTIVE), "also once its last stream went (D519)");
}
