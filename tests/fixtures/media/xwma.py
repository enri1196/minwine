"""Packs frames of FFmpeg's wmav2 encoder as xWMA (D1602).

    python3 xwma.py FRAMES RATE CHANNELS BYTES_PER_SECOND BLOCK_ALIGN OUT.xwma

FFmpeg's encoder writes one frame per packet and says so in the codec's own
data. An xWMA file has no such data: its frames follow each other across the
packets (the "bit reservoir") and each block says how long it is. So a patched
encoder writes the frames alone to a file, each as its count of bits (a 32-bit
number) and its bytes, and this puts them into packets as FFmpeg's decoder
(`wma_decode_superframe`) reads them. README.md has the patch.
"""

import math
import struct
import sys


def frames_of(data):
    at, frames = 0, []
    while at < len(data):
        bits, = struct.unpack_from('<I', data, at)
        size = (bits + 7) // 8
        frame = data[at + 4:at + 4 + size]
        frames.append(''.join(f'{b:08b}' for b in frame)[:bits])
        at += 4 + size
    return frames


def pack(frames, rate, channels, bytes_per_second, block_align):
    """The packets, and how many frames are whole after each."""
    frame_len = 2048 if rate > 22050 else 1024 if rate > 16000 else 512
    # `byte_offset_bits` and `nb_block_sizes` of `ff_wma_init`, flags2 = 31.
    bits_per_sample = bytes_per_second * 8 / (channels * rate)
    offset_bits = int(math.log2(int(bits_per_sample * frame_len / 8 + 0.5))) + 2 + 3
    sizes = 4 + (2 if bytes_per_second * 8 // channels >= 32000 else 0)
    sizes = min(sizes, int(math.log2(frame_len)) - 7) + 1
    length = '0' * (int(math.log2(sizes - 1)) + 1)  # The longest block.

    packets, whole, done, rest = [], [], 0, ''
    frames = list(frames)
    while frames or rest:
        room = block_align * 8 - 8 - offset_bits
        assert len(rest) <= room, 'a frame longer than a packet'
        body, count, first = rest, int(bool(rest)), True
        spanned, rest = len(rest), ''
        while frames and len(body) < room:
            # A packet's first new frame says the lengths of three blocks.
            body += (length * 3 if first else length) + frames.pop(0)
            first = False
            if len(body) <= room:
                count += 1
            else:
                body, rest = body[:room], body[room:]
        done += count
        # FFmpeg takes one off when no frame was cut before.
        head = f'{len(packets) % 16:04b}{count + (not spanned):04b}{spanned:0{offset_bits}b}'
        bits = (head + body).ljust(block_align * 8, '0')
        packets.append(int(bits, 2).to_bytes(block_align, 'big'))
        whole.append(done)
    return packets, [n * frame_len * channels * 2 for n in whole]


def chunk(name, data):
    return name + struct.pack('<I', len(data)) + data + b'\0' * (len(data) % 2)


def main():
    source, rate, channels, bytes_per_second, block_align, out = sys.argv[1:]
    rate, channels = int(rate), int(channels)
    bytes_per_second, block_align = int(bytes_per_second), int(block_align)
    with open(source, 'rb') as f:
        frames = frames_of(f.read())
    packets, decoded = pack(frames, rate, channels, bytes_per_second, block_align)
    fmt = struct.pack('<HHIIHHH', 0x161, channels, rate, bytes_per_second, block_align, 16, 0)
    body = b'XWMA' + chunk(b'fmt ', fmt)
    body += chunk(b'dpds', b''.join(struct.pack('<I', n) for n in decoded))
    body += chunk(b'data', b''.join(packets))
    with open(out, 'wb') as f:
        f.write(b'RIFF' + struct.pack('<I', len(body)) + body)
    print(len(frames), 'frames', len(packets), 'packets', decoded)


if __name__ == '__main__':
    main()
