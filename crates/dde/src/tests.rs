use std::alloc::System;
use std::vec::Vec;

use crate::gate::Gate;
use crate::ledger::{Ledger, Sent};
use crate::links::Links;
use crate::names::{Name, Names, wanted};
use crate::wire::{High, Record, decode, encode};
use crate::xact::{Answer, Xact, Xacts, valid};
use crate::*;

fn units(s: &str) -> Vec<u16, System> {
    let mut v = Vec::new_in(System);
    v.extend(s.encode_utf16());
    v
}

#[test]
fn packing_is_by_message() {
    for m in [msg::ADVISE, msg::DATA, msg::POKE, msg::ACK] {
        assert_eq!(packing(m), Pack::Block);
    }
    assert_eq!(packing(msg::EXECUTE), Pack::High);
    for m in [msg::INITIATE, msg::TERMINATE, msg::UNADVISE, msg::REQUEST, 0x400] {
        assert_eq!(packing(m), Pack::Words);
    }
    assert_eq!(words(0x11234, 0x5678), 0x5678_1234);
    // MAKELPARAM is a DWORD: not sign-extended.
    assert_eq!(words(1, 0xC001), 0xC001_0001);
}

fn sample() -> Record<System> {
    let mut r = Record::new(msg::DATA);
    r.bits = bits::RELEASE | bits::RESPONSE;
    r.format_name = Some(units("My format"));
    r.high = High::Name(units("item"));
    let mut d = Vec::new_in(System);
    d.extend_from_slice(b"hello");
    r.data = Some(d);
    r
}

#[test]
fn records_come_back_as_they_were() {
    let mut e = Record::new(msg::EXECUTE);
    e.handle = 0x1_2345_6789;
    e.data = Some(Vec::new_in(System));
    let mut i = Record::new(msg::INITIATE);
    i.low = High::Name(units("app"));
    i.high = High::Value(0);
    let mut a = Record::new(msg::ACK);
    a.high = High::Handle(77);
    for r in [sample(), e, i, a, Record::new(msg::TERMINATE)] {
        let b = encode(&r, System).unwrap();
        let back = decode(&b, System).unwrap();
        assert_eq!(std::format!("{back:?}"), std::format!("{r:?}"));
    }
}

#[test]
fn malformed_records_are_none() {
    let b = encode(&sample(), System).unwrap();
    for n in 0..b.len() {
        assert!(decode(&b[..n], System).is_none(), "cut at {n}");
    }
    let mut long = b.clone();
    long.push(0);
    assert!(decode(&long, System).is_none());
    // Every single changed byte is a record or none, never a panic.
    for at in 0..b.len() {
        for v in [0u8, 1, 0x7F, 0xFF] {
            let mut c = b.clone();
            c[at] = v;
            let _ = decode(&c, System);
        }
    }
    let mut other = b.clone();
    other[4..8].copy_from_slice(&0x400u32.to_le_bytes());
    assert!(decode(&other, System).is_none());
}

#[test]
fn the_senders_block_goes_when_the_receiver_would_have_freed_it() {
    let mut l = Ledger::new(System);
    // DATA with fRelease and no answer asked for: gone at once.
    assert_eq!(l.sent(1, 2, msg::DATA, bits::RELEASE, 5, 100), Sent::Free);
    // With an answer: at the acceptance; refused, it is the program's again.
    assert_eq!(l.sent(1, 2, msg::DATA, bits::RELEASE | bits::ACK_REQ, 5, 101), Sent::Keep);
    assert_eq!(l.sent(1, 2, msg::POKE, bits::RELEASE, 5, 102), Sent::Keep);
    assert_eq!(l.answered(false, 1, 2, bits::ACK, 5, 0), Some(101));
    assert_eq!(l.answered(false, 1, 2, 0, 5, 0), None);
    assert!(l.is_empty());
    // Without fRelease, and WM_DDE_EXECUTE's: always the program's.
    assert_eq!(l.sent(1, 2, msg::DATA, bits::ACK_REQ, 5, 103), Sent::Keep);
    assert_eq!(l.sent(1, 2, msg::EXECUTE, 0, 0, 104), Sent::Keep);
    assert!(l.is_empty());
    assert_eq!(l.sent(1, 2, msg::ADVISE, 0, 6, 105), Sent::Keep);
    // Another conversation's answer is not this one's.
    assert_eq!(l.answered(false, 1, 3, bits::ACK, 6, 0), None);
    assert_eq!(l.answered(false, 1, 2, bits::ACK, 6, 0), Some(105));
    // A NULL block (a warm link's DATA) is nothing to free.
    assert_eq!(l.sent(1, 2, msg::DATA, bits::RELEASE, 5, 0), Sent::Keep);
}

#[test]
fn the_receivers_copy_goes_when_the_sender_would_have_freed_it() {
    let mut l = Ledger::new(System);
    assert!(l.received(2, 1, msg::DATA, bits::RELEASE, 5, 200, 0));
    assert!(l.is_empty(), "the program frees it");
    assert!(l.received(2, 1, msg::ADVISE, bits::ACK_REQ, 5, 201, 0));
    assert_eq!(l.answered(true, 2, 1, 0, 5, 0), Some(201));
    assert!(l.received(2, 1, msg::ADVISE, 0, 5, 202, 0));
    assert_eq!(l.answered(true, 2, 1, bits::ACK, 5, 0), None);
    assert!(l.received(2, 1, msg::POKE, 0, 5, 203, 0));
    assert_eq!(l.answered(true, 2, 1, bits::ACK, 5, 0), Some(203));
    // WM_DDE_EXECUTE: by its handle, which goes back as the sender's.
    assert!(l.received(2, 1, msg::EXECUTE, 0, 0, 204, 0x1234_5678_9ABC));
    assert_eq!(l.original(2, 1, 204), Some(0x1234_5678_9ABC));
    assert_eq!(l.original(2, 9, 204), None);
    assert_eq!(l.answered(true, 2, 1, bits::ACK, 0, 204), Some(204));
    // What an ended conversation leaves.
    assert!(l.received(2, 1, msg::POKE, 0, 5, 205, 0));
    assert!(l.received(2, 1, msg::POKE, 0, 5, 206, 0));
    // What went out stays the program's.
    assert_eq!(l.sent(2, 1, msg::POKE, bits::RELEASE, 5, 207), Sent::Keep);
    assert_eq!((l.ended(2, 1), l.ended(2, 1), l.ended(2, 1)), (Some(205), Some(206), None));
    // Its answer may still be on the way, until the other side's end.
    assert_eq!(l.answered(false, 2, 1, bits::ACK, 5, 0), Some(207));
    assert_eq!(l.sent(2, 1, msg::POKE, bits::RELEASE, 5, 208), Sent::Keep);
    l.silent(2, 3);
    assert!(!l.is_empty());
    l.silent(2, 1);
    assert!(l.is_empty());
}

fn x(id: u32, kind: u32, item: u16, format: u16) -> Xact {
    Xact { id, kind, item, format, is_async: true, abandoned: false, user: 0, block: 0 }
}

#[test]
fn answers_go_to_the_oldest_transaction_they_fit() {
    let mut t = Xacts::new(System);
    assert!(t.begin(x(1, xtyp::REQUEST, 5, 1)));
    assert!(t.begin(x(2, xtyp::POKE, 5, 1)));
    assert!(t.begin(x(3, xtyp::REQUEST, 6, 1)));
    let mut e = x(4, xtyp::EXECUTE, 0, 0);
    e.block = 99;
    assert!(t.begin(e));
    assert_eq!(t.answer(Answer::Data { item: 6, format: 2 }), None);
    assert_eq!(t.answer(Answer::Data { item: 6, format: 1 }).unwrap().xact.id, 3);
    let d = t.answer(Answer::Ack { item: 5, status: 0 }).unwrap();
    assert_eq!((d.xact.id, d.error), (1, err::NOTPROCESSED));
    let d = t.answer(Answer::Ack { item: 5, status: bits::ACK | 7 }).unwrap();
    assert_eq!((d.xact.id, d.error, d.status), (2, err::NONE, 0x8007));
    assert_eq!(t.answer(Answer::Executed { block: 98, status: 0 }), None);
    let d = t.answer(Answer::Executed { block: 99, status: bits::BUSY }).unwrap();
    assert_eq!((d.xact.id, d.error), (4, err::BUSY));
    assert_eq!(t.ended(), None);
}

#[test]
fn an_abandoned_transaction_takes_its_answer() {
    let mut t = Xacts::new(System);
    assert!(t.begin(x(1, xtyp::REQUEST, 5, 1)));
    assert!(t.begin(x(2, xtyp::REQUEST, 5, 1)));
    assert!(t.abandon(1));
    assert!(!t.abandon(1));
    assert!(t.get(1).is_none());
    assert_eq!(t.last().unwrap().id, 2);
    assert!(t.answer(Answer::Data { item: 5, format: 1 }).unwrap().xact.abandoned);
    let d = t.answer(Answer::Data { item: 5, format: 1 }).unwrap();
    assert_eq!((d.xact.id, d.xact.abandoned), (2, false));
    // An accepting acknowledgement is not the data asked for.
    assert!(t.begin(x(3, xtyp::REQUEST, 5, 1)));
    assert_eq!(t.answer(Answer::Ack { item: 5, status: bits::ACK }).unwrap().error, err::NOTPROCESSED);
    // 0: every asynchronous one.
    assert!(t.begin(x(4, xtyp::POKE, 5, 1)));
    assert!(t.begin(Xact { is_async: false, ..x(5, xtyp::POKE, 5, 1) }));
    assert!(t.abandon(0));
    assert!(t.get(4).is_none() && t.get(5).is_some());
    t.cancel(5);
    assert_eq!(t.ended().map(|x| x.id), Some(4));
}

#[test]
fn only_client_transactions_are_valid() {
    for k in [xtyp::REQUEST, xtyp::POKE, xtyp::EXECUTE, xtyp::ADVSTOP, xtyp::ADVSTART, xtyp::ADVSTART | 12] {
        assert!(valid(k), "{k:#x}");
    }
    for k in [0, xtyp::ADVREQ, xtyp::CONNECT, xtyp::ADVDATA, xtyp::REQUEST | 4, 0xFFFF_FFFF] {
        assert!(!valid(k), "{k:#x}");
    }
    assert_eq!(timeout_error(xtyp::ADVSTART | 4), err::ADVACKTIMEOUT);
    assert_eq!(timeout_error(xtyp::REQUEST), err::DATAACKTIMEOUT);
    assert_eq!(timeout_error(xtyp::EXECUTE), err::EXECACKTIMEOUT);
    assert_eq!(timeout_error(xtyp::POKE), err::POKEACKTIMEOUT);
    assert_eq!(timeout_error(xtyp::ADVSTOP), err::UNADVACKTIMEOUT);
}

#[test]
fn a_loop_that_asks_for_answers_sends_one_at_a_time() {
    let mut l = Links::new(System);
    assert!(l.start(5, 1, false, true) && l.start(5, 2, true, false));
    assert!(l.may_post(5, 1));
    l.posted(5, 1, 70);
    assert!(!l.may_post(5, 1));
    let late = l.acked(5).unwrap();
    assert_eq!((late.item, late.format, late.changed, late.block), (5, 1, true, 70));
    assert!(l.may_post(5, 1));
    l.posted(5, 1, 71);
    let l2 = l.acked(5).unwrap();
    assert!(!l2.changed && l2.block == 71, "nothing changed meanwhile");
    assert_eq!(l.acked(5), None);
    // A loop without answers never waits.
    l.posted(5, 2, 72);
    assert!(l.may_post(5, 2));
    // Started again: the kind changes, there is still one.
    assert!(l.start(5, 2, false, false));
    assert_eq!(l.iter().filter(|l| l.format == 2).count(), 1);
    assert!(!l.may_post(9, 1));
    assert!(l.has(5, 0) && !l.has(6, 0));
    assert!(l.stop(5, 3).is_none());
    assert!(l.stop(0, 0).is_some() && l.stop(0, 0).is_some() && l.stop(0, 0).is_none());
    assert!(l.is_empty());
}

#[test]
fn the_gate_counts_only_what_can_block() {
    let mut g = Gate::from_command(gate::ENABLE_ONE).unwrap();
    assert!(g.pass(xtyp::DISCONNECT));
    assert_eq!(g, Gate::One);
    assert!(g.pass(xtyp::POKE));
    assert!(!g.pass(xtyp::POKE));
    assert!(g.pass(xtyp::ADVREQ));
    assert_eq!(g.status(), 8);
    assert_eq!(Gate::from_command(gate::QUERY_WAITING), None);
    assert!(Gate::default().pass(xtyp::REQUEST));
}

#[test]
fn names_and_filters() {
    let mut n = Names::new(System);
    // The filter is on and there is no name: not even a wild one.
    assert_eq!(n.initiate(0, 0), None);
    let (a, b) = (Name { base: 5, own: 9 }, Name { base: 6, own: 10 });
    assert!(n.register(a) && n.register(a) && n.register(b));
    assert_eq!(n.initiate(5, 1), Some((xtyp::CONNECT, 5)));
    assert_eq!(n.initiate(9, 1), Some((xtyp::CONNECT, 5)));
    assert_eq!(n.initiate(7, 1), None);
    assert_eq!(n.initiate(0, 1), Some((xtyp::WILDCONNECT, 0)));
    assert_eq!(n.initiate(5, 0), Some((xtyp::WILDCONNECT, 5)));
    n.filter = false;
    assert_eq!(n.initiate(7, 1), Some((xtyp::CONNECT, 7)));
    assert_eq!((n.unregister(5), n.unregister(5)), (Some(a), None));
    assert_eq!((n.unregister(0), n.unregister(0)), (Some(b), None));

    assert!(wanted(0, xtyp::CONNECT));
    assert!(!wanted(names::CLIENT_ONLY, xtyp::CONNECT));
    assert!(!wanted(names::CLIENT_ONLY, xtyp::EXECUTE));
    assert!(wanted(names::CLIENT_ONLY, xtyp::ADVDATA));
    assert!(!wanted(0x20_0000, xtyp::DISCONNECT));
    assert!(wanted(0x20_0000, xtyp::REGISTER));
    // CBF_FAIL_SELFCONNECTIONS alone bars nothing by its type.
    assert!(wanted(names::FAIL_SELF, xtyp::CONNECT));
}

#[test]
fn an_items_atom_is_held_until_the_answer() {
    let mut l = Ledger::new(System);
    assert!(l.hold(1, 2, msg::REQUEST, 0, 5) && l.hold(1, 2, msg::REQUEST, 0, 5));
    assert!(!l.hold(1, 2, msg::DATA, bits::RELEASE, 5));
    assert!(!l.hold(1, 2, msg::ACK, 0, 5));
    assert!(!l.hold(1, 2, msg::ADVISE, 0, 0));
    assert!(l.hold(1, 2, msg::DATA, bits::ACK_REQ, 6));
    assert!(l.let_go(1, 2, 5) && !l.let_go(1, 3, 5) && l.let_go(1, 2, 5) && !l.let_go(1, 2, 5));
    assert_eq!((l.ended_item(1, 2), l.ended_item(1, 2)), (Some(6), None));
    assert!(l.is_empty());
}
