//! Decoders for sound in packets without a container (D1602): xWMA's, which
//! `wmadmod.dll` decodes for a program. The caller's thread decodes, which is
//! an audio engine's: a packet takes a small part of a pass, and there is no
//! other thread to wait for.

use mfcore::wma;
use sys::media::{AudioDecoder, Packet, PacketCodec, PacketFormat, SampleFormat};

/// The largest packet, which is more than a `WAVEFORMATEX` can say.
pub const MAX_PACKET: u64 = 1 << 20;

/// One stream's decoder.
#[derive(Debug)]
pub struct Packets {
    format: PacketFormat,
    decoder: AudioDecoder,
    /// Decoded and not received yet, from `at` on.
    out: Vec<u8>,
    at: usize,
    /// The bytes of a frame in `out`.
    frame: usize,
}

impl Packets {
    pub fn new(f: &wma::Format, extra: Vec<u8>) -> Result<Packets, String> {
        if !wma::decodes(f) {
            return Err(format!("no decoder for {f:?}"));
        }
        let codec = if f.tag == wma::WMAUDIO3 { PacketCodec::WmaPro } else { PacketCodec::WmaV2 };
        let format = PacketFormat {
            codec,
            sample_rate: f.rate,
            channels: f.channels as u16,
            bytes_per_second: f.bytes_per_second,
            block_align: f.block_align,
            extra,
        };
        let decoder = AudioDecoder::for_packets(&format)?;
        Ok(Packets { format, decoder, out: Vec::new(), at: 0, frame: 1 })
    }

    /// Decode `packet`, or the stream's end when it is empty. An error is a
    /// packet that gave nothing; the next one goes on.
    pub fn send(&mut self, packet: &[u8], format: SampleFormat) -> Result<(), String> {
        self.out.drain(..self.at);
        self.at = 0;
        let sample = if format == SampleFormat::S16 { 2 } else { 4 };
        self.frame = sample * usize::from(self.format.channels);
        let sent = if packet.is_empty() { self.decoder.send_eof() } else { self.decoder.send(&Packet::of(packet)) };
        while let Some(f) = self.decoder.receive(format) {
            self.out.extend_from_slice(&f.data);
        }
        sent
    }

    /// The next decoded bytes, whole frames and at most `most` of them.
    pub fn next(&self, most: u64) -> &[u8] {
        let left = &self.out[self.at..];
        let most = usize::try_from(most).unwrap_or(usize::MAX) / self.frame * self.frame;
        &left[..left.len().min(most)]
    }

    /// The program has the first `n` bytes of [`Packets::next`].
    pub fn taken(&mut self, n: usize) {
        self.at = (self.at + n).min(self.out.len());
    }

    /// Another stream of the same format begins. The decoder is a new one, so
    /// that each start gives the same sound: FFmpeg's own flush leaves out the
    /// first frames after it.
    pub fn restart(&mut self) -> Result<(), String> {
        self.decoder = AudioDecoder::for_packets(&self.format)?;
        self.out.clear();
        self.at = 0;
        Ok(())
    }
}
