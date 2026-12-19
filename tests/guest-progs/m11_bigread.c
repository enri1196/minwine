// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// D983: a synchronous ReadFile of a regular file returns every byte asked
// for up to the end of the file, however long the read. The Witcher 3 reads
// the rest of its 85 MB main menu movie in one ReadFile; minwine returned the
// first 64 MiB (its staging bound) and the menu stayed black. The program
// writes an 80 MiB + 123 byte file in 1 MiB writes, then reads it through a
// synchronous handle: whole in one call, a longer read stopping at the end,
// a read at an OVERLAPPED offset on the synchronous handle, and a read at
// the end. Every byte is checked against the pattern it was written with.

#include "k32.h"

#define MIB (1024u * 1024u)
#define SIZE (80u * MIB + 123u)

static unsigned char pattern(DWORD i) {
    return (unsigned char)(i * 7u + (i >> 20));
}

/// The `n` bytes at `buf` are the file's from `from`.
static int matches(const unsigned char *buf, DWORD from, DWORD n) {
    for (DWORD i = 0; i < n; i++)
        if (buf[i] != pattern(from + i))
            return 0;
    return 1;
}

static int run(void) {
    char path[MAX_PATH + 32];
    DWORD len = GetTempPathA(MAX_PATH, path);
    const char *name = "m11_bigread.tmp";
    for (DWORD i = 0; name[i]; i++)
        path[len++] = name[i];
    path[len] = 0;

    unsigned char *buf = VirtualAlloc(0, 100u * MIB, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    check("buffer", buf != 0);
    if (!buf)
        return 1;
    for (DWORD i = 0; i < SIZE; i++)
        buf[i] = pattern(i);

    HANDLE w = CreateFileA(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    check("create", w != INVALID_HANDLE_VALUE);
    if (w == INVALID_HANDLE_VALUE)
        return 1;
    int wrote = 1;
    for (DWORD at = 0; at < SIZE; at += MIB) {
        DWORD n = SIZE - at < MIB ? SIZE - at : MIB, done = 0;
        if (!WriteFile(w, buf + at, n, &done, 0) || done != n)
            wrote = 0;
    }
    check("written in 1 MiB writes", wrote);
    CloseHandle(w);

    HANDLE h = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    check("open", h != INVALID_HANDLE_VALUE);

    // The whole file in one call.
    for (DWORD i = 0; i < SIZE; i += 4096)
        buf[i] = 0;
    DWORD n = 0;
    BOOL ok = ReadFile(h, buf, SIZE, &n, 0);
    result("ReadFile whole file", ok);
    out("count ");
    dec(n);
    out("\n");
    check("whole file matches", n == SIZE && matches(buf, 0, SIZE));

    // 100 MiB asked from 0: the read stops at the end of the file.
    SetFilePointer(h, 0, 0, FILE_BEGIN);
    n = 0;
    ok = ReadFile(h, buf, 100u * MIB, &n, 0);
    result("ReadFile 100 MiB", ok);
    out("count ");
    dec(n);
    out("\n");
    check("100 MiB read matches", n == SIZE && matches(buf, 0, n));

    // An OVERLAPPED offset on the synchronous handle: 72 MiB from 1 MiB.
    OVERLAPPED ov = {0};
    ov.Offset = MIB;
    n = 0;
    ok = ReadFile(h, buf, 72u * MIB, &n, &ov);
    result("ReadFile 72 MiB at 1 MiB", ok);
    out("count ");
    dec(n);
    out("\n");
    check("72 MiB read matches", n == 72u * MIB && matches(buf, MIB, n));
    check("file position after it", SetFilePointer(h, 0, 0, FILE_CURRENT) == 73u * MIB);

    // At the end: TRUE with nothing read.
    SetFilePointer(h, 0, 0, FILE_END);
    n = 7;
    ok = ReadFile(h, buf, 70u * MIB, &n, 0);
    result("ReadFile at the end", ok);
    out("count ");
    dec(n);
    out("\n");

    CloseHandle(h);
    check("delete", DeleteFileA(path));
    out("done\n");
    return 0;
}

void entry(void) {
    ExitProcess(run());
}
