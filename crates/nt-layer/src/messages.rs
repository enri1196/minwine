//! Window message queues: one per Windows thread (D235), with posted
//! messages and the quit code (D240), and since M9 Task 23 sent-message
//! envelopes, callback completions, window and thread timers, generated
//! WM_PAINT, the `QS_*` status bits and the wake condition of the thread's
//! current wait. Pure state: no guest memory, no clock (the caller passes
//! `now`, milliseconds), no window procedure. Windows' order and rules are
//! native run r1 of `m9_msg_probe` (`docs/m9-evidence/task23-msg-probe-r1-windows`).
use crate::sync::ReadySource;
use nt_types::abi::{Msg, Plain, Point};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// `QS_*`: queue status bits (`GetQueueStatus`, `MsgWaitForMultipleObjects`).
pub mod qs {
    pub const KEY: u32 = 0x1;
    pub const MOUSEMOVE: u32 = 0x2;
    pub const MOUSEBUTTON: u32 = 0x4;
    pub const POSTMESSAGE: u32 = 0x8;
    pub const TIMER: u32 = 0x10;
    pub const PAINT: u32 = 0x20;
    pub const SENDMESSAGE: u32 = 0x40;
    pub const HOTKEY: u32 = 0x80;
    pub const ALLPOSTMESSAGE: u32 = 0x100;
    pub const RAWINPUT: u32 = 0x400;
    pub const TOUCH: u32 = 0x800;
    pub const POINTER: u32 = 0x1000;
    /// The bits `GetQueueStatus` accepts; others are `ERROR_INVALID_FLAGS`.
    pub const VALID: u32 = 0x1DFF;
    /// Every kind of input: what `GetMessage` waits for.
    pub const ALLINPUT: u32 = 0x1CFF;
}

/// `InSendMessageEx` flags.
pub mod ismex {
    pub const SEND: u32 = 1;
    pub const NOTIFY: u32 = 2;
    pub const CALLBACK: u32 = 4;
    pub const REPLIED: u32 = 8;
}

pub const WM_QUIT: u32 = 0x12;
pub const WM_PAINT: u32 = 0x0F;
pub const WM_TIMER: u32 = 0x113;
/// The key messages: WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP.
pub const WM_KEYDOWN: u32 = 0x100;
pub const WM_KEYUP: u32 = 0x101;
pub const WM_SYSKEYDOWN: u32 = 0x104;
pub const WM_SYSKEYUP: u32 = 0x105;

/// Is `m` a key message (WM_KEYDOWN to WM_SYSKEYUP's range, D406)?
pub fn is_key(m: u32) -> bool {
    matches!(m, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP)
}
/// `ERROR_NOT_ENOUGH_QUOTA`: a queue holds at most [`MAX_POSTED`] messages.
pub const QUOTA: u32 = 1816;
pub const MAX_POSTED: usize = 10_000;
/// `USER_TIMER_MINIMUM` and `USER_TIMER_MAXIMUM`, milliseconds.
pub const TIMER_MIN: u32 = 0xA;
pub const TIMER_MAX: u32 = 0x7FFF_FFFF;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub hwnd: u64,
    pub message: u32,
    pub wparam: u64,
    pub lparam: u64,
    pub time: u32,
    pub x: i32,
    pub y: i32,
    /// GetMessageExtraInfo's value (M9 Task 28, D429).
    pub extra: u64,
    /// A pointer record not yet completed (D430): `x` and `y` then wait
    /// for the hit test.
    pub pointer: Option<crate::mouse::Pointer>,
    /// An injected key's (D1208): what its message does not carry.
    pub injected: Option<InjectedKey>,
    /// Key or mouse input that a program made (SendInput; D1314).
    pub synthetic: bool,
}

/// How long a thread may not look for messages before its windows hang, in
/// milliseconds (Learn, IsHungAppWindow).
const HUNG_AFTER: u64 = 5000;

/// What an injected key message leaves out (D1208).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InjectedKey {
    /// The virtual key, the left or right one for Shift, Ctrl and Alt.
    pub vk: u8,
    /// The UTF-16 unit of a KEYEVENTF_UNICODE key (VK_PACKET), for
    /// TranslateMessage.
    pub unit: u16,
}

impl Message {
    /// The program's `MSG`: the hole at 12 and `lPrivate` zero.
    pub fn bytes(&self) -> [u8; Msg::SIZE] {
        let mut b = [0; Msg::SIZE];
        Msg {
            hwnd: self.hwnd,
            message: self.message,
            _pad0: Default::default(),
            w_param: self.wparam,
            l_param: self.lparam,
            time: self.time,
            pt: Point { x: self.x, y: self.y },
            l_private: Default::default(),
        }
        .write_to(&mut b);
        b
    }
    pub fn read(mem: &dyn guest_mem::GuestMemory, p: u64) -> super::windows::Result<Self> {
        let b = super::windows::bytes(mem, p, Msg::SIZE)?;
        let m = Msg::read_from(&b).expect("the structure's bytes");
        Ok(Self {
            hwnd: m.hwnd,
            message: m.message,
            wparam: m.w_param,
            lparam: m.l_param,
            time: m.time,
            x: m.pt.x,
            y: m.pt.y,
            ..Self::default()
        })
    }
}

/// A retrieval filter: `hWnd`, `wMsgFilterMin`, `wMsgFilterMax`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// 0 any, `u64::MAX` (-1) thread messages only, else that window.
    pub hwnd: u64,
    pub min: u32,
    pub max: u32,
}
impl Filter {
    pub fn window(&self, hwnd: u64) -> bool {
        self.hwnd == 0 || (self.hwnd == u64::MAX && hwnd == 0) || self.hwnd == hwnd
    }
    pub fn message(&self, m: u32) -> bool {
        (self.min == 0 && self.max == 0) || (m >= self.min && m <= self.max)
    }
    pub fn takes(&self, hwnd: u64, m: u32) -> bool {
        self.window(hwnd) && self.message(m)
    }
}

/// How a message was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendKind {
    /// `SendMessage`, `SendMessageTimeout`: the sender waits.
    Sync,
    /// `SendNotifyMessage`: nobody waits.
    Notify,
    /// `SendMessageCallback`: the sender's thread gets the result later.
    Callback { proc: u64, data: u64 },
    /// A send from another process (D540), queued by this process's inbox
    /// thread from its proxy queue ([`Queues::send_proxy`]): the receiver
    /// sees a plain send (`ISMEX_SEND`). `data` names its entry in the
    /// queues' table of proxy sends. Its result goes to the ring by the
    /// [`ProxyReply`] as it is produced (early after a `ReplyMessage`), from
    /// the thread that produces it (D548). Once the window procedure has
    /// returned, a send that borrowed a WM_COPYDATA copy gives the proxy
    /// queue a [`PROXY_DONE`] completion whose `data` is the copy, for the
    /// inbox thread to free.
    Proxy { data: u64 },
}

/// Where a proxy send's result goes (D548): the prefix region's
/// [`reply`](crate::family::Family::reply) to ring record `record` with
/// sequence number `seq`.
pub trait ProxyReply: Send + Sync + std::fmt::Debug {
    fn reply(&self, record: u32, seq: u64, result: u64);
    /// The proxy queue has work for the inbox thread, which waits on the
    /// process's doorbell, not on the queue (D600).
    fn wake_inbox(&self) {}
}

impl ProxyReply for crate::family::Family {
    fn reply(&self, record: u32, seq: u64, result: u64) {
        crate::family::Family::reply(self, record, seq, result);
    }
    fn wake_inbox(&self) {
        self.ring_own_inbox();
    }
}

/// A send from another process being answered (D548): its ring record,
/// the WM_COPYDATA copy it borrowed, and the local send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ProxyAnswer {
    record: u32,
    seq: u64,
    copy: Option<u64>,
    local: u64,
}

/// The thread id of a process's proxy queue (D540): the inbox thread's,
/// never a Windows thread id (those are multiples of 4).
pub const PROXY_TID: u32 = 1;
/// A proxy send's completion `proc`: its window procedure returned and its
/// WM_COPYDATA copy, the completion's `data`, can be freed (D540, D548).
pub const PROXY_DONE: u64 = 1;

/// A sent message between threads (an envelope): what the receiver's
/// window procedure gets, and where its result goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub hwnd: u64,
    pub message: u32,
    pub wparam: u64,
    pub lparam: u64,
    /// Sent with an ANSI function: the receiver converts for a Unicode
    /// procedure (and the other way round).
    pub ansi: bool,
    pub kind: SendKind,
    /// The sending thread (0 for a notify send).
    pub sender: u32,
    pub receiver: u32,
    state: State,
    /// The result, once replied (early, by `ReplyMessage`, or when the
    /// window procedure returns).
    reply: Option<u64>,
    /// The sender took the reply or stopped waiting (a timeout).
    sender_done: bool,
    /// An outgoing send's ring record and sequence number (D548), which a
    /// withdrawal names.
    remote: Option<(u32, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// In the receiver's incoming list.
    Queued,
    /// Its window procedure runs on the receiver.
    Received,
    /// The receiver is done with it.
    Done,
}

impl Envelope {
    pub fn new(hwnd: u64, message: u32, wparam: u64, lparam: u64, ansi: bool, kind: SendKind) -> Self {
        Envelope {
            hwnd,
            message,
            wparam,
            lparam,
            ansi,
            kind,
            sender: 0,
            receiver: 0,
            state: State::Queued,
            reply: None,
            sender_done: false,
            remote: None,
        }
    }
}

/// A `SendMessageCallback` result for the sender's thread to call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub proc: u64,
    pub hwnd: u64,
    pub message: u32,
    pub data: u64,
    pub result: u64,
}

/// A window or thread timer (`SetTimer`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timer {
    pub hwnd: u64,
    pub id: u64,
    pub period: u32,
    pub proc: u64,
    due: u64,
    /// Seen by a retrieval that did not remove it: not in `QS_TIMER` until
    /// it is due again.
    reported: bool,
    /// Its expiry is in the new bits already.
    announced: bool,
}

/// What a thread's current wait waits for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wake {
    #[default]
    Nothing,
    /// New input of `mask`; with `available`, any input of `mask`
    /// (`MWMO_INPUTAVAILABLE`).
    Input { mask: u32, available: bool },
    /// A sender's wait: the reply to `id`, and unless `block`, incoming
    /// sent work and callback completions to serve meanwhile.
    Reply { id: u64, block: bool },
}

#[derive(Debug)]
pub struct Queue {
    source: ReadySource,
    posted: VecDeque<Message>,
    /// Hardware input in arrival order (M9 Task 27, D406): key messages,
    /// and since M9 Task 28 pointer records and the mouse messages they
    /// complete to (D429, D430).
    input: VecDeque<Message>,
    quit: Option<u32>,
    /// `QS_POSTMESSAGE` as Windows keeps it: set by a post or a quit,
    /// cleared by a removing retrieval of anything but `WM_QUIT` that leaves
    /// no posted message (run r1, `queue-quit-removed`, `queue-timer-removed`).
    post_bit: bool,
    /// The new bits (`GetQueueStatus`'s low word).
    new_bits: u32,
    incoming: VecDeque<u64>,
    /// Envelopes whose window procedure runs now, innermost last.
    receiving: Vec<u64>,
    callbacks: VecDeque<Completion>,
    timers: Vec<Timer>,
    wake: Wake,
    /// The last message retrieved: `GetMessageTime`, `GetMessagePos`.
    pub last: Message,
    /// `last` came from the input list.
    last_input: bool,
    /// When the thread last looked for messages; `None` until it does, or
    /// until someone asks whether it hangs (D1314).
    seen: Option<u64>,
}

/// What a `GetMessage`/`PeekMessage` step finds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Sent work for the caller to run and finish with [`Queues::received`].
    Sent(u64, Envelope),
    /// A callback result for the caller to call.
    Callback(Completion),
    Message(Message),
    /// A message from the input list (D406): removing it updates the
    /// input state's key state.
    Input(Message),
    /// A pointer record for the caller to complete (D430) with
    /// [`Queues::complete`]; it stays at its place meanwhile.
    Pointer(Message),
    Empty,
}

/// The QS_* bit an input-list entry sets: QS_KEY for keys, QS_MOUSEMOVE
/// for moves, QS_MOUSEBUTTON for buttons and the wheel (r1 `move-status`,
/// `click-status-down`), QS_RAWINPUT for WM_INPUT (D431, r1
/// `raw-status-after-move`).
fn input_bit(m: &Message) -> u32 {
    if m.message == crate::rawinput::WM_INPUT && m.pointer.is_none() {
        return qs::RAWINPUT;
    }
    if let Some(p) = &m.pointer {
        return if p.kind == crate::mouse::Kind::Move { qs::MOUSEMOVE } else { qs::MOUSEBUTTON };
    }
    if is_key(m.message) {
        qs::KEY
    } else if crate::mouse::is_move(m.message) {
        qs::MOUSEMOVE
    } else if crate::mouse::is_mouse(m.message) {
        qs::MOUSEBUTTON
    } else {
        0
    }
}

/// Can filter `f` take a mouse message at all? (Windows completes pointer
/// input only for a retrieval that could take it.)
fn takes_mouse(f: &Filter) -> bool {
    (f.min == 0 && f.max == 0) || (f.min <= 0x20E && f.max >= 0x200) || (f.min <= 0xAD && f.max >= 0xA0)
}

/// The paint state the queue cannot see: the calling thread's windows that
/// are visible and need painting, in creation order.
pub trait PaintSource {
    fn needs_paint(&self, tid: u32) -> Vec<u64>;
}

impl PaintSource for () {
    fn needs_paint(&self, _: u32) -> Vec<u64> {
        Vec::new()
    }
}

#[derive(Debug, Default)]
pub struct Queues {
    threads: BTreeMap<u32, Queue>,
    sends: HashMap<u64, Envelope>,
    next_send: u64,
    next_timer: u64,
    /// Raw input's records, which WM_INPUT carries (M9 Task 28, D431).
    pub raw: crate::rawinput::Records,
    /// Sends from other processes being answered, by their `data` (D548).
    proxies: HashMap<u64, ProxyAnswer>,
    next_proxy: u64,
    /// Where their results go: the prefix region, once the inbox starts.
    replier: Option<std::sync::Arc<dyn ProxyReply>>,
}

impl Queue {
    /// The first pointer record not yet completed (D430).
    pub fn first_pointer(&self) -> Option<Message> {
        self.input.iter().find(|m| m.pointer.is_some()).cloned()
    }

    fn new(source: ReadySource) -> Self {
        Queue {
            source,
            posted: VecDeque::new(),
            input: VecDeque::new(),
            quit: None,
            post_bit: false,
            new_bits: 0,
            incoming: VecDeque::new(),
            receiving: Vec::new(),
            callbacks: VecDeque::new(),
            timers: Vec::new(),
            wake: Wake::Nothing,
            last: Message::default(),
            last_input: false,
            seen: None,
        }
    }

    /// Timers due by `now` enter the new bits once per expiry.
    fn announce(&mut self, now: u64) {
        for t in &mut self.timers {
            if t.due <= now && !t.announced {
                t.announced = true;
                self.new_bits |= qs::TIMER;
            }
        }
    }

    /// The bits present now (`GetQueueStatus`'s high word).
    fn current(&self, now: u64, paint: bool) -> u32 {
        let mut b = 0;
        if self.post_bit {
            b |= qs::POSTMESSAGE;
        }
        if !self.posted.is_empty() || self.quit.is_some() {
            b |= qs::ALLPOSTMESSAGE;
        }
        if !self.incoming.is_empty() || !self.callbacks.is_empty() {
            b |= qs::SENDMESSAGE;
        }
        if self.timers.iter().any(|t| t.due <= now && !t.reported) {
            b |= qs::TIMER;
        }
        if paint {
            b |= qs::PAINT;
        }
        for m in &self.input {
            b |= input_bit(m);
        }
        b
    }

    /// Is the thread's wait satisfied? (Its paint is not looked up: new
    /// paint enters the new bits when a window becomes invalid.)
    fn satisfied(&self, sends: &HashMap<u64, Envelope>, now: u64, paint: bool) -> bool {
        match self.wake {
            Wake::Nothing => false,
            Wake::Input { mask, available } => {
                self.new_bits & mask != 0 || (available && self.current(now, paint) & mask != 0)
            }
            Wake::Reply { id, block } => {
                sends.get(&id).is_none_or(|e| e.reply.is_some())
                    || (!block && (!self.incoming.is_empty() || !self.callbacks.is_empty()))
            }
        }
    }

    /// The next timer expiry after `now`, for a wait's timeout.
    fn next_due(&self, now: u64) -> Option<u64> {
        self.timers.iter().filter(|t| t.due > now).map(|t| t.due).min()
    }
}

impl Queues {
    /// Does thread `tid` have a queue?
    pub fn has(&self, tid: u32) -> bool {
        self.threads.contains_key(&tid)
    }

    /// Give thread `tid` its queue, waking through `source`.
    pub fn create(&mut self, tid: u32, source: ReadySource) {
        self.threads.entry(tid).or_insert_with(|| Queue::new(source));
    }

    pub fn source(&self, tid: u32) -> Option<&ReadySource> {
        self.threads.get(&tid).map(|q| &q.source)
    }

    pub fn queue(&self, tid: u32) -> Option<&Queue> {
        self.threads.get(&tid)
    }

    /// Has thread `tid` not looked for messages for [`HUNG_AFTER`], nor waits
    /// for one now (IsHungAppWindow, D1314)? One that never looked is still
    /// starting: its time runs from the first question.
    pub fn hung(&mut self, tid: u32, now: u64) -> bool {
        let Some(q) = self.q(tid) else { return false };
        let seen = *q.seen.get_or_insert(now);
        !matches!(q.wake, Wake::Input { .. }) && now.saturating_sub(seen) >= HUNG_AFTER
    }

    /// Where the message thread `tid` works on came from, as
    /// INPUT_MESSAGE_DEVICE_TYPE and INPUT_MESSAGE_ORIGIN_ID (D1314): the
    /// keyboard (1) or the mouse (2), from hardware (1) or a program (2);
    /// (0, 0) for any other message, and while a sent one is answered (Learn).
    pub fn input_source(&self, tid: u32) -> (u32, u32) {
        let Some(q) = self.queue(tid).filter(|q| q.last_input && q.receiving.is_empty()) else { return (0, 0) };
        let device = match input_bit(&q.last) {
            qs::KEY => 1,
            qs::MOUSEMOVE | qs::MOUSEBUTTON => 2,
            _ => return (0, 0),
        };
        (device, if q.last.synthetic { 2 } else { 1 })
    }

    /// The window whose procedure thread `tid`'s innermost SendMessage waits
    /// for, or 0 (GetSendMessageReceiver, D1314).
    pub fn send_receiver(&self, tid: u32) -> u64 {
        let waits = |e: &Envelope| e.sender == tid && e.kind == SendKind::Sync && e.reply.is_none() && !e.sender_done;
        self.sends.iter().filter(|(_, e)| waits(e)).max_by_key(|(id, _)| **id).map_or(0, |(_, e)| e.hwnd)
    }

    /// SetMessageExtraInfo: the value GetMessageExtraInfo answers until the
    /// next message is retrieved; the one before (D1314).
    pub fn set_extra(&mut self, tid: u32, value: u64) -> u64 {
        self.q(tid).map_or(0, |q| std::mem::replace(&mut q.last.extra, value))
    }

    fn q(&mut self, tid: u32) -> Option<&mut Queue> {
        self.threads.get_mut(&tid)
    }

    /// Wake thread `tid` if what it waits for is there.
    fn kick(&mut self, tid: u32, now: u64, paint: bool) {
        if let Some(q) = self.threads.get(&tid)
            && q.satisfied(&self.sends, now, paint)
        {
            q.source.notify();
        }
    }

    /// `PostMessage`/`PostThreadMessage` to thread `tid`.
    pub fn post(&mut self, tid: u32, m: Message, now: u64) -> Result<(), u32> {
        let q = self.q(tid).ok_or(1444u32)?;
        if q.posted.len() >= MAX_POSTED {
            return Err(QUOTA);
        }
        q.posted.push_back(m);
        q.post_bit = true;
        q.new_bits |= qs::POSTMESSAGE | qs::ALLPOSTMESSAGE;
        self.kick(tid, now, false);
        Ok(())
    }

    /// Hardware input `m` for thread `tid` (D406). A key-down repeating the
    /// newest input message, a key-down of the same key and window not yet
    /// removed, adds to that message's repeat count instead (run r1
    /// `si-repeat-b`: three downs, one WM_KEYDOWN 0x00300003).
    pub fn input(&mut self, tid: u32, m: Message, now: u64) -> Result<(), u32> {
        let q = self.q(tid).ok_or(1444u32)?;
        // Two units of KEYEVENTF_UNICODE are never one message (r1
        // `si-unicode-surrogates`).
        let repeat = m.lparam & (1 << 30) != 0
            && matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            && m.wparam != u64::from(keyboard::layout::VK_PACKET);
        if let Some(last) = q.input.back_mut()
            && repeat
            && last.message == m.message
            && last.hwnd == m.hwnd
            && last.wparam == m.wparam
        {
            let count = (last.lparam & 0xFFFF) + (m.lparam & 0xFFFF);
            last.lparam = (last.lparam & !0xFFFF) | count.min(0xFFFF);
        } else {
            if q.input.len() >= MAX_POSTED {
                return Err(QUOTA);
            }
            q.input.push_back(m);
        }
        q.new_bits |= qs::KEY;
        self.kick(tid, now, false);
        Ok(())
    }

    /// A pointer record `m` for thread `tid` (D429). A move replaces the
    /// newest move not yet completed when nothing came after it (r1
    /// `move-coalesced-count 1`); a wheel turn adds to the newest turn of
    /// the same window and axis likewise (r1 `t-wheel-fractions-a`,
    /// `wheel-three-count 1`).
    ///
    /// WM_INPUT messages after that record do not stop the merge (D431): the
    /// merged record then moves behind them, so a raw record still comes
    /// before the legacy message of its event.
    pub fn pointer(&mut self, tid: u32, m: Message, now: u64) -> Result<(), u32> {
        use crate::mouse::Kind;
        let q = self.q(tid).ok_or(1444u32)?;
        let Some(p) = m.pointer else { return Err(87) };
        let newest = q.input.iter().rposition(|x| x.message != crate::rawinput::WM_INPUT || x.pointer.is_some());
        let merged = match newest.and_then(|i| q.input.get_mut(i)) {
            Some(last) => match (&mut last.pointer, p.kind) {
                (Some(lp), Kind::Move) if lp.kind == Kind::Move && lp.root == p.root && lp.captured == p.captured => {
                    *last = m.clone();
                    true
                }
                (Some(lp), Kind::Wheel(h, d)) if lp.root == p.root && lp.captured == p.captured => match lp.kind {
                    Kind::Wheel(lh, ld) if lh == h => {
                        lp.kind = Kind::Wheel(h, (ld + d).clamp(i32::from(i16::MIN), i32::from(i16::MAX)));
                        lp.x = p.x;
                        lp.y = p.y;
                        last.time = m.time;
                        true
                    }
                    _ => false,
                },
                _ => false,
            },
            None => false,
        };
        if merged {
            if let Some(i) = newest
                && i + 1 < q.input.len()
                && let Some(x) = q.input.remove(i)
            {
                q.input.push_back(x);
            }
        } else {
            if q.input.len() >= MAX_POSTED {
                return Err(QUOTA);
            }
            q.input.push_back(m.clone());
        }
        q.new_bits |= input_bit(&m);
        self.kick(tid, now, false);
        Ok(())
    }

    /// A pointer record `m` for thread `tid` ahead of all its other input,
    /// never merged into another: the press that ended a menu, given back
    /// (D446).
    pub fn pointer_front(&mut self, tid: u32, m: Message, now: u64) -> Result<(), u32> {
        let q = self.q(tid).ok_or(1444u32)?;
        if m.pointer.is_none() {
            return Err(87);
        }
        if q.input.len() >= MAX_POSTED {
            return Err(QUOTA);
        }
        q.new_bits |= input_bit(&m);
        q.input.push_front(m);
        self.kick(tid, now, false);
        Ok(())
    }

    /// Thread `tid` completed its first pointer record (D430): `done` takes
    /// its place, or it goes (`None`: dropped, eaten, nowhere). `to` is the
    /// thread the finished message belongs to when it is another's (a
    /// child of another thread): it is queued there. False when there was
    /// no record.
    pub fn complete(&mut self, tid: u32, done: Option<(u32, Message)>, now: u64) -> bool {
        let Some(q) = self.q(tid) else { return false };
        let Some(i) = q.input.iter().position(|m| m.pointer.is_some()) else { return false };
        match done {
            Some((to, m)) if to == tid => {
                let bit = input_bit(&m);
                q.input[i] = m;
                q.new_bits |= bit;
            }
            Some((to, m)) => {
                q.input.remove(i);
                if let Some(o) = self.q(to) {
                    o.new_bits |= input_bit(&m);
                    o.input.push_back(m);
                    self.kick(to, now, false);
                }
            }
            None => {
                q.input.remove(i);
            }
        }
        true
    }

    /// A WM_INPUT carrying `record` for thread `tid` (D431): `m` gives its
    /// window, wParam, time and point; its lParam becomes the record's
    /// handle, which is answered. Raw input is never coalesced.
    pub fn raw_input(
        &mut self,
        tid: u32,
        mut m: Message,
        record: crate::rawinput::Record,
        now: u64,
    ) -> Result<u64, u32> {
        let q = self.threads.get_mut(&tid).ok_or(1444u32)?;
        if q.input.len() >= MAX_POSTED {
            return Err(QUOTA);
        }
        let h = self.raw.add(tid, record).ok_or(QUOTA)?;
        m.message = crate::rawinput::WM_INPUT;
        m.lparam = h;
        m.pointer = None;
        q.input.push_back(m);
        q.new_bits |= qs::RAWINPUT;
        self.kick(tid, now, false);
        Ok(h)
    }

    /// The records of thread `tid` whose WM_INPUT is still queued, oldest
    /// first, with their handles.
    pub fn raw_queued(&self, tid: u32) -> Vec<(u64, crate::rawinput::Record)> {
        let Some(q) = self.threads.get(&tid) else { return Vec::new() };
        q.input
            .iter()
            .filter(|m| m.message == crate::rawinput::WM_INPUT && m.pointer.is_none())
            .filter_map(|m| self.raw.queued(tid, m.lparam).map(|r| (m.lparam, r)))
            .collect()
    }

    /// GetRawInputBuffer took the record of handle `h`: its WM_INPUT
    /// goes from thread `tid`'s queue, and QS_RAWINPUT stays new until
    /// the next retrieval (r1 `rib-status-after 0x400`).
    pub fn raw_taken(&mut self, tid: u32, h: u64) {
        let Some(q) = self.threads.get_mut(&tid) else { return };
        if let Some(i) =
            q.input.iter().position(|m| m.message == crate::rawinput::WM_INPUT && m.pointer.is_none() && m.lparam == h)
        {
            q.input.remove(i);
        }
        q.new_bits |= qs::RAWINPUT;
        self.raw.end(h);
    }

    /// Remove the first message of thread `tid`'s input list equal to `m`
    /// (window, message and parameters): a WH_KEYBOARD or WH_MOUSE hook
    /// blocked it while PeekMessage left it in the queue (D442). False when
    /// there is none.
    pub fn remove_input(&mut self, tid: u32, m: &Message) -> bool {
        let Some(q) = self.q(tid) else { return false };
        let Some(i) = q.input.iter().position(|x| {
            x.pointer.is_none()
                && x.hwnd == m.hwnd
                && x.message == m.message
                && x.wparam == m.wparam
                && x.lparam == m.lparam
        }) else {
            return false;
        };
        q.input.remove(i);
        true
    }

    /// Thread `tid`'s pointer records and mouse messages go (its window
    /// went, or the input is cancelled); `keep` says which to keep.
    pub fn drop_pointer(&mut self, tid: u32, keep: impl Fn(&Message) -> bool) {
        if let Some(q) = self.q(tid) {
            q.input.retain(|m| !(m.pointer.is_some() || crate::mouse::is_mouse(m.message)) || keep(m));
        }
    }

    /// The new bits of thread `tid`, left as they are (GetInputState, D406).
    pub fn new_bits(&mut self, tid: u32, now: u64) -> u32 {
        let Some(q) = self.q(tid) else { return 0 };
        q.announce(now);
        q.new_bits
    }

    /// `PostQuitMessage`: the quit flag and its code (D240).
    pub fn quit(&mut self, tid: u32, code: u32, now: u64) {
        if let Some(q) = self.q(tid) {
            q.quit = Some(code);
            q.post_bit = true;
            q.new_bits |= qs::POSTMESSAGE | qs::ALLPOSTMESSAGE;
            self.kick(tid, now, false);
        }
    }

    /// A window of thread `tid` became visible and invalid.
    pub fn invalidated(&mut self, tid: u32, now: u64) {
        if let Some(q) = self.q(tid) {
            q.new_bits |= qs::PAINT;
            self.kick(tid, now, true);
        }
    }

    /// `GetQueueStatus(flags)`: (present, new) in `flags`; the new bits of
    /// `flags` are cleared (run r1: a later call reports them no more).
    pub fn status(&mut self, tid: u32, flags: u32, now: u64, paint: bool) -> u32 {
        let Some(q) = self.q(tid) else { return 0 };
        q.announce(now);
        let cur = q.current(now, paint) & flags;
        let new = q.new_bits & flags;
        q.new_bits &= !flags;
        (cur << 16) | new
    }

    /// Present bits (for `GetInputState` and `MWMO_INPUTAVAILABLE`).
    pub fn current(&mut self, tid: u32, now: u64, paint: bool) -> u32 {
        let Some(q) = self.q(tid) else { return 0 };
        q.announce(now);
        q.current(now, paint)
    }

    /// Set what thread `tid` waits for and say whether it is there
    /// already. When it is not, the queue's source is consumed under the
    /// same lock, so a producer that makes it true later wakes the wait.
    pub fn arm(&mut self, tid: u32, wake: Wake, now: u64, paint: bool) -> bool {
        let Some(q) = self.threads.get_mut(&tid) else { return false };
        q.announce(now);
        q.wake = wake;
        if q.satisfied(&self.sends, now, paint) {
            return true;
        }
        let seq = q.source.observe().seq;
        q.source.consume(seq);
        false
    }

    /// The wait ended.
    pub fn disarm(&mut self, tid: u32) {
        if let Some(q) = self.q(tid) {
            q.wake = Wake::Nothing;
        }
    }

    /// Milliseconds after `now` until thread `tid`'s next timer is due.
    pub fn next_timer(&self, tid: u32, now: u64) -> Option<u64> {
        self.threads.get(&tid)?.next_due(now).map(|d| d - now)
    }

    /// One step of `GetMessage`/`PeekMessage` for thread `tid`: sent work
    /// and callback results first (whatever the filter), then a posted
    /// message the filter takes, then `WM_QUIT` once no posted message is
    /// left (D240), then input (D406), then `WM_PAINT`, then `WM_TIMER`
    /// (run r1: `cross-order`, `paint-order`, `paint-quit-order`,
    /// `timer-order-posted`; Task 27's `si-order`, `si-order-quit-first`).
    /// `types` is the `PM_QS_*` selection as `QS_*` bits; `windows` says
    /// which windows exist, for sent work to a destroyed one (replied 0).
    #[allow(clippy::too_many_arguments)]
    pub fn next(
        &mut self,
        tid: u32,
        f: Filter,
        remove: bool,
        types: u32,
        now: u64,
        paint: &dyn PaintSource,
        live: &dyn Fn(u64) -> bool,
    ) -> Next {
        let Some(q) = self.threads.get_mut(&tid) else { return Next::Empty };
        q.announce(now);
        q.seen = Some(now);
        // A retrieval marks the queue seen: only QS_ALLPOSTMESSAGE stays new
        // while a posted message is left (run r1, msgwait-filtered-peek-*).
        q.new_bits &= qs::ALLPOSTMESSAGE;
        if q.posted.is_empty() && q.quit.is_none() {
            q.new_bits = 0;
        }
        if types & qs::SENDMESSAGE != 0 {
            if let Some(c) = q.callbacks.pop_front() {
                return Next::Callback(c);
            }
            while let Some(id) = self.threads.get_mut(&tid).and_then(|q| q.incoming.pop_front()) {
                let Some(e) = self.sends.get_mut(&id) else { continue };
                e.state = State::Received;
                // A thread-addressed send (window 0, a hook call, D442) has
                // no window to lose.
                if e.hwnd != 0 && !live(e.hwnd) {
                    // Destroyed while the send waited: the sender gets TRUE
                    // and 0 (run r1, cross-destroyed).
                    self.finish(id, 0, now);
                    continue;
                }
                let e = e.clone();
                self.threads.get_mut(&tid).expect("own queue").receiving.push(id);
                return Next::Sent(id, e);
            }
        }
        let q = self.threads.get_mut(&tid).expect("own queue");
        if types & qs::POSTMESSAGE != 0 {
            if let Some(i) = q.posted.iter().position(|m| f.takes(m.hwnd, m.message)) {
                let m = if remove { q.posted.remove(i).expect("found") } else { q.posted[i].clone() };
                if remove && q.posted.is_empty() {
                    q.post_bit = false;
                }
                q.last = m.clone();
                q.last_input = false;
                if remove {
                    self.raw.retrieved(tid, None);
                }
                return Next::Message(m);
            }
            if q.posted.is_empty()
                && let Some(code) = q.quit
            {
                if remove {
                    q.quit = None;
                    self.raw.retrieved(tid, None);
                }
                let m = Message { message: WM_QUIT, wparam: u64::from(code), time: now as u32, ..Message::default() };
                q.last = m.clone();
                q.last_input = false;
                return Next::Message(m);
            }
        }
        // Input in arrival order (D406): a key or mouse message the filter
        // takes, or a pointer record to complete first (D430) when the
        // retrieval could take a mouse message.
        let pick = q.input.iter().position(|m| {
            if m.pointer.is_some() {
                return types & (qs::MOUSEMOVE | qs::MOUSEBUTTON) != 0 && takes_mouse(&f);
            }
            types & input_bit(m) != 0 && f.takes(m.hwnd, m.message)
        });
        if let Some(i) = pick {
            if q.input[i].pointer.is_some() {
                return Next::Pointer(q.input[i].clone());
            }
            let m = if remove { q.input.remove(i).expect("found") } else { q.input[i].clone() };
            if remove && q.posted.is_empty() {
                q.post_bit = false;
            }
            q.last = m.clone();
            q.last_input = true;
            // Any retrieval ends the readable raw record; a removed
            // WM_INPUT's record reads from now on (D431, r1 `life-*`).
            if remove {
                let raw = (m.message == crate::rawinput::WM_INPUT).then_some(m.lparam);
                self.raw.retrieved(tid, raw);
            }
            return Next::Input(m);
        }
        if types & qs::PAINT != 0 && f.message(WM_PAINT) {
            let hwnd = paint.needs_paint(tid).into_iter().find(|&h| f.window(h) && f.hwnd != u64::MAX);
            if let Some(hwnd) = hwnd {
                if remove && q.posted.is_empty() {
                    q.post_bit = false;
                }
                let m = Message { hwnd, message: WM_PAINT, time: now as u32, ..Message::default() };
                q.last = m.clone();
                q.last_input = false;
                if remove {
                    self.raw.retrieved(tid, None);
                }
                return Next::Message(m);
            }
        }
        if types & qs::TIMER != 0 && f.message(WM_TIMER) {
            // Thread timers are not "thread messages" for a -1 filter (run r1).
            if let Some(t) = q.timers.iter_mut().find(|t| t.due <= now && f.hwnd != u64::MAX && f.window(t.hwnd)) {
                let m = Message {
                    hwnd: t.hwnd,
                    message: WM_TIMER,
                    wparam: t.id,
                    lparam: t.proc,
                    time: now as u32,
                    ..Message::default()
                };
                if remove {
                    t.due = now + u64::from(t.period);
                    t.reported = false;
                    t.announced = false;
                } else {
                    t.reported = true;
                }
                if remove && q.posted.is_empty() {
                    q.post_bit = false;
                }
                q.last = m.clone();
                q.last_input = false;
                if remove {
                    self.raw.retrieved(tid, None);
                }
                return Next::Message(m);
            }
        }
        Next::Empty
    }

    // ------------------------------------------------------------ sends

    /// Queue `e` from thread `from` on thread `to`'s queue: its id.
    pub fn send(&mut self, from: u32, to: u32, mut e: Envelope, now: u64) -> Result<u64, u32> {
        let q = self.threads.get_mut(&to).ok_or(1400u32)?;
        if q.incoming.len() >= MAX_POSTED {
            return Err(QUOTA);
        }
        self.next_send += 1;
        let id = self.next_send;
        e.sender = if e.kind == SendKind::Notify { 0 } else { from };
        e.receiver = to;
        e.state = State::Queued;
        q.incoming.push_back(id);
        q.new_bits |= qs::SENDMESSAGE;
        self.sends.insert(id, e);
        self.kick(to, now, false);
        Ok(id)
    }

    /// A send by thread `from` to another process's window (D540): an
    /// envelope that waits for the reply the inbox thread brings
    /// ([`complete`](Self::complete)) and is never handed to a thread of
    /// this process. Its id, for the sender's wait.
    pub fn outgoing(&mut self, from: u32, mut e: Envelope) -> u64 {
        self.next_send += 1;
        let id = self.next_send;
        e.sender = from;
        e.receiver = PROXY_TID;
        e.state = State::Queued;
        self.sends.insert(id, e);
        id
    }

    /// Outgoing send `id` went out in ring record `record` with sequence
    /// number `seq` (D548).
    pub fn set_remote(&mut self, id: u64, record: u32, seq: u64) {
        if let Some(e) = self.sends.get_mut(&id) {
            e.remote = Some((record, seq));
        }
    }

    /// Outgoing send `id`'s ring record and sequence number (D548).
    pub fn remote(&self, id: u64) -> Option<(u32, u64)> {
        self.sends.get(&id).and_then(|e| e.remote)
    }

    /// Where the results of sends from other processes go (D548).
    pub fn set_replier(&mut self, replier: std::sync::Arc<dyn ProxyReply>) {
        self.replier = Some(replier);
    }

    /// A send from another process to thread `to` (D540, D548), from the
    /// proxy queue: ring record `record` with sequence number `seq` is
    /// answered with its result; `copy` is the WM_COPYDATA copy it borrows.
    /// The local send's id; on an error nothing is kept, and the caller
    /// answers the record and frees the copy.
    #[allow(clippy::too_many_arguments)]
    pub fn send_proxy(
        &mut self,
        to: u32,
        mut e: Envelope,
        record: u32,
        seq: u64,
        copy: Option<u64>,
        now: u64,
    ) -> Result<u64, u32> {
        self.next_proxy += 1;
        let key = self.next_proxy;
        e.kind = SendKind::Proxy { data: key };
        let local = self.send(PROXY_TID, to, e, now)?;
        self.proxies.insert(key, ProxyAnswer { record, seq, copy, local });
        Ok(local)
    }

    /// The sender of the send in ring record `record` (sequence `seq`)
    /// stopped waiting (D541, D548): if its procedure has not started it
    /// never runs, the record is answered 0 and `Some` carries the copy to
    /// free. `None` if it runs or ran: it is answered as usual.
    pub fn withdraw_proxy(&mut self, record: u32, seq: u64) -> Option<Option<u64>> {
        let (&key, a) = self.proxies.iter().find(|(_, a)| a.record == record && a.seq == seq)?;
        let a = *a;
        if !self.withdraw_queued(a.local) {
            return None;
        }
        self.proxies.remove(&key);
        if let Some(r) = &self.replier {
            r.reply(a.record, a.seq, 0);
        }
        Some(a.copy)
    }

    /// The reply from another process to outgoing send `id` (D540): its
    /// sender wakes as for a local reply. Nothing for a send its sender
    /// gave up on.
    pub fn complete_proxy(&mut self, id: u64, result: u64, now: u64) {
        if self.sends.get(&id).is_some_and(|e| e.receiver == PROXY_TID) {
            self.finish(id, result, now);
        }
    }

    /// The reply to send `id`, taken; `None` while it is pending.
    pub fn take_reply(&mut self, id: u64) -> Option<u64> {
        let Some(e) = self.sends.get_mut(&id) else { return Some(0) };
        let r = e.reply?;
        e.sender_done = true;
        if e.state == State::Done {
            self.sends.remove(&id);
        }
        Some(r)
    }

    /// The sender of `id` stops waiting (a timeout, run r1 cross-timeout):
    /// a send not yet received is withdrawn (cross-timeout-later: it never
    /// runs), the result of one being received goes nowhere. `Some(result)`
    /// if the reply came first.
    pub fn abandon(&mut self, id: u64) -> Option<u64> {
        if let Some(r) = self.sends.get(&id).and_then(|e| e.reply) {
            return self.take_reply(id).or(Some(r));
        }
        let e = self.sends.get_mut(&id)?;
        match e.state {
            State::Queued => {
                let to = e.receiver;
                self.sends.remove(&id);
                if let Some(q) = self.threads.get_mut(&to) {
                    q.incoming.retain(|&x| x != id);
                }
            }
            State::Received => e.sender_done = true,
            State::Done => {
                self.sends.remove(&id);
            }
        }
        None
    }

    /// Withdraw send `id` if its receiver has not started it (D540: another
    /// process's sender gave up): true if it was withdrawn, and then nothing
    /// is delivered for it.
    pub fn withdraw_queued(&mut self, id: u64) -> bool {
        let Some(e) = self.sends.get(&id) else { return false };
        if e.state != State::Queued {
            return false;
        }
        let to = e.receiver;
        self.sends.remove(&id);
        if let Some(q) = self.threads.get_mut(&to) {
            q.incoming.retain(|&x| x != id);
        }
        true
    }

    /// Is `id` an outgoing send to another process (D540)?
    pub fn is_outgoing(&self, id: u64) -> bool {
        self.sends.get(&id).is_some_and(|e| e.receiver == PROXY_TID)
    }

    /// Hand the result of `id` to whoever wants it, once: a waiting sender
    /// wakes, a callback's result goes to its sender's queue, a notify's
    /// goes nowhere.
    fn deliver(&mut self, id: u64, result: u64, now: u64) {
        let Some(e) = self.sends.get_mut(&id) else { return };
        if e.reply.is_some() {
            return;
        }
        e.reply = Some(result);
        let (kind, sender, hwnd, message, gone) = (e.kind, e.sender, e.hwnd, e.message, e.sender_done);
        match kind {
            SendKind::Sync if !gone => self.kick(sender, now, false),
            // Another process's send: its answer goes to the ring from this
            // thread, with no hop through the inbox thread (D548).
            SendKind::Proxy { data } => {
                if let (Some(a), Some(r)) = (self.proxies.get(&data), &self.replier) {
                    r.reply(a.record, a.seq, result);
                }
            }
            SendKind::Callback { proc, data } => {
                if let Some(q) = self.threads.get_mut(&sender) {
                    q.callbacks.push_back(Completion { proc, hwnd, message, data, result });
                    q.new_bits |= qs::SENDMESSAGE;
                    self.kick(sender, now, false);
                }
            }
            _ => {}
        }
    }

    /// The receiver is done with `id`, its window procedure having
    /// returned `result` (ignored after an early reply).
    fn finish(&mut self, id: u64, result: u64, now: u64) {
        self.deliver(id, result, now);
        let Some(e) = self.sends.get_mut(&id) else { return };
        e.state = State::Done;
        let (kind, sender, hwnd, message) = (e.kind, e.sender, e.hwnd, e.message);
        if kind != SendKind::Sync || e.sender_done {
            self.sends.remove(&id);
        }
        // A borrowed WM_COPYDATA copy goes once the procedure has returned:
        // the inbox thread frees it (D540, D548).
        if let SendKind::Proxy { data } = kind
            && let Some(a) = self.proxies.remove(&data)
            && let Some(copy) = a.copy
            && let Some(q) = self.threads.get_mut(&sender)
        {
            q.callbacks.push_back(Completion { proc: PROXY_DONE, hwnd, message, data: copy, result: 0 });
            q.new_bits |= qs::SENDMESSAGE;
            self.kick(sender, now, false);
            if let Some(r) = &self.replier {
                r.wake_inbox();
            }
        }
    }

    /// The receiver's window procedure returned `result` for `id`.
    pub fn received(&mut self, tid: u32, id: u64, result: u64, now: u64) {
        if let Some(q) = self.q(tid)
            && let Some(i) = q.receiving.iter().rposition(|&x| x == id)
        {
            q.receiving.remove(i);
        }
        self.finish(id, result, now);
    }

    /// `ReplyMessage(result)` on thread `tid`: true if the innermost sent
    /// message it receives came from another thread that waits for it or
    /// wants its result, and is not replied yet (run r1: a second reply, a
    /// same-thread send and no send are FALSE). The window procedure goes
    /// on; its return value is then ignored.
    pub fn reply(&mut self, tid: u32, result: u64, now: u64) -> bool {
        let Some(&id) = self.threads.get(&tid).and_then(|q| q.receiving.last()) else { return false };
        let Some(e) = self.sends.get(&id) else { return false };
        if e.reply.is_some() || e.kind == SendKind::Notify {
            return false;
        }
        self.deliver(id, result, now);
        true
    }

    /// `InSendMessageEx`: the innermost sent message thread `tid` receives.
    pub fn in_send(&self, tid: u32) -> u32 {
        let Some(&id) = self.threads.get(&tid).and_then(|q| q.receiving.last()) else { return 0 };
        let Some(e) = self.sends.get(&id) else { return 0 };
        let base = match e.kind {
            SendKind::Sync | SendKind::Proxy { .. } => ismex::SEND,
            SendKind::Notify => ismex::NOTIFY,
            SendKind::Callback { .. } => ismex::CALLBACK,
        };
        base | if e.reply.is_some() { ismex::REPLIED } else { 0 }
    }

    // ------------------------------------------------------------ timers

    /// `SetTimer` on thread `tid`'s queue: the id it returns. A window
    /// timer replaces the window's timer of the same id; a thread timer
    /// (`hwnd` 0) replaces the thread's timer `id` if there is one, else
    /// gets a new id (run r1, timer-thread-*).
    pub fn set_timer(&mut self, tid: u32, hwnd: u64, id: u64, elapse: u32, proc: u64, now: u64) -> Option<u64> {
        let period = elapse.clamp(TIMER_MIN, TIMER_MAX);
        let fresh = self.next_timer + 1;
        let q = self.threads.get_mut(&tid)?;
        let id = if hwnd == 0 && !q.timers.iter().any(|t| t.hwnd == 0 && t.id == id) {
            self.next_timer = fresh;
            0x7000_0000 + fresh
        } else {
            id
        };
        q.timers.retain(|t| !(t.hwnd == hwnd && t.id == id));
        q.timers.push(Timer {
            hwnd,
            id,
            period,
            proc,
            due: now + u64::from(period),
            reported: false,
            announced: false,
        });
        Some(id)
    }

    /// `KillTimer`: true if there was such a timer.
    pub fn kill_timer(&mut self, tid: u32, hwnd: u64, id: u64) -> bool {
        let Some(q) = self.q(tid) else { return false };
        let before = q.timers.len();
        q.timers.retain(|t| !(t.hwnd == hwnd && t.id == id));
        q.timers.len() != before
    }

    /// Is there a timer `hwnd`/`id` of procedure `proc`? (`DispatchMessage`
    /// calls a WM_TIMER's procedure only then, run r1 timer-forged-*.)
    pub fn timer_proc(&self, tid: u32, hwnd: u64, id: u64, proc: u64) -> bool {
        self.threads.get(&tid).is_some_and(|q| q.timers.iter().any(|t| t.hwnd == hwnd && t.id == id && t.proc == proc))
    }

    // ------------------------------------------------------------ lifetime

    /// Window `hwnd` went: its posted messages and timers go with it (run
    /// r1, modal-posted-to-destroyed, timer-destroyed-window).
    pub fn remove_window(&mut self, hwnd: u64) {
        let mut raw = Vec::new();
        for q in self.threads.values_mut() {
            q.posted.retain(|m| m.hwnd != hwnd);
            // A WM_INPUT going unretrieved ends its record (D431).
            raw.extend(
                q.input
                    .iter()
                    .filter(|m| m.hwnd == hwnd && m.message == crate::rawinput::WM_INPUT && m.pointer.is_none())
                    .map(|m| m.lparam),
            );
            q.input.retain(|m| m.hwnd != hwnd);
            q.timers.retain(|t| t.hwnd != hwnd);
        }
        for h in raw {
            self.raw.end(h);
        }
    }

    /// Thread `tid` ended: sends to it are answered 0 (run r1,
    /// cross-thread-ended: TRUE and 0), the results of its own sends go
    /// nowhere, its source is ready for good.
    pub fn end_thread(&mut self, tid: u32, now: u64) {
        let Some(q) = self.threads.remove(&tid) else { return };
        q.source.close();
        // Its raw records end with its queue (D431).
        self.raw.end_thread(tid);
        for id in q.incoming.into_iter().chain(q.receiving) {
            self.finish(id, 0, now);
        }
        self.sends.retain(|_, e| !(e.sender == tid && e.kind == SendKind::Sync && e.state == State::Done));
        for e in self.sends.values_mut() {
            if e.sender == tid {
                e.sender_done = true;
            }
        }
    }
}

#[cfg(test)]
mod tests;
