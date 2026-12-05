//! `wave`: waveOut with devices, each rule against the native line it comes
//! from (`m9_winmm_probe` r4, run 46186161982; D513, D514).

extern crate std;

use std::string::String;
use std::vec;
use std::vec::Vec;

use crate::code::*;
use crate::mme::{MAPPER, WAVE_FORMAT_QUERY};
use crate::wave::*;

// ------------------------------------------------------------ a fake header memory

/// Headers 1..=N as plain records: flags, length, loops, link.
struct Mem {
    h: [(u32, u32, u32, u64); 16],
}

impl Mem {
    fn new() -> Mem {
        Mem { h: [(0, 0, 0, 0xCCCC); 16] }
    }
    fn hdr(&mut self, i: u64, len: u32, flags: u32, loops: u32) -> u64 {
        self.h[i as usize] = (flags | WHDR_PREPARED, len, loops, 0xCCCC);
        i
    }
}

impl Headers for Mem {
    fn flags(&self, h: u64) -> u32 {
        self.h[h as usize].0
    }
    fn set_flags(&mut self, h: u64, f: u32) {
        self.h[h as usize].0 = f;
    }
    fn length(&self, h: u64) -> u32 {
        self.h[h as usize].1
    }
    fn loops(&self, h: u64) -> u32 {
        self.h[h as usize].2
    }
    fn link(&self, h: u64) -> u64 {
        self.h[h as usize].3
    }
    fn set_link(&mut self, h: u64, n: u64) {
        self.h[h as usize].3 = n;
    }
}

/// Records each copy as (at, header, from, n), and the bytes per header.
#[derive(Default)]
struct Out {
    copies: Vec<(u32, u64, u32, u32)>,
    per: [u64; 16],
}

impl Sink for Out {
    fn copy(&mut self, at: u32, h: u64, from: u32, n: u32) {
        self.copies.push((at, h, from, n));
        self.per[h as usize] += u64::from(n);
    }
}

fn write_all(q: &mut Queue, m: &mut Mem, hs: &[u64]) {
    for &h in hs {
        let f = write(m.flags(h)).unwrap();
        m.set_flags(h, f);
        q.push(m, h);
    }
}

/// Feed `room` frames, then play everything fed; the headers returned.
fn play(q: &mut Queue, m: &mut Mem, o: &mut Out, room: u32, block: u32) -> Vec<u64> {
    q.fill(m, o, room, block);
    q.update(0);
    let mut done = Vec::new();
    while let Some(h) = q.pop_done(m) {
        done.push(h);
    }
    done
}

// ------------------------------------------------------------ headers

#[test]
fn prepare_adds_the_flag_keeps_the_others_and_is_idempotent() {
    // r4 `hdr-flags-after-prepare 0x2`, `hdr-prepare-twice 0`,
    // `loop-flags-after-prepare 0xe`.
    assert_eq!(prepare(0), Ok(WHDR_PREPARED));
    assert_eq!(prepare(WHDR_PREPARED), Ok(WHDR_PREPARED));
    assert_eq!(prepare(WHDR_BEGINLOOP | WHDR_ENDLOOP), Ok(0xE));
    assert_eq!(prepare(WHDR_DONE), Ok(WHDR_DONE | WHDR_PREPARED));
    assert_eq!(prepare(WHDR_PREPARED | WHDR_INQUEUE), Ok(WHDR_PREPARED | WHDR_INQUEUE), "queued: no effect");
}

#[test]
fn prepare_refuses_a_header_marked_queued() {
    // r4 `hdr-prepare-preset-flags 11` (0x80000011).
    assert_eq!(prepare(0x8000_0011), Err(MMSYSERR_INVALPARAM));
    assert_eq!(prepare(WHDR_INQUEUE), Err(MMSYSERR_INVALPARAM));
}

#[test]
fn unprepare_answers_unprepared_headers_before_the_handle() {
    // r4 `hdr-unprepare-never-prepared 0`, `hdr-unprepare-preset 11`.
    assert_eq!(unprepare_first(0), Some(MMSYSERR_NOERROR));
    assert_eq!(unprepare_first(WHDR_DONE), Some(MMSYSERR_NOERROR));
    assert_eq!(unprepare_first(0x8000_0011), Some(MMSYSERR_INVALPARAM));
    assert_eq!(unprepare_first(WHDR_PREPARED), None);
    // r4 `hdr-unprepare-while-queued 33`, `hdr-flags-after-unprepare 0x1`.
    assert_eq!(unprepare(WHDR_PREPARED | WHDR_INQUEUE), Err(WAVERR_STILLPLAYING));
    assert_eq!(unprepare(WHDR_PREPARED | WHDR_DONE), Ok(WHDR_DONE));
}

#[test]
fn write_queues_a_prepared_header_once() {
    // r4 `hdr-flags-after-write 0x12`, `hdr-write-while-queued 33`,
    // `hdr-write-after-unprepare 34`, `hdr-write-done-again 0`.
    assert_eq!(write(WHDR_PREPARED), Ok(WHDR_PREPARED | WHDR_INQUEUE));
    assert_eq!(write(WHDR_PREPARED | WHDR_DONE), Ok(WHDR_PREPARED | WHDR_INQUEUE));
    assert_eq!(write(WHDR_PREPARED | WHDR_INQUEUE), Err(WAVERR_STILLPLAYING));
    assert_eq!(write(WHDR_DONE), Err(WAVERR_UNPREPARED));
    assert_eq!(write(0), Err(WAVERR_UNPREPARED));
    // r4 `hdr-flags-after-done 0x3`.
    assert_eq!(done(WHDR_PREPARED | WHDR_INQUEUE), 0x3);
}

// ------------------------------------------------------------ the queue

#[test]
fn headers_return_in_order_only_once_played() {
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let (a, b) = (m.hdr(1, 400, 0, 0), m.hdr(2, 400, 0, 0));
    write_all(&mut q, &mut m, &[a, b]);
    assert!(q.queued());
    // 150 frames of 4 bytes fit: all of a, half of b.
    assert_eq!(q.fill(&mut m, &mut o, 150, 4), 150);
    assert_eq!(o.copies, vec![(0, a, 0, 400), (400, b, 0, 200)]);
    // Nothing returns while 100 frames are still in the client.
    q.update(100);
    assert_eq!(q.pop_done(&mut m), None, "a ends at frame 100; only 50 played");
    assert_eq!(q.update(50), 100);
    assert_eq!(q.pop_done(&mut m), Some(a));
    assert_eq!(m.flags(a), WHDR_PREPARED | WHDR_DONE);
    assert_eq!(m.link(a), 0, "the link is cleared when returned");
    assert_eq!(q.pop_done(&mut m), None, "b is not fully fed");
    assert_eq!(q.fill(&mut m, &mut o, 1000, 4), 50);
    q.update(0);
    assert_eq!(q.pop_done(&mut m), Some(b));
    assert!(!q.queued());
    assert_eq!(q.played(), 200);
}

#[test]
fn the_played_position_never_goes_back() {
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let a = m.hdr(1, 400, 0, 0);
    write_all(&mut q, &mut m, &[a]);
    q.fill(&mut m, &mut o, 100, 4);
    assert_eq!(q.update(40), 60);
    assert_eq!(q.update(70), 60, "a larger padding never moves it back");
    assert_eq!(q.update(u32::MAX), 60);
}

#[test]
fn frames_span_headers_and_a_partial_frame_at_the_end_is_dropped() {
    // r4 `hdr-pos-delta-unaligned-length 8820` for 8,821 bytes.
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let a = m.hdr(1, 8821, 0, 0);
    write_all(&mut q, &mut m, &[a]);
    assert_eq!(q.fill(&mut m, &mut o, 10_000, 4), 2205);
    assert_eq!(play(&mut q, &mut m, &mut o, 0, 4), vec![a]);
    assert_eq!(position(TIME_BYTES, q.played(), 4), (TIME_BYTES, 8820));
    // Two odd headers queued together make whole frames across the join.
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let (a, b) = (m.hdr(1, 6, 0, 0), m.hdr(2, 6, 0, 0));
    write_all(&mut q, &mut m, &[a, b]);
    assert_eq!(q.fill(&mut m, &mut o, 10, 4), 3);
    assert_eq!(o.copies, vec![(0, a, 0, 6), (6, b, 0, 6)]);
}

#[test]
fn a_zero_length_header_returns_after_what_precedes_it() {
    // r4 `hdr-done-zero-length yes`, flags 0x3.
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let (a, z) = (m.hdr(1, 40, 0, 0), m.hdr(2, 0, 0, 0));
    write_all(&mut q, &mut m, &[a, z]);
    q.fill(&mut m, &mut o, 100, 4);
    q.update(5);
    assert_eq!(q.pop_done(&mut m), None);
    q.update(0);
    assert_eq!(q.pop_done(&mut m), Some(a));
    assert_eq!(q.pop_done(&mut m), Some(z));
    assert_eq!(m.flags(z), 0x3);
    // Alone, at once.
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let z = m.hdr(1, 0, 0, 0);
    write_all(&mut q, &mut m, &[z]);
    assert_eq!(play(&mut q, &mut m, &mut o, 10, 4), vec![z]);
}

#[test]
fn a_header_written_after_the_queue_ran_dry_is_fed() {
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let (a, b) = (m.hdr(1, 8, 0, 0), m.hdr(2, 8, 0, 0));
    write_all(&mut q, &mut m, &[a]);
    q.fill(&mut m, &mut o, 10, 4);
    assert!(!q.has_data());
    write_all(&mut q, &mut m, &[b]);
    assert!(q.has_data());
    assert_eq!(play(&mut q, &mut m, &mut o, 10, 4), vec![a, b]);
}

#[test]
fn the_feed_waits_while_sixty_four_headers_are_unplayed() {
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    // 15 headers are all the fake memory has: reuse them through rounds.
    let mut fed = 0u32;
    for _round in 0..5 {
        for i in 1..=15u64 {
            if m.flags(i) & WHDR_INQUEUE == 0 {
                m.hdr(i, 4, 0, 0);
                write_all(&mut q, &mut m, &[i]);
            }
        }
        fed += q.fill(&mut m, &mut o, 1000, 4);
    }
    assert_eq!(fed, 15, "each header fed once, none returned");
    // The table limit itself.
    let (mut q, mut m) = (Queue::new(), Mem::new());
    let z = m.hdr(1, 0, 0, 0);
    for _ in 0..MARKS {
        // The same zero-length header again: the fake allows it.
        m.set_flags(z, WHDR_PREPARED);
        write_all(&mut q, &mut m, &[z]);
        q.fill(&mut m, &mut Out::default(), 1, 4);
    }
    m.set_flags(z, WHDR_PREPARED);
    write_all(&mut q, &mut m, &[z]);
    assert!(!q.has_data(), "64 marks held: nothing more is fed");
}

#[test]
fn reset_returns_every_header_in_order_and_zeroes_the_position() {
    // r4 `hdr-flags-after-reset-<0|1|2> 0x3`, `hdr-pos-after-reset 0`.
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let hs = [m.hdr(1, 400, 0, 0), m.hdr(2, 400, 0, 0), m.hdr(3, 400, 0, 0)];
    write_all(&mut q, &mut m, &hs);
    q.fill(&mut m, &mut o, 150, 4);
    q.update(20);
    let mut got = Vec::new();
    let mut h = q.detach();
    assert_eq!(m.flags(hs[2]), WHDR_PREPARED | WHDR_INQUEUE, "queued until given back");
    while h != 0 {
        got.push(h);
        h = give_back(&mut m, h);
    }
    assert_eq!(got, hs);
    for h in hs {
        assert_eq!(m.flags(h), 0x3);
    }
    assert_eq!(q.played(), 0);
    assert!(!q.queued() && !q.has_data());
    // Written again after the reset: fed from its start.
    let a = m.hdr(1, 400, 0, 0);
    write_all(&mut q, &mut m, &[a]);
    assert_eq!(play(&mut q, &mut m, &mut o, 1000, 4), vec![a]);
    assert_eq!(q.played(), 100);
}

// ------------------------------------------------------------ loops

#[test]
fn a_one_header_loop_plays_dwloops_times() {
    // r4 `loop-begin-end-3 done ... plays=3`.
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let a = m.hdr(1, 40, WHDR_BEGINLOOP | WHDR_ENDLOOP, 3);
    write_all(&mut q, &mut m, &[a]);
    assert_eq!(play(&mut q, &mut m, &mut o, 1000, 4), vec![a]);
    assert_eq!(o.per[1], 120);
}

#[test]
fn a_loop_over_two_headers_returns_them_after_the_last_pass() {
    // r4 `loop-two-headers-plays 4` (two headers, 2 passes),
    // `loop-two-headers-done-ms h0:90 h1:90`.
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let (a, b, c) = (m.hdr(1, 40, WHDR_BEGINLOOP, 2), m.hdr(2, 40, WHDR_ENDLOOP, 0), m.hdr(3, 40, 0, 0));
    write_all(&mut q, &mut m, &[a, b, c]);
    // The first pass, played: nothing returns.
    q.fill(&mut m, &mut o, 20, 4);
    q.update(0);
    assert_eq!(q.pop_done(&mut m), None);
    assert_eq!(play(&mut q, &mut m, &mut o, 1000, 4), vec![a, b, c]);
    assert_eq!((o.per[1], o.per[2], o.per[3]), (80, 80, 40));
}

#[test]
fn loops_zero_plays_once_and_endloop_alone_is_ignored() {
    // r4 `loop-loops0 done plays=1`, `loop-end-only-5 done plays=1`.
    for (flags, loops) in [(WHDR_BEGINLOOP | WHDR_ENDLOOP, 0), (WHDR_ENDLOOP, 5)] {
        let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
        let a = m.hdr(1, 40, flags, loops);
        write_all(&mut q, &mut m, &[a]);
        assert_eq!(play(&mut q, &mut m, &mut o, 1000, 4), vec![a]);
        assert_eq!(o.per[1], 40);
    }
}

#[test]
fn a_loop_without_its_end_plays_once_and_holds_its_headers() {
    // r4 `loop-begin-only-5 missing plays=1`.
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let (x, a) = (m.hdr(1, 40, 0, 0), m.hdr(2, 40, WHDR_BEGINLOOP, 5));
    write_all(&mut q, &mut m, &[x, a]);
    assert_eq!(play(&mut q, &mut m, &mut o, 1000, 4), vec![x], "the loop's header stays");
    assert_eq!(o.per[2], 40);
    // A reset returns it.
    let h = q.detach();
    assert_eq!(h, a);
    assert_eq!(give_back(&mut m, h), 0);
    assert_eq!(m.flags(a), WHDR_BEGINLOOP | 0x3, "the loop flag stays");
}

#[test]
fn breakloop_ends_the_loop_after_the_pass_being_fed() {
    // r4 `breakloop-to-done done`; the page: the loop's blocks play to the
    // end.
    let (mut q, mut m, mut o) = (Queue::new(), Mem::new(), Out::default());
    let a = m.hdr(1, 40, WHDR_BEGINLOOP | WHDR_ENDLOOP, 1000);
    write_all(&mut q, &mut m, &[a]);
    q.fill(&mut m, &mut o, 25, 4);
    q.break_loop();
    assert_eq!(play(&mut q, &mut m, &mut o, 1000, 4), vec![a]);
    assert_eq!(o.per[1], 120, "two whole passes and the one being fed");
    // With no loop: nothing.
    q.break_loop();
    assert!(!q.queued());
}

// ------------------------------------------------------------ position

#[test]
fn positions_are_samples_or_bytes_and_wrap() {
    // r4 `pos-2 0 type=2 v=4410`, `pos-1 0 type=4`, `pos-8|16|32|0|64 ...
    // type=4 v=17640`.
    assert_eq!(position(TIME_SAMPLES, 4410, 4), (TIME_SAMPLES, 4410));
    for asked in [TIME_MS, TIME_BYTES, 0x8, 0x10, 0x20, 0, 64, u32::MAX] {
        assert_eq!(position(asked, 4410, 4), (TIME_BYTES, 17640), "wType {asked:#x}");
    }
    // DWORD wrap.
    assert_eq!(position(TIME_BYTES, 1 << 31, 4), (TIME_BYTES, 0));
    assert_eq!(position(TIME_BYTES, (1 << 30) + 1, 4), (TIME_BYTES, 4));
    assert_eq!(position(TIME_SAMPLES, (1 << 32) + 7, 4), (TIME_SAMPLES, 7));
}

#[test]
fn position_checks_null_then_size() {
    // r4 `pos-null 11`, `pos-size0 1`, `pos-size4 1`, `pos-size16 0`.
    assert_eq!(position_check(true, 12), Some(MMSYSERR_INVALPARAM));
    assert_eq!(position_check(true, 0), Some(MMSYSERR_INVALPARAM));
    assert_eq!(position_check(false, 0), Some(MMSYSERR_ERROR));
    assert_eq!(position_check(false, 4), Some(MMSYSERR_ERROR));
    assert_eq!(position_check(false, 11), Some(MMSYSERR_ERROR));
    assert_eq!(position_check(false, 12), None);
    assert_eq!(position_check(false, 16), None);
    assert_eq!(position_check(false, u32::MAX), None);
}

// ------------------------------------------------------------ volume

#[test]
fn volume_words_map_onto_master_and_channel_ratios() {
    // r4 `vol-after-set-h wave=0,0x4000c000 master=750 ch0=1000 ch1=333`.
    let (m, l, r) = session_levels(0x4000_C000, 2);
    assert!((m - 0.75).abs() < 1e-4 && (l - 1.0).abs() < 1e-6 && (r - 1.0 / 3.0).abs() < 1e-4);
    assert_eq!(volume_word(m, l, Some(r)), 0x4000_C000, "the set value reads back");
    // `vol-after-set-id0 wave=0,0x80008000 master=500 ch0=1000 ch1=1000`.
    let (m, l, r) = session_levels(0x8000_8000, 2);
    assert_eq!((l, r), (1.0, 1.0));
    assert_eq!(volume_word(m, l, Some(r)), 0x8000_8000);
    // `vol-after-session-master wave=0,0x3fff3fff master=250` and
    // `vol-after-session-channel wave=0,0x3fff1fff ... ch0=500`: floor.
    assert_eq!(volume_word(0.25, 1.0, Some(1.0)), 0x3FFF_3FFF);
    assert_eq!(volume_word(0.25, 0.5, Some(1.0)), 0x3FFF_1FFF);
    assert_eq!(volume_word(1.0, 1.0, Some(1.0)), FULL_VOLUME);
    for w in [0u32, 1, 0x1234_5678, 0xFFFF_0000, 0x0000_FFFF, 0x2000_2000, 0xFFFE_FFFF] {
        let (m, l, r) = session_levels(w, 2);
        assert_eq!(volume_word(m, l, Some(r)), w, "round trip {w:#x}");
    }
}

#[test]
fn zero_and_mono_volumes() {
    assert_eq!(session_levels(0, 2), (0.0, 1.0, 1.0));
    assert_eq!(volume_word(0.0, 1.0, Some(1.0)), 0);
    // Mono: the low word; read back in both words (to check).
    let (m, l, r) = session_levels(0xFFFF_4000, 1);
    assert_eq!((l, r), (1.0, 1.0));
    assert_eq!(volume_word(m, l, None), 0x4000_4000);
    // Out-of-range levels saturate.
    assert_eq!(volume_word(2.0, 1.0, Some(-1.0)), 0x0000_FFFF);
}

// ------------------------------------------------------------ open

#[test]
fn open_targets() {
    // r4 `wave-open-mapper 0 set`, `-0 0 set`, `-numdevs 2 null`,
    // `fmt-dev0-query-comm-pcm16-2-44100 10`, `fmt-open-mapper-comm-pcm16 0`.
    assert_eq!(open_target(MAPPER, 0, 2), Ok(Target::Following));
    assert_eq!(open_target(MAPPER, WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE, 2), Ok(Target::Following));
    assert_eq!(open_target(0, 0, 2), Ok(Target::Device(0)));
    assert_eq!(open_target(1, WAVE_MAPPED, 2), Ok(Target::Following));
    assert_eq!(open_target(0, WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE, 2), Err(MMSYSERR_INVALFLAG));
    for id in [2, 3, 0xFFFF_FFFE] {
        assert_eq!(open_target(id, 0, 2), Err(MMSYSERR_BADDEVICEID));
    }
    assert_eq!(open_target(MAPPER, 0, 0), Err(MMSYSERR_BADDEVICEID));
    assert_eq!(open_target(0, 0, 0), Err(MMSYSERR_BADDEVICEID));
    assert!(query(WAVE_FORMAT_QUERY) && !query(WAVE_ALLOWSYNC));
}

#[test]
fn callbacks_parse_every_type_without_refusing() {
    // r4 `wave-open-flag-0x60000 0`, `-0x70000 0`, `cb-bad-window-null 0`.
    assert_eq!(Callback::parse(0, 7), Callback::Null);
    assert_eq!(Callback::parse(CALLBACK_WINDOW, 0x42), Callback::Window(0x42));
    assert_eq!(Callback::parse(CALLBACK_WINDOW, 0), Callback::Null);
    assert_eq!(Callback::parse(CALLBACK_THREAD, 0x1_0000_0007), Callback::Thread(7));
    assert_eq!(Callback::parse(CALLBACK_FUNCTION | 0x8000_0000, 9), Callback::Function(9));
    assert_eq!(Callback::parse(CALLBACK_EVENT, 0), Callback::Event(0));
    for t in [0x4_0000, 0x6_0000, 0x7_0000] {
        assert_eq!(Callback::parse(t, 0x99), Callback::Null, "type {t:#x}");
    }
    assert!(needs_window_test(CALLBACK_WINDOW, 1));
    assert!(!needs_window_test(CALLBACK_WINDOW, 0));
    assert!(!needs_window_test(CALLBACK_THREAD, 1));
}

#[test]
fn deliveries_carry_the_handle_and_the_header() {
    // r4 `cb-function-trace open:inst:0:0`, `done:inst:h0:0`,
    // `cb-window-trace done:h:h0:posted`, `cb-thread-trace ... :nohwnd`.
    let hwo = 0x5000;
    assert_eq!(
        Callback::Function(0x77).delivery(WOM_DONE, hwo, 0x11, 0x900),
        Delivery::Call { proc: 0x77, args: [hwo, u64::from(WOM_DONE), 0x11, 0x900, 0] }
    );
    assert_eq!(Callback::Function(0).delivery(WOM_OPEN, hwo, 0, 0), Delivery::Nothing, "NULL: nothing called");
    assert_eq!(
        Callback::Window(0x42).delivery(WOM_OPEN, hwo, 0x11, 0),
        Delivery::Post { hwnd: 0x42, msg: WOM_OPEN, wparam: hwo, lparam: 0 }
    );
    assert_eq!(
        Callback::Thread(9).delivery(WOM_CLOSE, hwo, 0, 0),
        Delivery::PostThread { tid: 9, msg: WOM_CLOSE, wparam: hwo, lparam: 0 }
    );
    assert_eq!(Callback::Event(0x88).delivery(WOM_DONE, hwo, 0, 1), Delivery::Set(0x88));
    assert_eq!(Callback::Null.delivery(WOM_DONE, hwo, 0, 1), Delivery::Nothing);
    assert_eq!((WOM_OPEN, WOM_CLOSE, WOM_DONE), (0x3BB, 0x3BC, 0x3BD));
}

// ------------------------------------------------------------ formats

/// A WAVEFORMATEX(TENSIBLE) as r4's probe builds it (`mkfmt`).
fn fmt(
    tag: u16,
    ch: u16,
    rate: u32,
    bits: u16,
    align_add: i32,
    cb: Option<u16>,
    ext: Option<(u16, u32, u8)>,
) -> Vec<u8> {
    let mut b = vec![0u8; 40];
    let align = (i32::from(ch) * i32::from(bits) / 8 + align_add) as u16;
    let tag = if ext.is_some() { WAVE_FORMAT_EXTENSIBLE } else { tag };
    b[0..2].copy_from_slice(&tag.to_le_bytes());
    b[2..4].copy_from_slice(&ch.to_le_bytes());
    b[4..8].copy_from_slice(&rate.to_le_bytes());
    b[8..12].copy_from_slice(&(rate * u32::from(align)).to_le_bytes());
    b[12..14].copy_from_slice(&align.to_le_bytes());
    b[14..16].copy_from_slice(&bits.to_le_bytes());
    let cb = cb.unwrap_or(if ext.is_some() { 22 } else { 0 });
    b[16..18].copy_from_slice(&cb.to_le_bytes());
    if let Some((valid, mask, sub)) = ext {
        b[18..20].copy_from_slice(&valid.to_le_bytes());
        b[20..24].copy_from_slice(&mask.to_le_bytes());
        b[24] = sub;
        b[28..40].copy_from_slice(&[0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
    }
    let n = format_len(tag, cb);
    b.truncate(n);
    b
}

fn code(r: Result<Format, Refusal>) -> u32 {
    r.map_or_else(|e| e.code(), |_| 0)
}

#[test]
fn the_pcm_and_float_matrix_is_windows() {
    // r4 `fmt-<mapper|dev0>-query[-direct]-*`: the same answers for the
    // mapper and device 0, with and without WAVE_FORMAT_DIRECT.
    let cases: &[(&str, Vec<u8>, u32)] = &[
        ("pcm16-2-44100", fmt(1, 2, 44100, 16, 0, None, None), 0),
        ("pcm8-1-22050", fmt(1, 1, 22050, 8, 0, None, None), 0),
        ("pcm16-2-48000", fmt(1, 2, 48000, 16, 0, None, None), 0),
        ("pcm16-2-384000", fmt(1, 2, 384_000, 16, 0, None, None), 0),
        ("pcm16-2-1000", fmt(1, 2, 1000, 16, 0, None, None), 0),
        ("pcm16-2-0", fmt(1, 2, 0, 16, 0, None, None), WAVERR_BADFORMAT),
        ("pcm24-2-48000", fmt(1, 2, 48000, 24, 0, None, None), 0),
        ("pcm32-2-48000", fmt(1, 2, 48000, 32, 0, None, None), 0),
        ("pcm12-2-48000", fmt(1, 2, 48000, 12, 0, None, None), WAVERR_BADFORMAT),
        ("pcm0-2-48000", fmt(1, 2, 48000, 0, 0, None, None), WAVERR_BADFORMAT),
        ("pcm16-3-48000", fmt(1, 3, 48000, 16, 0, None, None), WAVERR_BADFORMAT),
        ("pcm16-8-48000", fmt(1, 8, 48000, 16, 0, None, None), WAVERR_BADFORMAT),
        ("pcm16-0-48000", fmt(1, 0, 48000, 16, 0, None, None), WAVERR_BADFORMAT),
        ("pcm16-2-align3", fmt(1, 2, 44100, 16, -1, None, None), WAVERR_BADFORMAT),
        ("pcm16-2-align8", fmt(1, 2, 44100, 16, 4, None, None), WAVERR_BADFORMAT),
        ("pcm16-2-cbsize32", fmt(1, 2, 44100, 16, 0, Some(32), None), 0),
        ("float32-2-48000", fmt(3, 2, 48000, 32, 0, None, None), 0),
        ("float32-1-44100", fmt(3, 1, 44100, 32, 0, None, None), 0),
        ("ext-pcm16-2", fmt(0, 2, 48000, 16, 0, None, Some((16, 3, 1))), 0),
        ("ext-pcm24-2", fmt(0, 2, 48000, 24, 0, None, Some((24, 3, 1))), 0),
        ("ext-pcm24in32-2", fmt(0, 2, 48000, 32, 0, None, Some((24, 3, 1))), 0),
        ("ext-float32-2-192000", fmt(0, 2, 192_000, 32, 0, None, Some((32, 3, 3))), 0),
        ("ext-pcm16-6", fmt(0, 6, 48000, 16, 0, None, Some((16, 0x3F, 1))), 0),
        ("ext-pcm16-8", fmt(0, 8, 48000, 16, 0, None, Some((16, 0x63F, 1))), 0),
        ("ext-pcm16-2-mask0", fmt(0, 2, 48000, 16, 0, None, Some((16, 0, 1))), 0),
        ("ext-pcm16-2-mask3bits", fmt(0, 2, 48000, 16, 0, None, Some((16, 7, 1))), 0),
        ("ext-pcm16-2-badsub", fmt(0, 2, 48000, 16, 0, None, Some((16, 3, 9))), WAVERR_BADFORMAT),
        ("unknown-tag", fmt(0x1234, 2, 44100, 16, 0, None, None), WAVERR_BADFORMAT),
    ];
    for (name, b, want) in cases {
        for (device, direct) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(code(check_format(b, device, false, direct)), *want, "{name} device {device} direct {direct}");
        }
    }
    // `avg-plus1`: nAvgBytesPerSec is not checked.
    let mut b = fmt(1, 2, 44100, 16, 0, None, None);
    b[8] = b[8].wrapping_add(1);
    assert_eq!(code(check_format(&b, true, false, false)), 0);
}

#[test]
fn the_formats_windows_accepts_and_operation_114_cannot_carry() {
    // r4 accepted all of these (0); D468 cannot carry them (D513 item 4).
    for b in [
        fmt(1, 2, 100, 16, 0, None, None),
        fmt(1, 2, 999, 16, 0, None, None),
        fmt(1, 2, 768_000, 16, 0, None, None),
        fmt(1, 2, 48000, 64, 0, None, None),
        fmt(3, 2, 48000, 64, 0, None, None),
        fmt(3, 2, 48000, 16, 0, None, None),
        fmt(0, 2, 48000, 16, 0, None, Some((32, 3, 1))),
        fmt(0, 9, 48000, 16, 0, None, Some((16, 0x1FF, 1))),
    ] {
        assert_eq!(check_format(&b, false, true, false), Err(Refusal::Beyond));
        assert_eq!(Refusal::Beyond.code(), WAVERR_BADFORMAT);
    }
}

#[test]
fn device_opens_answer_invalparam_where_windows_does() {
    // r4 `fmt-open-dev0-pcm16-9-48000 11 null`, `fmt-open-mapper-pcm16-9-48000 32`,
    // the query 32; `fmt-dev0-query-ext-pcm16-2-cb0 11`, the mapper's 32.
    let nine = fmt(1, 9, 48000, 16, 0, None, None);
    assert_eq!(code(check_format(&nine, true, true, false)), MMSYSERR_INVALPARAM);
    assert_eq!(code(check_format(&nine, true, false, false)), WAVERR_BADFORMAT);
    assert_eq!(code(check_format(&nine, false, true, false)), WAVERR_BADFORMAT);
    let cb0 = fmt(0, 2, 48000, 16, 0, Some(0), Some((16, 3, 1)));
    assert_eq!(cb0.len(), 18);
    assert_eq!(code(check_format(&cb0, true, false, false)), MMSYSERR_INVALPARAM);
    assert_eq!(code(check_format(&cb0, false, false, false)), WAVERR_BADFORMAT);
}

#[test]
fn compressed_tags_are_refused_as_acm_only_where_windows_converts() {
    // r4 `fmt-mapper-query-adpcm 0` (ACM), `fmt-dev0-query-adpcm 32`,
    // `fmt-open-mapper-direct-adpcm 32`.
    for tag in [WAVE_FORMAT_ADPCM, WAVE_FORMAT_IMA_ADPCM, WAVE_FORMAT_GSM610, WAVE_FORMAT_MPEGLAYER3] {
        let b = fmt(tag, 1, 22050, 4, 0, None, None);
        assert_eq!(check_format(&b, false, false, false), Err(Refusal::Acm), "tag {tag:#x}");
        assert_eq!(check_format(&b, true, false, false), Err(Refusal::Windows(WAVERR_BADFORMAT)));
        assert_eq!(check_format(&b, false, true, true), Err(Refusal::Windows(WAVERR_BADFORMAT)));
    }
}

#[test]
fn bad_format_bytes_never_panic() {
    assert_eq!(code(check_format(&[], false, false, false)), WAVERR_BADFORMAT);
    assert_eq!(code(check_format(&[1, 0, 2], false, false, false)), WAVERR_BADFORMAT);
    // An extensible tag read as 18 bytes (cbSize too small).
    let mut b = [0u8; 18];
    b[0..2].copy_from_slice(&WAVE_FORMAT_EXTENSIBLE.to_le_bytes());
    assert_eq!(code(check_format(&b, false, false, false)), WAVERR_BADFORMAT);
    assert_eq!(format_len(WAVE_FORMAT_PCM, 999), 16, "PCMWAVEFORMAT: cbSize never read");
    assert_eq!(format_len(WAVE_FORMAT_EXTENSIBLE, 21), 18);
    assert_eq!(format_len(WAVE_FORMAT_EXTENSIBLE, 22), 40);
    assert_eq!(format_len(WAVE_FORMAT_IEEE_FLOAT, 22), 18);
    // Huge rates never overflow.
    let b = fmt(1, 2, u32::MAX / 4, 16, 0, None, None);
    assert_eq!(check_format(&b, false, false, false), Err(Refusal::Beyond));
}

#[test]
fn an_accepted_format_is_rebuilt_for_the_client() {
    let f = check_format(&fmt(1, 2, 44100, 16, 0, Some(77), None), false, false, false).unwrap();
    let (b, n) = f.bytes();
    assert_eq!(n, 18);
    assert_eq!(
        &b[..18],
        &fmt(1, 2, 44100, 16, 0, None, None)[..16].iter().chain(&[0, 0]).copied().collect::<Vec<_>>()[..]
    );
    let e = fmt(0, 2, 48000, 32, 0, None, Some((24, 3, 1)));
    let f = check_format(&e, true, true, false).unwrap();
    assert_eq!(f.block_align(), 8);
    let (b, n) = f.bytes();
    assert_eq!((n, &b[..40]), (40, &e[..]));
}

// ------------------------------------------------------------ capabilities and messages

#[test]
fn capabilities_records() {
    // r4 `caps-w-mapper 0 mid=1 pid=2 ver=0x500 formats=0xfffff ch=2 res1=0
    // support=0xe namelen=22`, `caps-w-0 ... pid=100 ver=0xa00 ...
    // support=0x2e namelen=31`, `caps-a-* same-as-w`.
    let (b, n) = caps(&[], true, true);
    assert_eq!(n, WAVEOUTCAPSW_SIZE);
    assert_eq!(&b[0..8], &[1, 0, 2, 0, 0, 5, 0, 0]);
    assert_eq!(b[8], b'M');
    assert_eq!(&b[8 + 2 * 21..8 + 2 * 23], &[b'r', 0, 0, 0]);
    assert_eq!(&b[72..84], &[0xFF, 0xFF, 0x0F, 0, 2, 0, 0, 0, 0xE, 0, 0, 0]);
    let long: Vec<u16> = "Speakers (VB-Audio Virtual Cable 16 Ch)".encode_utf16().collect();
    let (b, _) = caps(&long, false, true);
    assert_eq!(&b[0..8], &[1, 0, 100, 0, 0, 0x0A, 0, 0]);
    assert_eq!(&b[8 + 2 * 30..8 + 2 * 32], &[long[30] as u8, 0, 0, 0], "31 characters and the NUL");
    assert_eq!(&b[72..84], &[0xFF, 0xFF, 0x0F, 0, 2, 0, 0, 0, 0x2E, 0, 0, 0]);
    let (a, n) = caps(&long, false, false);
    assert_eq!(n, WAVEOUTCAPSA_SIZE);
    assert_eq!(&a[8..39], "Speakers (VB-Audio Virtual Cabl".as_bytes());
    assert_eq!(a[39], 0);
    assert_eq!(&a[40..52], &[0xFF, 0xFF, 0x0F, 0, 2, 0, 0, 0, 0x2E, 0, 0, 0]);
    let (a, _) = caps(&[0x41, 0xE9, 0x263A], false, false);
    assert_eq!(&a[8..12], b"A??\0");
}

/// A capabilities record laid out by hand as `mmeapi.h` (packed 1) places
/// it: `wMid` 0, `wPid` 2, `vDriverVersion` 4, `szPname` 8 (32 units of
/// `unit` bytes), then `dwFormats`, `wChannels`, `wReserved1` and
/// `dwSupport`.
fn caps_by_hand(pid: u16, version: u32, name: &[u16], unit: usize, support: u32) -> Vec<u8> {
    let mut b = vec![0u8; 8 + 32 * unit + 12];
    b[0..2].copy_from_slice(&1u16.to_le_bytes());
    b[2..4].copy_from_slice(&pid.to_le_bytes());
    b[4..8].copy_from_slice(&version.to_le_bytes());
    for (i, &c) in name.iter().enumerate() {
        if unit == 2 {
            b[8 + 2 * i..10 + 2 * i].copy_from_slice(&c.to_le_bytes());
        } else {
            b[8 + i] = c as u8;
        }
    }
    let after = 8 + 32 * unit;
    b[after..after + 4].copy_from_slice(&0xF_FFFFu32.to_le_bytes());
    b[after + 4..after + 6].copy_from_slice(&2u16.to_le_bytes());
    b[after + 8..after + 12].copy_from_slice(&support.to_le_bytes());
    b
}

#[test]
fn capabilities_records_are_whole() {
    // Every byte of both forms, the zeros after the name and `wReserved1`
    // included, for the mapper and a device (the step 7 audit's §J unit 9
    // types them; r4 `caps-w-*`, `caps-a-* same-as-w`).
    let mapper: Vec<u16> = MAPPER_NAME.encode_utf16().collect();
    let long: Vec<u16> = "Speakers (VB-Audio Virtual Cable 16 Ch)".encode_utf16().collect();
    for (wide, unit, size) in [(true, 2, 84), (false, 1, 52)] {
        let (b, n) = caps(&[], true, wide);
        assert_eq!(n, size);
        assert_eq!(b[..n], caps_by_hand(2, 0x500, &mapper, unit, 0xE)[..], "mapper, wide {wide}");
        let (b, n) = caps(&long, false, wide);
        assert_eq!(n, size);
        assert_eq!(b[..n], caps_by_hand(100, 0xA00, &long[..31], unit, 0x2E)[..], "device, wide {wide}");
    }
}

#[test]
fn messages() {
    // r4 `msg-*`.
    assert_eq!(message(DRV_QUERYFUNCTIONINSTANCEIDSIZE, false), Message::Size(Text::FunctionInstance));
    assert_eq!(message(DRV_QUERYFUNCTIONINSTANCEID, true), Message::Copy(Text::FunctionInstance));
    assert_eq!(message(DRV_QUERYDEVICEINTERFACESIZE, false), Message::Size(Text::DeviceInterface));
    assert_eq!(message(DRV_QUERYDEVICEINTERFACE, false), Message::Copy(Text::DeviceInterface));
    assert_eq!(message(DRV_QUERYMAPPABLE, false), Message::Answer(0));
    assert_eq!(message(DRV_QUERYMAPPABLE, true), Message::Answer(0));
    assert_eq!(message(DRVM_MAPPER_PREFERRED_GET, true), Message::Preferred);
    assert_eq!(message(DRVM_MAPPER_CONSOLEVOICECOM_GET, true), Message::Preferred);
    assert_eq!(message(DRVM_MAPPER_PREFERRED_GET, false), Message::Answer(MMSYSERR_INVALPARAM));
    for msg in [0x4321, 0x800 + 99, 0x4000, 0, u32::MAX] {
        assert_eq!(message(msg, false), Message::Answer(MMSYSERR_NOTSUPPORTED), "msg {msg:#x}");
        assert_eq!(message(msg, true), Message::Answer(MMSYSERR_NOTSUPPORTED));
    }
    // `msg-function-instance-size-dev-0 0 112` for 55 characters; the
    // mapper's empty string 2.
    assert_eq!(string_answer(false, false, 55, 0), Ok(112));
    assert_eq!(string_answer(false, false, 0, 0), Ok(2));
    assert_eq!(string_answer(true, false, 55, 112), Ok(112));
    assert_eq!(string_answer(true, false, 55, 111), Err(MMSYSERR_INVALPARAM));
    assert_eq!(string_answer(true, true, 55, 112), Err(MMSYSERR_INVALPARAM));
    assert_eq!(string_answer(false, true, 55, 0), Err(MMSYSERR_INVALPARAM));
}

#[test]
fn the_device_interface_path_is_the_endpoints_swd_path() {
    let id: Vec<u16> = "{0.0.0.00000000}.{11111111-2222-3333-4444-555555555555}".encode_utf16().collect();
    let mut out = [0u16; PATH_UNITS];
    let n = interface_path(&id, &mut out);
    let got = String::from_utf16(&out[..n]).unwrap();
    assert_eq!(
        got,
        "\\\\?\\SWD#MMDEVAPI#{0.0.0.00000000}.{11111111-2222-3333-4444-555555555555}#{e6327cad-dcec-4949-ae8a-991e976a79d2}"
    );
    assert_eq!(out[n], 0);
    // A long ID is cut, never past the buffer.
    let long = [0x41u16; 300];
    let n = interface_path(&long, &mut out);
    assert_eq!(n, PATH_UNITS - 1);
    assert_eq!(out[n], 0);
}
