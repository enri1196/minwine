// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `pipe-stream` (M9 Task 15 fix, D285): a worker thread
// writes 4,096 chunks of 4,096 bytes (16 MiB) into the client end of a
// byte-type named pipe with 65,536-byte quotas; the main thread reads them
// from the server end in 65,536-byte reads and checks every byte. One
// operation is one chunk delivered. The writer runs ahead of the reader by
// at most the quota, so this times the write path both when a write fits
// and when it waits for the reader.

#include "bench.h"

#define OPERATIONS 4096
#define CHUNK 4096

static HANDLE server_end, client_end, go;
static unsigned char chunk[CHUNK];
static unsigned char in[65536];

static DWORD WINAPI writer(LPVOID arg) {
    (void)arg;
    if (WaitForSingleObject(go, INFINITE) != WAIT_OBJECT_0)
        bench_fail("writer wait");
    for (int i = 0; i < OPERATIONS; i++) {
        DWORD n = 0;
        if (!WriteFile(client_end, chunk, CHUNK, &n, 0) || n != CHUNK)
            bench_fail("writer write");
    }
    return 0;
}

void entry(void) {
    static const WCHAR name[] = L"\\\\.\\pipe\\minwine-bench-pipe-stream";
    server_end =
        CreateNamedPipeW(name, PIPE_ACCESS_INBOUND, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT, 1, 65536, 65536, 0, 0);
    if (server_end == INVALID_HANDLE_VALUE)
        bench_fail("CreateNamedPipeW");
    client_end = CreateFileW(name, GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    if (client_end == INVALID_HANDLE_VALUE)
        bench_fail("CreateFileW");
    for (int i = 0; i < CHUNK; i++)
        chunk[i] = (unsigned char)(i * 7 + 1);
    go = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, writer, 0, 0, 0);
    if (!go || !t)
        bench_fail("setup");
    LONGLONG frequency = bench_frequency();
    long long total = 0;
    LONGLONG start = bench_now();
    SetEvent(go);
    while (total < (long long)OPERATIONS * CHUNK) {
        DWORD n = 0;
        if (!ReadFile(server_end, in, sizeof in, &n, 0) || n == 0)
            bench_fail("read");
        for (DWORD k = 0; k < n; k++)
            if (in[k] != chunk[(total + k) % CHUNK])
                bench_fail("data");
        total += n;
    }
    LONGLONG end = bench_now();
    if (WaitForSingleObject(t, INFINITE) != WAIT_OBJECT_0 || total != (long long)OPERATIONS * CHUNK)
        bench_fail("writer");
    bench_report("pipe-stream", OPERATIONS, frequency, start, end, total / CHUNK);
}
