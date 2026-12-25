// level: crt
// link: ntdll
// ntdll's compression where Wine lacks it or differs from phnt, [MS-XCA] or
// the rules of D1275 and D1276 (oracle = no): XPRESS with and without Huffman
// codes, the statuses, LZNT1 words without room, and fragments of short
// chunks. Self-checking.

#include "m11_b_p03_lznt1.h"

NT(NTSTATUS) RtlGetCompressionWorkSpaceSize(USHORT, ULONG *, ULONG *);
NT(NTSTATUS) RtlCompressBuffer(USHORT, UCHAR *, ULONG, UCHAR *, ULONG, ULONG, ULONG *, void *);
NT(NTSTATUS) RtlDecompressBuffer(USHORT, UCHAR *, ULONG, UCHAR *, ULONG, ULONG *);
NT(NTSTATUS) RtlDecompressBufferEx(USHORT, UCHAR *, ULONG, UCHAR *, ULONG, ULONG *, void *);
NT(NTSTATUS) RtlDecompressFragment(USHORT, UCHAR *, ULONG, UCHAR *, ULONG, ULONG, ULONG *, void *);

#define INVALID ((NTSTATUS)0xC000000D)
#define NOT_SUPPORTED ((NTSTATUS)0xC00000BB)
#define UNSUPPORTED ((NTSTATUS)0xC000025F)
#define BAD ((NTSTATUS)0xC0000242)
#define TOO_SMALL ((NTSTATUS)0xC0000023)
#define ALL_ZEROS ((NTSTATUS)0x00000117)

#define SIZE 150000
static UCHAR data[SIZE], packed[2 * SIZE], out[SIZE + 16];

static void round_trip(const char *kind, int format, int len) {
    static const char *names[] = {"LZNT1", "XPRESS", "XPRESS_HUFF"};
    char name[80];
    for (int engine = 0; engine < 0x200; engine += 0x100) {
        ULONG a, b, size = 0, back = 0;
        int ok = !RtlGetCompressionWorkSpaceSize(format | engine, &a, &b);
        void *work = malloc(a);
        ok &= !RtlCompressBuffer(format | engine, data, len, packed, sizeof packed, 4096, &size, work);
        free(work);
        memset(out, 0x11, sizeof out);
        work = malloc(b);
        ok &= !RtlDecompressBufferEx(format, out, len, packed, size, &back, work);
        free(work);
        ok &= back == (ULONG)len && !memcmp(out, data, len) && out[len] == 0x11;
        ok &= RtlCompressBuffer(format | engine, data, len, packed, size - 1, 4096, &back, NULL) == TOO_SMALL;
        sprintf(name, "%s, %s%s", names[format - 2], kind, engine ? ", maximum" : "");
        check(name, ok);
        if (kind[0] == 't')
            check("it is smaller", size < (ULONG)len / 2);
    }
}

static Stream s;

// A compressed chunk into every smaller room: what ends inside a word is
// refused, and literals are cut.
static void rooms(void) {
    int ok = 1, literals = 0, refused = 0;
    start_chunk(&s);
    for (ULONG i = 0; i < 10; i++)
        literal(&s, (UCHAR)(i * i));
    word(&s, 7, 25);
    for (ULONG i = 0; i < 10; i++)
        literal(&s, (UCHAR)(i * 3));
    word(&s, 40, 4);
    finish_chunk(&s, 1 << 15);
    for (ULONG room = 0; room <= s.size; room++) {
        ULONG size = 0;
        int inside = (room > 10 && room < 35) || (room > 45 && room < 49);
        NTSTATUS status = RtlDecompressBuffer(2, out, room, s.packed, s.len, &size);
        ok &= inside ? status == BAD : !status && size == room && !memcmp(out, s.data, room);
        refused += inside;
        literals += !inside;
    }
    check("LZNT1, every smaller room", ok && refused == 27 && literals == 23);
}

// Every hundredth offset and more into a full chunk and a short one.
static void fragments(int plain) {
    ULONG size;
    int ok = 1;
    memset(&s, 0, sizeof s);
    compressed_chunk(&s, 0x1000);
    if (plain)
        plain_chunk(&s, 600);
    else
        compressed_chunk(&s, 600);
    for (ULONG offset = 0; offset < 0x3000; offset += 100) {
        memset(out, 0xEE, 0x3000);
        NTSTATUS status = RtlDecompressFragment(2, out, 0x3000, s.packed, s.len, offset, &size, packed);
        if (plain && offset < 0x2000) {
            ok &= status == BAD;
            continue;
        }
        // Behind the short chunk's data are zeroes up to its 4096 bytes.
        ULONG want = offset >= 0x2000 ? 0 : (offset >= s.size ? 0x2000 : s.size) - offset;
        ok &= !status && size == want && !memcmp(out, s.data + offset, want) && out[want] == 0xEE;
    }
    check(plain ? "fragments, a short plain chunk" : "fragments, a short compressed chunk", ok);
}

// 'x' and a match of 70000 at the distance 1, whose length needs the form
// with 32 bits: the codes are 0 for 'x', 10 for the end, 11 for the match.
static void long_match(void) {
    static UCHAR in[256 + 12] = {[0x78 / 2] = 1, [128] = 2, [128 + 7] = 2 << 4};
    static const UCHAR tail[] = {0x00, 0x70, 0, 0, 0xFF, 0, 0, 0x6D, 0x11, 1, 0};
    ULONG size = 0;
    memcpy(in + 256, tail, sizeof tail);
    int ok = !RtlDecompressBufferEx(4, out, 70001, in, 256 + sizeof tail, &size, NULL) && size == 70001;
    for (ULONG i = 0; i < size; i++)
        ok &= out[i] == 'x';
    memset(in + 256 + 7, 0xFF, 4);
    ok &= RtlDecompressBufferEx(4, out, 70001, in, 256 + sizeof tail, &size, NULL) == BAD;
    check("XPRESS_HUFF, a length of 32 bits", ok);
}

int main(void) {
    ULONG size = 0xdead, a, b;
    int ok;
    for (int format = 2; format <= 4; format++) {
        for (int i = 0; i < SIZE; i++)
            data[i] = "text, with words "[(i * (i / 1000 + 1)) % 17];
        round_trip("text", format, SIZE);
        round_trip("text of 64 K", format, 0x10000);
        for (int i = 0; i < SIZE; i++)
            data[i] = lcg(256);
        round_trip("noise", format, SIZE);
        round_trip("one byte", format, 1);
        memset(data, 'x', SIZE);
        round_trip("the same byte", format, SIZE);
        memset(data, 0, SIZE);
        check("zeroes", RtlCompressBuffer(format, data, 5000, packed, 5000, 4096, &size, NULL) == ALL_ZEROS &&
                            !RtlDecompressBufferEx(format, out, 5000, packed, size, &a, NULL) && a == 5000);
    }
    size = 0xdead;
    ok = 1;
    for (int f = 0x100; f <= 0x204; f += 2)
        ok &= RtlDecompressBuffer((USHORT)f, out, 9, packed, 9, &size) == UNSUPPORTED &&
              RtlDecompressBufferEx((USHORT)f, out, 9, packed, 9, &size, NULL) == UNSUPPORTED &&
              RtlDecompressFragment((USHORT)f, out, 9, packed, 9, 0, &size, packed) == UNSUPPORTED;
    check("decompression takes no engine", ok && size == 0xdead);
    check("engines", RtlCompressBuffer(0x202, data, 9, packed, 99, 4096, &size, NULL) == NOT_SUPPORTED &&
                         RtlGetCompressionWorkSpaceSize(0x204, &a, &b) == NOT_SUPPORTED && size == 0xdead);
    check("formats",
          RtlDecompressBufferEx(0, out, 9, packed, 9, &size, NULL) == INVALID &&
              RtlDecompressBufferEx(9, out, 9, packed, 9, &size, NULL) == UNSUPPORTED &&
              RtlDecompressBuffer(4, out, 9, packed, 9, &size) == UNSUPPORTED &&
              RtlDecompressFragment(3, out, 9, packed, 9, 0, &size, packed) == UNSUPPORTED && size == 0xdead);

    // The example of [MS-XCA] section 3.1.
    static UCHAR example[] = {0xff, 0xff, 0xff, 0x1f, 'a', 'b', 'c', 0x17, 0, 0x0f, 0xff, 0x26, 1};
    ok = !RtlDecompressBuffer(3, out, 300, example, sizeof example, &size) && size == 300;
    for (int i = 0; i < 300; i++)
        ok &= out[i] == 'a' + i % 3;
    check("the specification's XPRESS example", ok);
    check("XPRESS, no room", RtlDecompressBuffer(3, out, 299, example, sizeof example, &size) == BAD);
    check("XPRESS, cut", RtlDecompressBuffer(3, out, 300, example, sizeof example - 1, &size) == BAD);
    example[7] = 0x1f;
    check("XPRESS, too far back", RtlDecompressBuffer(3, out, 300, example, sizeof example, &size) == BAD);

    rooms();
    fragments(0);
    fragments(1);
    long_match();
    return finish();
}
