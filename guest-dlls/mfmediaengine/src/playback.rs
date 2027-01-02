//! What an engine is doing: the state that its methods and its threads share,
//! the thread that tells the program of events, and the end of both threads.
//!
//! Nothing here holds the lock while the program's code runs: events wait in a
//! queue, and the program's objects are let go of after it. A picture's buffer
//! is mfreadwrite's own, so taking a reference under the lock reaches nobody
//! else's code.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::com::{Com, IMFByteStream, IMFMediaBuffer, IMFMediaEngineNotify, IUnknown};
use guest_common::object::{Shared, create};
use guest_common::{class, fn_addr};
use mfcore::engine::{self as rules, Clock, event, network, ready};
use mfcore::hr;

use crate::GuestPtr;
use crate::base::{self, Event, Note, note};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::player;
use crate::queue::Queue;

pub type Units = Vec<u16, ProcessHeap>;

/// A decoded picture: four bytes a pixel, blue first, its rows one after the
/// other.
#[derive(Clone)]
pub struct Picture {
    /// When it is shown, on the clock's line.
    pub at: i64,
    /// Its own time in the medium.
    pub time: i64,
    pub pixels: Com<IMFMediaBuffer>,
    pub width: u32,
    pub height: u32,
}

/// Where a source comes from.
pub enum Source {
    Stream(Com<IMFByteStream>),
    Address(Units),
}

/// What the engine is to do next.
pub enum Request {
    New(Source),
    /// The source it has, from its start.
    Again,
}

/// What is known of a source once it is open.
#[derive(Clone, Copy, Default)]
pub struct Medium {
    pub has_video: bool,
    pub has_audio: bool,
    pub width: u32,
    pub height: u32,
    /// The shape of a pixel: its width and its height.
    pub pixel: (u32, u32),
    /// `None` when the source does not say.
    pub duration: Option<i64>,
}

#[derive(Clone, Copy)]
pub struct Occurrence(pub u32, pub usize, pub u32);

/// The clock's line goes on over the passes of a loop: the medium's time 0 of
/// this pass is at `base`, and that of the next one, once its pictures are being
/// decoded, at `next`.
pub struct State {
    pub quit: bool,
    pub request: Option<Request>,
    /// Where to go, in the medium.
    pub seek: Option<i64>,
    /// Counts sources and seeks: what the player read before one is not for
    /// after it.
    pub epoch: u32,
    pub network: u32,
    pub ready: u32,
    pub error: (u32, u32),
    pub address: Units,
    pub medium: Medium,
    pub clock: Clock,
    pub base: i64,
    pub next: Option<i64>,
    pub paused: bool,
    pub ended: bool,
    pub seeking: bool,
    /// The clock waits for data.
    pub stalled: bool,
    pub looping: bool,
    pub autoplay: bool,
    pub muted: bool,
    pub volume: f64,
    pub balance: f64,
    pub default_rate: f64,
    pub preload: i32,
    pub marker: Option<f64>,
    pub time_updates: bool,
    pub pictures: Queue<Picture>,
    pub shown: Option<Picture>,
    /// The next picture is the first one of a source or of a place that was
    /// sought: it is shown at once.
    pub fresh: bool,
    /// The program asks for the time of pictures.
    pub ticked: bool,
    pub rendered: u32,
    pub dropped: u32,
    events: Queue<Occurrence>,
}

impl State {
    fn new() -> State {
        State {
            quit: false,
            request: None,
            seek: None,
            epoch: 0,
            network: network::EMPTY,
            ready: ready::NOTHING,
            error: (rules::error::NONE, 0),
            address: Vec::new_in(ProcessHeap::new()),
            medium: Medium::default(),
            clock: Clock::default(),
            base: 0,
            next: None,
            paused: true,
            ended: false,
            seeking: false,
            stalled: false,
            looping: false,
            autoplay: false,
            muted: false,
            volume: 1.0,
            balance: 0.0,
            default_rate: 1.0,
            preload: 0,
            marker: None,
            time_updates: true,
            pictures: Queue::new(),
            shown: None,
            fresh: true,
            ticked: false,
            rendered: 0,
            dropped: 0,
            events: Queue::new(),
        }
    }

    /// Tell the program, in its turn. [`Core::tell`] wakes the thread that does.
    pub fn say(&mut self, event: u32) {
        self.say_with(event, 0, 0);
    }

    pub fn say_with(&mut self, event: u32, first: usize, second: u32) {
        if self.events.push(Occurrence(event, first, second)).is_err() {
            guest_common::log::log(&[b"mfmediaengine: no memory for an event; the program does not hear of it"]);
        }
    }

    /// The time in the medium.
    pub fn time(&self, now: u64) -> i64 {
        let at = self.clock.position(now);
        at - self.next.filter(|&next| at >= next).unwrap_or(self.base)
    }

    /// Whether the clock should run.
    pub fn plays(&self) -> bool {
        self.ready == ready::ENOUGH_DATA && !self.paused && !self.ended && !self.seeking && !self.stalled
    }

    /// Let the clock run if it should, and only then.
    pub fn run_clock(&mut self, now: u64) {
        self.clock.run(self.plays(), now);
    }

    /// Go to `at` in the medium, which the player does. What is left of the
    /// old place is the caller's to drop, without the lock.
    #[must_use = "pictures are dropped without the lock"]
    pub fn go_to(&mut self, at: i64, now: u64) -> Queue<Picture> {
        self.epoch += 1;
        (self.base, self.next) = (0, None);
        (self.ended, self.stalled, self.fresh) = (false, false, true);
        self.clock.run(false, now);
        self.clock.set(at, now);
        self.seek = Some(at);
        core::mem::replace(&mut self.pictures, Queue::new())
    }

    /// [`go_to`](Self::go_to) of a medium that is there, which the program hears
    /// of.
    #[must_use = "pictures are dropped without the lock"]
    pub fn start_seek(&mut self, at: i64, now: u64) -> Queue<Picture> {
        self.seeking = true;
        self.say(event::SEEKING);
        self.go_to(at, now)
    }

    /// Show the picture that is due, and count those that were not shown. Was
    /// there a new one? What it replaces is put into `old`.
    pub fn advance(&mut self, now: u64, old: &mut [Option<Picture>; player::PICTURES]) -> bool {
        let at = self.clock.position(now);
        let mut due = self.pictures.as_slice().iter().take_while(|p| p.at <= at).count();
        if due == 0 && self.fresh {
            due = self.pictures.as_slice().len().min(1);
        }
        for (i, place) in old.iter_mut().enumerate().take(due) {
            let picture = self.pictures.pop_first();
            *place = core::mem::replace(&mut self.shown, picture);
            self.dropped += u32::from(i > 0);
        }
        if due > 0 {
            self.fresh = false;
            self.rendered += 1;
        }
        due > 0
    }
}

/// An engine without its COM face: what its threads hold.
pub struct Core {
    pub state: RwLock<State>,
    /// The player has something to do.
    pub work: Event,
    /// There are events for the program.
    news: Event,
    player_done: Event,
    teller_done: Event,
    teller: AtomicU32,
    /// The program's, until the teller takes it.
    callback: RwLock<Option<Com<IMFMediaEngineNotify>>>,
    pub audio_only: bool,
    pub role: AtomicU32,
}

class! { Core in ProcessHeap { IUnknown } }

impl Core {
    /// Lock the state, tell the program what `f` says, and wake the player.
    pub fn change<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let (r, news) = {
            let mut state = self.state.write();
            let r = f(&mut state);
            (r, !state.events.as_slice().is_empty())
        };
        if news {
            self.news.set();
        }
        r
    }

    /// End both threads. Is it the first time?
    pub fn quit(&self) -> bool {
        let first = self.change(|s| {
            s.events.clear();
            !core::mem::replace(&mut s.quit, true)
        });
        self.work.set();
        self.news.set();
        first
    }

    /// Wait for the threads, so that the program's objects are let go of when
    /// `Shutdown` returns. Not for ever: the program may hold a lock that its
    /// callback or its stream waits for.
    pub fn join(&self) {
        const PLAYER_MS: u32 = 2000;
        const TELLER_MS: u32 = 500;
        if k::GetCurrentThreadId() == self.teller.load(Ordering::Acquire) {
            return;
        }
        if !(self.player_done.wait(PLAYER_MS) && self.teller_done.wait(TELLER_MS)) {
            note(Note::NoStop, &[b"mfmediaengine: Shutdown did not wait any longer for a source's read or an event's callback (D1660)"]);
        }
    }
}

/// The state and its two threads.
pub fn start(
    callback: Com<IMFMediaEngineNotify>,
    audio_only: bool,
    muted: bool,
    role: u32,
) -> Result<Shared<Core>, u32> {
    let mut state = State::new();
    state.muted = muted;
    let core = create(Core {
        state: RwLock::new(state),
        work: Event::new(false)?,
        news: Event::new(false)?,
        player_done: Event::new(true)?,
        teller_done: Event::new(true)?,
        teller: AtomicU32::new(0),
        callback: RwLock::new(Some(callback)),
        audio_only,
        role: AtomicU32::new(role),
    })?;
    base::pin(fn_addr!(play));
    let started = thread(&core, fn_addr!(play))
        .and_then(|_| thread(&core, fn_addr!(tell)).map(|id| core.teller.store(id, Ordering::Release)));
    started.inspect_err(|_| {
        core.quit();
        let callback = core.callback.write().take();
        drop(callback);
    })?;
    Ok(core)
}

/// A thread at `code` that holds `core`.
fn thread(core: &Shared<Core>, code: u64) -> Result<u32, u32> {
    let held = core.as_com::<IUnknown>().into_raw();
    let mut id = 0;
    let thread = k::CreateThread(GuestPtr::null(), 0, code, held, 0, GuestPtr::of(&mut id));
    if thread.is_null() {
        held.release();
        return Err(hr::E_OUTOFMEMORY);
    }
    k::CloseHandle(thread);
    Ok(id)
}

/// The core that a thread was given.
fn taken(held: GuestPtr<IUnknown>) -> Shared<Core> {
    let core = Shared::<Core>::called(held);
    held.release();
    core
}

extern "system" fn play(held: GuestPtr<IUnknown>) -> u32 {
    let core = taken(held);
    base::join_com();
    player::run(&core);
    core.player_done.set();
    0
}

/// Tell the program of the events, one after the other.
extern "system" fn tell(held: GuestPtr<IUnknown>) -> u32 {
    let core = taken(held);
    base::join_com();
    let callback = core.callback.write().take();
    loop {
        let (event, quit) = {
            let mut state = core.state.write();
            (state.events.pop_first(), state.quit)
        };
        match (event, &callback) {
            (Some(Occurrence(event, first, second)), Some(callback)) if !quit => {
                callback.ptr().event_notify(event, first, second);
            }
            _ if quit => break,
            _ => {
                core.news.wait(u32::MAX);
            }
        }
    }
    drop(callback);
    core.teller_done.set();
    0
}

impl State {
    /// A source replaces the one before, as HTML5's media element does it: the
    /// order of the events there is inferred to be the engine's.
    #[must_use = "what the program gave is dropped without the lock"]
    pub fn load(&mut self, request: Request, now: u64) -> (Option<Request>, Queue<Picture>, Option<Picture>) {
        let pictures = self.go_to(0, now);
        self.seek = None;
        if self.network != network::EMPTY {
            if self.network != network::NO_SOURCE {
                self.say(event::ABORT);
            }
            self.say(event::EMPTIED);
            self.paused = true;
        }
        self.network = network::LOADING;
        self.ready = ready::NOTHING;
        self.error = (rules::error::NONE, 0);
        self.medium = Medium::default();
        self.seeking = false;
        self.ticked = false;
        (self.rendered, self.dropped) = (0, 0);
        self.clock.set_rate(self.default_rate, now);
        self.say(event::LOAD_START);
        // A source that was not begun yet stays the one to load.
        let request = match (request, self.request.take()) {
            (Request::Again, Some(waiting)) => (waiting, None),
            (new, old) => (new, old),
        };
        self.request = Some(request.0);
        (request.1, pictures, self.shown.take())
    }

    /// The source cannot be played on.
    pub fn fail(&mut self, code: u32, why: u32, now: u64) {
        self.error = (code, why);
        self.network = if code == rules::error::SRC_NOT_SUPPORTED { network::NO_SOURCE } else { network::IDLE };
        self.ready = ready::NOTHING;
        self.seeking = false;
        self.run_clock(now);
        self.say_with(event::ERROR, code as usize, why);
    }
}
