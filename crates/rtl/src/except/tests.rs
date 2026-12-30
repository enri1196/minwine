use super::*;

extern crate std;
use std::boxed::Box;
use std::vec;
use std::vec::Vec;

use crate::unwind::tests::{BASE, Img, Mem, STACK, STACK_SIZE, code, func};
use crate::unwind::{UNW_FLAG_EHANDLER, UNW_FLAG_UHANDLER, search_table};

/// `ExceptionFlags` and `ExceptionCode` in a record.
const FLAGS: u64 = offset_of!(ExceptionRecord, exception_flags) as u64;
const CODE: u64 = offset_of!(ExceptionRecord, exception_code) as u64;

type Handler = Box<dyn for<'a> FnMut(&mut Mem, &mut HandlerCall<'a>) -> u32>;

/// One recorded handler call: handler, frame, record flags, scope index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Call {
    handler: u64,
    frame: u64,
    flags: u32,
    scope_index: u32,
}

struct TestEnv {
    mem: Mem,
    table: u64,
    count: u32,
    limits: (u64, u64),
    /// The function the host goes to, 0 for none.
    outermost: u64,
    handlers: Vec<(u64, Handler)>,
    calls: Vec<Call>,
}

impl Memory for TestEnv {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        self.mem.read(addr, buf)
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        self.mem.write(addr, buf)
    }
}

impl Env for TestEnv {
    fn lookup(&self, pc: u64) -> Result<Lookup, Error> {
        if (BASE..BASE + 0x1_0000).contains(&pc) {
            return Ok(match search_table(&self.mem, self.table, self.count, BASE, pc)? {
                Some((entry_addr, entry)) => Lookup::Function { image_base: BASE, entry_addr, entry },
                None => Lookup::Leaf,
            });
        }
        Ok(leaf_or_outside(pc))
    }

    fn stack_limits(&self) -> (u64, u64) {
        self.limits
    }

    fn outermost(&self, function: u64) -> bool {
        function == self.outermost
    }

    fn call_handler(&mut self, mut call: HandlerCall<'_>) -> u32 {
        let flags = self.mem.get_u32(call.record + FLAGS);
        self.calls.push(Call { handler: call.handler, frame: call.frame, flags, scope_index: call.dc.scope_index });
        let h = call.handler;
        let f = &mut self.handlers.iter_mut().find(|(a, _)| *a == h).expect("a known handler").1;
        f(&mut self.mem, &mut call)
    }
}

const H1: u64 = BASE + 0x3000;
const H2: u64 = BASE + 0x3100;
const H3: u64 = BASE + 0x3200;
const SP0: u64 = STACK + 0x1000;
const SP1: u64 = SP0 + 0x30;
const SP2: u64 = SP1 + 0x30;
const HOST: u64 = 0x7FFF_0000_0000;
const RECORD: u64 = STACK + 0x9_0000;
const CONTEXT: u64 = STACK + 0x9_1000;
const SAVED: u64 = STACK + 0x9_2000;
const TABLE: u64 = BASE + 0x6000;

/// F1, F2, F3 at 0x1000, 0x1100, 0x1200: `sub rsp, 0x28` each, with
/// handlers H1, H2, H3 (both kinds). F1 called by F2 called by F3 called
/// from host code. F4 at 0x1300 ends in a machine frame.
fn env() -> TestEnv {
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x90; 0x400]);
    let mut entries = Vec::new();
    for (i, h) in [H1, H2, H3].into_iter().enumerate() {
        let start = 0x1000 + 0x100 * i as u32;
        img.mem.put(BASE + start as u64, &[0x48, 0x83, 0xEC, 0x28]);
        let flags = (UNW_FLAG_EHANDLER | UNW_FLAG_UHANDLER) as u8;
        let rva = img.info(flags, 4, 0, &[code(4, 2, 4)], &((h - BASE) as u32).to_le_bytes());
        entries.push(func(start, start + 0x100, rva));
    }
    let machine = img.info(0, 0, 0, &[code(0, 10, 0)], &[]);
    entries.push(func(0x1300, 0x1400, machine));
    let mut mem = img.mem;
    for (i, f) in entries.iter().enumerate() {
        let a = TABLE + 12 * i as u64;
        mem.put_u32(a, f.begin_address);
        mem.put_u32(a + 4, f.end_address);
        mem.put_u32(a + 8, f.unwind_data);
    }
    mem.put_u64(SP0 + 0x28, BASE + 0x1108);
    mem.put_u64(SP1 + 0x28, BASE + 0x1208);
    mem.put_u64(SP2 + 0x28, HOST);
    let c = Context { rip: BASE + 0x1008, rsp: SP0, ..Context::default() };
    mem.put_context(CONTEXT, &c);
    mem.put_u32(RECORD + CODE, 0xC000_0005);
    TestEnv {
        mem,
        table: TABLE,
        count: entries.len() as u32,
        limits: (STACK, STACK + STACK_SIZE as u64),
        outermost: 0,
        handlers: Vec::new(),
        calls: Vec::new(),
    }
}

fn returning(d: u32) -> Handler {
    Box::new(move |_, _| d)
}

fn with(mut e: TestEnv, hs: [u32; 3]) -> TestEnv {
    e.handlers = vec![(H1, returning(hs[0])), (H2, returning(hs[1])), (H3, returning(hs[2]))];
    e
}

const SEARCH: u32 = disp::CONTINUE_SEARCH;

fn call(handler: u64, frame: u64, flags: u32) -> Call {
    Call { handler, frame, flags, scope_index: 0 }
}

#[test]
fn dispatch_calls_handlers_up_the_stack_until_one_continues() {
    let mut e = with(env(), [SEARCH, disp::CONTINUE_EXECUTION, SEARCH]);
    let seen = std::rc::Rc::new(std::cell::Cell::new((0, 0, 0)));
    let s = seen.clone();
    e.handlers[0].1 = Box::new(move |_, c| {
        // The dispatcher context describes F1; its context record is the
        // walk, already unwound to F2.
        s.set((c.dc.control_pc, c.dc.establisher_frame, c.walk.rip));
        assert_eq!(c.context, Some(CONTEXT));
        assert!(!c.unwinding);
        SEARCH
    });
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Continue));
    assert_eq!(e.calls, [call(H1, SP0, 0), call(H2, SP1, 0)]);
    assert_eq!(seen.get(), (BASE + 0x1008, SP0, BASE + 0x1108));
}

#[test]
fn dispatch_ends_unhandled_at_host_code() {
    let mut e = with(env(), [SEARCH; 3]);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Unhandled));
    assert_eq!(e.calls.len(), 3);
}

/// A return address of 0 ends both walks if it is that of a function the host
/// goes to (D1642), though the stack above it holds more; any other does not.
#[test]
fn a_zero_return_address_ends_a_walk_at_an_outermost_function() {
    let zero = |outermost| {
        let mut e = with(env(), [SEARCH; 3]);
        e.outermost = outermost;
        e.mem.put_u64(SP1 + 0x28, 0);
        // What the 0, taken for a leaf's address, returns to: F3.
        e.mem.put_u64(SP2, BASE + 0x1208);
        e.mem.put_u64(SP2 + 8 + 0x28, HOST);
        e
    };
    let (u, f3) = (ExceptionRecord::UNWINDING, SP2 + 8);
    let mut e = zero(BASE + 0x1100);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Unhandled));
    assert_eq!(e.calls, [call(H1, SP0, 0), call(H2, SP1, 0)]);
    assert_eq!(e.mem.get_u32(RECORD + FLAGS), 0);
    e.calls.clear();
    assert_eq!(unwind(&mut e, f3, 0, RECORD, 0, &mut start()), Err(NtStatus::INVALID_UNWIND_TARGET));
    assert_eq!(e.calls, [call(H1, SP0, u), call(H2, SP1, u)]);
    let mut e = zero(BASE + 0x1000);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Unhandled));
    assert_eq!(e.calls, [call(H1, SP0, 0), call(H2, SP1, 0), call(H3, f3, 0)]);
}

#[test]
fn a_call_through_null_unwinds_as_a_leaf_to_its_caller() {
    // F1 called NULL: the fault's PC is 0, its return address at RSP.
    let mut e = with(env(), [disp::CONTINUE_EXECUTION, SEARCH, SEARCH]);
    e.mem.put_u64(SP0 - 8, BASE + 0x1008);
    let c = Context { rip: 0, rsp: SP0 - 8, ..Context::default() };
    e.mem.put_context(CONTEXT, &c);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Continue));
    assert_eq!(e.calls, [call(H1, SP0, 0)]);
    assert_eq!(leaf_or_outside(0x1234), Lookup::Leaf);
    assert_eq!(leaf_or_outside(GUEST_END), Lookup::Outside);
}

#[test]
fn continuing_a_noncontinuable_exception_or_a_bad_disposition_is_an_error() {
    let mut e = with(env(), [disp::CONTINUE_EXECUTION, SEARCH, SEARCH]);
    e.mem.put_u32(RECORD + FLAGS, ExceptionRecord::NONCONTINUABLE);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Err(NtStatus::NONCONTINUABLE_EXCEPTION));
    let mut e = with(env(), [7, SEARCH, SEARCH]);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Err(NtStatus::INVALID_DISPOSITION));
    // Collided unwinds happen only while unwinding.
    let mut e = with(env(), [disp::COLLIDED_UNWIND, SEARCH, SEARCH]);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Err(NtStatus::INVALID_DISPOSITION));
}

#[test]
fn a_nested_exception_flags_frames_up_to_the_nested_frame() {
    let mut e = with(env(), [SEARCH; 3]);
    e.handlers[0].1 = Box::new(|_, c| {
        c.dc.establisher_frame = SP1;
        disp::NESTED_EXCEPTION
    });
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Unhandled));
    assert_eq!(e.calls, [call(H1, SP0, 0), call(H2, SP1, ExceptionRecord::NESTED_CALL), call(H3, SP2, 0)]);
}

#[test]
fn a_frame_outside_the_stack_ends_dispatch_with_stack_invalid() {
    let mut e = with(env(), [SEARCH; 3]);
    e.limits = (SP0 + 8, STACK + STACK_SIZE as u64);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Unhandled));
    assert!(e.calls.is_empty());
    assert_eq!(e.mem.get_u32(RECORD + FLAGS), ExceptionRecord::STACK_INVALID);
    // The stack's base ends the walk normally.
    let mut e = with(env(), [SEARCH; 3]);
    e.limits = (STACK, SP1);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Unhandled));
    assert_eq!(e.calls, [call(H1, SP0, 0)]);
    assert_eq!(e.mem.get_u32(RECORD + FLAGS), 0);
}

#[test]
fn bad_unwind_data_ends_dispatch_unhandled() {
    let mut e = with(env(), [SEARCH; 3]);
    // F2's unwind info gets version 7.
    let f2_info = BASE + e.mem.get_u32(TABLE + 12 + 8) as u64;
    e.mem.put(f2_info, &[7]);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Unhandled));
    assert_eq!(e.calls, [call(H1, SP0, 0)]);
    // An unreadable context or record is unhandled too.
    assert_eq!(dispatch(&mut e, RECORD, 0x10), Ok(Dispatched::Unhandled));
    assert_eq!(dispatch(&mut e, 0x10, CONTEXT), Ok(Dispatched::Unhandled));
}

#[test]
fn a_stack_that_does_not_grow_ends_dispatch() {
    let mut e = with(env(), [SEARCH; 3]);
    // F4's machine frame points RSP below the current frame.
    e.mem.put_u64(SP0, BASE + 0x1008);
    e.mem.put_u64(SP0 + 0x18, SP0 - 0x100);
    let c = Context { rip: BASE + 0x1308, rsp: SP0, ..Context::default() };
    e.mem.put_context(CONTEXT, &c);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Unhandled));
    assert!(e.calls.is_empty());
}

#[test]
fn an_endless_chain_of_leaves_stops_at_the_frame_limit() {
    let mut e = with(env(), [SEARCH; 3]);
    let leaf = BASE + 0x9000;
    for i in 0..(crate::unwind::MAX_FRAMES as u64 + 10) {
        e.mem.put_u64(SP0 + 8 * i, leaf);
    }
    let c = Context { rip: leaf, rsp: SP0, ..Context::default() };
    e.mem.put_context(CONTEXT, &c);
    assert_eq!(dispatch(&mut e, RECORD, CONTEXT), Ok(Dispatched::Unhandled));
}

fn start() -> Context {
    Context { rip: BASE + 0x1008, rsp: SP0, ..Context::default() }
}

#[test]
fn unwind_calls_unwind_handlers_up_to_the_target() {
    let mut e = with(env(), [SEARCH; 3]);
    let mut ctx = start();
    let target = BASE + 0x1150;
    assert_eq!(unwind(&mut e, SP1, target, RECORD, 0x77, &mut ctx), Ok(()));
    assert_eq!(
        e.calls,
        [
            call(H1, SP0, ExceptionRecord::UNWINDING),
            call(H2, SP1, ExceptionRecord::UNWINDING | ExceptionRecord::TARGET_UNWIND)
        ]
    );
    assert_eq!((ctx.rip, ctx.rsp, ctx.reg(0)), (target, SP1, 0x77));
}

#[test]
fn an_exit_unwind_or_a_missing_target_cannot_cross_host_code() {
    let mut e = with(env(), [SEARCH; 3]);
    assert_eq!(unwind(&mut e, 0, 0, RECORD, 0, &mut start()), Err(NtStatus::INVALID_UNWIND_TARGET));
    let all = ExceptionRecord::UNWINDING | ExceptionRecord::EXIT_UNWIND;
    assert_eq!(e.calls, [call(H1, SP0, all), call(H2, SP1, all), call(H3, SP2, all)]);
    // A target between frames is passed without being reached.
    let mut e = with(env(), [SEARCH; 3]);
    assert_eq!(unwind(&mut e, SP0 + 8, 0, RECORD, 0, &mut start()), Err(NtStatus::INVALID_UNWIND_TARGET));
    assert_eq!(e.calls, [call(H1, SP0, ExceptionRecord::UNWINDING)]);
}

#[test]
fn a_bad_disposition_or_stack_while_unwinding_is_an_error() {
    let mut e = with(env(), [disp::CONTINUE_EXECUTION, SEARCH, SEARCH]);
    assert_eq!(unwind(&mut e, SP2, 0, RECORD, 0, &mut start()), Err(NtStatus::INVALID_DISPOSITION));
    let mut e = with(env(), [SEARCH; 3]);
    e.limits = (STACK, SP1);
    assert_eq!(unwind(&mut e, SP2, 0, RECORD, 0, &mut start()), Err(NtStatus::BAD_STACK));
    let mut e = with(env(), [SEARCH; 3]);
    let f2_info = BASE + e.mem.get_u32(TABLE + 12 + 8) as u64;
    e.mem.put(f2_info, &[7]);
    assert_eq!(unwind(&mut e, SP2, 0, RECORD, 0, &mut start()), Err(NtStatus::BAD_FUNCTION_TABLE));
}

#[test]
fn a_collided_unwind_resumes_the_earlier_unwind() {
    let mut e = with(env(), [SEARCH; 3]);
    // The earlier unwind was at F2 (its in-frame context saved at SAVED)
    // with scope index 5 when H1's frame started this unwind.
    let old = Context { rip: BASE + 0x1108, rsp: SP1, ..Context::default() };
    e.mem.put_context(SAVED, &old);
    e.handlers[0].1 = Box::new(|_, c| {
        *c.dc = DispatcherContext {
            control_pc: BASE + 0x1108,
            image_base: BASE,
            function_entry: TABLE + 12,
            establisher_frame: SP1,
            target_ip: c.dc.target_ip,
            context_record: SAVED,
            language_handler: H2,
            handler_data: 0,
            history_table: 0,
            scope_index: 5,
            fill0: 0,
        };
        disp::COLLIDED_UNWIND
    });
    let mut ctx = start();
    assert_eq!(unwind(&mut e, SP2, BASE + 0x1250, RECORD, 1, &mut ctx), Ok(()));
    let u = ExceptionRecord::UNWINDING;
    assert_eq!(
        e.calls,
        [
            call(H1, SP0, u),
            Call { handler: H2, frame: SP1, flags: u | ExceptionRecord::COLLIDED_UNWIND, scope_index: 5 },
            call(H3, SP2, u | ExceptionRecord::TARGET_UNWIND),
        ]
    );
    assert_eq!((ctx.rip, ctx.rsp), (BASE + 0x1250, SP2));
}

#[test]
fn a_consolidating_unwind_keeps_the_handlers_rip() {
    let mut e = with(env(), [SEARCH; 3]);
    e.mem.put_u32(RECORD + CODE, NtStatus::UNWIND_CONSOLIDATE.to_raw());
    let mut ctx = start();
    assert_eq!(unwind(&mut e, SP1, BASE + 0x1150, RECORD, 0, &mut ctx), Ok(()));
    assert_eq!(ctx.rip, BASE + 0x1108, "the target frame's own RIP");
}

// ------------------------------------------------------------ __C_specific_handler

#[derive(Default)]
struct Scopes {
    mem: Mem,
    filter_results: Vec<(u64, i32)>,
    log: Vec<(char, u64)>,
    unwound: Option<[u64; 6]>,
}

impl Memory for Scopes {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        self.mem.read(addr, buf)
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        self.mem.write(addr, buf)
    }
}

impl ScopeEnv for Scopes {
    fn call_filter(&mut self, filter: u64, record: u64, context: u64, frame: u64) -> i32 {
        assert_eq!((record, context, frame), (RECORD, CONTEXT, SP1));
        self.log.push(('f', filter));
        self.filter_results.iter().find(|(f, _)| *f == filter).map_or(0, |r| r.1)
    }

    fn call_termination(&mut self, handler: u64, frame: u64) {
        assert_eq!(frame, SP1);
        self.log.push(('t', handler));
    }

    fn unwind(&mut self, frame: u64, target: u64, record: u64, retval: u64, context: u64, history: u64) {
        self.unwound = Some([frame, target, record, retval, context, history]);
    }
}

const DC: u64 = STACK + 0x9_3000;
const SCOPES: u64 = BASE + 0x7000;

/// Scopes (begin, end, handler, jump), innermost first, and a dispatcher
/// context at PC `pc`.
fn scopes(table: &[[u32; 4]], pc: u32, flags: u32, target: u32) -> Scopes {
    let mut s = Scopes { mem: Img::new().mem, ..Scopes::default() };
    s.mem.put_u32(SCOPES, table.len() as u32);
    for (i, r) in table.iter().enumerate() {
        for (k, v) in r.iter().enumerate() {
            s.mem.put_u32(SCOPES + 4 + 16 * i as u64 + 4 * k as u64, *v);
        }
    }
    let dc = DispatcherContext {
        control_pc: BASE + pc as u64,
        image_base: BASE,
        target_ip: BASE + target as u64,
        context_record: SAVED,
        handler_data: SCOPES,
        history_table: 0x99,
        ..DispatcherContext::default()
    };
    let words = [
        dc.control_pc,
        dc.image_base,
        0,
        SP1,
        dc.target_ip,
        dc.context_record,
        0,
        dc.handler_data,
        dc.history_table,
        0,
    ];
    for (i, w) in words.iter().enumerate() {
        s.mem.put_u64(DC + 8 * i as u64, *w);
    }
    s.mem.put_u32(RECORD + CODE, 0xC000_0094);
    s.mem.put_u32(RECORD + FLAGS, flags);
    s
}

fn run(s: &mut Scopes) -> u32 {
    c_specific_handler(s, RECORD, SP1, CONTEXT, DC)
}

#[test]
fn dispatch_runs_filters_and_unwinds_to_the_first_that_accepts() {
    // inner __finally, inner __except (filter 0x500), outer __except (filter 0x600).
    let table = [[0x100, 0x200, 0x400, 0], [0x100, 0x210, 0x500, 0x220], [0x80, 0x300, 0x600, 0x310]];
    let mut s = scopes(&table, 0x150, 0, 0);
    s.filter_results = vec![(BASE + 0x500, 0), (BASE + 0x600, 1)];
    assert_eq!(run(&mut s), disp::CONTINUE_SEARCH);
    assert_eq!(s.log, [('f', BASE + 0x500), ('f', BASE + 0x600)], "no __finally while dispatching");
    assert_eq!(s.unwound, Some([SP1, BASE + 0x310, RECORD, 0xC000_0094, SAVED, 0x99]));
}

#[test]
fn a_filter_can_continue_execution_and_handler_one_needs_no_filter() {
    let mut s = scopes(&[[0x100, 0x200, 0x500, 0x220]], 0x150, 0, 0);
    s.filter_results = vec![(BASE + 0x500, -1)];
    assert_eq!(run(&mut s), disp::CONTINUE_EXECUTION);
    assert_eq!(s.unwound, None);
    let mut s = scopes(&[[0x100, 0x200, 1, 0x220]], 0x150, 0, 0);
    assert_eq!(run(&mut s), disp::CONTINUE_SEARCH);
    assert!(s.log.is_empty());
    assert_eq!(s.unwound.map(|u| u[1]), Some(BASE + 0x220));
    // A PC outside every scope.
    let mut s = scopes(&[[0x100, 0x200, 1, 0x220]], 0x200, 0, 0);
    assert_eq!(run(&mut s), disp::CONTINUE_SEARCH);
    assert_eq!(s.unwound, None);
}

#[test]
fn unwinding_runs_the_finally_blocks_left() {
    let table = [[0x100, 0x200, 0x400, 0], [0x100, 0x210, 0x500, 0x220], [0x80, 0x300, 0x480, 0]];
    let mut s = scopes(&table, 0x150, ExceptionRecord::UNWINDING, 0x1000);
    assert_eq!(run(&mut s), disp::CONTINUE_SEARCH);
    assert_eq!(s.log, [('t', BASE + 0x400), ('t', BASE + 0x480)]);
    assert_eq!(s.mem.get_u32(DC + 0x48), 3, "the scope index passes each handler run");
    // The target unwind to the inner __except stops there.
    let mut s = scopes(&table, 0x150, ExceptionRecord::UNWINDING | ExceptionRecord::TARGET_UNWIND, 0x220);
    run(&mut s);
    assert_eq!(s.log, [('t', BASE + 0x400)]);
    // A collided unwind resumes after the scope index.
    let mut s = scopes(&table, 0x150, ExceptionRecord::UNWINDING | ExceptionRecord::COLLIDED_UNWIND, 0x1000);
    s.mem.put_u32(DC + 0x48, 1);
    run(&mut s);
    assert_eq!(s.log, [('t', BASE + 0x480)]);
}

#[test]
fn a_malformed_scope_table_continues_the_search() {
    let mut s = scopes(&[[0x100, 0x200, 1, 0x220]], 0x150, 0, 0);
    s.mem.put_u32(SCOPES, MAX_SCOPES + 1);
    assert_eq!(run(&mut s), disp::CONTINUE_SEARCH);
    assert_eq!(s.unwound, None);
    // A count past the end of the image.
    let mut s = scopes(&[[0x100, 0x200, 0x400, 0]], 0x150, ExceptionRecord::UNWINDING, 0);
    s.mem.put_u32(SCOPES, 0x1000);
    s.mem.put_u32(SCOPES + 4 + 16, 0);
    assert_eq!(run(&mut s), disp::CONTINUE_SEARCH);
    assert_eq!(s.log, [('t', BASE + 0x400)], "records before the bad one ran");
    // Unreadable handler data.
    let mut s = scopes(&[], 0x150, 0, 0);
    s.mem.put_u64(DC + 0x38, 0x10);
    assert_eq!(run(&mut s), disp::CONTINUE_SEARCH);
}
