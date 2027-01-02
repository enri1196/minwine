//! Container reading and decoding over the pinned FFmpeg 9.1 (D945, D1004),
//! through `ffmpeg-next`'s safe API. The bytes come from a [`Source`] the
//! caller supplies (FFmpeg's custom `AVIOContext`, `StreamIo`), never from a
//! path: Media Foundation programs hand over their own `IMFByteStream`.
//!
//! Decoded video comes out in one contiguous buffer per frame, each plane
//! packed with the narrowest stride (Media Foundation's default stride for
//! the format); audio comes out interleaved at the stream's own rate and
//! channel count.

use std::io::{Read, Seek, SeekFrom};

use ff::format::Pixel;
use ff::software::{resampling, scaling};
use ff::util::format::sample::{Sample, Type as SampleType};
use ffmpeg_next as ff;

/// Where the container's bytes come from: random access over a known length.
pub trait Source: Send {
    /// The stream's length in bytes.
    fn len(&self) -> u64;
    /// Whether the stream has no bytes.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Read at `offset` into `buf`: the bytes read, 0 at the end.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize>;
}

/// A [`Source`] as `Read + Seek`, for `StreamIo`.
struct Cursor {
    src: Box<dyn Source>,
    pos: u64,
}

impl Read for Cursor {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.src.read_at(self.pos, buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Cursor {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let len = self.src.len() as i128;
        let at = match to {
            SeekFrom::Start(o) => i128::from(o),
            SeekFrom::Current(d) => i128::from(self.pos) + i128::from(d),
            SeekFrom::End(d) => len + i128::from(d),
        };
        if at < 0 {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        self.pos = at.min(i128::from(u64::MAX)) as u64;
        Ok(self.pos)
    }
}

/// What a stream carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Other,
}

/// One stream of a container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamInfo {
    pub index: usize,
    pub kind: Kind,
    /// FFmpeg's codec name (`wmv2`, `h264`, ...).
    pub codec: String,
    pub width: u32,
    pub height: u32,
    /// Frames per second as a fraction, (0, 1) when unknown.
    pub frame_rate: (i32, i32),
    pub sample_rate: u32,
    pub channels: u16,
    pub bit_rate: u64,
}

/// Video output formats, Media Foundation's subtypes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// `MFVideoFormat_NV12`: Y plane, then interleaved UV at half height.
    Nv12,
    /// `MFVideoFormat_YUY2`.
    Yuy2,
    /// `MFVideoFormat_RGB32`: B, G, R, X bytes.
    Rgb32,
    /// `MFVideoFormat_ARGB32`: B, G, R, A bytes.
    Argb32,
    /// `MFVideoFormat_I420`: Y, U, V planes.
    I420,
}

impl PixelFormat {
    fn ff(self) -> Pixel {
        match self {
            PixelFormat::Nv12 => Pixel::NV12,
            PixelFormat::Yuy2 => Pixel::YUYV422,
            PixelFormat::Rgb32 => Pixel::BGRZ,
            PixelFormat::Argb32 => Pixel::BGRA,
            PixelFormat::I420 => Pixel::YUV420P,
        }
    }

    /// The bytes of a `width` x `height` frame, packed.
    pub fn frame_size(self, width: u32, height: u32) -> usize {
        let (w, h) = (width as usize, height as usize);
        match self {
            PixelFormat::Nv12 | PixelFormat::I420 => w * h + 2 * (w.div_ceil(2) * h.div_ceil(2)),
            PixelFormat::Yuy2 => w.div_ceil(2) * 4 * h,
            PixelFormat::Rgb32 | PixelFormat::Argb32 => w * h * 4,
        }
    }
}

/// Audio output formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    /// `MFAudioFormat_PCM` with 16 bits.
    S16,
    /// `MFAudioFormat_Float`.
    F32,
}

/// A decoded frame: its bytes and its time in 100-ns units.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub data: Vec<u8>,
    pub time: i64,
    pub duration: i64,
}

/// Sound in packets without a container, as a `WAVEFORMATEX` describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacketFormat {
    pub codec: PacketCodec,
    pub sample_rate: u32,
    pub channels: u16,
    pub bytes_per_second: u32,
    /// The bytes of a packet.
    pub block_align: u32,
    /// What follows the `WAVEFORMATEX`: the codec's own settings.
    pub extra: Vec<u8>,
}

/// What [`PacketFormat`]'s sound is coded with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketCodec {
    /// Windows Media Audio 2, which is versions 7, 8 and 9 of it.
    WmaV2,
    /// Windows Media Audio Professional.
    WmaPro,
}

/// A demuxed packet.
pub struct Packet {
    stream: usize,
    packet: ff::Packet,
}

impl std::fmt::Debug for Packet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Packet").field("stream", &self.stream).field("size", &self.packet.size()).finish()
    }
}

impl Packet {
    /// A packet of a stream without a container.
    pub fn of(data: &[u8]) -> Packet {
        Packet { stream: 0, packet: ff::Packet::copy(data) }
    }

    pub fn stream(&self) -> usize {
        self.stream
    }
}

fn err(e: ff::Error) -> String {
    e.to_string()
}

/// `ts` in `tb` units as 100-ns units.
fn to_hns(ts: i64, tb: ff::Rational) -> i64 {
    if tb.denominator() == 0 {
        return 0;
    }
    (i128::from(ts) * i128::from(tb.numerator()) * 10_000_000 / i128::from(tb.denominator())) as i64
}

/// An error that names the codec `id`, when the FFmpeg that minwine builds has
/// no decoder for it (D945, D1660).
fn has_decoder(id: ff::codec::Id) -> Result<(), String> {
    if ff::codec::decoder::find(id).is_some() {
        return Ok(());
    }
    Err(format!("minwine's FFmpeg has no decoder for {id:?} (D945)"))
}

/// An open container.
pub struct Demuxer {
    input: ff::format::context::Input,
    streams: Vec<StreamInfo>,
}

impl std::fmt::Debug for Demuxer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Demuxer").field("streams", &self.streams).finish()
    }
}

impl Demuxer {
    /// Probe and open the container `src` holds.
    pub fn open(src: Box<dyn Source>) -> Result<Demuxer, String> {
        // FFmpeg's own messages go nowhere: failures come back as errors.
        ff::util::log::set_level(ff::util::log::Level::Quiet);
        let io = ff::format::context::StreamIo::from_read_seek(Cursor { src, pos: 0 }).map_err(err)?;
        let input = ff::format::input_from_stream(io, None, None).map_err(err)?;
        let streams = input
            .streams()
            .map(|s| {
                let p = s.parameters();
                let kind = match p.medium() {
                    ff::media::Type::Video => Kind::Video,
                    ff::media::Type::Audio => Kind::Audio,
                    _ => Kind::Other,
                };
                let codec = ff::codec::decoder::find(p.id()).map(|c| c.name().to_string()).unwrap_or_default();
                let ctx = ff::codec::Context::from_parameters(p);
                let (mut width, mut height, mut sample_rate, mut channels, mut bit_rate) = (0, 0, 0, 0, 0);
                if let Ok(ctx) = ctx {
                    match kind {
                        Kind::Video => {
                            if let Ok(v) = ctx.decoder().video() {
                                (width, height, bit_rate) = (v.width(), v.height(), v.bit_rate() as u64);
                            }
                        }
                        Kind::Audio => {
                            if let Ok(a) = ctx.decoder().audio() {
                                sample_rate = a.rate();
                                channels = a.channels();
                                bit_rate = a.bit_rate() as u64;
                            }
                        }
                        Kind::Other => {}
                    }
                }
                let r = s.avg_frame_rate();
                let frame_rate =
                    if r.denominator() != 0 && r.numerator() != 0 { (r.numerator(), r.denominator()) } else { (0, 1) };
                StreamInfo { index: s.index(), kind, codec, width, height, frame_rate, sample_rate, channels, bit_rate }
            })
            .collect();
        Ok(Demuxer { input, streams })
    }

    pub fn streams(&self) -> &[StreamInfo] {
        &self.streams
    }

    /// The container's duration in 100-ns units, 0 when unknown.
    pub fn duration(&self) -> i64 {
        let d = self.input.duration();
        if d <= 0 { 0 } else { d * 10 }
    }

    /// The next packet, `None` at the end.
    pub fn next_packet(&mut self) -> Option<Result<Packet, String>> {
        let mut packet = ff::Packet::empty();
        match packet.read(&mut self.input) {
            Ok(()) => Some(Ok(Packet { stream: packet.stream(), packet })),
            Err(ff::Error::Eof) => None,
            Err(e) => Some(Err(err(e))),
        }
    }

    /// Seek every stream to the key frame at or before `time` (100 ns).
    pub fn seek(&mut self, time: i64) -> Result<(), String> {
        let ts = time / 10;
        self.input.seek(ts, ..ts.saturating_add(1)).map_err(err)
    }

    /// A decoder for video stream `index`.
    pub fn video_decoder(&self, index: usize) -> Result<VideoDecoder, String> {
        let s = self.input.stream(index).ok_or("no such stream")?;
        has_decoder(s.parameters().id())?;
        let mut ctx = ff::codec::Context::from_parameters(s.parameters()).map_err(err)?;
        // One thread decodes no heavy 4K picture in its time (D1660). Each
        // thread more keeps a picture back, so a small one has none.
        if self.streams.get(index).is_some_and(|s| u64::from(s.width) * u64::from(s.height) > SMALL_PICTURE) {
            let count = std::thread::available_parallelism().map_or(1, |n| n.get().min(DECODER_THREADS));
            ctx.set_threading(ff::threading::Config {
                count,
                ..ff::threading::Config::kind(ff::threading::Type::Frame)
            });
        }
        let dec = ctx.decoder().video().map_err(err)?;
        Ok(VideoDecoder { dec, tb: s.time_base(), scaler: None, rate: s.avg_frame_rate() })
    }

    /// A decoder for audio stream `index`.
    pub fn audio_decoder(&self, index: usize) -> Result<AudioDecoder, String> {
        let s = self.input.stream(index).ok_or("no such stream")?;
        has_decoder(s.parameters().id())?;
        let ctx = ff::codec::Context::from_parameters(s.parameters()).map_err(err)?;
        let dec = ctx.decoder().audio().map_err(err)?;
        Ok(AudioDecoder { dec, tb: s.time_base(), resampler: None, skip: 0 })
    }
}

/// The pixels of a picture that one thread decodes alone.
const SMALL_PICTURE: u64 = 1280 * 720;
const DECODER_THREADS: usize = 6;

/// Have `ctx` turn YUV into RGB by the matrix and the range that `f` says it
/// has. One that says nothing is BT.709 when it is higher than 576 lines, else
/// BT.601, as Media Foundation takes it. swscale alone takes BT.601 for all.
fn set_matrix(ctx: &mut scaling::Context, f: &ff::frame::Video) {
    use ff::color::{Range, Space};
    let matrix = match f.color_space() {
        Space::BT709 => ff::ffi::SWS_CS_ITU709,
        Space::BT2020NCL | Space::BT2020CL => ff::ffi::SWS_CS_BT2020,
        Space::SMPTE240M => ff::ffi::SWS_CS_SMPTE240M,
        Space::FCC => ff::ffi::SWS_CS_FCC,
        Space::BT470BG | Space::SMPTE170M => ff::ffi::SWS_CS_ITU601,
        _ if f.height() > 576 => ff::ffi::SWS_CS_ITU709,
        _ => ff::ffi::SWS_CS_ITU601,
    };
    let full = i32::from(f.color_range() == Range::JPEG);
    const ONE: i32 = 1 << 16;
    // SAFETY: the pointer is only used below, while `ctx` lives.
    let raw = unsafe { ctx.as_mut_ptr() };
    // SAFETY: it takes any number, and gives a table of swscale's own that stays.
    let table = unsafe { ff::ffi::sws_getCoefficients(matrix) };
    // SAFETY: both are valid, and it copies what it needs of the table.
    unsafe { ff::ffi::sws_setColorspaceDetails(raw, table, full, table, 1, 0, ONE, ONE) };
}

/// A video stream's decoder and its conversion to the output format.
pub struct VideoDecoder {
    dec: ff::decoder::Video,
    tb: ff::Rational,
    rate: ff::Rational,
    scaler: Option<(Pixel, u32, u32, Pixel, scaling::Context)>,
}

impl std::fmt::Debug for VideoDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoDecoder").finish_non_exhaustive()
    }
}

impl VideoDecoder {
    pub fn send(&mut self, p: &Packet) -> Result<(), String> {
        self.dec.send_packet(&p.packet).map_err(err)
    }

    pub fn send_eof(&mut self) -> Result<(), String> {
        self.dec.send_eof().map_err(err)
    }

    /// Drop what the decoder holds (after a seek).
    pub fn flush(&mut self) {
        self.dec.flush();
    }

    /// The next decoded frame in `format`, `None` when the decoder needs
    /// more packets (or has ended).
    pub fn receive(&mut self, format: PixelFormat) -> Option<Frame> {
        let mut f = ff::frame::Video::empty();
        self.dec.receive_frame(&mut f).ok()?;
        let (w, h) = (f.width(), f.height());
        let want = format.ff();
        let fresh =
            !matches!(&self.scaler, Some((s, sw, sh, o, _)) if *s == f.format() && *sw == w && *sh == h && *o == want);
        if fresh {
            let mut ctx = scaling::Context::get(f.format(), w, h, want, w, h, scaling::Flags::BILINEAR).ok()?;
            if matches!(format, PixelFormat::Rgb32 | PixelFormat::Argb32) {
                set_matrix(&mut ctx, &f);
            }
            self.scaler = Some((f.format(), w, h, want, ctx));
        }
        let (.., ctx) = self.scaler.as_mut()?;
        let mut out = ff::frame::Video::empty();
        ctx.run(&f, &mut out).ok()?;
        let data = pack(&out, format, w, h);
        let pts = f.timestamp().unwrap_or(0);
        let duration = if self.rate.numerator() > 0 {
            (10_000_000i64 * i64::from(self.rate.denominator())) / i64::from(self.rate.numerator())
        } else {
            to_hns(f.packet().duration, self.tb)
        };
        Some(Frame { data, time: to_hns(pts, self.tb), duration })
    }
}

/// The planes of `f` packed without padding.
fn pack(f: &ff::frame::Video, format: PixelFormat, w: u32, h: u32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut out = Vec::with_capacity(format.frame_size(w as u32, h as u32));
    let mut copy = |plane: usize, row: usize, rows: usize| {
        let stride = f.stride(plane);
        let d = f.data(plane);
        for y in 0..rows {
            out.extend_from_slice(&d[y * stride..y * stride + row]);
        }
    };
    match format {
        PixelFormat::Nv12 => {
            copy(0, w, h);
            copy(1, 2 * w.div_ceil(2), h.div_ceil(2));
        }
        PixelFormat::I420 => {
            copy(0, w, h);
            copy(1, w.div_ceil(2), h.div_ceil(2));
            copy(2, w.div_ceil(2), h.div_ceil(2));
        }
        PixelFormat::Yuy2 => copy(0, w.div_ceil(2) * 4, h),
        PixelFormat::Rgb32 | PixelFormat::Argb32 => copy(0, w * 4, h),
    }
    out
}

/// An audio stream's decoder and its conversion to interleaved samples.
pub struct AudioDecoder {
    dec: ff::decoder::Audio,
    tb: ff::Rational,
    resampler: Option<(SampleFormat, resampling::Context)>,
    /// The samples of each channel that are still to be left out.
    skip: usize,
}

impl std::fmt::Debug for AudioDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioDecoder").finish_non_exhaustive()
    }
}

impl AudioDecoder {
    /// A decoder for the packets that `format` describes. It gives as many
    /// frames of the codec as there are in the packets. The first one only
    /// starts the overlap and is left out; the last one comes at the end
    /// (D1602).
    pub fn for_packets(format: &PacketFormat) -> Result<AudioDecoder, String> {
        ff::util::log::set_level(ff::util::log::Level::Quiet);
        let id = match format.codec {
            PacketCodec::WmaV2 => ff::codec::Id::WMAV2,
            PacketCodec::WmaPro => ff::codec::Id::WMAPRO,
        };
        let small = |n: u32, what: &str| i32::try_from(n).map_err(|_| format!("{what} {n} is too large"));
        let rate = small(format.sample_rate, "the sample rate")?;
        let align = small(format.block_align, "the block alignment")?;
        let extra = small(format.extra.len() as u32, "the codec's data")?;
        let codec = ff::codec::decoder::find(id).ok_or_else(|| format!("no decoder for {id:?}"))?;
        let mut ctx = ff::codec::Context::new_with_codec(codec);
        // SAFETY: the pointer is only used below, while `ctx` lives.
        let raw = unsafe { ctx.as_mut_ptr() };
        if raw.is_null() {
            return Err("no memory for a decoder".into());
        }
        // FFmpeg reads a little past the end of what it parses.
        let room = format.extra.len() + ff::ffi::AV_INPUT_BUFFER_PADDING_SIZE as usize;
        // SAFETY: av_mallocz takes any size; NULL is checked below.
        let data = unsafe { ff::ffi::av_mallocz(room) }.cast::<u8>();
        if data.is_null() {
            return Err("no memory for the codec's data".into());
        }
        // SAFETY: `data` is a new block of at least `extra.len()` bytes.
        unsafe { std::ptr::copy_nonoverlapping(format.extra.as_ptr(), data, format.extra.len()) };
        // SAFETY: `raw` is the context that `ctx` owns, not opened yet, and
        // nothing else refers to it.
        let c = unsafe { &mut *raw };
        // The context frees it.
        c.extradata = data;
        c.extradata_size = extra;
        c.sample_rate = rate;
        c.bit_rate = i64::from(format.bytes_per_second) * 8;
        c.block_align = align;
        // Else FFmpeg leaves out two frames of WMA v2.
        c.flags2 |= ff::ffi::AV_CODEC_FLAG2_SKIP_MANUAL;
        // SAFETY: the layout is the context's own, empty in a new one.
        unsafe { ff::ffi::av_channel_layout_default(&mut c.ch_layout, i32::from(format.channels)) };
        let dec = ctx.decoder().audio().map_err(err)?;
        if dec.channels() != format.channels {
            return Err(format!("the codec's data say {} channels, the format {}", dec.channels(), format.channels));
        }
        // FFmpeg's WMA Pro leaves its first frame out itself.
        let skip = if format.codec == PacketCodec::WmaV2 { dec.delay() / 2 } else { 0 };
        Ok(AudioDecoder { dec, tb: ff::Rational::new(1, rate.max(1)), resampler: None, skip })
    }

    pub fn send(&mut self, p: &Packet) -> Result<(), String> {
        self.dec.send_packet(&p.packet).map_err(err)
    }

    pub fn send_eof(&mut self) -> Result<(), String> {
        self.dec.send_eof().map_err(err)
    }

    pub fn flush(&mut self) {
        self.dec.flush();
    }

    /// The next decoded frame as interleaved `format` samples at the
    /// stream's rate and channels, `None` when it needs more packets.
    pub fn receive(&mut self, format: SampleFormat) -> Option<Frame> {
        let mut f = ff::frame::Audio::empty();
        self.dec.receive_frame(&mut f).ok()?;
        let want = match format {
            SampleFormat::S16 => Sample::I16(SampleType::Packed),
            SampleFormat::F32 => Sample::F32(SampleType::Packed),
        };
        if !matches!(&self.resampler, Some((s, _)) if *s == format) {
            // The standard layout of the frame's channel count: a decoder
            // may leave the order unspecified (wmav2 does), which the
            // resampler refuses.
            let layout = ff::ChannelLayout::default(i32::from(f.channels()));
            let ctx = resampling::Context::get(f.format(), layout, f.rate(), want, layout, f.rate()).ok()?;
            self.resampler = Some((format, ctx));
        }
        let (_, ctx) = self.resampler.as_mut()?;
        let mut out = ff::frame::Audio::empty();
        f.set_channel_layout(ff::ChannelLayout::default(i32::from(f.channels())));
        ctx.run(&f, &mut out).ok()?;
        let frame = usize::from(out.channels()) * if format == SampleFormat::S16 { 2 } else { 4 };
        let skip = self.skip.min(out.samples());
        self.skip -= skip;
        let data = out.data(0)[skip * frame..out.samples() * frame].to_vec();
        let pts = f.timestamp().unwrap_or(0);
        let duration = if f.rate() > 0 { f.samples() as i64 * 10_000_000 / i64::from(f.rate()) } else { 0 };
        Some(Frame { data, time: to_hns(pts, self.tb), duration })
    }
}
