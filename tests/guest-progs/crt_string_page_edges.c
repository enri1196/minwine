// level: crt
//
// D827: ucrtbase's strlen and memcmp read 16 bytes at a step. strlen reads
// aligned blocks only, from the block that holds the first byte, so it
// never reads past the page that holds the terminator; memcmp reads only
// inside both ranges. Self-checking (D49): strings and ranges that end at
// the last byte of a page whose next page is PAGE_NOACCESS, at every
// alignment and length up to 64, and memcmp's sign by the first differing
// byte compared as unsigned char (the C standard's rule, which Windows'
// CRT documents). "FAIL <what>" for each difference; the failure count is
// the exit code.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static size_t (*volatile p_strlen)(const char *) = strlen;
static int (*volatile p_memcmp)(const void *, const void *, size_t) = memcmp;
static int fails;

static void check(const char *what, int ok, int a, int b) {
    if (!ok) {
        fails++;
        if (fails < 20) printf("FAIL %s (%d, %d)\n", what, a, b);
    }
}

static int sign(int v) { return v < 0 ? -1 : v > 0; }

int main(void) {
    // Two pages for each operand, the second one no-access.
    char *a = VirtualAlloc(NULL, 0x4000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD old;
    if (!a || !VirtualProtect(a + 0x1000, 0x1000, PAGE_NOACCESS, &old) ||
        !VirtualProtect(a + 0x3000, 0x1000, PAGE_NOACCESS, &old)) {
        printf("FAIL setup %lu\n", GetLastError());
        return 1;
    }
    char *end_a = a + 0x1000, *end_b = a + 0x3000;
    // strlen: the terminator is the page's last byte.
    for (int len = 0; len <= 64; len++) {
        memset(end_a - 1 - len, 'x', len);
        end_a[-1] = 0;
        check("strlen at a page end", p_strlen(end_a - 1 - len) == (size_t)len, len, 0);
    }
    // Every start alignment and length inside the page.
    for (int start = 0; start < 48; start++)
        for (int len = 0; len < 100; len++) {
            char *s = a + 0x100 + start;
            memset(s, 'y', len);
            s[len] = 0;
            check("strlen", p_strlen(s) == (size_t)len, start, len);
        }
    // memcmp: both ranges end at a page end; equal, then one byte apart.
    for (int len = 0; len <= 64; len++) {
        for (int i = 0; i < len; i++) end_a[-len + i] = end_b[-len + i] = (char)(0x41 + i * 37);
        check("memcmp equal at a page end", p_memcmp(end_a - len, end_b - len, len) == 0, len, 0);
        for (int d = 0; d < len; d++) {
            unsigned char was = (unsigned char)end_b[-len + d];
            end_b[-len + d] = (char)(was ^ 0x80);
            int want = sign((int)(unsigned char)end_a[-len + d] - (int)(unsigned char)end_b[-len + d]);
            check("memcmp sign at a page end", sign(p_memcmp(end_a - len, end_b - len, len)) == want, len, d);
            check("memcmp sign reversed", sign(p_memcmp(end_b - len, end_a - len, len)) == -want, len, d);
            end_b[-len + d] = (char)was;
        }
    }
    // Bytes above 0x7f compare as unsigned.
    check("memcmp unsigned", p_memcmp("\x80", "\x01", 1) > 0, 0, 0);
    printf("%d failures\n", fails);
    return fails;
}
