// What P09's programs share (D1308, D1309): the checks' counting. Structures
// and prototypes are the SDK's.
#ifndef M11_B_P09_H
#define M11_B_P09_H
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;

static __attribute__((unused)) void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    // A program that ends early still shows how far it came.
    fflush(stdout);
    fails += !ok;
}

/// A rule Microsoft does not document: what this system answers, for a
/// native run to compare.
static __attribute__((unused)) void observe(const char *what, unsigned long long value) {
    printf("observe %s: 0x%llx\n", what, value);
}

static __attribute__((unused)) int failed_with(DWORD want) {
    DWORD have = GetLastError();
    return have == want || (printf("  error %lu (0x%lx), not %lu\n", have, have, want), 0);
}

/// Did `call` give FALSE (or NULL) with the last error `want`?
#define FAILS(call, want) (SetLastError(0xDEAD), !(call) && failed_with((DWORD)(want)))

/// Did `call` return the error `want`?
static __attribute__((unused)) int returned(DWORD have, DWORD want) {
    return have == want || (printf("  result %lu (0x%lx), not %lu\n", have, have, want), 0);
}

static __attribute__((unused)) int nibble(char c) {
    return c <= '9' ? c - '0' : (c | 32) - 'a' + 10;
}

/// The bytes of the hex string `s`; their number.
static __attribute__((unused)) DWORD unhex(const char *s, BYTE *out) {
    DWORD n = 0;
    for (; s[0] && s[1]; s += 2)
        out[n++] = (BYTE)(nibble(s[0]) << 4 | nibble(s[1]));
    return n;
}

/// Do the `n` bytes at `have` read `want` in hex?
static __attribute__((unused)) int is_hex(const void *have, DWORD n, const char *want) {
    const BYTE *b = have;
    if (strlen(want) != 2 * n)
        return 0;
    for (DWORD i = 0; i < n; i++)
        if (b[i] != (BYTE)(nibble(want[2 * i]) << 4 | nibble(want[2 * i + 1])))
            return 0;
    return 1;
}

static __attribute__((unused)) int finish(void) {
    printf("%s\n", fails ? "FAILED" : "all ok");
    return fails != 0;
}
#endif
