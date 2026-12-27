// level: crt
//
// M11, D1415: a call without an OVERLAPPED on a handle opened with
// FILE_FLAG_OVERLAPPED. Learn forbids it ("the function can incorrectly report
// that the read operation is complete"). Here the call lasts until its request
// is over, whatever else the file's other requests and the other threads do,
// and nothing writes to the stack it had. The answers to a closed handle and to
// CancelSynchronousIo are "observe" lines.
#include "m11_b_p07.h"
#include <io.h>

#define PIPE L"\\\\.\\pipe\\m11_b_p07_pended"

enum what { READ, WRITE, CONNECT, WATCH, CRT };
static struct call {
    enum what what;
    HANDLE file, thread, returned, look;
    int fd, ok, dirty;
    DWORD n, error, id;
} call;
static _Alignas(4) char got[4096]; // a watch needs it aligned
static char big[60000];

// Take the stack that the call had, and see whether anything else writes it.
static __declspec(noinline) int stack_is_written(void) {
    volatile unsigned char mine[8192];
    int written = 0;
    for (unsigned i = 0; i < sizeof mine; i++) mine[i] = 0xA5;
    SetEvent(call.returned);
    WaitForSingleObject(call.look, INFINITE);
    for (unsigned i = 0; i < sizeof mine; i++) written += mine[i] != 0xA5;
    return written;
}
static __declspec(noinline) void do_call(void) {
    call.n = 0;
    SetLastError(0xDEAD);
    switch (call.what) {
    case READ: call.ok = ReadFile(call.file, got, 1, &call.n, NULL); break;
    case WRITE: call.ok = WriteFile(call.file, big, sizeof big, &call.n, NULL); break;
    case CONNECT: call.ok = ConnectNamedPipe(call.file, NULL); break;
    case WATCH:
        call.ok = ReadDirectoryChangesW(call.file, got, sizeof got, FALSE, FILE_NOTIFY_CHANGE_DIR_NAME, &call.n, NULL, NULL);
        break;
    case CRT: call.n = _read(call.fd, got, 1), call.ok = call.n == 1; break;
    }
    call.error = GetLastError();
}
static DWORD CALLBACK caller(void *unused) {
    (void)unused;
    do_call();
    call.dirty = stack_is_written();
    return 0;
}
// Start the call in a thread of its own; it is in its wait on return.
static void begin(enum what what, HANDLE file) {
    call.what = what;
    call.file = file;
    got[0] = 0;
    ResetEvent(call.returned);
    ResetEvent(call.look);
    call.thread = CreateThread(NULL, 0, caller, NULL, 0, &call.id);
    Sleep(100);
}
static int returned(DWORD ms) { return WaitForSingleObject(call.returned, ms) == WAIT_OBJECT_0; }
static void waits(const char *what) { check(what, !returned(100)); }
// The call must have returned by now; then its stack is looked at.
static void end(const char *what) {
    char line[200];
    int back = returned(5000);
    snprintf(line, sizeof line, "%s: it returns", what);
    check(line, back);
    if (!back) TerminateThread(call.thread, 0);
    Sleep(50);
    SetEvent(call.look);
    WaitForSingleObject(call.thread, INFINITE);
    CloseHandle(call.thread);
    snprintf(line, sizeof line, "%s: its stack is not written", what);
    check(line, back && !call.dirty);
}

static HANDLE server(void) {
    return CreateNamedPipeW(PIPE, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 512, 512, 0, NULL);
}
static HANDLE client(void) { return CreateFileW(PIPE, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); }
static void put(HANDLE c, char b) {
    DWORD n;
    if (!WriteFile(c, &b, 1, &n, NULL) || n != 1) check("a byte for the test", 0);
}

static OVERLAPPED first;
static char first_byte[1];
static void read_first(HANDLE s) {
    ResetEvent(first.hEvent);
    ERR("another read of the file", ReadFile(s, first_byte, 1, NULL, &first), FALSE, ERROR_IO_PENDING);
}
static void first_done(HANDLE s, char want) {
    DWORD n = 0;
    check("the other read", GetOverlappedResult(s, &first, &n, TRUE) && n == 1 && first_byte[0] == want);
}

// Another request of the file begins and ends, a write the client reads.
static void other_write(HANDLE s, HANDLE c) {
    DWORD n = 0;
    char b = 0;
    ResetEvent(first.hEvent);
    check("another write of the file", WriteFile(s, "w", 1, NULL, &first) || GetLastError() == ERROR_IO_PENDING);
    check("the other write", GetOverlappedResult(s, &first, &n, TRUE) && n == 1);
    check("the client has it", ReadFile(c, &b, 1, &n, NULL) && n == 1 && b == 'w');
}

static DWORD CALLBACK dirty_stack(void *unused) {
    (void)unused;
    return stack_is_written();
}

int main(void) {
    DWORD n = 0;
    enter(L"pended");
    call.returned = CreateEventW(NULL, TRUE, FALSE, NULL);
    call.look = CreateEventW(NULL, TRUE, FALSE, NULL);
    first.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE s = server(), c;

    begin(CONNECT, s);
    waits("a connect waits for a client");
    c = client();
    end("connect");
    check("the client", s != INVALID_HANDLE_VALUE && c != INVALID_HANDLE_VALUE && call.ok);

    // The file's event says that the other request is over.
    begin(READ, s);
    other_write(s, c);
    waits("a read outlasts another request of its file");
    put(c, 'b');
    end("read");
    check("the byte read", call.ok && call.n == 1 && got[0] == 'b');

    read_first(s);
    begin(WRITE, s);
    put(c, 'c');
    first_done(s, 'c');
    waits("a write outlasts another request of its file");
    static char all[sizeof big];
    DWORD total = 0;
    while (total < sizeof all && ReadFile(c, all + total, sizeof all - total, &n, NULL) && n) total += n;
    end("write");
    check("the bytes written", call.ok && call.n == sizeof big && total == sizeof big);

    // The C runtime reads a handle it is given this way.
    HANDLE copy;
    DOES(DuplicateHandle(GetCurrentProcess(), s, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS));
    call.fd = _open_osfhandle((intptr_t)copy, 0x8000 /* _O_BINARY */);
    begin(CRT, NULL);
    other_write(s, c);
    waits("_read outlasts another request of its file");
    put(c, 'e');
    end("_read");
    check("the byte _read got", call.ok && got[0] == 'e');
    _close(call.fd);

    begin(READ, s);
    DOES(CancelIoEx(s, NULL));
    end("cancelled read");
    check("ERROR_OPERATION_ABORTED", !call.ok && call.error == ERROR_OPERATION_ABORTED);

    begin(READ, s);
    HANDLE t = OpenThread(THREAD_TERMINATE, FALSE, call.id);
    SetLastError(0);
    observe("CancelSynchronousIo", CancelSynchronousIo(t));
    observe("its error", GetLastError());
    CloseHandle(t);
    put(c, 'f');
    end("read somebody tried to cancel");

    // A thread that is ended in the call takes its stack along, and its request
    // with it: no byte is lost.
    begin(READ, s);
    TerminateThread(call.thread, 0);
    WaitForSingleObject(call.thread, INFINITE);
    CloseHandle(call.thread);
    Sleep(100);
    HANDLE next[8];
    ResetEvent(call.look);
    for (int i = 0; i < 8; i++) next[i] = CreateThread(NULL, 0, dirty_stack, NULL, 0, NULL);
    Sleep(100);
    put(c, 'g');
    Sleep(100);
    SetEvent(call.look);
    DWORD written = 0;
    for (int i = 0; i < 8; i++) {
        DWORD code = 1;
        WaitForSingleObject(next[i], INFINITE);
        GetExitCodeThread(next[i], &code);
        written += code;
        CloseHandle(next[i]);
    }
    SAME(written, 0);
    first_byte[0] = 0;
    ResetEvent(first.hEvent);
    if (!ReadFile(s, first_byte, 1, NULL, &first)) WaitForSingleObject(first.hEvent, 2000);
    check("the byte is there for the next read", first_byte[0] == 'g');
    CancelIoEx(s, NULL);

    begin(READ, s);
    CloseHandle(s);
    end("read of a file somebody closes");
    check("it fails", !call.ok);
    observe("its error", call.error);
    CloseHandle(c);

    HANDLE d = CreateFileW(L".", FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL);
    static _Alignas(4) char changes[4096];
    ResetEvent(first.hEvent);
    DOES(ReadDirectoryChangesW(d, changes, sizeof changes, FALSE, FILE_NOTIFY_CHANGE_DIR_NAME, NULL, &first, NULL));
    begin(WATCH, d);
    DOES(CancelIoEx(d, &first));
    FAILS(GetOverlappedResult(d, &first, &n, TRUE), ERROR_OPERATION_ABORTED);
    waits("a watch outlasts another request of its file");
    DOES(CreateDirectoryW(L"two", NULL));
    end("watch");
    FILE_NOTIFY_INFORMATION *change = (void *)got;
    check("the change", call.ok && call.n && change->FileNameLength == 6 && !memcmp(change->FileName, L"two", 6));
    CloseHandle(d);

    // Nothing sets the file's event. Here the read returns; on Windows it did
    // not in five seconds (run 52106714478, D1416), so nothing is asked of it.
    s = server();
    c = client();
    DOES(SetFileCompletionNotificationModes(s, FILE_SKIP_SET_EVENT_ON_HANDLE));
    begin(READ, s);
    waits("a read of a file whose event is off waits");
    put(c, 'h');
    int back = returned(5000);
    observe("a read without the file's event returns", back);
    if (!back) TerminateThread(call.thread, 0);
    SetEvent(call.look);
    WaitForSingleObject(call.thread, INFINITE);
    CloseHandle(call.thread);
    CloseHandle(c);
    CloseHandle(s);
    return leave();
}
