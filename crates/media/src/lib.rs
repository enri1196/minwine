//! The media host extension (D945, D1005): containers read and decoded on
//! the host with the pinned FFmpeg (`sys::media`), for `mfreadwrite.dll`'s
//! source reader. The ABI is `mfcore::bridge`.
//!
//! Each session runs FFmpeg on a thread of its own. When FFmpeg needs bytes
//! of the stream, the thread asks for them and waits: the call in progress
//! answers [`bridge::NEED`], the guest reads them from its own
//! `IMFByteStream` and sends them with [`bridge::op::FEED`], and the thread
//! goes on. So the guest's byte stream is read on the guest's thread, and
//! FFmpeg never calls into the guest.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use guest_mem::GuestMemory;
use mfcore::bridge::{self, op};
use nt_types::NtStatus;
use runtime::extension::{Call, Extension};
use sys::media::{AudioDecoder, Demuxer, Frame, Kind, Packet, PixelFormat, SampleFormat, Source, VideoDecoder};

/// A request to a session's thread.
#[derive(Debug)]
enum Req {
    Probe,
    Info(usize),
    Read { stream: usize, format: u64 },
    Seek(i64),
}

/// What a session's thread answers.
#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    /// Done, with the reply slots.
    Done(Vec<u64>),
    /// A frame (READ).
    Frame(Frame, bool),
    /// Bytes `offset..offset + len` of the stream, please.
    Need {
        offset: u64,
        len: u64,
    },
    Failed(String),
}

/// The thread's view of the guest's stream: each read asks the caller.
struct Pull {
    len: u64,
    ask: Sender<Reply>,
    data: Receiver<Vec<u8>>,
}

impl Source for Pull {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        if offset >= self.len || buf.is_empty() {
            return Ok(0);
        }
        let want = (buf.len() as u64).min(self.len - offset);
        self.ask.send(Reply::Need { offset, len: want }).map_err(|_| std::io::ErrorKind::BrokenPipe)?;
        let got = self.data.recv().map_err(|_| std::io::ErrorKind::BrokenPipe)?;
        if got.is_empty() {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let n = got.len().min(buf.len());
        buf[..n].copy_from_slice(&got[..n]);
        Ok(n)
    }
}

/// A decoder of either kind.
enum Dec {
    Video(VideoDecoder),
    Audio(AudioDecoder),
}

/// The most packets queued for a stream no one reads yet; older ones go.
const QUEUE_LIMIT: usize = 4096;

/// A session's thread state.
struct Worker {
    demuxer: Option<Demuxer>,
    decoders: HashMap<usize, Dec>,
    queues: HashMap<usize, VecDeque<Packet>>,
    drained: HashMap<usize, bool>,
    end: bool,
}

fn video_format(f: u64) -> Option<PixelFormat> {
    Some(match f {
        bridge::NV12 => PixelFormat::Nv12,
        bridge::YUY2 => PixelFormat::Yuy2,
        bridge::RGB32 => PixelFormat::Rgb32,
        bridge::ARGB32 => PixelFormat::Argb32,
        bridge::I420 => PixelFormat::I420,
        _ => return None,
    })
}

fn audio_format(f: u64) -> Option<SampleFormat> {
    Some(match f {
        bridge::PCM16 => SampleFormat::S16,
        bridge::FLOAT => SampleFormat::F32,
        _ => return None,
    })
}

fn codec_id(name: &str) -> u64 {
    match name {
        "wmv2" => bridge::CODEC_WMV2,
        "wmav2" => bridge::CODEC_WMAV2,
        "h264" => bridge::CODEC_H264,
        "aac" => bridge::CODEC_AAC,
        _ => bridge::CODEC_OTHER,
    }
}

impl Worker {
    fn handle(&mut self, req: Req, pull: &mut Option<Pull>) -> Reply {
        match req {
            Req::Probe => {
                let Some(p) = pull.take() else { return Reply::Failed("already probed".into()) };
                match Demuxer::open(Box::new(p)) {
                    Ok(d) => {
                        let r = vec![d.streams().len() as u64, d.duration() as u64];
                        self.demuxer = Some(d);
                        Reply::Done(r)
                    }
                    Err(e) => Reply::Failed(format!("the container could not be opened: {e}")),
                }
            }
            Req::Info(i) => {
                let Some(s) = self.demuxer.as_ref().and_then(|d| d.streams().get(i)) else {
                    return Reply::Failed(format!("no stream {i}"));
                };
                let kind = match s.kind {
                    Kind::Video => bridge::VIDEO,
                    Kind::Audio => bridge::AUDIO,
                    Kind::Other => 0,
                };
                Reply::Done(vec![
                    kind,
                    codec_id(&s.codec),
                    u64::from(s.width),
                    u64::from(s.height),
                    s.frame_rate.0 as u64,
                    s.frame_rate.1 as u64,
                    u64::from(s.sample_rate),
                    u64::from(s.channels),
                    s.bit_rate,
                ])
            }
            Req::Read { stream, format } => self.read(stream, format),
            Req::Seek(t) => {
                let Some(d) = self.demuxer.as_mut() else { return Reply::Failed("not probed".into()) };
                if let Err(e) = d.seek(t) {
                    return Reply::Failed(format!("seek to {t}: {e}"));
                }
                for dec in self.decoders.values_mut() {
                    match dec {
                        Dec::Video(v) => v.flush(),
                        Dec::Audio(a) => a.flush(),
                    }
                }
                self.queues.clear();
                self.drained.clear();
                self.end = false;
                Reply::Done(Vec::new())
            }
        }
    }

    fn read(&mut self, stream: usize, format: u64) -> Reply {
        let Some(d) = self.demuxer.as_ref() else { return Reply::Failed("not probed".into()) };
        if let std::collections::hash_map::Entry::Vacant(slot) = self.decoders.entry(stream) {
            let kind = d.streams().get(stream).map(|s| s.kind);
            let dec = match kind {
                Some(Kind::Video) => d.video_decoder(stream).map(Dec::Video),
                Some(Kind::Audio) => d.audio_decoder(stream).map(Dec::Audio),
                _ => Err(format!("stream {stream} is neither video nor audio")),
            };
            match dec {
                Ok(dec) => {
                    slot.insert(dec);
                }
                Err(e) => return Reply::Failed(e),
            }
        }
        loop {
            let dec = self.decoders.get_mut(&stream).expect("made above");
            let frame = match dec {
                Dec::Video(v) => match video_format(format) {
                    Some(f) => v.receive(f),
                    None => return Reply::Failed(format!("video format {format} is unknown")),
                },
                Dec::Audio(a) => match audio_format(format) {
                    Some(f) => a.receive(f),
                    None => return Reply::Failed(format!("audio format {format} is unknown")),
                },
            };
            if let Some(f) = frame {
                return Reply::Frame(f, false);
            }
            if self.drained.get(&stream) == Some(&true) {
                return Reply::Frame(Frame::default(), true);
            }
            let packet = match self.queues.get_mut(&stream).and_then(VecDeque::pop_front) {
                Some(p) => Some(p),
                None => self.next_packet_for(stream),
            };
            let dec = self.decoders.get_mut(&stream).expect("made above");
            let sent = match (packet, dec) {
                (Some(p), Dec::Video(v)) => v.send(&p),
                (Some(p), Dec::Audio(a)) => a.send(&p),
                (None, d) => {
                    self.drained.insert(stream, true);
                    match d {
                        Dec::Video(v) => v.send_eof(),
                        Dec::Audio(a) => a.send_eof(),
                    }
                }
            };
            // A packet the decoder refuses is skipped, as a decoder error
            // in the middle of a stream is.
            let _ = sent;
        }
    }

    /// The next packet of `stream` from the container, queueing the others.
    fn next_packet_for(&mut self, stream: usize) -> Option<Packet> {
        if self.end {
            return None;
        }
        let d = self.demuxer.as_mut()?;
        loop {
            match d.next_packet() {
                None | Some(Err(_)) => {
                    self.end = true;
                    return None;
                }
                Some(Ok(p)) if p.stream() == stream => return Some(p),
                Some(Ok(p)) => {
                    let q = self.queues.entry(p.stream()).or_default();
                    if q.len() == QUEUE_LIMIT {
                        q.pop_front();
                    }
                    q.push_back(p);
                }
            }
        }
    }
}

/// One session: its thread, and the channels to it.
pub struct Session {
    req: Sender<Req>,
    data: Sender<Vec<u8>>,
    reply: Receiver<Reply>,
    /// A frame READ could not hand over, for the next READ.
    kept: Option<(Frame, bool)>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}

impl Session {
    /// A session over a stream of `len` bytes; `None` when no thread starts.
    pub fn new(len: u64) -> Option<Session> {
        let (req_tx, req_rx) = channel::<Req>();
        let (data_tx, data_rx) = channel::<Vec<u8>>();
        let (reply_tx, reply_rx) = channel::<Reply>();
        let mut pull = Some(Pull { len, ask: reply_tx.clone(), data: data_rx });
        std::thread::Builder::new()
            .name("minwine-media".into())
            .spawn(move || {
                let mut w = Worker {
                    demuxer: None,
                    decoders: HashMap::new(),
                    queues: HashMap::new(),
                    drained: HashMap::new(),
                    end: false,
                };
                while let Ok(r) = req_rx.recv() {
                    let out = w.handle(r, &mut pull);
                    if reply_tx.send(out).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Session { req: req_tx, data: data_tx, reply: reply_rx, kept: None })
    }

    fn wait(&self) -> Reply {
        self.reply.recv().unwrap_or_else(|_| Reply::Failed("the media thread ended".into()))
    }

    fn ask(&self, r: Req) -> Reply {
        if self.req.send(r).is_err() {
            return Reply::Failed("the media thread ended".into());
        }
        self.wait()
    }

    pub fn probe(&self) -> Reply {
        self.ask(Req::Probe)
    }

    pub fn feed(&self, bytes: Vec<u8>) -> Reply {
        if self.data.send(bytes).is_err() {
            return Reply::Failed("the media thread ended".into());
        }
        self.wait()
    }

    pub fn info(&self, stream: usize) -> Reply {
        self.ask(Req::Info(stream))
    }

    /// The next frame of `stream`; a kept frame first.
    pub fn read(&mut self, stream: usize, format: u64) -> Reply {
        if let Some((f, end)) = self.kept.take() {
            return Reply::Frame(f, end);
        }
        self.ask(Req::Read { stream, format })
    }

    pub fn seek(&mut self, time: i64) -> Reply {
        self.kept = None;
        self.ask(Req::Seek(time))
    }
}

/// The next session number and the open sessions.
type Sessions = (u64, HashMap<u64, Arc<Mutex<Session>>>);

/// The extension of one process: its sessions by handle.
#[derive(Debug, Default)]
pub struct Media {
    sessions: Mutex<Sessions>,
}

/// The most sessions a process holds at once.
pub const MAX_SESSIONS: usize = 64;

/// The largest FEED, in bytes.
pub const MAX_FEED: u64 = 16 << 20;

impl Media {
    fn session(&self, h: u64) -> Result<Arc<Mutex<Session>>, NtStatus> {
        let s = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
        s.1.get(&h).cloned().ok_or(NtStatus::INVALID_HANDLE)
    }

    /// One call: the result, the reply written through `mem`.
    pub fn serve(
        &self,
        mem: &dyn GuestMemory,
        log: &dyn Fn(&str),
        operation: u64,
        block: &[u8],
    ) -> Result<u64, NtStatus> {
        if block.len() != bridge::BLOCK_SIZE {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let b: [u64; bridge::SLOTS] =
            core::array::from_fn(|i| u64::from_le_bytes(block[8 * i..8 * i + 8].try_into().expect("8 bytes")));
        let reply_at = b[bridge::REPLY];
        let mut reply = [0u64; bridge::REPLY_SLOTS];
        let result = match operation {
            op::CREATE => {
                let mut s = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
                if s.1.len() >= MAX_SESSIONS {
                    log("media: more than 64 media sessions open at once (D1005)");
                    return Err(NtStatus::INSUFFICIENT_RESOURCES);
                }
                let Some(session) = Session::new(b[0]) else { return Err(NtStatus::INSUFFICIENT_RESOURCES) };
                s.0 += 1;
                let h = s.0;
                s.1.insert(h, Arc::new(Mutex::new(session)));
                return Ok(h);
            }
            op::CLOSE => {
                let mut s = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
                return s.1.remove(&b[0]).map(|_| bridge::DONE).ok_or(NtStatus::INVALID_HANDLE);
            }
            op::PROBE => {
                let s = self.session(b[0])?;
                let r = s.lock().unwrap_or_else(|p| p.into_inner()).probe();
                answer(r, &mut reply, mem, 0, 0, log)?
            }
            op::FEED => {
                let s = self.session(b[0])?;
                if b[2] > MAX_FEED {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                let mut bytes = vec![0u8; b[2] as usize];
                if !bytes.is_empty() {
                    mem.read(b[1], &mut bytes).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
                }
                let r = s.lock().unwrap_or_else(|p| p.into_inner()).feed(bytes);
                // A READ that this FEED finishes puts its frame in the
                // READ's buffer, named again in slots 3 and 4.
                frame_or(r, &s, &mut reply, mem, b[3], b[4], log)?
            }
            op::INFO => {
                let s = self.session(b[0])?;
                let r = s.lock().unwrap_or_else(|p| p.into_inner()).info(b[1] as usize);
                answer(r, &mut reply, mem, 0, 0, log)?
            }
            op::READ => {
                let s = self.session(b[0])?;
                let r = s.lock().unwrap_or_else(|p| p.into_inner()).read(b[1] as usize, b[2]);
                frame_or(r, &s, &mut reply, mem, b[3], b[4], log)?
            }
            op::SEEK => {
                let s = self.session(b[0])?;
                let r = s.lock().unwrap_or_else(|p| p.into_inner()).seek(b[1] as i64);
                answer(r, &mut reply, mem, 0, 0, log)?
            }
            _ => return Err(NtStatus::NOT_IMPLEMENTED),
        };
        let bytes: Vec<u8> = reply.iter().flat_map(|v| v.to_le_bytes()).collect();
        mem.write(reply_at, &bytes).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
        Ok(result)
    }
}

/// [`answer`], except that a frame larger than `cap` is kept for the
/// next READ and answered [`bridge::SMALL`] with its size.
fn frame_or(
    r: Reply,
    s: &Mutex<Session>,
    reply: &mut [u64; bridge::REPLY_SLOTS],
    mem: &dyn GuestMemory,
    buf: u64,
    cap: u64,
    log: &dyn Fn(&str),
) -> Result<u64, NtStatus> {
    match r {
        Reply::Frame(f, end) if f.data.len() as u64 > cap => {
            reply[0] = f.data.len() as u64;
            s.lock().unwrap_or_else(|p| p.into_inner()).kept = Some((f, end));
            Ok(bridge::SMALL)
        }
        r => answer(r, reply, mem, buf, cap, log),
    }
}

/// Write `r` into `reply` (and a frame into the guest's `buf`): the result.
fn answer(
    r: Reply,
    reply: &mut [u64; bridge::REPLY_SLOTS],
    mem: &dyn GuestMemory,
    buf: u64,
    cap: u64,
    log: &dyn Fn(&str),
) -> Result<u64, NtStatus> {
    Ok(match r {
        Reply::Done(v) => {
            for (s, x) in reply.iter_mut().zip(v) {
                *s = x;
            }
            bridge::DONE
        }
        Reply::Frame(f, end) => {
            if f.data.len() as u64 > cap {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            if !f.data.is_empty() {
                mem.write(buf, &f.data).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
            }
            *reply = [0; bridge::REPLY_SLOTS];
            reply[0] = f.data.len() as u64;
            reply[1] = f.time as u64;
            reply[2] = f.duration as u64;
            reply[3] = if end { bridge::END_OF_STREAM } else { 0 };
            bridge::DONE
        }
        Reply::Need { offset, len } => {
            reply[0] = offset;
            reply[1] = len;
            bridge::NEED
        }
        Reply::Failed(e) => {
            log(&format!("media: {e}"));
            bridge::FAILED
        }
    })
}

impl Extension for Media {
    fn call(&self, c: &Call<'_>) -> Result<u64, NtStatus> {
        self.serve(c.mem, c.log, c.operation, c.block)
    }
}

/// The embedder's provider for this crate's extension: a new [`Media`] for
/// [`bridge::EXTENSION_ID`], nothing for any other id.
pub fn provide(id: u32) -> Option<Arc<dyn Extension>> {
    (id == bridge::EXTENSION_ID).then(|| Arc::new(Media::default()) as Arc<dyn Extension>)
}

#[cfg(test)]
mod tests;
