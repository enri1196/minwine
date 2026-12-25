// level: crt
// link: ntdll
//
// P03 (D1275): RTL_BITMAP's functions, the bit searches, MD4, SHA-1 and CRC-32,
// printed for the golden: every function here is Wine's too. Wine's
// clear-run functions misplace the runs, so those are in m11_b_p03_bitmap2.

#include "m11_b_p03.h"

NT(void) RtlInitializeBitMap(BITMAP32 *, PULONG, ULONG);
NT(void) RtlClearAllBits(BITMAP32 *);
NT(void) RtlSetAllBits(BITMAP32 *);
NT(void) RtlClearBits(BITMAP32 *, ULONG, ULONG);
NT(void) RtlSetBits(BITMAP32 *, ULONG, ULONG);
NT(BOOLEAN) RtlAreBitsClear(BITMAP32 *, ULONG, ULONG);
NT(BOOLEAN) RtlAreBitsSet(BITMAP32 *, ULONG, ULONG);
NT(ULONG) RtlNumberOfClearBits(BITMAP32 *);
NT(ULONG) RtlNumberOfSetBits(BITMAP32 *);
NT(ULONG) RtlFindClearBits(BITMAP32 *, ULONG, ULONG);
NT(ULONG) RtlFindSetBits(BITMAP32 *, ULONG, ULONG);
NT(ULONG) RtlFindClearBitsAndSet(BITMAP32 *, ULONG, ULONG);
NT(ULONG) RtlFindSetBitsAndClear(BITMAP32 *, ULONG, ULONG);
NT(CCHAR) RtlFindMostSignificantBit(ULONGLONG);
NT(CCHAR) RtlFindLeastSignificantBit(ULONGLONG);
NT(ULONG) RtlComputeCrc32(ULONG, const void *, ULONG);

typedef struct {
    ULONG buf[4], i[2];
    UCHAR in[64], digest[16];
} MD4_CTX;
NT(void) MD4Init(MD4_CTX *);
NT(void) MD4Update(MD4_CTX *, const void *, ULONG);
NT(void) MD4Final(MD4_CTX *);
typedef struct {
    ULONG finish_flag, value[5], state[5], count[2];
    UCHAR buffer[64];
} SHA_CTX;
NT(void) A_SHAInit(SHA_CTX *);
NT(void) A_SHAUpdate(SHA_CTX *, const void *, ULONG);
NT(void) A_SHAFinal(SHA_CTX *, void *);

static ULONG words[5];
static BITMAP32 bm;

static void show(const char *what) {
    printf("%s: %08lx %08lx %08lx %08lx %08lx\n", what, words[0], words[1], words[2], words[3], words[4]);
}

static void hex(const char *what, const UCHAR *p, int n) {
    printf("%s: ", what);
    while (n--)
        printf("%02x", *p++);
    printf("\n");
}

static void bitmaps(void) {
    RtlInitializeBitMap(&bm, words, 150);
    printf("header: %lu, buffer %s\n", bm.SizeOfBitMap, bm.Buffer == words ? "ours" : "not ours");
    RtlSetAllBits(&bm);
    show("set all");
    RtlClearAllBits(&bm);
    show("clear all");
    RtlSetBits(&bm, 3, 0);
    show("set none");
    RtlSetBits(&bm, 5, 20);
    RtlSetBits(&bm, 40, 70);
    show("set two runs");
    RtlClearBits(&bm, 63, 3);
    RtlClearBits(&bm, 6, 1);
    show("clear in them");
    printf("counts: %lu set, %lu clear\n", RtlNumberOfSetBits(&bm), RtlNumberOfClearBits(&bm));
    printf("set: %d %d %d\n", RtlAreBitsSet(&bm, 7, 18), RtlAreBitsSet(&bm, 7, 19), RtlAreBitsSet(&bm, 6, 3));
    printf("clear: %d %d %d\n", RtlAreBitsClear(&bm, 25, 15), RtlAreBitsClear(&bm, 25, 16), RtlAreBitsClear(&bm, 63, 3));
    printf("outside: %d %d\n", RtlAreBitsClear(&bm, 149, 2), RtlAreBitsClear(&bm, 25, 0));

    static const ULONG find[][2] = {{1, 0}, {3, 0}, {6, 0}, {16, 0}, {40, 0}, {41, 0}, {200, 0}, {5, 30}, {3, 66}, {16, 100}};
    for (int i = 0; i < 10; i++)
        printf("find %lu from %lu: clear %ld, set %ld\n", find[i][0], find[i][1],
               RtlFindClearBits(&bm, find[i][0], find[i][1]), RtlFindSetBits(&bm, find[i][0], find[i][1]));
    printf("take 12: %ld\n", RtlFindClearBitsAndSet(&bm, 12, 0));
    printf("take 12: %ld\n", RtlFindClearBitsAndSet(&bm, 12, 0));
    printf("give 30: %ld\n", RtlFindSetBitsAndClear(&bm, 30, 0));
    show("after");
}

static void numbers(void) {
    static const ULONGLONG v[] = {0, 1, 0x80000000, 0x100000000, 0x8000000000000000, 0x00F0000000001000};
    for (int i = 0; i < 6; i++)
        printf("bits %d: high %d, low %d\n", i, RtlFindMostSignificantBit(v[i]), RtlFindLeastSignificantBit(v[i]));
    printf("crc: %08lx %08lx %08lx\n", RtlComputeCrc32(0, "123456789", 9), RtlComputeCrc32(0, "", 0),
           RtlComputeCrc32(RtlComputeCrc32(0, "1234", 4), "56789", 5));
}

static void digests(void) {
    static const char text[] = "The quick brown fox jumps over the lazy dog, twice, so that it fills more than a block.";
    MD4_CTX m;
    MD4Init(&m);
    MD4Update(&m, text, 10);
    printf("md4 count: %lu %lu\n", m.i[0], m.i[1]);
    MD4Update(&m, text + 10, sizeof(text) - 11);
    printf("md4 state: %08lx %08lx %08lx %08lx\n", m.buf[0], m.buf[1], m.buf[2], m.buf[3]);
    MD4Final(&m);
    hex("md4", m.digest, 16);
    SHA_CTX s;
    UCHAR d[20];
    A_SHAInit(&s);
    printf("sha state: %08lx %08lx\n", s.state[0], s.state[4]);
    A_SHAUpdate(&s, text, 10);
    A_SHAUpdate(&s, text + 10, sizeof(text) - 11);
    printf("sha state: %08lx %08lx\n", s.state[0], s.state[4]);
    A_SHAFinal(&s, d);
    hex("sha", d, 20);
}

int main(void) {
    bitmaps();
    numbers();
    digests();
    return 0;
}
