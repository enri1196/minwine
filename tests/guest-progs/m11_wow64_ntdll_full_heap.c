// arch: x86
// level: crt
//
// M11, D1426, self-checking (D49, oracle = no): a 32-bit program whose address space is
// full gets memory from what it has freed, in whatever size it was.
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define BIG 100000
#define SMALL 3000
#define BIGS 40
/// So many small blocks at least are in 4 MB, whatever the heap adds to each.
#define SMALLS 1000
static int failures;
static BYTE *big[BIGS], *more[4096], *small[4096];

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    failures += !ok;
}

/// Blocks of `size` until there is no more, `most` of them. Each is filled with its number.
static int take(HANDLE h, BYTE **p, SIZE_T size, int most) {
    int n = 0;
    while (n < most && (p[n] = HeapAlloc(h, 0, size))) memset(p[n], n, size), n++;
    return n;
}

/// Free them. Were all still what `take` left?
static int release(HANDLE h, BYTE **p, SIZE_T size, int n) {
    int whole = 1;
    for (int i = 0; i < n; i++) {
        for (SIZE_T k = 0; k < size; k++) whole &= p[i][k] == (BYTE)i;
        whole &= HeapFree(h, 0, p[i]);
    }
    return whole;
}

int main(void) {
    printf("start\n");
    fflush(stdout);
    HANDLE h = HeapCreate(0, 0, 0);
    int bigs = take(h, big, BIG, BIGS);
    // The whole address space, and then the rest of the heap.
    for (SIZE_T step = 0x10000000; step >= 0x10000; step /= 2)
        while (VirtualAlloc(NULL, step, MEM_RESERVE, PAGE_NOACCESS)) {}
    int rest_big = take(h, more, BIG, 4096), rest = take(h, small, SMALL, 4096);
    int full = !HeapAlloc(h, 0, SMALL) && !HeapAlloc(h, 0, BIG);
    int whole = release(h, small, SMALL, rest) && release(h, more, BIG, rest_big) && release(h, big, BIG, bigs);
    // As many as there are, so that the large blocks after them come from joined ones.
    int smalls = take(h, small, SMALL, 4096);
    int valid = HeapValidate(h, 0, NULL);
    whole &= release(h, small, SMALL, smalls);
    int again = take(h, big, BIG, BIGS);
    valid &= HeapValidate(h, 0, NULL);
    whole &= release(h, big, BIG, again);

    check(bigs == BIGS && full, "heap.full");
    check(smalls >= SMALLS, "heap.small-from-large");
    check(again >= BIGS * 3 / 4, "heap.large-from-small");
    check(whole, "heap.contents");
    check(valid, "heap.valid");
    printf("small blocks %d, large ones after them %d\n", smalls, again);
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
