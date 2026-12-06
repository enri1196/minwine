// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `iocp-pipes` (M9 Task 44, row 3): many overlapped reads
// in flight at once, completed through one I/O completion port by a pool of
// threads, as a server that streams from many peers does. Sixteen byte-type
// named pipes; each server end is opened with FILE_FLAG_OVERLAPPED and bound
// to the port with its index as the key, each client end is synchronous.
// Every pipe keeps one overlapped 512-byte read in flight. Two worker
// threads wait in GetQueuedCompletionStatus (under minwine, two keep the
// reactor busiest: one worker is itself the bottleneck, more contend for
// the port; docs/m9-evidence/task44-row3-ring-flags/); for each completed read a
// worker checks every byte, issues the pipe's next read (the pipe is empty
// then, so it pends) and only then writes the pipe's next chunk into the
// client end. The data therefore always arrives for a read that waits, and
// each chunk's read completes through the engine's asynchronous path (under
// minwine, the io_uring reactor), not on the reading thread. A short read
// is continued without a write. One operation is one chunk delivered and
// checked; each pipe carries 4,096 chunks.

#include "bench_child.h"

#define PIPES 16
#define THREADS 2
#define CHUNK 512
#define PER_PIPE 4096
#define OPERATIONS (PIPES * PER_PIPE)
#define STOP_KEY 0x5700

struct pipe {
    OVERLAPPED o; // first: the packet's OVERLAPPED is the pipe's
    HANDLE server, client;
    int index;
    int sent;     // chunks written
    int received; // chunks received and checked
    DWORD got;    // bytes of the current chunk received
    unsigned char in[CHUNK], out[CHUNK];
};

static struct pipe pipes[PIPES];
static HANDLE port;
static volatile LONG delivered, finished;

static unsigned char byte_of(int pipe, int chunk, int k) {
    return (unsigned char)(pipe * 31 + chunk * 7 + k);
}

static void fill_out(struct pipe *p) {
    for (int k = 0; k < CHUNK; k++)
        p->out[k] = byte_of(p->index, p->sent, k);
}

/// The pipe's read of the rest of its current chunk; pends while the pipe
/// is empty. A read that completes at once also queues its packet.
static void issue_read(struct pipe *p) {
    for (unsigned k = 0; k < sizeof p->o; k++)
        ((char *)&p->o)[k] = 0;
    if (!ReadFile(p->server, p->in + p->got, CHUNK - p->got, 0, &p->o) && GetLastError() != ERROR_IO_PENDING)
        bench_fail("ReadFile");
}

/// Write the chunk `fill_out` prepared. Once it is written, a worker may
/// own the pipe: nothing of it is touched after this.
static void send_chunk(struct pipe *p) {
    HANDLE client = p->client;
    DWORD n = 0;
    p->sent++;
    if (!WriteFile(client, p->out, CHUNK, &n, 0) || n != CHUNK)
        bench_fail("WriteFile");
}

static DWORD WINAPI worker(LPVOID arg) {
    (void)arg;
    for (;;) {
        DWORD bytes = 0;
        ULONG_PTR key = 0;
        LPOVERLAPPED done = 0;
        if (!GetQueuedCompletionStatus(port, &bytes, &key, &done, INFINITE))
            bench_fail("GetQueuedCompletionStatus");
        if (key == STOP_KEY && !done)
            return 0;
        if (key >= PIPES || done != &pipes[key].o || bytes == 0 || bytes > CHUNK - pipes[key].got)
            bench_fail("packet");
        struct pipe *p = &pipes[key];
        for (DWORD k = 0; k < bytes; k++)
            if (p->in[p->got + k] != byte_of(p->index, p->received, (int)(p->got + k)))
                bench_fail("data");
        p->got += bytes;
        if (p->got < CHUNK) {
            issue_read(p); // a short read: the rest of the chunk is queued
            continue;
        }
        p->got = 0;
        p->received++;
        InterlockedIncrement(&delivered);
        if (p->received == PER_PIPE) {
            if (InterlockedIncrement(&finished) == PIPES)
                for (int i = 0; i < THREADS; i++)
                    if (!PostQueuedCompletionStatus(port, 0, STOP_KEY, 0))
                        bench_fail("PostQueuedCompletionStatus");
            continue;
        }
        fill_out(p);
        issue_read(p);
        send_chunk(p);
    }
}

void entry(void) {
    port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, THREADS);
    if (!port)
        bench_fail("CreateIoCompletionPort");
    for (int i = 0; i < PIPES; i++) {
        struct pipe *p = &pipes[i];
        WCHAR name[80];
        WCHAR *e = bench_hex_name(name, L"\\\\.\\pipe\\minwine-bench-iocp-pipes-", GetCurrentProcessId());
        e[0] = L'-';
        e[1] = (WCHAR)(L'a' + i);
        e[2] = 0;
        p->index = i;
        p->server = CreateNamedPipeW(name, PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                                     PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT, 1, 65536, 65536, 0, 0);
        if (p->server == INVALID_HANDLE_VALUE)
            bench_fail("CreateNamedPipeW");
        p->client = CreateFileW(name, GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
        if (p->client == INVALID_HANDLE_VALUE)
            bench_fail("CreateFileW");
        if (CreateIoCompletionPort(p->server, port, (ULONG_PTR)i, 0) != port)
            bench_fail("bind");
    }
    HANDLE threads[THREADS];
    for (int i = 0; i < THREADS; i++)
        if (!(threads[i] = CreateThread(0, 0, worker, 0, 0, 0)))
            bench_fail("CreateThread");
    LONGLONG frequency = bench_frequency();
    LONGLONG start = bench_now();
    // Every pipe's first read, then its first chunk.
    for (int i = 0; i < PIPES; i++) {
        fill_out(&pipes[i]);
        issue_read(&pipes[i]);
        send_chunk(&pipes[i]);
    }
    if (WaitForMultipleObjects(THREADS, threads, TRUE, INFINITE) != WAIT_OBJECT_0)
        bench_fail("workers");
    LONGLONG end = bench_now();
    long long checked = 0;
    for (int i = 0; i < PIPES; i++) {
        if (pipes[i].sent != PER_PIPE || pipes[i].received != PER_PIPE || pipes[i].got != 0)
            bench_fail("counts");
        checked += pipes[i].received;
        CloseHandle(pipes[i].client);
        CloseHandle(pipes[i].server);
    }
    for (int i = 0; i < THREADS; i++)
        CloseHandle(threads[i]);
    CloseHandle(port);
    if (checked != delivered)
        bench_fail("delivered");
    bench_report("iocp-pipes", OPERATIONS, frequency, start, end, checked);
}
