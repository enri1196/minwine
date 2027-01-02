//! The audio thread: every PipeWire object of the audio part (D1600).
//!
//! PipeWire calls back only while the thread runs its loop. The callbacks
//! put what happened in an inbox, and the thread acts on it between two
//! turns of the loop, so nothing is made or destroyed under a callback.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::{Arc, atomic::Ordering};
use std::time::{Duration, Instant};

use pipewire as pw;
use pw::keys;
use pw::loop_::Timeout;
use pw::properties::{PropertiesBox, properties};
use pw::registry::GlobalObject;
use pw::spa;
use pw::spa::param::ParamType;
use pw::spa::param::audio::{AudioFormat, AudioInfoRaw};
use pw::spa::pod::{ChoiceValue, Object, Pod, Value, deserialize::PodDeserializer, serialize::PodSerializer};
use pw::spa::utils::result::AsyncSeq;
use pw::spa::utils::{Choice, ChoiceEnum, Direction as SpaDirection, Id};
use pw::stream::{StreamFlags, StreamState};
use pw::types::ObjectType;

use super::{
    AudioDevice, AudioEvent, Command, DeviceFormat, Direction, Link, Listed, Position, SampleFormat, Shared, lock,
    period_frames,
};

/// How long a paused stream's node keeps running (silent), so a program that
/// stops and starts again does not wait for the device.
const IDLE: Duration = Duration::from_secs(1);
/// The graph cycle every stream asks for: 10 ms (D939).
const LATENCY: &str = "480/48000";
/// How well PipeWire converts a stream whose rate is not the graph's (0 to
/// 14). Its default, 4, takes 4 dB away at 18 kHz and 13 dB at 19 kHz of
/// 44.1 kHz sound; this keeps it whole to 20 kHz, for 1 ms more of delay.
const RESAMPLE_QUALITY: &str = "8";
/// The longest [`probe`] waits for the server.
const PROBE: Duration = Duration::from_secs(5);
/// A device's rate until PipeWire gives it: PipeWire's own default.
const DEFAULT_RATE: u32 = 48_000;

/// What a callback saw.
enum Seen {
    Command(Command),
    Global(GlobalObject<PropertiesBox>),
    Gone(u32),
    /// A format param of the node with this global id; `true` for the one in
    /// use, `false` for the first it offers.
    Format(u32, bool, NodeFormat),
    /// The default node of a direction, by `node.name`.
    Default(Direction, Option<String>),
    /// The server handled every request before this one.
    Synced(AsyncSeq),
    /// The connection broke.
    Broken(String),
    /// A stream's node changed state.
    State(u32, StreamState),
}

type Inbox = Rc<RefCell<Vec<Seen>>>;

/// What a format param says; `None` for what it leaves out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct NodeFormat {
    format: Option<SampleFormat>,
    rate: Option<u32>,
    channels: Option<u32>,
}

impl NodeFormat {
    /// These values, `other`'s where one is missing.
    fn or(self, other: Self) -> Self {
        Self {
            format: self.format.or(other.format),
            rate: self.rate.or(other.rate),
            channels: self.channels.or(other.channels),
        }
    }

    fn device(self) -> DeviceFormat {
        let freq = self.rate.unwrap_or(DEFAULT_RATE);
        DeviceFormat {
            format: self.format,
            channels: self.channels.unwrap_or(2),
            freq,
            sample_frames: period_frames(freq),
        }
    }

    /// Read an audio format object; a choice counts as its default.
    fn parse(pod: &Pod) -> Self {
        let mut out = Self::default();
        let Ok((_, Value::Object(o))) = PodDeserializer::deserialize_any_from(pod.as_bytes()) else { return out };
        for p in o.properties {
            match p.key {
                spa::sys::SPA_FORMAT_AUDIO_format => out.format = id(&p.value).and_then(sample_format),
                spa::sys::SPA_FORMAT_AUDIO_rate => out.rate = int(&p.value),
                spa::sys::SPA_FORMAT_AUDIO_channels => out.channels = int(&p.value),
                _ => {}
            }
        }
        out
    }
}

fn first<T: Copy + spa::pod::CanonicalFixedSizedPod>(c: &Choice<T>) -> T {
    match c.1 {
        ChoiceEnum::None(v) => v,
        ChoiceEnum::Range { default, .. }
        | ChoiceEnum::Step { default, .. }
        | ChoiceEnum::Enum { default, .. }
        | ChoiceEnum::Flags { default, .. } => default,
    }
}

fn int(v: &Value) -> Option<u32> {
    let v = match v {
        Value::Int(v) => *v,
        Value::Choice(ChoiceValue::Int(c)) => first(c),
        _ => return None,
    };
    u32::try_from(v).ok().filter(|v| *v != 0)
}

fn id(v: &Value) -> Option<AudioFormat> {
    match v {
        Value::Id(v) => Some(AudioFormat::from_raw(v.0)),
        Value::Choice(ChoiceValue::Id(c)) => Some(AudioFormat::from_raw(first::<Id>(c).0)),
        _ => None,
    }
}

/// The samples of a PipeWire format, planar or interleaved.
fn sample_format(f: AudioFormat) -> Option<SampleFormat> {
    Some(match f {
        AudioFormat::U8 | AudioFormat::U8P => SampleFormat::U8,
        AudioFormat::S8 => SampleFormat::S8,
        AudioFormat::S16LE | AudioFormat::S16P => SampleFormat::S16,
        AudioFormat::S32LE | AudioFormat::S32P => SampleFormat::S32,
        AudioFormat::F32LE | AudioFormat::F32P => SampleFormat::F32,
        _ => return None,
    })
}

fn spa_format(f: SampleFormat) -> AudioFormat {
    match f {
        SampleFormat::U8 => AudioFormat::U8,
        SampleFormat::S8 => AudioFormat::S8,
        SampleFormat::S16 => AudioFormat::S16LE,
        SampleFormat::S32 => AudioFormat::S32LE,
        SampleFormat::F32 => AudioFormat::F32LE,
    }
}

fn spa_position(p: Position) -> u32 {
    match p {
        Position::Mono => spa::sys::SPA_AUDIO_CHANNEL_MONO,
        Position::FrontLeft => spa::sys::SPA_AUDIO_CHANNEL_FL,
        Position::FrontRight => spa::sys::SPA_AUDIO_CHANNEL_FR,
        Position::FrontCenter => spa::sys::SPA_AUDIO_CHANNEL_FC,
        Position::LowFrequency => spa::sys::SPA_AUDIO_CHANNEL_LFE,
        Position::BackLeft => spa::sys::SPA_AUDIO_CHANNEL_RL,
        Position::BackRight => spa::sys::SPA_AUDIO_CHANNEL_RR,
        Position::BackCenter => spa::sys::SPA_AUDIO_CHANNEL_RC,
        Position::SideLeft => spa::sys::SPA_AUDIO_CHANNEL_SL,
        Position::SideRight => spa::sys::SPA_AUDIO_CHANNEL_SR,
    }
}

/// The `name` of the session manager's default metadata, a JSON object such
/// as `{"name":"alsa_output.pci"}`.
fn metadata_name(json: &str) -> Option<String> {
    let rest = json.split_once("\"name\"")?.1.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
}

/// A sink or a source. Its listener goes before its proxy.
struct Device {
    _listener: pw::node::NodeListener,
    _node: pw::node::Node,
    instance: u32,
    direction: Direction,
    /// `node.name`, which the default metadata uses.
    node_name: String,
    name: String,
    target: String,
    current: NodeFormat,
    offered: NodeFormat,
    /// Listed once the server answered this.
    pending: Option<AsyncSeq>,
}

impl Device {
    fn format(&self) -> DeviceFormat {
        self.current.or(self.offered).device()
    }
}

/// A guest stream's PipeWire side. The listeners go before the stream.
struct Playing {
    _process: pw::stream::StreamListener<Arc<Shared>>,
    _state: pw::stream::StreamListener<()>,
    stream: pw::stream::StreamRc,
    direction: Direction,
    /// The instance of a fixed stream's device.
    fixed: Option<u32>,
    /// `open` waits for the node to run.
    opened: Option<mpsc::SyncSender<Result<(), String>>>,
    active: bool,
    /// Paused: stop the node then.
    idle: Option<Instant>,
}

impl Drop for Playing {
    fn drop(&mut self) {
        // Takes the node off the realtime thread before the listeners go.
        let _ = self.stream.disconnect();
    }
}

impl Playing {
    fn set_active(&mut self, active: bool) {
        if self.active != active && self.stream.set_active(active).is_ok() {
            self.active = active;
        }
    }
}

/// One stream's process callback, on PipeWire's realtime thread.
fn process(stream: &pw::stream::Stream, shared: &Shared) {
    let Some(mut buffer) = stream.dequeue_buffer() else { return };
    let Some(data) = buffer.datas_mut().first_mut() else { return };
    let frame = shared.spec.frame_bytes() as usize;
    match shared.direction {
        Direction::Playback => {
            // One period at a time, whatever the graph's cycle is, so the
            // guest's events and padding move as on Windows (D939).
            let taken = data.data().map_or(0, |out| {
                let n = out.len().min(shared.spec.period_bytes());
                let n = n - n % frame;
                shared.play(&mut out[..n]);
                n
            });
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.stride_mut() = frame as i32;
            *chunk.size_mut() = taken as u32;
        }
        Direction::Recording => {
            let (at, size) = (data.chunk().offset() as usize, data.chunk().size() as usize);
            let Some(bytes) = data.data().and_then(|b| b.get(at..at.checked_add(size)?)) else { return };
            shared.record(&bytes[..size - size % frame]);
        }
    }
}

/// The connection's objects and what the thread knows.
struct Server<'a> {
    // Destroyed in this order: each may use the ones below it.
    streams: BTreeMap<u32, Playing>,
    /// By global id.
    devices: BTreeMap<u32, Device>,
    metadata: Option<(u32, pw::metadata::MetadataListener, pw::metadata::Metadata)>,
    _globals: pw::registry::Listener,
    registry: pw::registry::RegistryRc,
    core: pw::core::CoreRc,
    link: &'a Link,
    inbox: Inbox,
    stream_name: &'a str,
    /// The session manager's default nodes, by `node.name`.
    defaults: [Option<String>; 2],
    instances: u32,
    /// The latest request the server was asked to confirm.
    asked: Option<AsyncSeq>,
    /// `Audio::start` waits for the first listing.
    ready: Option<&'a mpsc::SyncSender<Result<(), String>>>,
    /// Why the connection broke.
    broken: Option<String>,
    stopping: bool,
}

impl Server<'_> {
    fn see(&mut self, seen: Seen) {
        match seen {
            Seen::Command(c) => self.command(c),
            Seen::Global(g) => self.global(&g),
            Seen::Gone(id) => self.gone(id),
            Seen::Format(id, current, format) => {
                let Some(d) = self.devices.get_mut(&id) else { return };
                if current {
                    d.current = format;
                } else {
                    d.offered = format;
                }
                if d.pending.is_none() {
                    let (instance, direction, format) = (d.instance, d.direction, d.format());
                    let mut table = lock(&self.link.table);
                    if let Some(l) = table.devices.get_mut(&instance)
                        && l.device.format != format
                    {
                        l.device.format = format;
                        table.events.push(AudioEvent::FormatChanged { instance, direction, format });
                    }
                }
            }
            Seen::Default(direction, name) => {
                self.defaults[direction.index()] = name;
                self.resolve_defaults();
            }
            Seen::Synced(seq) => self.synced(seq),
            Seen::Broken(e) => self.broke(&e),
            Seen::State(key, state) => self.state(key, state),
        }
    }

    /// Ask the server to answer after everything asked before.
    fn sync(&mut self) -> Option<AsyncSeq> {
        let seq = self.core.sync(0).ok();
        self.asked = seq.or(self.asked);
        seq
    }

    fn global(&mut self, g: &GlobalObject<PropertiesBox>) {
        let Some(props) = g.props.as_ref().map(|p| p.dict()) else { return };
        match g.type_ {
            ObjectType::Metadata if props.get("metadata.name") == Some("default") => {
                let Ok(metadata) = self.registry.bind::<pw::metadata::Metadata, _>(g) else { return };
                let inbox = self.inbox.clone();
                let listener = metadata
                    .add_listener_local()
                    .property(move |subject, key, _, value| {
                        for (d, k) in [
                            (Direction::Playback, "default.audio.sink"),
                            (Direction::Recording, "default.audio.source"),
                        ] {
                            // No key: every property went.
                            if subject == 0 && key.is_none_or(|key| key == k) {
                                let name = key.and(value).and_then(metadata_name);
                                inbox.borrow_mut().push(Seen::Default(d, name));
                            }
                        }
                        0
                    })
                    .register();
                self.metadata = Some((g.id, listener, metadata));
                self.sync();
            }
            ObjectType::Node => {
                let class = props.get(*keys::MEDIA_CLASS).unwrap_or_default().to_ascii_lowercase();
                let direction = match class.as_str() {
                    "audio/sink" => Direction::Playback,
                    // An effect's source, such as a noise filter's.
                    "audio/source" | "audio/source/virtual" => Direction::Recording,
                    _ => return,
                };
                let Some(node_name) = props.get(*keys::NODE_NAME) else { return };
                let Ok(node) = self.registry.bind::<pw::node::Node, _>(g) else { return };
                let (inbox, id) = (self.inbox.clone(), g.id);
                let listener = node
                    .add_listener_local()
                    .param(move |_, kind, index, _, pod| {
                        if let (0, Some(pod)) = (index, pod) {
                            let current = kind == ParamType::Format;
                            inbox.borrow_mut().push(Seen::Format(id, current, NodeFormat::parse(pod)));
                        }
                    })
                    .register();
                node.subscribe_params(&[ParamType::EnumFormat, ParamType::Format]);
                self.instances += 1;
                let device = Device {
                    _listener: listener,
                    _node: node,
                    instance: self.instances,
                    direction,
                    node_name: node_name.into(),
                    name: props.get(*keys::NODE_DESCRIPTION).unwrap_or(node_name).into(),
                    // A serial names one node; two may share a name.
                    target: props.get("object.serial").unwrap_or(node_name).into(),
                    current: NodeFormat::default(),
                    offered: NodeFormat::default(),
                    pending: self.sync(),
                };
                self.devices.insert(g.id, device);
            }
            _ => {}
        }
    }

    fn gone(&mut self, id: u32) {
        if self.metadata.as_ref().is_some_and(|m| m.0 == id) {
            self.metadata = None;
            self.defaults = [None, None];
            self.resolve_defaults();
        }
        if let Some(d) = self.devices.remove(&id) {
            self.unlist(&d);
            self.resolve_defaults();
        }
    }

    /// `d` went: the fixed streams on it end, then it leaves the table.
    fn unlist(&mut self, d: &Device) {
        let on_it: Vec<u32> =
            self.streams.iter().filter(|(_, s)| s.fixed == Some(d.instance)).map(|(k, _)| *k).collect();
        for key in on_it {
            self.lose(key, "the stream's device went");
        }
        let mut table = lock(&self.link.table);
        if table.devices.remove(&d.instance).is_some() {
            table.events.push(AudioEvent::Removed { instance: d.instance, direction: d.direction });
        }
    }

    /// Point the table's defaults at the devices the session manager names.
    fn resolve_defaults(&mut self) {
        let mut table = lock(&self.link.table);
        for direction in [Direction::Playback, Direction::Recording] {
            let i = direction.index();
            let before = table.default_name(direction);
            table.defaults[i] = self.defaults[i].as_ref().and_then(|n| {
                self.devices
                    .values()
                    .find(|d| d.pending.is_none() && d.direction == direction && d.node_name == *n)
                    .map(|d| d.instance)
            });
            let name = table.default_name(direction);
            if name != before {
                table.events.push(AudioEvent::DefaultChanged { direction, name });
            }
        }
    }

    fn synced(&mut self, seq: AsyncSeq) {
        for d in self.devices.values_mut().filter(|d| d.pending == Some(seq)) {
            d.pending = None;
            let device =
                AudioDevice { instance: d.instance, direction: d.direction, name: d.name.clone(), format: d.format() };
            let mut table = lock(&self.link.table);
            table.events.push(AudioEvent::Added(device.clone()));
            table.devices.insert(d.instance, Listed { device, target: d.target.clone() });
        }
        self.resolve_defaults();
        if self.asked == Some(seq)
            && let Some(ready) = self.ready.take()
        {
            // `Audio::devices` lists what is here now.
            lock(&self.link.table).events.clear();
            let _ = ready.send(Ok(()));
        }
    }

    /// PipeWire went: every stream and device with it.
    fn broke(&mut self, e: &str) {
        if self.broken.is_some() {
            return;
        }
        let why = format!("PipeWire went away: {e}");
        lock(&self.link.table).events.push(AudioEvent::ServerLost(why.clone()));
        self.broken = Some(why);
        for key in self.streams.keys().copied().collect::<Vec<_>>() {
            self.lose(key, e);
        }
        self.metadata = None;
        self.defaults = [None, None];
        for d in std::mem::take(&mut self.devices).into_values() {
            self.unlist(&d);
        }
        self.resolve_defaults();
        if let Some(ready) = self.ready.take() {
            let _ = ready.send(Err(e.into()));
        }
    }

    /// Stream `key` ends, not by its handle: its `open` fails, or an event
    /// says so.
    fn lose(&mut self, key: u32, why: &str) {
        let Some(mut s) = self.streams.remove(&key) else { return };
        match s.opened.take() {
            Some(opened) => {
                let _ = opened.send(Err(why.into()));
            }
            None => {
                let direction = s.direction;
                lock(&self.link.table).events.push(AudioEvent::StreamDeviceLost { key, direction });
            }
        }
    }

    fn state(&mut self, key: u32, state: StreamState) {
        match state {
            StreamState::Streaming => {
                if let Some(opened) = self.streams.get_mut(&key).and_then(|s| s.opened.take()) {
                    let _ = opened.send(Ok(()));
                }
            }
            StreamState::Error(e) => self.lose(key, &e),
            StreamState::Unconnected => self.lose(key, "PipeWire ended the stream"),
            StreamState::Connecting | StreamState::Paused => {}
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Open { key, fixed, shared, positions, opened } => {
                match self.open(key, fixed, &shared, &positions) {
                    Ok(mut s) => {
                        s.opened = Some(opened);
                        self.streams.insert(key, s);
                    }
                    Err(e) => {
                        let _ = opened.send(Err(e));
                    }
                }
            }
            Command::Resume(key) => {
                if let Some(s) = self.streams.get_mut(&key) {
                    s.idle = None;
                    s.set_active(true);
                }
            }
            Command::Pause(key) => {
                if let Some(s) = self.streams.get_mut(&key) {
                    s.idle = Some(Instant::now() + IDLE);
                }
            }
            Command::Close(key) => drop(self.streams.remove(&key)),
            Command::Stop => self.stopping = true,
        }
    }

    /// Make and connect stream `key`; it runs, silent, until it was paused
    /// for [`IDLE`].
    fn open(
        &self,
        key: u32,
        fixed: Option<(u32, String)>,
        shared: &Arc<Shared>,
        positions: &[Position],
    ) -> Result<Playing, String> {
        if let Some(e) = &self.broken {
            return Err(e.clone());
        }
        let (spec, direction) = (shared.spec, shared.direction);
        let mut props = properties! {
            *keys::MEDIA_TYPE => "Audio",
            *keys::MEDIA_CATEGORY => match direction {
                Direction::Playback => "Playback",
                Direction::Recording => "Capture",
            },
            *keys::MEDIA_ROLE => "Game",
            *keys::MEDIA_NAME => self.stream_name,
            *keys::APP_NAME => self.stream_name,
            *keys::APP_ICON_NAME => "applications-games",
            *keys::NODE_NAME => self.stream_name,
            *keys::NODE_DESCRIPTION => self.stream_name,
            *keys::NODE_LATENCY => LATENCY,
            "node.rate" => format!("1/{}", spec.freq),
            "resample.quality" => RESAMPLE_QUALITY,
            // The guest's clock runs on while no device is linked.
            *keys::NODE_ALWAYS_PROCESS => "true",
        };
        let instance = fixed.map(|(instance, target)| {
            props.insert("target.object", target);
            // The session manager ends it with its device (D497).
            props.insert(*keys::NODE_DONT_RECONNECT, "true");
            instance
        });
        let stream = pw::stream::StreamRc::new(self.core.clone(), self.stream_name, props)
            .map_err(|e| format!("a stream: {e}"))?;
        // Two listeners, so the state's and the realtime thread's callbacks
        // share nothing.
        let inbox = self.inbox.clone();
        let state = stream
            .add_local_listener::<()>()
            .state_changed(move |_, (), _, new| inbox.borrow_mut().push(Seen::State(key, new)))
            .register()
            .map_err(|e| format!("a stream's listener: {e}"))?;
        let process = stream
            .add_local_listener_with_user_data(shared.clone())
            .process(|stream, shared| process(stream, shared))
            .register()
            .map_err(|e| format!("a stream's listener: {e}"))?;
        let mut info = AudioInfoRaw::new();
        info.set_format(spa_format(spec.format));
        info.set_rate(spec.freq);
        info.set_channels(spec.channels);
        let mut at = info.position();
        for (slot, p) in at.iter_mut().zip(positions) {
            *slot = spa_position(*p);
        }
        info.set_position(at);
        let object = Value::Object(Object {
            type_: spa::sys::SPA_TYPE_OBJECT_Format,
            id: spa::sys::SPA_PARAM_EnumFormat,
            properties: info.into(),
        });
        let (bytes, _) = PodSerializer::serialize(Cursor::new(Vec::new()), &object)
            .map_err(|e| format!("a stream's format: {e:?}"))?;
        let bytes = bytes.into_inner();
        let pod = Pod::from_bytes(&bytes).ok_or("a stream's format")?;
        let side = match direction {
            Direction::Playback => SpaDirection::Output,
            Direction::Recording => SpaDirection::Input,
        };
        let flags = StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS | StreamFlags::RT_PROCESS;
        stream.connect(side, None, flags, &mut [pod]).map_err(|e| format!("a stream's connection: {e}"))?;
        Ok(Playing {
            _process: process,
            _state: state,
            stream,
            direction,
            fixed: instance,
            opened: None,
            active: true,
            idle: Some(Instant::now() + IDLE),
        })
    }

    /// Stop the nodes paused long enough: how long until the next.
    fn rest(&mut self) -> Timeout {
        let now = Instant::now();
        for s in self.streams.values_mut().filter(|s| s.opened.is_none() && s.idle.is_some_and(|t| t <= now)) {
            s.idle = None;
            s.set_active(false);
        }
        match self.streams.values().filter(|s| s.opened.is_none()).filter_map(|s| s.idle).min() {
            Some(t) => Timeout::Finite(t.saturating_duration_since(now) + Duration::from_millis(1)),
            None => Timeout::Infinite,
        }
    }
}

/// A connection: its loop, and its core with a listener that reports to
/// `inbox`.
struct Connection {
    _listener: pw::core::Listener,
    core: pw::core::CoreRc,
    main: pw::main_loop::MainLoopRc,
}

fn connect(name: &str, inbox: &Inbox) -> Result<Connection, String> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None).map_err(|e| format!("PipeWire's loop: {e}"))?;
    let context = pw::context::ContextRc::new(&main, Some(properties! { *keys::APP_NAME => name }))
        .map_err(|e| format!("PipeWire's context: {e}"))?;
    let core = context
        .connect_rc(None)
        .map_err(|_| format!("cannot connect to PipeWire: {}", std::io::Error::last_os_error()))?;
    let (synced, broken) = (inbox.clone(), inbox.clone());
    let listener = core
        .add_listener_local()
        .done(move |id, seq| {
            if id == pw::core::PW_ID_CORE {
                synced.borrow_mut().push(Seen::Synced(seq));
            }
        })
        .error(move |id, _, res, message| {
            // An error of another object is that object's.
            if id == pw::core::PW_ID_CORE && res == -rustix::io::Errno::PIPE.raw_os_error() {
                broken.borrow_mut().push(Seen::Broken(message.into()));
            }
        })
        .register();
    Ok(Connection { _listener: listener, core, main })
}

/// The audio thread: until [`Command::Stop`]. `ready` gets the first
/// listing's outcome.
pub(super) fn run(
    link: &Link,
    commands: pw::channel::Receiver<Command>,
    stream_name: &str,
    ready: &mpsc::SyncSender<Result<(), String>>,
) {
    let inbox = Inbox::default();
    let made = connect(stream_name, &inbox).and_then(|c| {
        let registry = c.core.get_registry_rc().map_err(|e| format!("PipeWire's registry: {e}"))?;
        Ok((c, registry))
    });
    let (connection, registry) = match made {
        Ok(m) => m,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let (new, gone) = (inbox.clone(), inbox.clone());
    let globals = registry
        .add_listener_local()
        .global(move |g| {
            if matches!(g.type_, ObjectType::Node | ObjectType::Metadata) {
                new.borrow_mut().push(Seen::Global(g.to_owned()));
            }
        })
        .global_remove(move |id| gone.borrow_mut().push(Seen::Gone(id)))
        .register();
    let mut server = Server {
        streams: BTreeMap::new(),
        devices: BTreeMap::new(),
        metadata: None,
        _globals: globals,
        registry,
        core: connection.core.clone(),
        link,
        inbox: inbox.clone(),
        stream_name,
        defaults: [None, None],
        instances: 0,
        asked: None,
        ready: Some(ready),
        broken: None,
        stopping: false,
    };
    if server.sync().is_none() {
        server.broke("it takes no requests");
    }
    let asked = inbox.clone();
    let _commands = commands.attach(connection.main.loop_(), move |c| asked.borrow_mut().push(Seen::Command(c)));
    while !server.stopping && link.up.load(Ordering::Acquire) {
        connection.main.loop_().iterate(server.rest());
        // Acting on one may put more there.
        loop {
            let seen = std::mem::take(&mut *inbox.borrow_mut());
            if seen.is_empty() {
                break;
            }
            seen.into_iter().for_each(|s| server.see(s));
        }
        let events = !lock(&link.table).events.is_empty();
        if let Some(ring) = link.ring.as_ref().filter(|_| events) {
            (ring.0)();
        }
    }
}

/// Connect to PipeWire and leave again: the server's name and version.
pub fn probe() -> Result<String, String> {
    let inbox = Inbox::default();
    let c = connect("minwine", &inbox)?;
    let version = Rc::new(RefCell::new(String::new()));
    let its = version.clone();
    let _info =
        c.core.add_listener_local().info(move |i| *its.borrow_mut() = format!("PipeWire {}", i.version())).register();
    c.core.sync(0).map_err(|e| format!("PipeWire takes no requests: {e}"))?;
    let end = Instant::now() + PROBE;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("PipeWire did not answer in time".into());
        }
        c.main.loop_().iterate(Timeout::Finite(left));
        for seen in inbox.borrow_mut().drain(..) {
            match seen {
                Seen::Synced(_) => return Ok(version.borrow().clone()),
                Seen::Broken(e) => return Err(e),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_metadata_names_a_node() {
        let name = |s| metadata_name(s);
        assert_eq!(name(r#"{"name":"alsa_output.pci"}"#).as_deref(), Some("alsa_output.pci"));
        assert_eq!(name(r#"{ "name" : "a \"b\" \\ \u00e9" }"#).as_deref(), Some("a \"b\" \\ é"));
        for bad in ["", "{}", r#"{"name":null}"#, r#"{"name":"open"#, r#"{"name":"\u12"}"#] {
            assert_eq!(name(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_format_param_gives_its_values_or_their_defaults() {
        let parse = |properties| {
            let object = Value::Object(Object {
                type_: spa::sys::SPA_TYPE_OBJECT_Format,
                id: spa::sys::SPA_PARAM_EnumFormat,
                properties,
            });
            let bytes = PodSerializer::serialize(Cursor::new(Vec::new()), &object).unwrap().0.into_inner();
            NodeFormat::parse(Pod::from_bytes(&bytes).unwrap())
        };
        let mut info = AudioInfoRaw::new();
        info.set_format(AudioFormat::S16LE);
        info.set_rate(44_100);
        info.set_channels(6);
        let f = parse(info.into());
        assert_eq!(f, NodeFormat { format: Some(SampleFormat::S16), rate: Some(44_100), channels: Some(6) });
        assert_eq!(f.device().sample_frames, 441);
        let range = ChoiceEnum::Range { default: 96_000, min: 1, max: 384_000 };
        let choice = Value::Choice(ChoiceValue::Int(Choice(spa::utils::ChoiceFlags::empty(), range)));
        let f = parse(vec![spa::pod::Property::new(spa::sys::SPA_FORMAT_AUDIO_rate, choice)]);
        assert_eq!(f, NodeFormat { rate: Some(96_000), ..NodeFormat::default() });
        assert_eq!(f.or(NodeFormat { channels: Some(8), rate: Some(1), format: None }).channels, Some(8));
        assert_eq!(NodeFormat::default().device().freq, DEFAULT_RATE);
    }
}
