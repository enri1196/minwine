// level: crt
// link: ntdll
// LZNT1 in ntdll (D1165, D1166), as far as Wine has it and agrees with the
// rules there. The streams are generated from the grammar of [MS-XCA].

#include "m11_b_p03_lznt1.h"

NT(NTSTATUS) RtlGetCompressionWorkSpaceSize(USHORT, ULONG *, ULONG *);
NT(NTSTATUS) RtlCompressBuffer(USHORT, UCHAR *, ULONG, UCHAR *, ULONG, ULONG, ULONG *, void *);
NT(NTSTATUS) RtlDecompressBuffer(USHORT, UCHAR *, ULONG, UCHAR *, ULONG, ULONG *);
NT(NTSTATUS) RtlDecompressFragment(USHORT, UCHAR *, ULONG, UCHAR *, ULONG, ULONG, ULONG *, void *);

static UCHAR out[0x5000], packed[0x5000], work[0x20000];
static Stream s;

// Of a word behind u bytes.
static ULONG longest(ULONG u) {
    return (1u << (16 - width(u))) + 2;
}

// The status, the size, and whether these are the stream's first bytes.
static void unpack(const char *name, ULONG n, ULONG len, ULONG room) {
    ULONG size = 0;
    memset(out, 0xEE, sizeof out);
    NTSTATUS status = RtlDecompressBuffer(2, out, room, s.packed, len, &size);
    printf("%s %lu: %08lx, %lu bytes, %s\n", name, n, status, size,
           status ? "refused" : !memcmp(out, s.data, size) && out[size] == 0xEE ? "right" : "WRONG");
}

static void widths(void) {
    // Each width of the displacement at the first and at the last place that
    // has it, with the longest reach and the longest length.
    for (ULONG d = 4; d <= 12; d++) {
        ULONG ends[2] = {d == 4 ? 1 : (1u << (d - 1)) + 1, d == 12 ? 4093 : 1u << d};
        for (int i = 0; i < 2; i++) {
            ULONG left = 0x1000 - ends[i], length = longest(ends[i]);
            memset(&s, 0, sizeof s);
            start_chunk(&s);
            advance(&s, ends[i]);
            word(&s, ends[i], length < left ? length : left);
            finish_chunk(&s, 1 << 15);
            printf("%lu bits, ", d);
            unpack("after", ends[i], s.len, sizeof out);
        }
    }
}

static void grammar(void) {
    memset(&s, 0, sizeof s);
    plain_chunk(&s, 0x1000);
    unpack("Uncompressed_chunk", s.size, s.len, sizeof out);
    for (ULONG n = 1; n <= 9; n += 4) {
        memset(&s, 0, sizeof s);
        start_chunk(&s);
        for (ULONG i = 0; i < n; i++)
            literal(&s, (UCHAR)(0x80 + i));
        finish_chunk(&s, 1 << 15);
        unpack("Flag_group of literals", n, s.len, sizeof out);
    }
    memset(&s, 0, sizeof s);
    compressed_chunk(&s, 0x1000);
    plain_chunk(&s, 0x1000);
    compressed_chunk(&s, 1234);
    unpack("Buffer of chunks", 3, s.len, sizeof out);
    ULONG len = s.len;
    s.len += 2; // End_of_buffer
    plain_chunk(&s, 50);
    unpack("End_of_buffer and more", s.len - len, s.len, sizeof out);
}

// The same three chunks, cut off after every byte.
static void cut(void) {
    ULONG refused = 0, len;
    memset(&s, 0, sizeof s);
    compressed_chunk(&s, 0x1000);
    compressed_chunk(&s, 0x1000);
    compressed_chunk(&s, 77);
    for (len = 0; len <= s.len; len++) {
        ULONG size = 0;
        if (RtlDecompressBuffer(2, out, sizeof out, s.packed, len, &size))
            refused++;
        else
            unpack("cut", s.len - len, len, sizeof out);
    }
    printf("refused: all but %lu\n", len - refused);
}

static void rooms(void) {
    memset(&s, 0, sizeof s);
    start_chunk(&s);
    for (int i = 0; i < 19; i++)
        literal(&s, (UCHAR)(i * 13));
    finish_chunk(&s, 1 << 15);
    for (ULONG room = 0; room <= 20; room += 4)
        unpack("literals into", room, s.len, room);
}

static void round_trips(void) {
    static const ULONG sizes[] = {1, 0xFFF, 0x1000, 0x1001, 0x1FFF, 0x2000, 0x2001};
    ULONG size, back, wrong = 0;
    for (int i = 0; i < 0x2001; i++)
        s.data[i] = i / 0x1000 == 1 ? (UCHAR)lcg(256) : (UCHAR)(lcg(4) + i / 100);
    for (int i = 0; i < 7; i++) {
        ULONG n = sizes[i];
        NTSTATUS a = RtlCompressBuffer(2, s.data, n, packed, sizeof packed, 0x1000, &size, work);
        NTSTATUS b = RtlDecompressBuffer(2, out, sizeof out, packed, size, &back);
        printf("round trip of %lu: %08lx %08lx %s\n", n, a, b, back == n && !memcmp(out, s.data, n) ? "right" : "WRONG");
    }
    RtlCompressBuffer(2, s.data, 0x2000, packed, sizeof packed, 0x1000, &size, work);
    for (ULONG offset = 0; offset < 0x2000; offset += 371)
        for (ULONG room = 1; room < 0x2100; room += 997) {
            ULONG want = min(room, 0x2000 - offset);
            wrong += RtlDecompressFragment(2, out, room, packed, size, offset, &back, work) != 0 || back != want ||
                     memcmp(out, s.data + offset, want);
        }
    printf("fragments that are wrong: %lu\n", wrong);
    printf("no room: %08lx\n", RtlCompressBuffer(2, s.data + 0x1000, 0x1000, packed, 1000, 0x1000, &size, work));
}

int main(void) {
    static const USHORT formats[] = {0, 1, 9, 200};
    ULONG a = 0, b = 0;
    for (int i = 0; i < 4; i++) {
        USHORT f = formats[i];
        printf("format %d: %08lx", f, RtlGetCompressionWorkSpaceSize(f, &a, &b));
        printf(" %08lx", RtlCompressBuffer(f, out, 9, packed, 99, 0x1000, &a, work));
        printf(" %08lx", RtlDecompressBuffer(f, out, 99, packed, 9, &a));
        printf(" %08lx\n", RtlDecompressFragment(f, out, 99, packed, 9, 0, &a, work));
    }
    for (USHORT engine = 0; engine < 0x200; engine += 0x100)
        printf("work space: %08lx, some %d\n", RtlGetCompressionWorkSpaceSize(2 | engine, &a, &b), a && b);
    grammar();
    widths();
    cut();
    rooms();
    round_trips();
    return 0;
}
