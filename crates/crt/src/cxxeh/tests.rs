//! Host tests of the C++ exception engine over a mock image and stack,
//! hostile tables included (D165).

extern crate std;
use std::cell::RefCell;
use std::vec;
use std::vec::Vec;

use super::chain::{self, Words};
use super::fh3::FuncInfo;
use super::fh4::{FuncInfo4, Reader};
use super::frame::{self, Env, Exception, Frame, Search, Target};
use super::throw::{CatchObject, Pmd, Thrown, adjust, catch_object, same_type};
use super::*;

const BASE: u64 = 0x1_4000_0000;
const SIZE: u64 = 0x8000;
/// The executable section: [0x1000, 0x3000).
const TEXT: u32 = 0x1000;
const STACK: u64 = 0x7_0000;

/// An image (with PE headers and one executable section) and a stack.
struct Mock {
    image: Vec<u8>,
    stack: Vec<u8>,
    records: RefCell<Vec<(u64, i32)>>,
    consumed: Vec<u64>,
    actions: Vec<(Action, u64)>,
}

impl Mock {
    fn new() -> Mock {
        let mut m = Mock {
            image: vec![0; SIZE as usize],
            stack: vec![0; 0x1000],
            records: RefCell::new(Vec::new()),
            consumed: Vec::new(),
            actions: Vec::new(),
        };
        m.put16(0, 0x5A4D);
        m.put32(0x3C, 0x40);
        m.put32(0x40, 0x4550);
        m.put16(0x40 + 6, 1);
        m.put16(0x40 + 0x14, 0xF0);
        m.put16(0x40 + 0x18, 0x20B);
        m.put32(0x40 + 0x18 + 0x38, SIZE as u32);
        let s = 0x40 + 0x18 + 0xF0;
        m.put32(s + 8, 0x2000);
        m.put32(s + 12, TEXT);
        m.put32(s + 36, 0x6000_0020);
        m
    }

    fn put(&mut self, at: u32, b: &[u8]) {
        self.image[at as usize..at as usize + b.len()].copy_from_slice(b);
    }
    fn put16(&mut self, at: u32, v: u16) {
        self.put(at, &v.to_le_bytes());
    }
    fn put32(&mut self, at: u32, v: u32) {
        self.put(at, &v.to_le_bytes());
    }
    fn put_i32s(&mut self, at: u32, vs: &[i32]) {
        for (i, v) in vs.iter().enumerate() {
            self.put32(at + 4 * i as u32, *v as u32);
        }
    }
    fn stack64(&mut self, at: u64, v: u64) {
        let o = (at - STACK) as usize;
        self.stack[o..o + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn img(&self) -> Image {
        Image::from_headers(self, BASE).unwrap()
    }
}

impl Mem for Mock {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        let n = buf.len() as u64;
        for (mem, base) in [(&self.image, BASE), (&self.stack, STACK)] {
            if addr >= base && addr.checked_add(n).is_some_and(|e| e <= base + mem.len() as u64) {
                let o = (addr - base) as usize;
                buf.copy_from_slice(&mem[o..o + n as usize]);
                return true;
            }
        }
        false
    }
}

impl Env for Mock {
    fn record_state(&self, frame: u64) -> Option<i32> {
        self.records.borrow().iter().rev().find(|r| r.0 == frame).map(|r| r.1)
    }
    fn consume_records(&mut self, frame: u64) {
        self.consumed.push(frame);
        self.records.borrow_mut().retain(|r| r.0 != frame);
    }
    fn collided_state(&self) -> Option<i32> {
        None
    }
    fn save_unwind_state(&mut self, _state: i32) {}
    fn call_action(&mut self, action: Action, root: u64) {
        self.actions.push((action, root));
    }
}

#[test]
fn image_headers_and_checked_rvas() {
    let m = Mock::new();
    let img = m.img();
    assert_eq!(img, Image { base: BASE, size: SIZE });
    assert_eq!(img.at(0x10, 8), Ok(BASE + 0x10));
    assert!(img.at(0, 1).is_err(), "RVA 0 is none");
    assert!(img.at(SIZE as u32 - 4, 8).is_err());
    assert!(img.at(u32::MAX, 8).is_err());
    assert_eq!(img.code(&m, 0x1000), Ok(BASE + 0x1000));
    assert!(img.code(&m, 0x3000).is_err(), "past the executable section");
    let mut bad = Mock::new();
    bad.put16(0, 0);
    assert!(Image::from_headers(&bad, BASE).is_err());
    let mut pe32 = Mock::new();
    pe32.put16(0x40 + 0x18, 0x10B);
    assert!(Image::from_headers(&pe32, BASE).is_err());
}

// ------------------------------------------------------------ FH3

/// The FuncInfo at 0x4000 of a function at 0x1000..0x1100, shaped like
/// clang's output for:
///
/// ```text
/// state 0: Obj a (action 0x1800)
/// try { state 1, try { state 2 } catch (Other &) { state 3 } } catch (Obj &o) { state 4 }
/// ```
///
/// Try map: the inner try (2, 2, 3) first, then the outer (1, 3, 4).
fn fh3(m: &mut Mock) -> FuncInfo {
    m.put_i32s(0x4000, &[0x1993_0522, 5, 0x4100, 2, 0x4200, 4, 0x4300, 0x28, 0, 1]);
    // Unwind map: toState, action.
    m.put_i32s(0x4100, &[-1, 0x1800, 0, 0, 1, 0, 1, 0, 0, 0]);
    // Try map: low, high, catchHigh, nCatches, pHandlerArray.
    m.put_i32s(0x4200, &[2, 2, 3, 1, 0x4400, 1, 3, 4, 2, 0x4420]);
    // Handlers: adjectives, pType, dispCatchObj, addressOfHandler, dispFrame.
    m.put_i32s(0x4400, &[8, 0x5000, 0, 0x1900, 0x38]);
    m.put_i32s(0x4420, &[8, 0x5100, 0x40, 0x1A00, 0x38, 0x40, 0, 0, 0x1B00, 0x38]);
    // IP map: 0x1000 -> 0, 0x1010 -> 1, 0x1020 -> 2, 0x1030 -> 1,
    // 0x1900 (inner catch funclet) -> 3, 0x1A00 (outer) -> 4.
    m.put_i32s(0x4300, &[0x1000, 0, 0x1010, 1, 0x1020, 2, 0x1030, 1]);
    m.put_i32s(0x4300 + 32, &[0x1900, 3, 0x1A00, 4]);
    // The FuncInfo says 4 IP entries; widen it to 6.
    m.put32(0x4000 + 20, 6);
    // TypeDescriptors: Other, Obj.
    m.put(0x5000 + 16, b".?AUOther@@\0");
    m.put(0x5100 + 16, b".?AUObj@@\0");
    FuncInfo::read(&*m, m.img(), 0x4000).unwrap()
}

#[test]
fn fh3_decodes_states_maps_and_handlers() {
    let mut m = Mock::new();
    let fi = fh3(&mut m);
    assert!(fi.ehs() && !fi.noexcept());
    assert_eq!(fi.state_from_ip(&m, BASE + 0xFFF), Ok(-1));
    assert_eq!(fi.state_from_ip(&m, BASE + 0x1000), Ok(0));
    assert_eq!(fi.state_from_ip(&m, BASE + 0x1025), Ok(2));
    assert_eq!(fi.state_from_ip(&m, BASE + 0x1050), Ok(1));
    assert_eq!(fi.state_from_ip(&m, BASE + 0x1910), Ok(3));
    assert_eq!(fi.unwind_entry(&m, 0), Ok((-1, Action::Funclet(BASE + 0x1800))));
    assert_eq!(fi.unwind_entry(&m, 3), Ok((1, Action::None)));
    assert!(fi.unwind_entry(&m, 5).is_err() && fi.unwind_entry(&m, -1).is_err());
    let t = fi.try_block(&m, 1).unwrap();
    assert_eq!((t.low, t.high, t.catch_high, t.handlers), (1, 3, 4, 2));
    let h = fi.handler(&m, &t, 0).unwrap();
    assert_eq!(h.catch_object, Some(0x40));
    assert_eq!(h.funclet, BASE + 0x1A00);
    let all = fi.handler(&m, &t, 1).unwrap();
    assert!(all.is_catch_all() && all.catch_object.is_none());
    let inner = fi.try_block(&m, 0).unwrap();
    assert_eq!(fi.classify(&m, BASE + 0x1900), Ok(Kind::Catch { try_block: inner, disp_frame: 0x38 }));
    assert_eq!(fi.classify(&m, BASE + 0x1800), Ok(Kind::Cleanup));
    assert_eq!(fi.classify(&m, BASE + 0x1000), Ok(Kind::Parent));
}

#[test]
fn of_fh3_ip_entries_at_one_address_the_last_counts() {
    let mut m = Mock::new();
    let fi = fh3(&mut m);
    // 0x1020 -> 2 and 0x1030 -> 1 become 0x1020 -> 2 and 0x1020 -> 1.
    m.put32(0x4300 + 24, 0x1020);
    assert_eq!(fi.state_from_ip(&m, BASE + 0x101F), Ok(1));
    assert_eq!(fi.state_from_ip(&m, BASE + 0x1020), Ok(1));
    m.put32(0x4300 + 28, 4);
    assert_eq!(fi.state_from_ip(&m, BASE + 0x1020), Ok(4));
}

#[test]
fn fh3_rejects_hostile_tables() {
    let cases: [(u32, i32); 8] = [
        (0x4000, 0x1993_0523), // unknown magic
        (0x4000, 0x3993_0522), // a BBT bit
        (0x4004, 0x2_0000),    // maxState past the limit
        (0x4008, 0x7FF0),      // unwind map past the image
        (0x4104, 0x3800),      // an action outside the executable section
        (0x4110, 2),           // state 2's toState is itself
        (0x4200 + 20 + 8, 5),  // catchHigh past maxState
        (0x4300 + 8, 0x0F00),  // an IP map that goes backwards
    ];
    for (at, v) in cases {
        let mut m = Mock::new();
        fh3(&mut m);
        m.put32(at, v as u32);
        let r = FuncInfo::read(&m, m.img(), 0x4000).and_then(|fi| {
            for s in 0..fi.max_state {
                fi.unwind_entry(&m, s)?;
            }
            for i in 0..fi.try_count() {
                let t = fi.try_block(&m, i)?;
                for j in 0..t.handlers {
                    fi.handler(&m, &t, j)?;
                }
            }
            fi.state_from_ip(&m, BASE + 0x2000)
        });
        assert!(r.is_err(), "{at:#x} = {v:#x} accepted");
    }
}

// ------------------------------------------------------------ throw

/// ThrowInfo at 0x6000: a `Derived` (copy ctor 0x1C00, dtor 0x1D00) with
/// catchable types Derived (0x6100) and its virtual base VBase (0x6140).
fn throw_info(m: &mut Mock, attributes: u32) {
    m.put_i32s(0x6000, &[attributes as i32, 0x1D00, 0, 0x6080]);
    m.put_i32s(0x6080, &[2, 0x6100, 0x6140]);
    m.put_i32s(0x6100, &[0, 0x5200, 0, -1, 0, 24, 0x1C00]);
    m.put_i32s(0x6140, &[4, 0x5300, 0, 0, 4, 8, 0]);
    m.put(0x5200 + 16, b".?AUDerived@@\0");
    m.put(0x5300 + 16, b".?AUVBase@@\0");
}

fn handler(adjectives: u32, td: u64) -> Handler {
    Handler { adjectives, type_descriptor: td, catch_object: Some(0x10), funclet: 0, disp_frame: 0, continuation: None }
}

#[test]
fn throw_info_matching_and_adjustment() {
    let mut m = Mock::new();
    throw_info(&mut m, 0);
    // A second TypeDescriptor with the same name, elsewhere (another
    // image's copy).
    m.put(0x5400 + 16, b".?AUVBase@@\0");
    m.put(0x5500 + 16, b".?AUVBase@@X\0");
    let t = Thrown::read(&m, STACK + 0x100, BASE + 0x6000, BASE).unwrap();
    assert_eq!(t.count, 2);
    assert_eq!(t.destructor, BASE + 0x1D00);
    assert!(same_type(&m, BASE + 0x5300, BASE + 0x5400).unwrap());
    assert!(!same_type(&m, BASE + 0x5300, BASE + 0x5500).unwrap());
    let ct = t.find(&m, &handler(8, BASE + 0x5400)).unwrap().unwrap();
    assert_eq!(ct.address, BASE + 0x6140);
    assert!(t.find(&m, &handler(8, BASE + 0x5500)).unwrap().is_none());
    // `_is_exception_typeof` (D1271): by the names, whatever the handler.
    let is_a = |td| t.is_a(&m, BASE + td);
    assert_eq!([is_a(0x5200), is_a(0x5400), is_a(0x5500)], [Ok(true), Ok(true), Ok(false)]);
    // The virtual-base PMD (0, 0, 4): the vbtable pointer is at the
    // object, and its entry at +4 holds the base's offset, 16.
    m.stack64(STACK + 0x100, BASE + 0x7000);
    m.put32(0x7004, 16);
    assert_eq!(adjust(&m, STACK + 0x100, ct.pmd), Ok(STACK + 0x110));
    assert_eq!(adjust(&m, STACK + 0x100, Pmd { mdisp: 4, pdisp: -1, vdisp: 0 }), Ok(STACK + 0x104));
    // By reference: the adjusted address. By value with a copy
    // constructor: construct; without one: copy the bytes.
    assert_eq!(catch_object(&m, &m, 8, &ct, STACK + 0x100), Ok(CatchObject::Store(STACK + 0x110)));
    let derived = t.catchable(&m, 0).unwrap();
    assert_eq!(
        catch_object(&m, &m, 0, &derived, STACK + 0x100),
        Ok(CatchObject::Construct { copy: BASE + 0x1C00, src: STACK + 0x100, virtual_base: false })
    );
    assert_eq!(catch_object(&m, &m, 0, &ct, STACK + 0x100), Ok(CatchObject::Copy { src: STACK + 0x110, len: 8 }));
}

#[test]
fn throw_qualifiers_and_reference_only() {
    let mut m = Mock::new();
    throw_info(&mut m, attribute_const());
    let t = Thrown::read(&m, STACK, BASE + 0x6000, BASE).unwrap();
    assert!(t.find(&m, &handler(0, BASE + 0x5200)).unwrap().is_none(), "a const throw needs a const handler");
    assert!(t.find(&m, &handler(adjective::CONST, BASE + 0x5200)).unwrap().is_some());
    let mut m = Mock::new();
    throw_info(&mut m, 0);
    m.put32(0x6100, 2);
    let t = Thrown::read(&m, STACK, BASE + 0x6000, BASE).unwrap();
    assert!(t.find(&m, &handler(0, BASE + 0x5200)).unwrap().is_none(), "by-reference only");
    assert!(t.find(&m, &handler(8, BASE + 0x5200)).unwrap().is_some());
    for (at, v) in [(0x6000, 0x10), (0x6000, 0x08), (0x6000, 0x20), (0x6080, 0), (0x6080, 5000), (0x6100, 8)] {
        let mut m = Mock::new();
        throw_info(&mut m, 0);
        m.put32(at, v);
        let r = Thrown::read(&m, STACK, BASE + 0x6000, BASE).and_then(|t| t.catchable(&m, 0));
        assert!(r.is_err(), "{at:#x} = {v:#x} accepted");
    }
    assert!(Thrown::read(&Mock::new(), STACK, BASE + 0x9000, BASE).is_err(), "ThrowInfo outside its image");
}

fn attribute_const() -> u32 {
    throw::attribute::CONST
}

#[test]
fn simple_pointers_are_adjusted_as_values() {
    let mut m = Mock::new();
    throw_info(&mut m, 0);
    m.put32(0x6100, 1);
    m.put32(0x6100 + 20, 8);
    m.put32(0x6100 + 8, 8);
    let t = Thrown::read(&m, STACK, BASE + 0x6000, BASE).unwrap();
    let ct = t.catchable(&m, 0).unwrap();
    m.stack64(STACK, STACK + 0x200);
    assert_eq!(catch_object(&m, &m, 0, &ct, STACK), Ok(CatchObject::Store(STACK + 0x208)));
    m.stack64(STACK, 0);
    assert_eq!(catch_object(&m, &m, 0, &ct, STACK), Ok(CatchObject::Store(0)), "null stays null");
}

// ------------------------------------------------------------ frames

const EF: u64 = STACK + 0x800;

fn obj_exception(m: &mut Mock) -> Exception {
    m.put_i32s(0x6000, &[0, 0, 0, 0x6080]);
    m.put_i32s(0x6080, &[1, 0x6100]);
    m.put_i32s(0x6100, &[0, 0x5100, 0, -1, 0, 4, 0]);
    Exception::Cxx(Thrown::read(&*m, STACK, BASE + 0x6000, BASE).unwrap())
}

#[test]
fn search_takes_the_first_matching_try_in_map_order() {
    let mut m = Mock::new();
    let fi = fh3(&mut m);
    let e = obj_exception(&mut m);
    // In the inner try body (state 2): the inner try's Other& does not
    // match, the outer's Obj& does.
    let f = Frame { pc: BASE + 0x1025, establisher: EF, function_start: BASE + 0x1000 };
    let Ok(Search::Catch(c)) = frame::search(&m, &fi, &f, &e) else { panic!("no catch") };
    assert_eq!(c.target_frame, EF);
    assert_eq!(c.root_frame, EF);
    assert_eq!(c.funclet, BASE + 0x1A00);
    assert_eq!(c.catch_object, Some(EF + 0x40));
    assert_eq!(c.state, 0, "the outer try's tryLow unwinds to state 0");
    assert_eq!(c.catchable.unwrap().address, BASE + 0x6100);
    // Outside every try block (state 0): nothing.
    let f0 = Frame { pc: BASE + 0x1005, ..f };
    assert_eq!(frame::search(&m, &fi, &f0, &e), Ok(Search::ContinueSearch));
    // A structured exception: catch (...) of a /EHs function does not
    // catch it.
    assert_eq!(frame::search(&m, &fi, &f, &Exception::Other), Ok(Search::ContinueSearch));
    m.put32(0x4000 + 36, 0);
    let fi = FuncInfo::read(&m, m.img(), 0x4000).unwrap();
    let Ok(Search::Catch(c)) = frame::search(&m, &fi, &f, &Exception::Other) else { panic!("no catch") };
    assert_eq!((c.funclet, c.catch_object, c.catchable), (BASE + 0x1B00, None, None));
}

#[test]
fn a_running_catch_replaces_the_frame_state() {
    let mut m = Mock::new();
    let fi = fh3(&mut m);
    let e = obj_exception(&mut m);
    // The outer catch runs: the frame's state is 0, outside every try, so
    // the same try block does not catch again.
    m.records.borrow_mut().push((EF, 0));
    let f = Frame { pc: BASE + 0x1025, establisher: EF, function_start: BASE + 0x1000 };
    assert_eq!(frame::search(&m, &fi, &f, &e), Ok(Search::ContinueSearch));
}

#[test]
fn a_catch_funclet_searches_only_its_own_catch_states() {
    let mut m = Mock::new();
    let fi = fh3(&mut m);
    let e = obj_exception(&mut m);
    // The inner catch funclet (state 3, inside the outer try's range): the
    // outer try is not searched from the funclet's frame; the parent's
    // frame finds it (in state 1, its catch record's).
    let fef = STACK + 0x400;
    m.stack64(fef + 0x38, EF);
    let f = Frame { pc: BASE + 0x1910, establisher: fef, function_start: BASE + 0x1900 };
    assert_eq!(frame::search(&m, &fi, &f, &e), Ok(Search::ContinueSearch));
    m.records.borrow_mut().push((EF, 1));
    let parent = Frame { pc: BASE + 0x1025, establisher: EF, function_start: BASE + 0x1000 };
    let Ok(Search::Catch(c)) = frame::search(&m, &fi, &parent, &e) else { panic!("no catch") };
    assert_eq!((c.target_frame, c.funclet), (EF, BASE + 0x1A00));
    // A cleanup funclet's handler does nothing.
    let cleanup = Frame { pc: BASE + 0x1810, establisher: fef, function_start: BASE + 0x1800 };
    assert_eq!(frame::search(&m, &fi, &cleanup, &e), Ok(Search::ContinueSearch));
}

#[test]
fn noexcept_frames_terminate_on_cxx_exceptions_only() {
    let mut m = Mock::new();
    fh3(&mut m);
    m.put32(0x4000 + 36, 5);
    let fi = FuncInfo::read(&m, m.img(), 0x4000).unwrap();
    let e = obj_exception(&mut m);
    let f = Frame { pc: BASE + 0x1005, establisher: EF, function_start: BASE + 0x1000 };
    assert_eq!(frame::search(&m, &fi, &f, &e), Ok(Search::Terminate));
    assert_eq!(frame::search(&m, &fi, &f, &Exception::Other), Ok(Search::ContinueSearch));
}

#[test]
fn unwind_runs_actions_to_the_target_and_consumes_records() {
    let mut m = Mock::new();
    let fi = fh3(&mut m);
    let f = Frame { pc: BASE + 0x1025, establisher: EF, function_start: BASE + 0x1000 };
    // Passed through: from state 2 to -1, so state 0's action runs.
    frame::unwind(&mut m, &fi, &f, Target::PassThrough).unwrap();
    assert_eq!(m.actions, vec![(Action::Funclet(BASE + 0x1800), EF)]);
    assert_eq!(m.consumed, vec![EF]);
    // The target, to state 0: no action.
    m.actions.clear();
    frame::unwind(&mut m, &fi, &f, Target::State(0)).unwrap();
    assert!(m.actions.is_empty());
    // Another unwind into the function at an IP in state 0.
    frame::unwind(&mut m, &fi, &f, Target::Ip(BASE + 0x1008)).unwrap();
    assert!(m.actions.is_empty());
    // A catch record replaces the IP state: from state 0, passed through.
    m.records.borrow_mut().push((EF, 0));
    frame::unwind(&mut m, &fi, &f, Target::PassThrough).unwrap();
    assert_eq!(m.actions, vec![(Action::Funclet(BASE + 0x1800), EF)]);
    assert!(m.records.borrow().is_empty());
    // A catch funclet passed through stops at its try's tryLow's toState
    // (the inner try: state 1), with the root frame from dispFrame.
    m.actions.clear();
    let fef = STACK + 0x400;
    m.stack64(fef + 0x38, EF);
    let funclet = Frame { pc: BASE + 0x1910, establisher: fef, function_start: BASE + 0x1900 };
    frame::unwind(&mut m, &fi, &funclet, Target::PassThrough).unwrap();
    assert!(m.actions.is_empty());
}

// ------------------------------------------------------------ FH4

fn compressed(v: u32) -> Vec<u8> {
    match v {
        0..0x80 => vec![(v << 1) as u8],
        0x80..0x4000 => ((v << 2) | 1).to_le_bytes()[..2].to_vec(),
        0x4000..0x20_0000 => ((v << 3) | 3).to_le_bytes()[..3].to_vec(),
        0x20_0000..0x1000_0000 => ((v << 4) | 7).to_le_bytes().to_vec(),
        _ => {
            let mut b = vec![0x0F];
            b.extend_from_slice(&v.to_le_bytes());
            b
        }
    }
}

#[test]
fn fh4_compressed_integers() {
    for v in [0, 1, 0x7F, 0x80, 0x3FFF, 0x4000, 0x1F_FFFF, 0x20_0000, 0x0FFF_FFFF, 0x1000_0000, u32::MAX] {
        let mut m = Mock::new();
        let b = compressed(v);
        m.put(0x4000, &b);
        let mut r = Reader::new(&m, m.img(), BASE + 0x4000);
        assert_eq!(r.compressed(), Ok(v), "{v:#x}");
        assert_eq!(r.at, BASE + 0x4000 + b.len() as u64);
    }
    let m = Mock::new();
    let mut r = Reader::new(&m, m.img(), BASE + SIZE - 1);
    let mut m2 = Mock::new();
    m2.put(SIZE as u32 - 1, &[0x01]);
    let mut r2 = Reader::new(&m2, m2.img(), BASE + SIZE - 1);
    assert!(r2.compressed().is_err(), "a 2-byte integer past the image");
    assert_eq!(r.compressed(), Ok(0));
}

/// A FuncInfo4 at 0x4800 for a function at 0x1000, shaped like MSVC's:
///
/// ```text
/// state 0: Obj a (kind 1, dtor 0x1800, object at +0x20) -> -1
/// state 1: try body -> 0; state 2: catch states -> 0
/// try (1, 1, 2): catch (Obj &) at 0x1900, object +0x40, continuation +0x50
/// ```
fn fh4(m: &mut Mock, header: u8, handler_flags: u8) -> Result<FuncInfo4> {
    let mut f = vec![header];
    f.extend_from_slice(&0x4900u32.to_le_bytes());
    f.extend_from_slice(&0x4A00u32.to_le_bytes());
    f.extend_from_slice(&0x4B00u32.to_le_bytes());
    if header & fh4::header::IS_CATCH != 0 {
        f.extend(compressed(0x38));
    }
    m.put(0x4800, &f);
    // Unwind map: entry 0 at +1, back 1 (the count): -1.
    let mut u = compressed(3);
    let e0 = u.len() as u32;
    u.extend(compressed((e0 << 2) | 1));
    u.extend_from_slice(&0x1800u32.to_le_bytes());
    u.extend(compressed(0x20));
    let e1 = u.len() as u32;
    u.extend(compressed((e1 - e0) << 2)); // kind 0
    let e2 = u.len() as u32;
    u.extend(compressed((e2 - e0) << 2)); // kind 0
    m.put(0x4900, &u);
    // Try map.
    let mut t = compressed(1);
    t.extend(compressed(1));
    t.extend(compressed(1));
    t.extend(compressed(2));
    t.extend_from_slice(&0x4C00u32.to_le_bytes());
    m.put(0x4A00, &t);
    // Handler map.
    let mut h = compressed(1);
    h.push(handler_flags);
    if handler_flags & 0x01 != 0 {
        h.extend(compressed(8));
    }
    if handler_flags & 0x02 != 0 {
        h.extend_from_slice(&0x5100u32.to_le_bytes());
    }
    if handler_flags & 0x04 != 0 {
        h.extend(compressed(0x40));
    }
    h.extend_from_slice(&0x1900u32.to_le_bytes());
    h.extend(compressed(0x50));
    h.extend(compressed(0x60));
    m.put(0x4C00, &h);
    m.put(0x5100 + 16, b".?AUObj@@\0");
    // IP map: +0 -> 0, +0x10 -> 1, +0x20 -> 0.
    let mut ip = compressed(3);
    for (d, s) in [(0, 0), (0x10, 1), (0x10, 0)] {
        ip.extend(compressed(d));
        ip.extend(compressed(s + 1));
    }
    m.put(0x4B00, &ip);
    FuncInfo4::read(&*m, m.img(), 0x4800, BASE + 0x1000)
}

#[test]
fn fh4_decodes_the_verified_forms() {
    let mut m = Mock::new();
    let fi = fh4(&mut m, 0x08 | 0x10 | 0x20, 0x01 | 0x02 | 0x04 | 0x10).unwrap();
    assert!(fi.ehs() && !fi.noexcept() && !fi.is_catch());
    assert_eq!(fi.state_from_ip(&m, BASE + 0xFFF), Ok(-1));
    assert_eq!(fi.state_from_ip(&m, BASE + 0x1000), Ok(0));
    assert_eq!(fi.state_from_ip(&m, BASE + 0x1015), Ok(1));
    assert_eq!(fi.state_from_ip(&m, BASE + 0x1020), Ok(0));
    assert_eq!(fi.unwind_entry(&m, 0), Ok((-1, Action::DtorObject(BASE + 0x1800, 0x20))));
    assert_eq!(fi.unwind_entry(&m, 1), Ok((0, Action::None)));
    assert_eq!(fi.unwind_entry(&m, 2), Ok((0, Action::None)));
    let t = fi.try_block(&m, 0).unwrap();
    assert_eq!((t.low, t.high, t.catch_high, t.handlers), (1, 1, 2, 1));
    let h = fi.handler(&m, &t, 0).unwrap();
    assert_eq!(h.adjectives, 8);
    assert_eq!(h.type_descriptor, BASE + 0x5100);
    assert_eq!(h.catch_object, Some(0x40));
    assert_eq!(h.funclet, BASE + 0x1900);
    assert_eq!(h.continuation, Some(BASE + 0x1050));
    assert_eq!(fi.classify(&m, BASE + 0x1000), Ok(Kind::Parent));
    let mut m = Mock::new();
    let fi = fh4(&mut m, 0x01 | 0x08 | 0x10 | 0x40, 0x02).unwrap();
    assert!(fi.noexcept());
    assert_eq!(fi.classify(&m, BASE + 0x1000), Ok(Kind::OwnCatch { disp_frame: 0x38 }));
    let t = fi.try_block(&m, 0).unwrap();
    let h = fi.handler(&m, &t, 0).unwrap();
    assert_eq!((h.adjectives, h.catch_object, h.continuation), (0, None, None));
}

#[test]
fn fh4_unsupported_and_hostile_forms_fail() {
    for header in [0x02 | 0x18, 0x04 | 0x18, 0x80 | 0x18] {
        let mut m = Mock::new();
        assert!(fh4(&mut m, header, 0x02).is_err(), "header {header:#x}");
    }
    for flags in [0x08 | 0x02, 0x20 | 0x02, 0x40 | 0x02] {
        let mut m = Mock::new();
        let fi = fh4(&mut m, 0x18, flags).unwrap();
        let t = fi.try_block(&m, 0).unwrap();
        assert!(fi.handler(&m, &t, 0).is_err(), "handler flags {flags:#x}");
    }
    // A back distance of 0, and one that lands inside an entry.
    for back in [0u32, 2] {
        let mut m = Mock::new();
        let fi = fh4(&mut m, 0x18, 0x02).unwrap();
        let e1 = 0x4900 + 1 + 1 + 4 + 1;
        m.put(e1, &compressed(back << 2));
        assert!(fi.unwind_entry(&m, 1).is_err(), "back {back}");
    }
    // A try block past the states, and an IP map state past the states.
    let mut m = Mock::new();
    let fi = fh4(&mut m, 0x18, 0x02).unwrap();
    m.put(0x4A00 + 3, &compressed(3));
    assert!(fi.try_block(&m, 0).is_err());
    let mut m = Mock::new();
    let fi = fh4(&mut m, 0x18, 0x02).unwrap();
    m.put(0x4B00 + 4, &compressed(9));
    assert!(fi.state_from_ip(&m, BASE + 0x1015).is_err());
}

#[test]
fn fh4_frames_search_and_unwind() {
    let mut m = Mock::new();
    let fi = fh4(&mut m, 0x18 | 0x20, 0x01 | 0x02 | 0x04 | 0x10).unwrap();
    let e = obj_exception(&mut m);
    let f = Frame { pc: BASE + 0x1015, establisher: EF, function_start: BASE + 0x1000 };
    let Ok(Search::Catch(c)) = frame::search(&m, &fi, &f, &e) else { panic!("no catch") };
    assert_eq!((c.state, c.catch_object, c.continuation), (0, Some(EF + 0x40), Some(BASE + 0x1050)));
    frame::unwind(&mut m, &fi, &f, Target::PassThrough).unwrap();
    assert_eq!(m.actions, vec![(Action::DtorObject(BASE + 0x1800, 0x20), EF)]);
    // An isCatch funclet: its root frame comes through dispFrame.
    let mut m = Mock::new();
    let fi = fh4(&mut m, 0x01 | 0x18, 0x02).unwrap();
    let fef = STACK + 0x400;
    m.stack64(fef + 0x38, EF);
    let f = Frame { pc: BASE + 0x1015, establisher: fef, function_start: BASE + 0x1000 };
    frame::unwind(&mut m, &fi, &f, Target::PassThrough).unwrap();
    assert_eq!(m.actions, vec![(Action::DtorObject(BASE + 0x1800, 0x20), EF)]);
}

// ------------------------------------------------------------ the chain

struct Cells(Vec<(u64, u64)>);

impl Words for Cells {
    fn get(&self, addr: u64) -> Result<u64> {
        Ok(self.0.iter().find(|c| c.0 == addr).map_or(0, |c| c.1))
    }
    fn set(&mut self, addr: u64, v: u64) -> Result<()> {
        match self.0.iter_mut().find(|c| c.0 == addr) {
            Some(c) => c.1 = v,
            None => self.0.push((addr, v)),
        }
        Ok(())
    }
}

fn record(w: &mut Cells, at: u64, target: u64, state: i32, status: u64) {
    w.set(at + chain::field::TARGET, target).unwrap();
    w.set(at + chain::field::STATE, state as i64 as u64).unwrap();
    w.set(at + chain::field::STATUS, status).unwrap();
}

#[test]
fn catch_record_chain() {
    const HEAD: u64 = 0x10;
    let mut w = Cells(Vec::new());
    // A catch of frame 0x9000 runs; inside it, a catch of frame 0x8000.
    record(&mut w, 0x1000, 0x9000, 3, chain::ACTIVE);
    chain::push(&mut w, HEAD, 0x1000).unwrap();
    record(&mut w, 0x2000, 0x8000, 1, chain::ACTIVE);
    chain::push(&mut w, HEAD, 0x2000).unwrap();
    assert_eq!(chain::state(&w, HEAD, 0x9000), Ok(Some(3)));
    assert_eq!(chain::state(&w, HEAD, 0x8000), Ok(Some(1)));
    assert_eq!(chain::state(&w, HEAD, 0x7000), Ok(None));
    // Only unwound records are consumed.
    chain::consume(&mut w, HEAD, 0x8000).unwrap();
    assert_eq!(chain::state(&w, HEAD, 0x8000), Ok(Some(1)));
    w.set(0x2000 + chain::field::STATUS, chain::UNWOUND).unwrap();
    chain::consume(&mut w, HEAD, 0x8000).unwrap();
    assert_eq!(chain::state(&w, HEAD, 0x8000), Ok(None));
    assert_eq!(w.get(HEAD), Ok(0x1000));
    // Popping a record also drops the ones pushed after it.
    record(&mut w, 0x3000, 0x8800, 2, chain::ACTIVE);
    chain::push(&mut w, HEAD, 0x3000).unwrap();
    chain::pop(&mut w, HEAD, 0x1000).unwrap();
    assert_eq!(w.get(HEAD), Ok(0));
    // A push drops records whose target is at or below the new one's.
    record(&mut w, 0x1000, 0x9000, 3, chain::ACTIVE);
    chain::push(&mut w, HEAD, 0x1000).unwrap();
    record(&mut w, 0x2000, 0x8000, 1, chain::UNWOUND);
    chain::push(&mut w, HEAD, 0x2000).unwrap();
    record(&mut w, 0x3000, 0x8800, 2, chain::ACTIVE);
    chain::push(&mut w, HEAD, 0x3000).unwrap();
    assert_eq!(chain::state(&w, HEAD, 0x8000), Ok(None));
    assert_eq!(chain::state(&w, HEAD, 0x9000), Ok(Some(3)));
    // A cycle is a corrupt chain.
    w.set(0x1000 + chain::field::NEXT, 0x3000).unwrap();
    assert!(chain::state(&w, HEAD, 0x1).is_err());
}

#[test]
fn continuations_are_checked() {
    let m = Mock::new();
    let img = m.img();
    assert_eq!(frame::continuation(&m, false, &img, BASE + 0x1234, None), Ok(BASE + 0x1234));
    assert!(frame::continuation(&m, false, &img, BASE + 0x4000, None).is_err(), "FH3 into data");
    assert!(frame::continuation(&m, false, &img, 0x1234, None).is_err(), "FH3 outside the image");
    assert_eq!(frame::continuation(&m, true, &img, 0, Some(BASE + 0x1050)), Ok(BASE + 0x1050));
    assert!(frame::continuation(&m, true, &img, 1, Some(BASE + 0x1050)).is_err(), "FH4 index past the list");
    assert!(frame::continuation(&m, true, &img, 0, None).is_err(), "FH4 entry without a continuation");
}

// D208: model the dispatcher context retained by ntdll across a collision.
// The first action leaves nonlocally; a fresh handler invocation must read
// its saved next state rather than repeat the IP/catch-record state.
struct Collision {
    mem: Mock,
    scope_index: u32,
    collided: bool,
    interrupt: bool,
    seen: Vec<(Action, i32)>,
}

impl Mem for Collision {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        self.mem.read(addr, buf)
    }
}

impl Env for Collision {
    fn record_state(&self, frame: u64) -> Option<i32> {
        self.mem.record_state(frame)
    }
    fn consume_records(&mut self, frame: u64) {
        self.mem.consume_records(frame);
    }
    fn collided_state(&self) -> Option<i32> {
        if self.collided { frame::decode_unwind_state(self.scope_index).unwrap() } else { None }
    }
    fn save_unwind_state(&mut self, state: i32) {
        self.scope_index = frame::encode_unwind_state(state).unwrap();
    }
    fn call_action(&mut self, action: Action, _root: u64) {
        assert_ne!(self.scope_index, 0, "state must be recorded before the action");
        self.seen.push((action, frame::decode_unwind_state(self.scope_index).unwrap().unwrap()));
        if self.interrupt {
            self.interrupt = false;
            std::panic::panic_any("simulated nonlocal SEH unwind");
        }
    }
}

fn collide_and_resume<T: Tables>(mut e: Collision, t: &T, f: &Frame, expected: &[(Action, i32)]) {
    let left = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        frame::unwind(&mut e, t, f, Target::PassThrough).unwrap();
    }));
    assert!(left.is_err());
    assert_eq!(e.seen, expected[..1]);
    assert!(e.mem.consumed.is_empty(), "the first unwind did not finish");
    e.collided = true;
    frame::unwind(&mut e, t, f, Target::PassThrough).unwrap();
    assert_eq!(e.seen, expected, "only actions after the colliding action run");
    assert_eq!(e.mem.consumed, [f.establisher]);
}

#[test]
fn collided_fh3_action_records_state_before_resuming() {
    let mut m = Mock::new();
    fh3(&mut m);
    // Two real actions: 2 -> 1 (no action) -> 0 -> -1.
    m.put32(0x4100 + 2 * 8 + 4, 0x1820);
    let fi = FuncInfo::read(&m, m.img(), 0x4000).unwrap();
    // Also prove that collision progress takes precedence over a catch record.
    m.records.borrow_mut().push((EF, 2));
    let f = Frame { pc: BASE + 0x1025, establisher: EF, function_start: BASE + 0x1000 };
    let e = Collision { mem: m, scope_index: 0, collided: false, interrupt: true, seen: Vec::new() };
    collide_and_resume(e, &fi, &f, &[(Action::Funclet(BASE + 0x1820), 1), (Action::Funclet(BASE + 0x1800), -1)]);
}

#[test]
fn collided_fh4_final_action_records_minus_one_before_resuming() {
    let mut m = Mock::new();
    let fi = fh4(&mut m, 0x18 | 0x20, 0x02).unwrap();
    let f = Frame { pc: BASE + 0x1015, establisher: EF, function_start: BASE + 0x1000 };
    let e = Collision { mem: m, scope_index: 0, collided: false, interrupt: true, seen: Vec::new() };
    collide_and_resume(e, &fi, &f, &[(Action::DtorObject(BASE + 0x1800, 0x20), -1)]);
}

#[test]
fn collided_unwind_state_encoding_bounds() {
    assert_eq!(frame::decode_unwind_state(0), Ok(None));
    assert_eq!(frame::encode_unwind_state(-1), Ok(1));
    for state in [-1, 0, 1, MAX_ENTRIES as i32 - 1] {
        assert_eq!(frame::decode_unwind_state(frame::encode_unwind_state(state).unwrap()), Ok(Some(state)));
    }
    assert!(frame::encode_unwind_state(-2).is_err());
    assert!(frame::encode_unwind_state(MAX_ENTRIES as i32).is_err());
    assert!(frame::decode_unwind_state(MAX_ENTRIES + 2).is_err());
    assert!(frame::decode_unwind_state(u32::MAX).is_err());
}
