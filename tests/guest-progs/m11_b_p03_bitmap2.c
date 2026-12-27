// level: crt
// link: ntdll
//
// P03 (D1275): the bitmap functions Wine lacks, or where it differs from
// Learn or phnt, self-checking from those two: single bits, ranges, copies,
// interlocked runs, RTL_BITMAP_EX (64-bit processes only) and RtlUdiv128;
// that RtlUniform keeps to the range Learn gives, and RtlRandom moves the
// seed as RtlUniform does (its value may be above MAXLONG, run r1).

#include "m11_b_p03.h"

NT(void) RtlInitializeBitMap(BITMAP32 *, PULONG, ULONG);
NT(void) RtlSetBit(BITMAP32 *, ULONG);
NT(void) RtlClearBit(BITMAP32 *, ULONG);
NT(BOOLEAN) RtlTestBit(BITMAP32 *, ULONG);
NT(ULONG) RtlNumberOfSetBitsInRange(BITMAP32 *, ULONG, ULONG);
NT(ULONG) RtlNumberOfClearBitsInRange(BITMAP32 *, ULONG, ULONG);
NT(ULONG) RtlFindClearBits(BITMAP32 *, ULONG, ULONG);
NT(ULONG) RtlFindSetBits(BITMAP32 *, ULONG, ULONG);
NT(void) RtlInterlockedSetBitRun(BITMAP32 *, ULONG, ULONG);
NT(void) RtlInterlockedClearBitRun(BITMAP32 *, ULONG, ULONG);
NT(void) RtlCopyBitMap(BITMAP32 *, BITMAP32 *, ULONG);
NT(void) RtlExtractBitMap(BITMAP32 *, BITMAP32 *, ULONG, ULONG);
NT(void) RtlSetBits(BITMAP32 *, ULONG, ULONG);
NT(ULONG) RtlFindLongestRunClear(BITMAP32 *, PULONG);
NT(ULONG) RtlFindNextForwardRunClear(BITMAP32 *, ULONG, PULONG);
NT(ULONG) RtlFindLastBackwardRunClear(BITMAP32 *, ULONG, PULONG);
NT(ULONG) RtlFindClearRuns(BITMAP32 *, BITMAP_RUN *, ULONG, BOOLEAN);
NT(ULONG) RtlNumberOfSetBitsUlongPtr(ULONG_PTR);
NT(ULONG64) RtlUdiv128(ULONG64, ULONG64, ULONG64, PULONG64);
NT(ULONG) RtlRandom(PULONG);
NT(ULONG) RtlUniform(PULONG);

static void small(void) {
    ULONG a[3] = {0}, b[3] = {0};
    BITMAP32 x, y;
    RtlInitializeBitMap(&x, a, 80);
    RtlInitializeBitMap(&y, b, 70);
    RtlSetBit(&x, 0);
    RtlSetBit(&x, 37);
    RtlSetBit(&x, 79);
    check("set bit", a[0] == 1 && a[1] == 0x20 && a[2] == 0x8000);
    RtlClearBit(&x, 0);
    check("test bit", RtlTestBit(&x, 37) == 1 && RtlTestBit(&x, 0) == 0 && RtlTestBit(&x, 79) == 1);
    check("counts in a range", RtlNumberOfSetBitsInRange(&x, 37, 43) == 2 && RtlNumberOfSetBitsInRange(&x, 38, 41) == 0 &&
                                   RtlNumberOfClearBitsInRange(&x, 0, 80) == 78);
    check("no such range", RtlNumberOfSetBitsInRange(&x, 0, 81) == ~0u && RtlNumberOfClearBitsInRange(&x, 80, 1) == ~0u &&
                               RtlNumberOfSetBitsInRange(&x, 5, 0) == ~0u);
    check("find no bits", RtlFindClearBits(&x, 0, 21) == 16 && RtlFindSetBits(&x, 0, 80) == 0);
    RtlInterlockedSetBitRun(&x, 30, 40);
    check("interlocked set", a[0] == 0xC0000000 && a[1] == ~0u && a[2] == 0x803F);
    RtlInterlockedClearBitRun(&x, 31, 34);
    check("interlocked clear", a[0] == 0x40000000 && a[1] == 0 && a[2] == 0x803E);
    RtlCopyBitMap(&x, &y, 3);
    check("copy", b[0] == 0 && b[1] == 2 && b[2] == 0x30);
    RtlExtractBitMap(&x, &y, 65, 4);
    check("extract", (b[0] & 0xF) == 0xF && b[1] == 2 && b[2] == 0x30);
    check("bits of a pointer", RtlNumberOfSetBitsUlongPtr((ULONG_PTR)-1) == sizeof(void *) * 8 &&
                                   RtlNumberOfSetBitsUlongPtr(0x111) == 3);
}

static void runs(void) {
    ULONG a[5] = {0}, at = 77;
    BITMAP32 x;
    RtlInitializeBitMap(&x, a, 150);
    // Clear: 0+5, 6+34, 63+3 and 122+28.
    RtlSetBits(&x, 5, 1);
    RtlSetBits(&x, 40, 23);
    RtlSetBits(&x, 66, 56);
    check("longest run", RtlFindLongestRunClear(&x, &at) == 34 && at == 6);
    static const ULONG want[][5] = {{0, 5, 0, 1, 0},    {5, 34, 6, 5, 0},   {26, 14, 26, 21, 6},
                                    {39, 1, 39, 34, 6}, {64, 2, 64, 2, 63}, {140, 10, 140, 19, 122}};
    int next = 1, back = 1;
    for (int i = 0; i < 6; i++) {
        next &= RtlFindNextForwardRunClear(&x, want[i][0], &at) == want[i][1] && at == want[i][2];
        back &= RtlFindLastBackwardRunClear(&x, want[i][0], &at) == want[i][3] && at == want[i][4];
    }
    check("next run", next);
    check("last run", back);
    BITMAP_RUN r[4];
    check("runs", RtlFindClearRuns(&x, r, 4, FALSE) == 4 && r[0].StartingIndex == 0 && r[0].NumberOfBits == 5 &&
                      r[2].StartingIndex == 63 && r[3].NumberOfBits == 28);
    check("longest runs", RtlFindClearRuns(&x, r, 2, TRUE) == 2 && r[0].StartingIndex == 6 && r[0].NumberOfBits == 34 &&
                              r[1].StartingIndex == 122 && r[1].NumberOfBits == 28);
    RtlSetBits(&x, 0, 150);
    check("no run", RtlFindLongestRunClear(&x, &at) == 0 && RtlFindNextForwardRunClear(&x, 0, &at) == 0 &&
                        RtlFindLastBackwardRunClear(&x, 149, &at) == 0 && RtlFindClearRuns(&x, r, 4, TRUE) == 0);
}

static void numbers(void) {
    ULONG64 rest = 0;
    check("divide", RtlUdiv128(0, 100, 7, &rest) == 14 && rest == 2);
    check("divide 128 bits", RtlUdiv128(5, 0, 0x8000000000000000, &rest) == 10 && rest == 0);
    check("divide wide", RtlUdiv128(0xFFFFFFFFFFFFFFFE, 0xFFFFFFFFFFFFFFFF, 0xFFFFFFFFFFFFFFFF, &rest) ==
                             0xFFFFFFFFFFFFFFFF && rest == 0xFFFFFFFFFFFFFFFE);
    check("no remainder wanted", RtlUdiv128(1, 0, 2, NULL) == 0x8000000000000000);
    for (int f = 0; f < 2; f++) {
        ULONG seed = 1, same = 1, seen = 0, low = 1;
        for (int i = 0; i < 1000; i++) {
            ULONG before = seed, r = f ? RtlUniform(&seed) : RtlRandom(&seed);
            low &= (!f || r < 0x7FFFFFFF) && seed != before;
            seen |= r;
            RtlUniform(&same);
            low &= same == seed;
        }
        check(f ? "uniform below MAXLONG, seed moves" : "random, seed moves",
              low && (f ? seen == 0x7FFFFFFF : (seen & 0x7FFFFFFF) == 0x7FFFFFFF));
    }
    ULONG seed = 12345;
    check("uniform, a value of run r1", RtlUniform(&seed) == 0x7FFC9BC1 && seed == 0x7FFC9BC1);
}

#ifdef _WIN64
NT(void) RtlInitializeBitMapEx(BITMAP64 *, PULONG64, ULONG64);
NT(void) RtlSetBitEx(BITMAP64 *, ULONG64);
NT(void) RtlClearBitEx(BITMAP64 *, ULONG64);
NT(BOOLEAN) RtlTestBitEx(BITMAP64 *, ULONG64);
NT(void) RtlSetAllBitsEx(BITMAP64 *);
NT(void) RtlClearAllBitsEx(BITMAP64 *);
NT(void) RtlSetBitsEx(BITMAP64 *, ULONG64, ULONG64);
NT(void) RtlClearBitsEx(BITMAP64 *, ULONG64, ULONG64);
NT(BOOLEAN) RtlAreBitsClearEx(BITMAP64 *, ULONG64, ULONG64);
NT(ULONG64) RtlNumberOfSetBitsEx(BITMAP64 *);
NT(ULONG64) RtlNumberOfClearBitsEx(BITMAP64 *);
NT(ULONG64) RtlFindClearBitsEx(BITMAP64 *, ULONG64, ULONG64);
NT(ULONG64) RtlFindSetBitsEx(BITMAP64 *, ULONG64, ULONG64);
NT(ULONG64) RtlFindClearBitsAndSetEx(BITMAP64 *, ULONG64, ULONG64);
NT(ULONG64) RtlFindSetBitsAndClearEx(BITMAP64 *, ULONG64, ULONG64);

static void extended(void) {
    ULONG64 a[3];
    BITMAP64 x;
    RtlInitializeBitMapEx(&x, a, 130);
    check("ex header", x.SizeOfBitMap == 130 && x.Buffer == a);
    a[2] = 0xAAAAAAAAAAAAAAAA;
    RtlSetAllBitsEx(&x);
    check("ex set all, whole ULONGs", a[0] == ~0ull && a[1] == ~0ull && a[2] == 0xAAAAAAAAFFFFFFFF);
    RtlClearAllBitsEx(&x);
    check("ex clear all", RtlNumberOfSetBitsEx(&x) == 0 && RtlNumberOfClearBitsEx(&x) == 130);
    RtlSetBitEx(&x, 129);
    RtlSetBitsEx(&x, 60, 10);
    RtlClearBitEx(&x, 63);
    RtlClearBitsEx(&x, 66, 2);
    check("ex bits", a[0] == 0x7000000000000000 && a[1] == 0x33 && RtlTestBitEx(&x, 129) && !RtlTestBitEx(&x, 63));
    check("ex range", RtlAreBitsClearEx(&x, 0, 60) && !RtlAreBitsClearEx(&x, 0, 61) && !RtlAreBitsClearEx(&x, 130, 1));
    check("ex find", RtlFindClearBitsEx(&x, 59, 61) == 70 && RtlFindSetBitsEx(&x, 3, 0) == 60 &&
                         RtlFindClearBitsEx(&x, 61, 0) == ~0ull);
    check("ex take", RtlFindClearBitsAndSetEx(&x, 59, 0) == 0 && RtlNumberOfSetBitsEx(&x) == 67);
    check("ex give", RtlFindSetBitsAndClearEx(&x, 59, 0) == 0 && RtlNumberOfSetBitsEx(&x) == 8);
}
#else
static void extended(void) {}
#endif

// Run r1 (D1400): RtlCrc32 is CRC-32C, and both go on from a value.
static void checksums(void) {
    static const char text[] = "123456789";
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    ULONG(NTAPI * crc32)(const void *, SIZE_T, ULONG) = (void *)GetProcAddress(nt, "RtlCrc32");
    ULONG64(NTAPI * crc64)(const void *, SIZE_T, ULONG64) = (void *)GetProcAddress(nt, "RtlCrc64");
    check("crc32", crc32 && crc32(text, 9, 0) == 0xE3069283 && crc32(text, 9, ~0u) == 0xA71C05DF && crc32(text, 0, 7) == 7);
    check("crc64", crc64 && crc64(text, 9, 0) == 0xAE8B14860A799888 && crc64(text, 9, ~0ull) == 0x87FF3F9B2B57C87B);
}

// Run r1 (D1400): A_SHA_CTX starts with the block being filled.
static void sha(void) {
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    void(NTAPI * init)(void *) = (void *)GetProcAddress(nt, "A_SHAInit");
    void(NTAPI * update)(void *, const void *, ULONG) = (void *)GetProcAddress(nt, "A_SHAUpdate");
    ULONG context[29];
    init(context);
    update(context, "a block that is not full", 24);
    check("sha block", !memcmp(context, "a block that is not full", 24));
}

int main(void) {
    small();
    runs();
    numbers();
    checksums();
    sha();
    extended();
    return finish();
}
