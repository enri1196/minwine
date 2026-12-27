// level: crt
// link: ntdll
// cflags: -fms-extensions
// ntdll's compression where Wine lacks it or differs from phnt, [MS-XCA] or
// the rules of D1275 and D1276 (oracle = no): XPRESS with and without Huffman
// codes, the statuses, LZNT1 words without room, and fragments of short
// chunks. Self-checking; run r1 of the wave probes has the rules that this
// says are its. Every call gets a work space, which Windows writes to without
// a check.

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

#define INVALID_USER_BUFFER ((NTSTATUS)0xC00000E8)

static UCHAR work[0x80000]; // more than any format's

#define SIZE 150000
static UCHAR data[SIZE], packed[2 * SIZE], out[SIZE + 16];

static void round_trip(const char *kind, int format, int len) {
    static const char *names[] = {"LZNT1", "XPRESS", "XPRESS_HUFF"};
    char name[80];
    for (int engine = 0; engine < 0x200; engine += 0x100) {
        // XPRESS_HUFF's maximum engine raises in a 64-bit Windows (run r1).
        if (engine && format == 4)
            break;
        ULONG a = 0, b = 0, size = 0, back = 0;
        int ok = !RtlGetCompressionWorkSpaceSize(format | engine, &a, &b) && a <= sizeof work && b <= sizeof work;
        ok &= !RtlCompressBuffer(format | engine, data, len, packed, sizeof packed, 4096, &size, work);
        memset(out, 0x11, sizeof out);
        ok &= !RtlDecompressBufferEx(format, out, len, packed, size, &back, work);
        ok &= back == (ULONG)len && !memcmp(out, data, len) && out[len] == 0x11;
        // A chunk of LZNT1 may still fit as it is.
        if (format != 2)
            ok &= RtlCompressBuffer(format | engine, data, len, packed, size - 1, 4096, &back, work) == TOO_SMALL;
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
    // Run r1's: which errors store a size of 0.
    ULONG size = 0xdead;
    ok = RtlDecompressBuffer(2, out, 20, s.packed, s.len, &size) == BAD && !size;
    size = 0xdead;
    ok &= RtlDecompressBuffer(2, out, 100, s.packed, 1, &size) == BAD && !size;
    check("LZNT1, the size of an error", ok);
}

// Run r1's: sizes, and what small input becomes.
static void small(void) {
    static const ULONG sizes[][4] = {
        {2, 65568, 32784, 4096}, {0x102, 32, 16, 4096}, {3, 61223, 30611, 0}, {0x103, 393223, 196611, 0},
    };
    int ok = 1;
    ULONG a, b, size;
    for (int i = 0; i < 4; i++)
        ok &= !RtlGetCompressionWorkSpaceSize((USHORT)sizes[i][0], &a, &b) && b == sizes[i][3] &&
              a == sizes[i][sizeof(void *) == 8 ? 1 : 2];
    ok &= !RtlGetCompressionWorkSpaceSize(4, &a, &b);
    ok &= sizeof(void *) == 8 ? a == 166495 && b == 5161 : a == 123575 && b == 5157;
    check("work spaces", ok);
    static UCHAR five[] = {1, 2, 3, 4, 5}, five_packed[] = {5, 0xB0, 0, 1, 2, 3, 4, 5}, zeroes[4097];
    static UCHAR zeroes_packed[] = {3, 0xB0, 2, 0, 0xFC, 0x0F, 1, 0xB0, 0, 1};
    check("LZNT1, a chunk that does not shrink",
          !RtlCompressBuffer(2, five, 5, packed, 100, 4096, &size, work) && size == 8 && !memcmp(packed, five_packed, 8));
    zeroes[4096] = 1;
    check("LZNT1, a chunk of one byte", !RtlCompressBuffer(2, zeroes, 4097, packed, 100, 4096, &size, work) &&
                                            size == 10 && !memcmp(packed, zeroes_packed, 10));
    check("LZNT1, nothing", RtlCompressBuffer(2, five, 0, packed, 100, 4096, &size, work) == ALL_ZEROS && !size);
    size = 0xdead;
    check("XPRESS, too little", RtlCompressBuffer(3, five, 5, packed, 20000, 4096, &size, work) == TOO_SMALL &&
                                    RtlCompressBuffer(3, five, 0, packed, 20000, 4096, &size, work) == TOO_SMALL &&
                                    size == 0xdead);
}

// Every hundredth offset and more into a full chunk and a short one. An
// uncompressed chunk is taken for 4096 bytes when its own reach the offset (run
// r1), so its room here ends where the input does.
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
        ULONG room = plain && offset < s.size ? s.size - offset : 0x3000;
        NTSTATUS status = RtlDecompressFragment(2, out, room, s.packed, s.len, offset, &size, work);
        if (plain && offset >= s.size && offset < 0x2000) {
            ok &= status == BAD;
            continue;
        }
        // Behind the short chunk's data are zeroes up to its 4096 bytes, but
        // right behind it is the end. That is run r1's, with a room of 6 bytes;
        // with this room run 52106714478 answers one of these offsets otherwise,
        // it does not say which nor how, so they are not checked.
        if (offset > s.size && offset < 0x2000)
            continue;
        ULONG want = offset >= 0x2000 || offset == s.size ? 0 : (offset > s.size ? 0x2000 : s.size) - offset;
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
    int ok = !RtlDecompressBufferEx(4, out, 70001, in, 256 + sizeof tail, &size, work) && size == 70001;
    for (ULONG i = 0; i < size; i++)
        ok &= out[i] == 'x';
    memset(in + 256 + 7, 0xFF, 4);
    ok &= RtlDecompressBufferEx(4, out, 70001, in, 256 + sizeof tail, &size, work) == BAD;
    check("XPRESS_HUFF, a length of 32 bits", ok);
}

static void round_trips(void) {
    ULONG size, a;
    for (int format = 2; format <= 4; format++) {
        for (int i = 0; i < SIZE; i++)
            data[i] = "text, with words "[(i * (i / 1000 + 1)) % 17];
        round_trip("text", format, SIZE);
        round_trip("text of 64 K", format, 0x10000);
        for (int i = 0; i < SIZE; i++)
            data[i] = lcg(256);
        round_trip("noise", format, SIZE);
        round_trip("forty bytes", format, 40);
        if (format != 3)
            round_trip("one byte", format, 1);
        memset(data, 'x', SIZE);
        round_trip("the same byte", format, SIZE);
        memset(data, 0, SIZE);
        // Only LZNT1 says so (run r1).
        check("zeroes", RtlCompressBuffer(format, data, 5000, packed, 5000, 4096, &size, work) ==
                                (format == 2 ? ALL_ZEROS : 0) &&
                            !RtlDecompressBufferEx(format, out, 5000, packed, size, &a, work) && a == 5000);
    }
}

static void formats(void) {
    ULONG size, a, b;
    int ok = 1;
    // Any engine beside the format does (run r1).
    for (int e = 0; e <= 0x400; e = e ? 2 * e : 0x100) {
        UCHAR three[] = {3, 0xB0, 0, 'k', 'l', 'm'};
        ok &= !RtlDecompressBuffer((USHORT)(2 | e), out, 9, three, 6, &size) && size == 3 &&
              !RtlDecompressFragment((USHORT)(2 | e), out, 9, three, 6, 1, &size, work) && size == 2 && out[0] == 'l';
    }
    check("decompression passes over the engine", ok);
    size = 0xdead;
    check("engines", RtlCompressBuffer(0x202, data, 9, packed, 99, 4096, &size, work) == NOT_SUPPORTED &&
                         RtlGetCompressionWorkSpaceSize(0x204, &a, &b) == NOT_SUPPORTED && size == 0xdead);
    check("formats",
          RtlDecompressBufferEx(0, out, 9, packed, 9, &size, work) == INVALID &&
              RtlDecompressBufferEx(9, out, 9, packed, 9, &size, work) == UNSUPPORTED &&
              RtlDecompressBuffer(4, out, 9, packed, 9, &size) == INVALID_USER_BUFFER &&
              RtlDecompressFragment(3, out, 9, packed, 9, 0, &size, work) == UNSUPPORTED && size == 0xdead);
}

static void example(void) {
    ULONG size;
    // The example of [MS-XCA] section 3.1.
    static UCHAR packed[] = {0xff, 0xff, 0xff, 0x1f, 'a', 'b', 'c', 0x17, 0, 0x0f, 0xff, 0x26, 1};
    int ok = !RtlDecompressBuffer(3, out, 300, packed, sizeof packed, &size) && size == 300;
    for (int i = 0; i < 300; i++)
        ok &= out[i] == 'a' + i % 3;
    check("the specification's XPRESS example", ok);
    check("XPRESS, no room", RtlDecompressBuffer(3, out, 299, packed, sizeof packed, &size) == BAD);
    check("XPRESS, cut", RtlDecompressBuffer(3, out, 300, packed, sizeof packed - 1, &size) == BAD);
    packed[7] = 0x1f;
    check("XPRESS, too far back", RtlDecompressBuffer(3, out, 300, packed, sizeof packed, &size) == BAD);
}

int main(void) {
    STEP(formats());
    STEP(small());
    STEP(example());
    STEP(rooms());
    STEP(fragments(0));
    STEP(fragments(1));
    // A 32-bit Windows raises an access violation (run 52106714478).
#ifdef _WIN64
    STEP(long_match());
#else
    (void)long_match;
#endif
    STEP(round_trips());
    return finish();
}
