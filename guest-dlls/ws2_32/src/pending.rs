//! The overlapped calls that wait (D914, D1441).
//!
//! The calls of one socket and [`Lane`] stand in a [`Line`], in the order they
//! were made. Only one thread at a time tries the first of them, so that a
//! stream's bytes go in order: the calling thread for a line it has just opened,
//! and otherwise the reactor, one thread of this DLL for all lines, which waits
//! for their sockets in one `op::POLL`. It starts with the first call that waits
//! and ends when none has for a second.
//!
//! A line belongs to its socket and not to the socket's number:
//! [`close`] takes the lines out before the number can be another socket's, and
//! ends their calls. After a `CloseHandle`, which this DLL does not see, the
//! next socket with the number ends them ([`born`]), and no call is tried
//! between that socket's making and its birth ([`BIRTHS`]).
//!
//! Locks: [`STATE`] is held for looks at the lines alone, never for a transfer,
//! a completion or a wait. While a thread tries a call, its line says so
//! ([`Line::trying`]), others wait for that ([`TURNS`]), and it is not stopped by
//! another thread ([`NoStop`]).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use guest_common::sync::NoStop;
use nt_types::abi::Overlapped;
use nt_types::socket::{self as ns, info_flags, op, ready};
use nt_types::{NtStatus, Ptr};

use winsock::overlapped::Ended;

use crate::completion::{Completion, Ending, Event, ended_with};
use crate::error::*;
use crate::handle::Socket;
use crate::imports::{self as im, ProcessHeap, RwLock};
use crate::kernel::{self, Changes};
use crate::ptr::{self, GuestPtr};
use crate::request::ask_host;
use crate::sock::{self, Waker};
use crate::text::{Bytes, bytes};
use crate::transfer::{Lane, Step, Transfer};

type List<T> = Vec<T, ProcessHeap>;

/// A call that waits.
pub struct Waiting {
    transfer: Transfer,
    ending: Ending,
    /// The thread that made it, 0 for none: its calls end with it.
    thread: u32,
}

/// A call in a line.
type Call = Box<Waiting, ProcessHeap>;

impl Waiting {
    /// The call of `transfer` waits from now on.
    pub fn of(mut transfer: Transfer, completion: Completion) -> R<Call> {
        transfer.outlive_the_call()?;
        transfer.know_its_peer();
        // The block says that it waits only once nothing can fail any more.
        let waiting = Waiting { transfer, ending: Ending::UNTOLD, thread: ptr::thread_id() };
        let mut call = boxed(waiting)?;
        call.ending = completion.later()?;
        Ok(call)
    }

    /// The transfer ended with `r`: give the program what there is and tell it.
    /// The event that is still to be set comes back.
    fn finish(self, r: R<()>) -> Option<Event> {
        let Waiting { transfer, ending, .. } = self;
        let there = r.is_err_and(|e| e != WSAEMSGSIZE) || transfer.deliver(kernel::write);
        ending.tell(transfer.done, transfer.ended(if there { r } else { Err(WSAEFAULT) }))
    }

    /// The call ends undone.
    fn abort(self, ended: Ended) {
        let Waiting { transfer, ending, .. } = self;
        if let Some(event) = ending.tell(transfer.done, ended) {
            event.set();
        }
    }

    /// Its socket is closed.
    fn end_with_socket(self) {
        let ended = self.transfer.closed();
        self.abort(ended);
    }
}

struct Line {
    id: LineId,
    s: Socket,
    lane: Lane,
    calls: List<Call>,
    /// A thread tries the first call, which is out of `calls` meanwhile: who made
    /// that call.
    trying: Option<u32>,
    /// The reactor's poll of now waits for it.
    polled: bool,
}

impl Line {
    /// Nobody needs it any more. Whoever tries its first call finds it again, or the
    /// call would be lost.
    fn is_over(&self) -> bool {
        self.trying.is_none() && self.calls.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct LineId(u64);

struct State {
    /// By socket number and lane.
    lines: List<Line>,
    last: LineId,
    /// The sockets that are about to be closed: they take no call any more.
    closing: List<Socket>,
    reactor: Reactor,
    /// The sockets that the reactor's poll holds.
    held: List<Socket>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reactor {
    None,
    /// It looks at the lines again before it waits.
    Awake,
    /// It waits, until this socket is shut down; or not for long.
    Asleep(Option<Socket>),
}

static STATE: RwLock<Option<State>> = RwLock::new(None);
/// Whether an overlapped call was ever made: most programs' sockets have none.
static USED: AtomicBool = AtomicBool::new(false);
/// A line has gone, or nobody tries its first call any more.
static TURNS: Changes = Changes::new();
/// The reactor's poll has ended.
static POLLS: Changes = Changes::new();
/// Held while a socket is made and born, and, shared, while the reactor tries a
/// call. It comes before [`STATE`] and the other locks.
static BIRTHS: RwLock<()> = RwLock::new(());
/// The `accept`s on their way, which may wait for long: the host may have made a
/// socket that is not born yet.
static ACCEPTING: AtomicU32 = AtomicU32::new(0);

/// How long the reactor stays without a line, and how long it waits when it
/// cannot be woken, in milliseconds.
const IDLE: u32 = 1000;
const UNWAKEABLE: u32 = 10;
/// The most that a close waits for the reactor to let go of the socket.
const LET_GO: u32 = 100;
/// The calls of a line that are tried one after the other.
const MOST_CALLS: usize = 16;

fn boxed(waiting: Waiting) -> R<Call> {
    guest_common::try_box!(waiting, ProcessHeap::new()).map_err(|_| WSAENOBUFS)
}

fn list<T>() -> List<T> {
    Vec::new_in(ProcessHeap::new())
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    // Let go of the lock first, then of this.
    let _stop = NoStop::new();
    let mut state = STATE.write();
    f(state.get_or_insert_with(|| State {
        lines: list(),
        last: LineId(0),
        closing: list(),
        reactor: Reactor::None,
        held: list(),
    }))
}

impl State {
    fn find(&self, s: Socket, lane: Lane) -> Result<usize, usize> {
        self.lines.binary_search_by_key(&(s, lane), |l| (l.s, l.lane))
    }

    fn by_id(&self, id: LineId) -> Option<usize> {
        self.lines.iter().position(|l| l.id == id)
    }

    /// A new line at place `i`.
    fn open(&mut self, i: usize, s: Socket, lane: Lane) -> R<&mut Line> {
        self.lines.try_reserve(1).map_err(|_| WSAENOBUFS)?;
        self.last.0 += 1;
        let mut calls = list();
        // For a call that comes back from its turn.
        calls.try_reserve(1).map_err(|_| WSAENOBUFS)?;
        self.lines.insert(i, Line { id: self.last, s, lane, calls, trying: None, polled: false });
        Ok(&mut self.lines[i])
    }

    fn takes_calls(&self, s: Socket) -> R<()> {
        if self.closing.contains(&s) { Err(WSAENOTSOCK) } else { Ok(()) }
    }

    /// Take the calls of `s` that `is_meant` picks out of its lines, and the lines
    /// that nobody needs any more: all of the calls or, without memory, none.
    fn take_calls(&mut self, s: Socket, is_meant: impl Fn(&Call) -> bool) -> R<List<Call>> {
        let count = |line: &Line| if line.s == s { line.calls.iter().filter(|c| is_meant(c)).count() } else { 0 };
        let mut taken = list();
        taken.try_reserve_exact(self.lines.iter().map(count).sum()).map_err(|_| WSAENOBUFS)?;
        for line in self.lines.iter_mut().filter(|l| l.s == s) {
            while let Some(i) = line.calls.iter().position(&is_meant) {
                taken.push(line.calls.remove(i));
            }
        }
        let mut polled = false;
        self.lines.retain(|l| {
            let stays = l.s != s || !l.is_over();
            polled |= !stays && l.polled;
            stays
        });
        if polled {
            // There is a reactor: it lets go of the socket.
            let Start(_) = self.wake();
        }
        Ok(taken)
    }

    /// See to it that the reactor looks at line `i`.
    fn attend(&mut self, i: usize) -> Start {
        if self.lines[i].polled { Start(false) } else { self.wake() }
    }

    fn wake(&mut self) -> Start {
        if let Reactor::Asleep(Some(waker)) = self.reactor {
            sock::wake(waker);
        }
        Start(core::mem::replace(&mut self.reactor, Reactor::Awake) == Reactor::None)
    }
}

/// Whether the reactor has to be started, by who has let go of [`STATE`]: to
/// make a thread takes locks of kernelbase and ntdll.
#[must_use = "the calls wait for a thread that nobody makes"]
struct Start(bool);

impl Start {
    /// If there can be no thread, the calls that wait end: nobody else would end
    /// them.
    fn now(self) {
        if !self.0 || kernel::thread(reactor, 0).is_some() {
            return;
        }
        with(|state| state.reactor = Reactor::None);
        // One that is being tried starts the reactor again if it waits; and
        // another thread may have started one by now.
        while let Some(line) = with(|state| {
            let i = state.lines.iter().position(|l| l.trying.is_none())?;
            (state.reactor == Reactor::None).then(|| state.lines.remove(i))
        }) {
            TURNS.tell();
            for call in line.calls {
                call.abort(ended_with(Err(WSAENOBUFS)));
            }
        }
    }
}

/// The turn of a line's first call. Everything that waits for the line waits
/// until it is given up or back, `closesocket` in a `DllMain` too: meanwhile the
/// program's memory is touched through the kernel alone, for an exception would
/// leave the turn for ever, and nothing takes the loader's lock.
#[must_use = "the line waits until the turn ends"]
pub struct Turn {
    id: LineId,
    stop: NoStop,
}

/// The turn for a call on `s`, or `None` behind others.
pub fn turn(s: Socket, lane: Lane) -> R<Option<Turn>> {
    USED.store(true, Ordering::SeqCst);
    let stop = NoStop::new();
    let id = with(|state| -> R<Option<LineId>> {
        state.takes_calls(s)?;
        let Err(i) = state.find(s, lane) else { return Ok(None) };
        let line = state.open(i, s, lane)?;
        line.trying = Some(ptr::thread_id());
        Ok(Some(line.id))
    })?;
    Ok(id.map(|id| Turn { id, stop }))
}

impl Turn {
    /// The call has ended: the next one's turn.
    pub fn end(self) {
        let start = with(|state| {
            let i = state.by_id(self.id)?;
            state.lines[i].trying = None;
            if state.lines[i].calls.is_empty() {
                state.lines.remove(i);
                return None;
            }
            Some(state.attend(i))
        });
        self.over(start);
    }

    /// The call waits, in front of those that came meanwhile.
    pub fn wait(self, call: Call) {
        let start = with(|state| {
            // Whoever takes lines out waits for the turn first.
            let i = state.by_id(self.id)?;
            let line = &mut state.lines[i];
            line.trying = None;
            line.calls.insert(0, call);
            Some(state.attend(i))
        });
        self.over(start);
    }

    /// The line knows. Whoever stops this thread does not wait for the reactor to
    /// start.
    fn over(self, start: Option<Start>) {
        TURNS.tell();
        drop(self.stop);
        if let Some(start) = start {
            start.now();
        }
    }
}

/// `call` waits behind the others of its line.
pub fn wait_behind(call: Call) -> R<()> {
    let (s, lane) = (call.transfer.socket(), call.transfer.lane);
    let mut call = Some(call);
    let start = with(|state| {
        state.takes_calls(s)?;
        let i = match state.find(s, lane) {
            Ok(i) => i,
            Err(i) => {
                state.open(i, s, lane)?;
                i
            }
        };
        let line = &mut state.lines[i];
        // One place stays for a call that comes back from its turn.
        if line.calls.try_reserve(2).is_err() {
            if line.is_over() {
                state.lines.remove(i);
            }
            return Err(WSAENOBUFS);
        }
        line.calls.extend(call.take());
        Ok(if line.trying.is_some() { Start(false) } else { state.attend(i) })
    });
    match start {
        Ok(start) => {
            start.now();
            Ok(())
        }
        Err(e) => {
            if let Some(call) = call {
                call.abort(ended_with(Err(e)));
            }
            Err(e)
        }
    }
}

/// The end of the sending side of `s` waits behind its sends; `false` if none
/// waits.
pub fn shut_behind(s: Socket) -> R<bool> {
    if !USED.load(Ordering::SeqCst) || !with(|state| state.find(s, Lane::Send).is_ok()) {
        return Ok(false);
    }
    let mut transfer = Transfer::shutdown(s);
    transfer.know_its_peer();
    let call = Waiting { transfer, ending: Ending::UNTOLD, thread: 0 };
    wait_behind(boxed(call)?).map(|()| true)
}

/// Wait until no overlapped call of `s` waits in `lane`, for a call that is not
/// overlapped: it comes behind them. On a non-blocking socket it would wait
/// (`WSAEWOULDBLOCK`).
pub fn wait_turn(s: Socket, lane: Lane) -> R<()> {
    if !USED.load(Ordering::SeqCst) {
        return Ok(());
    }
    // Whether calls wait, or one is only being tried.
    let ahead = || with(|state| state.find(s, lane).ok().map(|i| !state.lines[i].calls.is_empty()));
    let mut until = None;
    loop {
        let seen = TURNS.now();
        let Some(waiting) = ahead() else { return Ok(()) };
        let mut ms = UNWAKEABLE;
        if waiting {
            if sock::info(s)?.flags & info_flags::NONBLOCKING != 0 {
                return Err(WSAEWOULDBLOCK);
            }
            let now = im::GetTickCount64();
            let until = match until {
                Some(until) => until,
                None => *until.insert(sock::time_limit(s, lane)?.map(|ms| now + u64::from(ms))),
            };
            ms = until.map_or(kernel::INFINITE, |t| t.saturating_sub(now) as u32);
            if ms == 0 {
                return Err(WSAETIMEDOUT);
            }
        }
        TURNS.wait(seen, ms);
    }
}

/// Make a socket with `make`, which does not wait.
pub fn birth(make: impl FnOnce() -> R<Socket>) -> R<Socket> {
    let _stop = NoStop::new();
    let _births = BIRTHS.write();
    let s = make()?;
    born(s);
    Ok(s)
}

/// An `accept` on its way, until its socket is born.
pub struct Accepting(());

impl Accepting {
    pub fn begin() -> Accepting {
        let _stop = NoStop::new();
        let _births = BIRTHS.write();
        ACCEPTING.fetch_add(1, Ordering::SeqCst);
        Accepting(())
    }
}

impl Drop for Accepting {
    fn drop(&mut self) {
        ACCEPTING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A new socket has the number `s`, which one that was closed may have had: by
/// `CloseHandle`, and then its calls end now.
pub fn born(s: Socket) {
    if !USED.load(Ordering::SeqCst) {
        return;
    }
    let lines = take_out(s, |state| state.closing.retain(|c| *c != s)).0;
    end_with_socket(lines);
}

/// Take out what `f` picks once nobody tries a call that `busy` names.
fn once_idle<T>(busy: impl Fn(&Line) -> bool, mut f: impl FnMut(&mut State) -> T) -> T {
    loop {
        let seen = TURNS.now();
        let done = with(|state| if state.lines.iter().any(&busy) { None } else { Some(f(state)) });
        if let Some(done) = done {
            return done;
        }
        TURNS.wait(seen, UNWAKEABLE);
    }
}

/// The lines of a socket, one for each lane at most.
type Lines = [Option<Line>; 3];

/// Take out the lines of `s`, and do `f` with them.
fn take_out<T>(s: Socket, mut f: impl FnMut(&mut State) -> T) -> (Lines, T) {
    once_idle(
        |line| line.s == s && line.trying.is_some(),
        |state| {
            let lines = core::array::from_fn(|_| {
                let i = state.lines.iter().position(|l| l.s == s)?;
                Some(state.lines.remove(i))
            });
            (lines, f(state))
        },
    )
}

/// The calls of `lines` end: their socket is closed.
fn end_with_socket(lines: Lines) {
    TURNS.tell();
    for call in lines.into_iter().flatten().flat_map(|line| line.calls) {
        call.end_with_socket();
    }
}

/// Close `s` with `close`. Its overlapped calls end, and nothing of this DLL
/// holds the socket when it is closed, so its port is free at once.
pub fn close(s: Socket, close: impl FnOnce() -> R<()>) -> R<()> {
    if !USED.load(Ordering::SeqCst) {
        return close();
    }
    with(|state| {
        if state.closing.try_reserve(1).is_ok() {
            state.closing.push(s);
        }
    });
    let polls = POLLS.now();
    let (lines, held) = take_out(s, |state| {
        let held = state.held.contains(&s);
        if held {
            // There is a reactor: it holds the socket.
            let Start(_) = state.wake();
        }
        held
    });
    if held {
        let begin = im::GetTickCount64();
        while with(|state| state.held.contains(&s)) && im::GetTickCount64() - begin < u64::from(LET_GO) {
            POLLS.wait(polls, UNWAKEABLE);
        }
    }
    let r = close();
    // Unless a new socket has the number and did it already.
    with(|state| {
        if let Some(i) = state.closing.iter().position(|c| *c == s) {
            state.closing.swap_remove(i);
        }
    });
    end_with_socket(lines);
    r
}

/// The calling thread ends, and with it the calls it made (Learn, `WSARecv`):
/// nothing is received for it any more. A send that is partly on its way goes on,
/// for the stream's sake.
pub fn thread_ends() {
    if !USED.load(Ordering::SeqCst) {
        return;
    }
    let me = ptr::thread_id();
    let is_mine = |call: &Call| call.thread == me && !call.transfer.is_partly_sent();
    let mut over = list();
    loop {
        // One at a time: the list of them may need memory.
        let call = once_idle(
            |line| line.trying == Some(me),
            |state| {
                let (l, i) = state
                    .lines
                    .iter()
                    .enumerate()
                    .find_map(|(l, line)| line.calls.iter().position(is_mine).map(|i| (l, i)))?;
                let call = state.lines[l].calls.remove(i);
                if state.lines[l].is_over() {
                    state.lines.remove(l);
                }
                Some(call)
            },
        );
        let Some(mut call) = call else { break };
        call.ending = core::mem::replace(&mut call.ending, Ending::UNTOLD).without_routine();
        if over.try_reserve(1).is_ok() {
            over.push(call);
        } else {
            call.abort(Ended::CANCELLED);
        }
    }
    TURNS.tell();
    for call in over {
        call.abort(Ended::CANCELLED);
    }
}

/// The type of [`cancel`].
pub type Cancel = extern "system" fn(Socket, GuestPtr<Overlapped>, u32) -> NtStatus;

/// The part of `CancelIo` and `CancelIoEx` that is about sockets, for kernelbase
/// (D1453): the calls that wait on `s` end with `WSA_OPERATION_ABORTED`, all of them
/// or the one with `block`, and for a `thread` other than 0 only its own.
/// `STATUS_NOT_FOUND` if there is none. If there is none that was made with `s`, those
/// made with another handle of the same socket are meant (D1454).
///
/// A stream cannot do without a send, so its connection is reset (D1454), under the
/// lock: whoever closes the socket waits for that before the number can be another's.
///
/// A call that is being tried is waited for: it ends, and then there is nothing to
/// cancel, or it waits again. All are taken out in one look, so that none can be of a
/// later socket with the number of the first one's.
pub extern "system" fn cancel(s: Socket, block: GuestPtr<Overlapped>, thread: u32) -> NtStatus {
    // The number may be a file's now, and the lines those of a socket that
    // `CloseHandle` closed.
    if !USED.load(Ordering::SeqCst) || sock::info(s).is_err() {
        return NtStatus::NOT_FOUND;
    }
    // The end of the sending side is no call of the program's.
    let is_ours = |by: u32| by != 0 && (thread == 0 || by == thread);
    let is_meant = |call: &Call| is_ours(call.thread) && (block.is_null() || call.ending.is_of(block));
    let is_tried = |line: &Line| line.trying.is_some_and(is_ours);
    let taken_from = |of: Socket| -> R<List<Call>> {
        once_idle(
            |line| line.s == of && is_tried(line),
            |state| {
                if !sock::is_same(of, s) {
                    return Ok(list());
                }
                let calls = state.take_calls(of, is_meant)?;
                if calls.iter().any(|call| call.transfer.is_of_a_stream_out()) {
                    sock::abort(of);
                }
                Ok(calls)
            },
        )
    };
    // Who has taken the calls out is not ended before it has told the program.
    let _stop = NoStop::new();
    let mut calls = taken_from(s);
    if calls.as_ref().is_ok_and(|calls| calls.is_empty()) {
        let other = with(|state| {
            let mut others = state.lines.iter().filter(|l| l.s != s && (is_tried(l) || l.calls.iter().any(is_meant)));
            others.find(|l| sock::is_same(l.s, s)).map(|l| l.s)
        });
        if let Some(other) = other {
            calls = taken_from(other);
        }
    }
    match calls {
        Err(_) => NtStatus::NO_MEMORY,
        Ok(calls) if calls.is_empty() => NtStatus::NOT_FOUND,
        Ok(calls) => {
            TURNS.tell();
            for call in calls {
                call.abort(Ended::CANCELLED);
            }
            NtStatus::SUCCESS
        }
    }
}

// ---------------------------------------------------------------- the reactor

/// One round's poll: a request, the lines it is about, and its answer.
struct Poll {
    lines: List<LineId>,
    request: Bytes,
    answer: Bytes,
}

impl Poll {
    /// Take up the lines whose first call waits, and the waker behind them. From
    /// here on the reactor counts as asleep.
    fn take_up(&mut self, state: &mut State, waker: Option<Socket>) -> R<()> {
        self.lines.clear();
        self.request.clear();
        let count = state.lines.len() + 1;
        let memory = |_| WSAENOBUFS;
        self.lines.try_reserve(count).map_err(memory)?;
        self.request.try_reserve(ns::PollHeader::SIZE + count * ns::PollEntry::SIZE).map_err(memory)?;
        self.answer.try_reserve(4 * count).map_err(memory)?;
        state.held.try_reserve(count).map_err(memory)?;
        self.request.resize(ns::PollHeader::SIZE, 0);
        let mut add = |s: Socket, events: u32| {
            self.request.extend_from_slice(&ns::PollEntry { handle: s.wide(), events }.encode());
        };
        for line in state.lines.iter_mut().filter(|l| l.trying.is_none() && !l.calls.is_empty()) {
            line.polled = true;
            self.lines.push(line.id);
            state.held.push(line.s);
            add(line.s, line.lane.interest());
        }
        if let Some(waker) = waker {
            add(waker, ready::READ);
        }
        state.reactor = Reactor::Asleep(waker);
        Ok(())
    }

    /// Wait at most `ms` milliseconds: whether the answer is one.
    fn wait(&mut self, ms: u32, waker: bool) -> bool {
        let count = self.lines.len() + usize::from(waker);
        let timeout_us = if ms == kernel::INFINITE { -1 } else { i64::from(ms) * 1000 };
        self.request[..ns::PollHeader::SIZE]
            .copy_from_slice(&ns::PollHeader { timeout_us, count: count as u32 }.encode());
        self.answer.clear();
        self.answer.resize(4 * count, 0);
        count != 0 && ask_host(op::POLL, &self.request, &mut self.answer).0.is_success()
    }

    /// The lines that are ready, and how.
    fn ready(&self) -> impl Iterator<Item = (LineId, u32)> {
        let answers = self.answer.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b));
        self.lines.iter().copied().zip(answers).filter(|(_, bits)| *bits != 0)
    }
}

extern "system" fn reactor(_: Ptr) -> u32 {
    let mut poll = Poll { lines: list(), request: bytes(), answer: bytes() };
    let mut waker: Option<Waker> = None;
    loop {
        if waker.is_none() {
            waker = Waker::new().ok();
        }
        let wake_by = waker.as_ref().map(Waker::socket);
        if with(|state| poll.take_up(state, wake_by)).is_err() {
            pause(UNWAKEABLE);
            continue;
        }
        let idle = poll.lines.is_empty();
        let ms = match (wake_by, idle) {
            (None, _) => UNWAKEABLE,
            (Some(_), true) => IDLE,
            (Some(_), false) => kernel::INFINITE,
        };
        let answered = poll.wait(ms, wake_by.is_some());
        let (woken, over) = with(|state| {
            let woken = state.reactor == Reactor::Awake;
            state.held.clear();
            state.lines.iter_mut().for_each(|l| l.polled = false);
            let over = idle && !woken && state.lines.is_empty();
            state.reactor = if over { Reactor::None } else { Reactor::Awake };
            (woken, over)
        });
        POLLS.tell();
        if over {
            return 0;
        }
        if woken {
            waker = None;
        }
        if !answered {
            // Without an answer every first call is tried.
            pause(UNWAKEABLE);
            poll.answer.clear();
            for _ in 0..poll.lines.len() {
                poll.answer.extend_from_slice(&ready::ERR.to_le_bytes());
            }
        }
        let mut any = false;
        let mut moved = false;
        for (id, bits) in poll.ready() {
            any = true;
            moved |= serve(id, bits);
        }
        if any && !moved && !woken {
            // Ready, and yet nothing could be moved: not at once again.
            pause(1);
        }
    }
}

fn pause(ms: u32) {
    // Nobody tells this one.
    static NEVER: Changes = Changes::new();
    NEVER.wait(NEVER.now(), ms);
}

/// The socket of line `id` is ready: go on with its calls. Whether anything
/// moved.
fn serve(id: LineId, bits: u32) -> bool {
    if bits & (ready::CLOSED | ready::NVAL) != 0 {
        // Closed behind this DLL's back, by `CloseHandle`.
        let line = with(|state| state.by_id(id).map(|i| state.lines.remove(i)));
        TURNS.tell();
        for call in line.into_iter().flat_map(|line| line.calls) {
            call.end_with_socket();
        }
        return true;
    }
    let mut any = false;
    for _ in 0..MOST_CALLS {
        let stop = NoStop::new();
        let births = BIRTHS.read();
        let taken = with(|state| {
            let i = state.by_id(id)?;
            let line = &mut state.lines[i];
            if line.calls.is_empty() || line.trying.is_some() {
                return None;
            }
            let call = line.calls.remove(0);
            line.trying = Some(call.thread);
            Some(call)
        });
        let Some(mut call) = taken else { break };
        let turn = Turn { id, stop };
        let before = call.transfer.done;
        // The number may be that of a socket which an `accept` is about to have.
        let step = if ACCEPTING.load(Ordering::SeqCst) != 0 && call.transfer.is_with_another() {
            Step::Done(Err(WSAENOTSOCK))
        } else {
            call.transfer.attempt()
        };
        drop(births);
        match step {
            Step::Done(r) => {
                any = true;
                // Told before the turn ends, so that a later call is not told
                // first. The event may wait: the block is written already.
                let event = call.finish(r);
                turn.end();
                if let Some(event) = event {
                    event.set();
                }
            }
            step => {
                any |= call.transfer.done != before;
                turn.wait(call);
                if matches!(step, Step::Wait) {
                    break;
                }
            }
        }
    }
    any
}
