//! The process's audio sessions (D489): the session table, the session
//! volumes and how they combine with a stream's, the session events and
//! their queue, the registrations of IAudioSessionEvents clients, and the
//! session identifiers.
//!
//! The guest DLL keeps one [`Table`] in a heap block under an SRW lock and
//! asks it what to do; strings (display name, icon path) are the DLL's own
//! heap blocks, which the table holds as opaque handles and hands back when
//! they are to be freed.

use crate::client::MAX_CHANNELS;
use crate::device::Flow;
use crate::guid::Guid;
use crate::hr;
use crate::id;

/// The most sessions a process holds (D489 item 1).
pub const MAX_SESSIONS: usize = 32;
/// The most clients in all sessions: operation 114's stream bound (D468).
pub const MAX_MEMBERS: usize = 64;
/// The most endpoints with a live session manager.
pub const MAX_MANAGERS: usize = 16;
/// The most session events waiting for the worker (D489 item 7).
pub const MAX_EVENTS: usize = 64;
/// The most IAudioSessionEvents registrations (D489 item 6).
pub const MAX_REGISTRATIONS: usize = 64;

/// `AudioSessionState`.
pub const STATE_INACTIVE: u32 = 0;
pub const STATE_ACTIVE: u32 = 1;
pub const STATE_EXPIRED: u32 = 2;

/// `AudioSessionDisconnectReason`'s `DisconnectReasonDeviceRemoval`.
pub const DISCONNECT_DEVICE_REMOVAL: u32 = 0;

/// `OnChannelVolumeChanged`'s `ChangedChannel` when several may have
/// changed (`SetAllVolumes`).
pub const ALL_CHANNELS: u32 = u32::MAX;

/// What finds a session (D489 item 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub flow: Flow,
    pub endpoint: Guid,
    /// GUID_NULL is the default session.
    pub session: Guid,
    pub cross: bool,
}

/// A session: its slot in bits 0 to 7, its slot's generation above (never
/// 0), so a freed session's handle never names a new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle(u64);

impl Handle {
    pub fn to_raw(self) -> u64 {
        self.0
    }

    /// A handle from its raw value; `None` for 0.
    pub fn from_raw(v: u64) -> Option<Handle> {
        (v != 0).then_some(Handle(v))
    }

    fn slot(self) -> usize {
        (self.0 & 0xFF) as usize
    }

    fn generation(self) -> u64 {
        self.0 >> 8
    }
}

/// A session's volumes (D489 items 3 and 4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    pub master: f32,
    pub mute: bool,
    pub channels: u16,
    pub levels: [f32; MAX_CHANNELS],
}

impl Volume {
    /// A new session's: master 1.0, unmuted, every channel 1.0.
    pub fn new(channels: u16) -> Volume {
        Volume { master: 1.0, mute: false, channels: channels.min(MAX_CHANNELS as u16), levels: [1.0; MAX_CHANNELS] }
    }
}

/// A valid volume level: 0.0 to 1.0 (NaN is not).
pub fn good_level(level: f32) -> bool {
    (0.0..=1.0).contains(&level)
}

/// GAIN's arguments for a render stream (D489 item 5): SDL's scalar gain,
/// and the per-channel factors (`count` 0: none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gain {
    pub scalar: f32,
    pub factors: [f32; MAX_CHANNELS],
    pub count: usize,
    /// The session's channel levels could not be mapped onto the stream
    /// (another channel count, levels not all equal): not applied, logged.
    pub unmapped: bool,
}

/// The session's channel levels as they apply to a stream of `n` channels:
/// per channel, folded into one scalar, or not at all (D489 item 5).
fn channel_part(n: usize, v: &Volume) -> (Option<[f32; MAX_CHANNELS]>, f32, bool) {
    let ch = usize::from(v.channels);
    if ch == n {
        return (Some(v.levels), 1.0, false);
    }
    let l = &v.levels[..ch.min(MAX_CHANNELS)];
    match l.first() {
        Some(&first) if l.iter().all(|&x| x == first) => (None, first, false),
        None => (None, 1.0, false),
        Some(_) => (None, 1.0, true),
    }
}

/// A render stream's GAIN from its `stream` levels (one per channel) and its
/// session's volume (D489 item 5).
pub fn render_gain(stream: &[f32], v: &Volume) -> Gain {
    let n = stream.len().min(MAX_CHANNELS);
    let (per, folded, unmapped) = channel_part(n, v);
    let scalar = if v.mute { 0.0 } else { v.master * folded };
    let mut factors = [1.0f32; MAX_CHANNELS];
    for (i, f) in factors[..n].iter_mut().enumerate() {
        *f = stream[i] * per.map_or(1.0, |p| p[i]);
    }
    let count = if factors[..n].iter().all(|&f| f == 1.0) { 0 } else { n };
    Gain { scalar, factors, count, unmapped }
}

/// A capture stream's factors, one per channel, which the DLL applies to its
/// copy (D488 item 9): the stream's level times the session's channel level,
/// master and mute. The flag is [`Gain::unmapped`]'s.
pub fn capture_factors(stream: &[f32], v: &Volume) -> ([f32; MAX_CHANNELS], bool) {
    let g = render_gain(stream, v);
    let mut out = [1.0f32; MAX_CHANNELS];
    for (i, o) in out[..stream.len().min(MAX_CHANNELS)].iter_mut().enumerate() {
        *o = g.factors[i] * g.scalar;
    }
    (out, g.unmapped)
}

/// Which text of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    DisplayName,
    IconPath,
}

/// A session event (D489 item 7).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// `OnSimpleVolumeChanged(level, mute, ctx)`.
    SimpleVolume { level: f32, mute: bool },
    /// `OnChannelVolumeChanged(count, levels, changed, ctx)`.
    ChannelVolume { count: u32, levels: [f32; MAX_CHANNELS], changed: u32 },
    /// `OnDisplayNameChanged(text, ctx)`; `text` is the DLL's copy, owned by
    /// the event.
    DisplayName { text: u64 },
    /// `OnIconPathChanged(text, ctx)`.
    IconPath { text: u64 },
    /// `OnGroupingParamChanged(&param, ctx)`.
    Grouping { param: Guid },
    /// `OnStateChanged(state)`.
    State(u32),
    /// `OnSessionDisconnected(reason)`.
    Disconnected(u32),
}

impl EventKind {
    /// The method's slot in IAudioSessionEvents' vtable.
    pub fn slot(&self) -> usize {
        match self {
            EventKind::DisplayName { .. } => 3,
            EventKind::IconPath { .. } => 4,
            EventKind::SimpleVolume { .. } => 5,
            EventKind::ChannelVolume { .. } => 6,
            EventKind::Grouping { .. } => 7,
            EventKind::State(_) => 8,
            EventKind::Disconnected(_) => 9,
        }
    }

    /// The text the event owns, which the DLL frees after delivering it.
    pub fn text(&self) -> Option<u64> {
        match *self {
            EventKind::DisplayName { text } | EventKind::IconPath { text } if text != 0 => Some(text),
            _ => None,
        }
    }
}

/// An event of one session, with the caller's event context (`None` for a
/// NULL `EventContext`, and for events the system makes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub session: Handle,
    pub kind: EventKind,
    pub context: Option<Guid>,
}

/// Which counted reference an object holds on a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ref {
    /// ISimpleAudioVolume, IChannelAudioVolume.
    Object,
    /// IAudioSessionControl: also keeps its session's events deliverable
    /// (D489 item 6).
    Control,
}

/// Strings a freed session leaves, for the DLL to free (0: none).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Freed {
    pub name: u64,
    pub icon: u64,
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    live: bool,
    generation: u64,
    key: Key,
    disconnected: bool,
    refs: u32,
    controls: u32,
    clients: u32,
    running: u32,
    registrations: u32,
    volume: Volume,
    name: u64,
    icon: u64,
    grouping: Guid,
    duck_opt_out: bool,
}

const EMPTY_KEY: Key = Key { flow: Flow::Render, endpoint: [0; 16], session: [0; 16], cross: false };

impl Entry {
    const FREE: Entry = Entry {
        live: false,
        generation: 0,
        key: EMPTY_KEY,
        disconnected: false,
        refs: 0,
        controls: 0,
        clients: 0,
        running: 0,
        registrations: 0,
        volume: Volume { master: 1.0, mute: false, channels: 0, levels: [1.0; MAX_CHANNELS] },
        name: 0,
        icon: 0,
        grouping: [0; 16],
        duck_opt_out: false,
    };

    /// D489 item 2, amended by D517: a session that never had a stream is
    /// inactive, not expired (native run r4's `m9_wasapi_session`: a
    /// session opened by GetAudioSessionControl with a new GUID answered
    /// `AudioSessionStateInactive`, and so did the probe's default session
    /// opened by the session manager, `sess-control-state 0`). Amended by
    /// D519: it stays inactive once its last stream went (native run r5
    /// `sess2-state-after-last-stream 0`, no state event), so GetState never
    /// answers expired.
    fn state(&self) -> u32 {
        if self.clients > 0 && self.running > 0 { STATE_ACTIVE } else { STATE_INACTIVE }
    }

    fn unreferenced(&self) -> bool {
        self.refs == 0 && self.clients == 0 && self.registrations == 0
    }
}

/// The session table (D489).
#[derive(Clone, Debug)]
pub struct Table {
    entries: [Entry; MAX_SESSIONS],
    /// Initialised clients: the client object and its session (0: free).
    members: [(u64, u64); MAX_MEMBERS],
    /// Live session managers per endpoint: flow (0 render, 1 capture),
    /// endpoint, count (0: free).
    managers: [(u8, Guid, u32); MAX_MANAGERS],
    events: [Option<Event>; MAX_EVENTS],
    head: usize,
    len: usize,
    /// Texts of events dropped from a full queue, for the DLL to free.
    orphans: [u64; MAX_EVENTS],
    orphan_count: usize,
    /// Events were dropped since the last [`Table::take_lost`].
    lost: bool,
    /// The grouping parameter a new session starts with (D517).
    default_grouping: Guid,
    /// A session was made since the last [`Table::take_made`] (D519: the
    /// DLL gives the next one a new grouping parameter).
    made: bool,
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}

fn flow_byte(f: Flow) -> u8 {
    match f {
        Flow::Render => 0,
        Flow::Capture => 1,
    }
}

impl Table {
    pub const fn new() -> Table {
        Table {
            entries: [Entry::FREE; MAX_SESSIONS],
            members: [(0, 0); MAX_MEMBERS],
            managers: [(0, [0; 16], 0); MAX_MANAGERS],
            events: [None; MAX_EVENTS],
            head: 0,
            len: 0,
            orphans: [0; MAX_EVENTS],
            orphan_count: 0,
            lost: false,
            default_grouping: [0; 16],
            made: false,
        }
    }

    /// The grouping parameter the next session made starts with (D517:
    /// native run r4's `m9_wasapi_session` read a grouping parameter other
    /// than GUID_NULL from a session nobody had set one on). The DLL sets a
    /// new GUID after each session made (D519: native run r5
    /// `sess2-grouping-two-sessions other`, one per session).
    pub fn set_default_grouping(&mut self, g: &Guid) {
        self.default_grouping = *g;
    }

    /// Whether a session was made since the last call.
    pub fn take_made(&mut self) -> bool {
        core::mem::take(&mut self.made)
    }

    fn entry(&self, h: Handle) -> Option<&Entry> {
        self.entries.get(h.slot()).filter(|e| e.live && e.generation == h.generation())
    }

    fn entry_mut(&mut self, h: Handle) -> Option<&mut Entry> {
        self.entries.get_mut(h.slot()).filter(|e| e.live && e.generation == h.generation())
    }

    /// The live entry `h` names that is still connected, or the HRESULT the
    /// session's methods answer (D489 item 10).
    fn connected(&mut self, h: Handle) -> Result<&mut Entry, u32> {
        match self.entry_mut(h) {
            Some(e) if !e.disconnected => Ok(e),
            _ => Err(hr::AUDCLNT_E_DEVICE_INVALIDATED),
        }
    }

    /// The session `key` names, made when absent with `channels` (the mix
    /// format's of its endpoint, D489 item 4); `E_OUTOFMEMORY` when the
    /// table is full. The caller takes a reference right away.
    fn find_or_open(&mut self, key: &Key, channels: u16) -> Result<Handle, u32> {
        if let Some(i) = self.entries.iter().position(|e| e.live && !e.disconnected && e.key == *key) {
            return Ok(Handle(i as u64 | self.entries[i].generation << 8));
        }
        let i = self.entries.iter().position(|e| !e.live).ok_or(hr::E_OUTOFMEMORY)?;
        let generation = (self.entries[i].generation.wrapping_add(1) & 0x00FF_FFFF_FFFF_FFFF).max(1);
        self.entries[i] = Entry {
            live: true,
            generation,
            key: *key,
            volume: Volume::new(channels),
            grouping: self.default_grouping,
            ..Entry::FREE
        };
        self.made = true;
        Ok(Handle(i as u64 | generation << 8))
    }

    /// An object's reference on session `key` (GetService's and the
    /// session managers' objects): found or made (D489 items 1, 8, 9).
    pub fn open(&mut self, key: &Key, channels: u16, r: Ref) -> Result<Handle, u32> {
        let h = self.find_or_open(key, channels)?;
        self.add_ref(h, r)?;
        Ok(h)
    }

    /// One more reference of kind `r` on `h`.
    pub fn add_ref(&mut self, h: Handle, r: Ref) -> Result<(), u32> {
        let e = self.entry_mut(h).ok_or(hr::E_FAIL)?;
        e.refs += 1;
        if r == Ref::Control {
            e.controls += 1;
        }
        Ok(())
    }

    /// Free `h`'s entry when nothing refers to it any more.
    fn collect(&mut self, h: Handle) -> Freed {
        match self.entry_mut(h) {
            Some(e) if e.unreferenced() => {
                let freed = Freed { name: e.name, icon: e.icon };
                let generation = e.generation;
                *e = Entry { generation, ..Entry::FREE };
                freed
            }
            _ => Freed::default(),
        }
    }

    /// An object's reference goes; the strings to free if the session went.
    pub fn drop_ref(&mut self, h: Handle, r: Ref) -> Freed {
        if let Some(e) = self.entry_mut(h) {
            e.refs = e.refs.saturating_sub(1);
            if r == Ref::Control {
                e.controls = e.controls.saturating_sub(1);
            }
        }
        self.collect(h)
    }

    /// Queue an event, dropping the oldest when the queue is full (its text
    /// goes to the orphans, D489 item 7).
    pub fn queue(&mut self, session: Handle, kind: EventKind, context: Option<Guid>) {
        if self.len == MAX_EVENTS {
            if let Some(t) = self.events[self.head].take().and_then(|old| old.kind.text()) {
                self.orphans[self.orphan_count.min(MAX_EVENTS - 1)] = t;
                self.orphan_count = (self.orphan_count + 1).min(MAX_EVENTS);
            }
            self.head = (self.head + 1) % MAX_EVENTS;
            self.len -= 1;
            self.lost = true;
        }
        self.events[(self.head + self.len) % MAX_EVENTS] = Some(Event { session, kind, context });
        self.len += 1;
    }

    /// The next event, and whether its session's clients are to be called
    /// (an IAudioSessionControl of it, or a session manager of its
    /// endpoint, is alive: D489 item 6).
    pub fn pop(&mut self) -> Option<(Event, bool)> {
        if self.len == 0 {
            return None;
        }
        let e = self.events[self.head].take()?;
        self.head = (self.head + 1) % MAX_EVENTS;
        self.len -= 1;
        Some((e, self.deliverable(e.session)))
    }

    /// The events waiting.
    pub fn pending(&self) -> usize {
        self.len
    }

    /// Whether events were dropped since the last call.
    pub fn take_lost(&mut self) -> bool {
        core::mem::take(&mut self.lost)
    }

    /// The texts of dropped events, for the DLL to free.
    pub fn take_orphans(&mut self) -> ([u64; MAX_EVENTS], usize) {
        let out = (self.orphans, self.orphan_count);
        self.orphans = [0; MAX_EVENTS];
        self.orphan_count = 0;
        out
    }

    fn deliverable(&self, h: Handle) -> bool {
        let Some(e) = self.entries.get(h.slot()).filter(|e| e.generation == h.generation()) else { return false };
        e.controls > 0 || self.managers(e.key.flow, &e.key.endpoint) > 0
    }

    fn managers(&self, flow: Flow, endpoint: &Guid) -> u32 {
        let f = flow_byte(flow);
        self.managers.iter().find(|m| m.2 > 0 && m.0 == f && m.1 == *endpoint).map_or(0, |m| m.2)
    }

    /// A session manager of endpoint `endpoint` was made (D489 item 8).
    pub fn manager_made(&mut self, flow: Flow, endpoint: &Guid) -> Result<(), u32> {
        let f = flow_byte(flow);
        if let Some(m) = self.managers.iter_mut().find(|m| m.2 > 0 && m.0 == f && m.1 == *endpoint) {
            m.2 += 1;
            return Ok(());
        }
        let m = self.managers.iter_mut().find(|m| m.2 == 0).ok_or(hr::E_OUTOFMEMORY)?;
        *m = (f, *endpoint, 1);
        Ok(())
    }

    /// A session manager of `endpoint` went.
    pub fn manager_freed(&mut self, flow: Flow, endpoint: &Guid) {
        let f = flow_byte(flow);
        if let Some(m) = self.managers.iter_mut().find(|m| m.2 > 0 && m.0 == f && m.1 == *endpoint) {
            m.2 -= 1;
        }
    }

    fn state_change(&mut self, h: Handle, before: u32) {
        if let Some(after) = self.entry(h).map(Entry::state).filter(|&a| a != before) {
            self.queue(h, EventKind::State(after), None);
        }
    }

    /// An initialised client `client` joins session `key` (D489 item 1):
    /// `E_OUTOFMEMORY` when the table or the member list is full.
    pub fn join(&mut self, key: &Key, channels: u16, client: u64) -> Result<Handle, u32> {
        let h = self.find_or_open(key, channels)?;
        let Some(slot) = self.members.iter().position(|m| m.0 == 0) else {
            let _ = self.collect(h);
            return Err(hr::E_OUTOFMEMORY);
        };
        self.members[slot] = (client, h.to_raw());
        let before = self.entry(h).map_or(STATE_EXPIRED, Entry::state);
        if let Some(e) = self.entry_mut(h) {
            e.clients += 1;
        }
        self.state_change(h, before);
        Ok(h)
    }

    /// Client `client` leaves `h` (its last reference went); `running` when
    /// it was still running.
    pub fn leave(&mut self, h: Handle, client: u64, running: bool) -> Freed {
        if let Some(m) = self.members.iter_mut().find(|m| m.0 == client && m.1 == h.to_raw()) {
            *m = (0, 0);
        }
        let before = self.entry(h).map_or(STATE_EXPIRED, Entry::state);
        if let Some(e) = self.entry_mut(h) {
            e.clients = e.clients.saturating_sub(1);
            if running {
                e.running = e.running.saturating_sub(1);
            }
        }
        if !self.entry(h).is_some_and(|e| e.disconnected) {
            self.state_change(h, before);
        }
        self.collect(h)
    }

    /// A client of `h` started (`true`) or stopped.
    pub fn set_running(&mut self, h: Handle, running: bool) {
        let before = self.entry(h).map_or(STATE_EXPIRED, Entry::state);
        let Some(e) = self.entry_mut(h) else { return };
        if running {
            e.running += 1;
        } else {
            e.running = e.running.saturating_sub(1);
        }
        if !e.disconnected {
            self.state_change(h, before);
        }
    }

    /// The clients of `h`, for a new GAIN.
    pub fn members(&self, h: Handle) -> impl Iterator<Item = u64> + '_ {
        self.members.iter().filter(move |m| m.0 != 0 && m.1 == h.to_raw()).map(|m| m.0)
    }

    /// The session's key (its identifier).
    pub fn key(&self, h: Handle) -> Option<Key> {
        self.entry(h).map(|e| e.key)
    }

    /// GetState (D489 item 2).
    pub fn state(&mut self, h: Handle) -> Result<u32, u32> {
        self.connected(h).map(|e| e.state())
    }

    /// The session's volumes, for the samples (a disconnected session's too:
    /// its streams are invalidated anyway).
    pub fn volume(&self, h: Handle) -> Option<Volume> {
        self.entry(h).map(|e| e.volume)
    }

    /// The session's volumes, for the getters.
    pub fn get_volume(&mut self, h: Handle) -> Result<Volume, u32> {
        self.connected(h).map(|e| e.volume)
    }

    /// `SetMasterVolume(level, ctx)`: `Ok(true)` when the level changed.
    /// Every success queues an event, also an unchanged level (D519: native
    /// run r5 `sess2-events-same-level 2`; Windows called twice per call,
    /// minwine once, a recorded difference).
    pub fn set_master(&mut self, h: Handle, level: f32, ctx: Option<Guid>) -> Result<bool, u32> {
        let e = self.connected(h)?;
        if !good_level(level) {
            return Err(hr::E_INVALIDARG);
        }
        let changed = e.volume.master != level;
        e.volume.master = level;
        let mute = e.volume.mute;
        self.queue(h, EventKind::SimpleVolume { level, mute }, ctx);
        Ok(changed)
    }

    /// `SetMute(mute, ctx)`: `Ok(true)` when it changed; an event either way
    /// (D519, as [`Table::set_master`], by inference).
    pub fn set_mute(&mut self, h: Handle, mute: bool, ctx: Option<Guid>) -> Result<bool, u32> {
        let e = self.connected(h)?;
        let changed = e.volume.mute != mute;
        e.volume.mute = mute;
        let level = e.volume.master;
        self.queue(h, EventKind::SimpleVolume { level, mute }, ctx);
        Ok(changed)
    }

    fn channel_event(&mut self, h: Handle, changed: u32, ctx: Option<Guid>) {
        if let Some(v) = self.entry(h).map(|e| e.volume) {
            self.queue(h, EventKind::ChannelVolume { count: u32::from(v.channels), levels: v.levels, changed }, ctx);
        }
    }

    /// `IChannelAudioVolume::SetChannelVolume(i, level, ctx)` (D489 item 4):
    /// an event on every success.
    pub fn set_channel(&mut self, h: Handle, i: u32, level: f32, ctx: Option<Guid>) -> Result<(), u32> {
        let e = self.connected(h)?;
        if i >= u32::from(e.volume.channels) || !good_level(level) {
            return Err(hr::E_INVALIDARG);
        }
        e.volume.levels[i as usize] = level;
        self.channel_event(h, i, ctx);
        Ok(())
    }

    /// `SetAllVolumes(levels, ctx)`: all or nothing; one event.
    pub fn set_all(&mut self, h: Handle, levels: &[f32], ctx: Option<Guid>) -> Result<(), u32> {
        let e = self.connected(h)?;
        if levels.len() != usize::from(e.volume.channels) || !levels.iter().all(|&l| good_level(l)) {
            return Err(hr::E_INVALIDARG);
        }
        e.volume.levels[..levels.len()].copy_from_slice(levels);
        self.channel_event(h, ALL_CHANNELS, ctx);
        Ok(())
    }

    /// A text's handle (0: empty, D489 item 6).
    pub fn text(&mut self, h: Handle, which: Text) -> Result<u64, u32> {
        self.connected(h).map(|e| match which {
            Text::DisplayName => e.name,
            Text::IconPath => e.icon,
        })
    }

    /// Replace a text (the DLL compared the strings and found them
    /// different): the old handle, for the DLL to free; `event_copy` is
    /// queued with the event.
    pub fn set_text(
        &mut self,
        h: Handle,
        which: Text,
        new: u64,
        event_copy: u64,
        ctx: Option<Guid>,
    ) -> Result<u64, u32> {
        let e = self.connected(h)?;
        let slot = match which {
            Text::DisplayName => &mut e.name,
            Text::IconPath => &mut e.icon,
        };
        let old = core::mem::replace(slot, new);
        let kind = match which {
            Text::DisplayName => EventKind::DisplayName { text: event_copy },
            Text::IconPath => EventKind::IconPath { text: event_copy },
        };
        self.queue(h, kind, ctx);
        Ok(old)
    }

    /// GetGroupingParam: the default grouping until set (D517).
    pub fn grouping(&mut self, h: Handle) -> Result<Guid, u32> {
        self.connected(h).map(|e| e.grouping)
    }

    /// SetGroupingParam: `Ok(true)` when it changed (an event).
    pub fn set_grouping(&mut self, h: Handle, param: &Guid, ctx: Option<Guid>) -> Result<bool, u32> {
        let e = self.connected(h)?;
        if e.grouping == *param {
            return Ok(false);
        }
        e.grouping = *param;
        self.queue(h, EventKind::Grouping { param: *param }, ctx);
        Ok(true)
    }

    /// SetDuckingPreference: kept; minwine never ducks (D489 item 6).
    pub fn set_duck_opt_out(&mut self, h: Handle, opt_out: bool) -> Result<(), u32> {
        self.connected(h).map(|e| e.duck_opt_out = opt_out)
    }

    /// The session's methods' common check: `AUDCLNT_E_DEVICE_INVALIDATED`
    /// once it is disconnected.
    pub fn check(&mut self, h: Handle) -> Result<(), u32> {
        self.connected(h).map(|_| ())
    }

    /// A registration of `h` was added (`true`) or removed: a registration
    /// keeps the entry; the strings to free if it went.
    pub fn registered(&mut self, h: Handle, added: bool) -> Freed {
        if let Some(e) = self.entry_mut(h) {
            if added {
                e.registrations += 1;
            } else {
                e.registrations = e.registrations.saturating_sub(1);
            }
        }
        self.collect(h)
    }

    /// Endpoint `endpoint` of `flow` was removed (D490 item 2): each of its
    /// connected sessions is disconnected, taken off its key, and gets one
    /// `OnSessionDisconnected(DisconnectReasonDeviceRemoval)`. The count.
    pub fn disconnect(&mut self, flow: Flow, endpoint: &Guid) -> usize {
        let mut n = 0;
        for i in 0..MAX_SESSIONS {
            let e = &mut self.entries[i];
            if e.live && !e.disconnected && e.key.flow == flow && e.key.endpoint == *endpoint {
                e.disconnected = true;
                let h = Handle(i as u64 | e.generation << 8);
                self.queue(h, EventKind::Disconnected(DISCONNECT_DEVICE_REMOVAL), None);
                n += 1;
            }
        }
        n
    }
}

/// `RegisterAudioSessionNotification(client)` on session `h` (D489 item 6):
/// NULL is `E_POINTER`; a full list `E_OUTOFMEMORY`. The slot used. The DLL
/// calls the client's AddRef.
pub fn register(slots: &mut [(u64, u64); MAX_REGISTRATIONS], h: Handle, client: u64) -> Result<usize, u32> {
    if client == 0 {
        return Err(hr::E_POINTER);
    }
    let i = slots.iter().position(|s| s.1 == 0).ok_or(hr::E_OUTOFMEMORY)?;
    slots[i] = (h.to_raw(), client);
    Ok(i)
}

/// `UnregisterAudioSessionNotification(client)` on session `h`: NULL is
/// `E_POINTER`; not registered on it `E_NOTFOUND`. One registration goes;
/// the DLL calls the client's Release after its lock is dropped.
pub fn unregister(slots: &mut [(u64, u64); MAX_REGISTRATIONS], h: Handle, client: u64) -> Result<usize, u32> {
    if client == 0 {
        return Err(hr::E_POINTER);
    }
    let i = slots.iter().position(|s| s.0 == h.to_raw() && s.1 == client).ok_or(hr::E_NOTFOUND)?;
    slots[i] = (0, 0);
    Ok(i)
}

/// The IDs of a session (D489 item 6), into `out` (cut at its length): the
/// identifier is `<endpoint ID>|<image path>%b<session GUID>`, with an empty
/// image path for a cross-process session; the instance identifier
/// (`pid` given) adds `|<pid>`. The units written.
pub fn identifier(out: &mut [u16], key: &Key, image: &[u16], pid: Option<u32>) -> usize {
    let mut n = 0;
    let mut put = |u: u16| {
        if n < out.len() {
            out[n] = u;
        }
        n += 1;
    };
    for u in id::format(key.flow, &key.endpoint).iter().take(id::UNITS) {
        put(*u);
    }
    put(u16::from(b'|'));
    if !key.cross {
        for &u in image {
            put(u);
        }
    }
    put(u16::from(b'%'));
    put(u16::from(b'b'));
    for u in id::guid_text(&key.session) {
        put(u);
    }
    if let Some(mut p) = pid {
        put(u16::from(b'|'));
        let mut digits = [0u16; 10];
        let mut d = 0;
        loop {
            digits[d] = u16::from(b'0') + (p % 10) as u16;
            d += 1;
            p /= 10;
            if p == 0 {
                break;
            }
        }
        for i in (0..d).rev() {
            put(digits[i]);
        }
    }
    n.min(out.len())
}
