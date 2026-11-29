// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `copydata-process`: one WM_COPYDATA of 64 bytes from a
// child process to a message-only window of its parent, round trip: the
// parent checks dwData (the sequence number), cbData and every byte, and
// answers dwData + 1, which the child checks. The child is the program's
// own exe and times its own batch (bench_xprocess.h).

#include "bench_xprocess.h"

#define OPERATIONS 50000
#define SIZE 64

static long long expected;

static unsigned char payload_byte(long long i, int k) {
    return (unsigned char)(i * 7 + k * 13);
}

static int xp_child_send(HWND h, long long i) {
    static unsigned char data[SIZE];
    for (int k = 0; k < SIZE; k++)
        data[k] = payload_byte(i, k);
    COPYDATASTRUCT cds;
    cds.dwData = (ULONG_PTR)i;
    cds.cbData = SIZE;
    cds.lpData = data;
    return SendMessageW(h, WM_COPYDATA, 0, (LPARAM)&cds) == (LRESULT)(i + 1);
}

static int xp_parent_message(UINT m, WPARAM w, LPARAM l, LRESULT *answer) {
    (void)w;
    if (m != WM_COPYDATA)
        return 0;
    const COPYDATASTRUCT *cds = (const COPYDATASTRUCT *)l;
    if (!cds || (long long)cds->dwData != expected || cds->cbData != SIZE || !cds->lpData)
        bench_fail("parent copy");
    const unsigned char *data = cds->lpData;
    for (int k = 0; k < SIZE; k++)
        if (data[k] != payload_byte(expected, k))
            bench_fail("parent bytes");
    expected++;
    *answer = (LRESULT)(cds->dwData + 1);
    return 1;
}

void entry(void) {
    xp_main("copydata-process", OPERATIONS);
}
