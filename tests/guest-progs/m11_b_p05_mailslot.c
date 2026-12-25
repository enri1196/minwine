// level: crt
// link: advapi32 ntdll
//
// M11, D1301, self-checking (D49, oracle = no): mailslots by the NT calls.
// Prototypes and structures are phnt's; that a message stays whole, that one
// longer than the buffer is an error and that a mailslot goes with its last
// handle is Learn's (About Mailslots, CreateMailslot, ReadFile). "observe"
// lines are inferred rules, for a native run.
#include "m11_b_p05.h"

#define E_BUFFER_TOO_SMALL ((ST)0xC0000023)
#define E_TIMEOUT ((ST)0xC00000B5)
#define E_CANCELLED ((ST)0xC0000120)
#define PENDING_ ((ST)0x00000103)
#define NO_MESSAGE 0xFFFFFFFFu
#define READS (GENERIC_READ | SYNCHRONIZE)

typedef struct {
  ULONG max_message, quota, next, count;
  LARGE_INTEGER timeout;
} QUERY;

static IO_STATUS_BLOCK io;
static WCHAR name[64];
static char text[4096];

/// `NtCreateMailslotFile` of `name`, with a quota of 77.
static ST make(HANDLE *h, ULONG options, ULONG max, LONGLONG *timeout) {
  FN(ST, NtCreateMailslotFile, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *,
     IO_STATUS_BLOCK *, ULONG, ULONG, ULONG, LARGE_INTEGER *);
  UNICODE_STRING us;
  OBJECT_ATTRIBUTES oa;
  us.Buffer = name;
  us.Length = (USHORT)(2 * wcslen(name));
  us.MaximumLength = us.Length + 2;
  InitializeObjectAttributes(&oa, &us, 0x40, NULL, NULL);
  *h = NULL;
  return NtCreateMailslotFile(h, READS, &oa, &io, options, 77, max,
                              (LARGE_INTEGER *)timeout);
}

static ST get(HANDLE h, HANDLE event, ULONG room) {
  FN(ST, NtReadFile, HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *,
     ULONG, LARGE_INTEGER *, ULONG *);
  return NtReadFile(h, event, NULL, NULL, &io, text, room, NULL, NULL);
}

static ST query(HANDLE h, QUERY *q) {
  FN(ST, NtQueryInformationFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG,
     ULONG);
  memset(q, 0xCC, sizeof *q);
  return NtQueryInformationFile(h, &io, q, sizeof *q, 26);
}

static ST set_timeout(HANDLE h, LONGLONG t) {
  FN(ST, NtSetInformationFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);
  LONGLONG *at = &t;
  return NtSetInformationFile(h, &io, &at, sizeof at, 27);
}

static HANDLE client(void) {
  return CreateFileW(L"\\\\.\\mailslot\\p05\\slot", GENERIC_WRITE,
                     FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0,
                     NULL);
}

/// Does `h` take the `n` bytes at `p`?
static BOOL put(HANDLE h, const void *p, DWORD n) {
  DWORD done = 0;
  return WriteFile(h, p, n, &done, NULL) && done == n;
}

static void synchronous(void) {
  HANDLE r, other;
  QUERY q;
  LONGLONG now = 0;
  check("no mailslot yet", client() == INVALID_HANDLE_VALUE &&
                               GetLastError() == ERROR_FILE_NOT_FOUND);
  WANT(make(&r, 0x20, 2000, &now), OK);
  check("made", io.Information == 2);
  WANT(make(&other, 0x20, 0, &now), E_COLLISION);
  WANT(query(r, &q), OK);
  check("empty", q.max_message == 2000 && q.next == NO_MESSAGE &&
                     q.count == 0 && q.timeout.QuadPart == 0);
  observe("its quota", q.quota);
  WANT(get(r, NULL, 16), E_TIMEOUT);
  HANDLE a = client(), b = client();
  check("two clients", a != INVALID_HANDLE_VALUE && b != INVALID_HANDLE_VALUE);
  check("three messages",
        put(a, "first", 5) && put(b, "2nd", 3) && put(a, "", 0));
  check("too long a message", !put(a, text, 2001));
  observe("its error", GetLastError());
  CloseHandle(a);
  WANT(query(r, &q), OK);
  check("three wait", q.next == 5 && q.count == 3);
  WANT(get(r, NULL, 4), E_BUFFER_TOO_SMALL);
  WANT(get(r, NULL, sizeof text), OK);
  check("the first", io.Information == 5 && !memcmp(text, "first", 5));
  WANT(get(r, NULL, sizeof text), OK);
  check("the second", io.Information == 3 && !memcmp(text, "2nd", 3));
  WANT(get(r, NULL, sizeof text), OK);
  check("the empty one", io.Information == 0);
  // 50 ms.
  WANT(set_timeout(r, -500000), OK);
  ULONGLONG start = GetTickCount64();
  WANT(get(r, NULL, 16), E_TIMEOUT);
  check("it waited", GetTickCount64() - start >= 30);
  WANT(query(r, &q), OK);
  check("the new time", q.timeout.QuadPart == -500000);
  observe("a client asked", (ULONG)query(b, &q));
  CloseHandle(r);
  check("closed", !put(b, "x", 1));
  observe("its error", GetLastError());
  check("gone", client() == INVALID_HANDLE_VALUE &&
                    GetLastError() == ERROR_FILE_NOT_FOUND);
  CloseHandle(b);
}

static DWORD WINAPI later(void *h) {
  Sleep(50);
  return put(h, "late", 4);
}

static void asynchronous(void) {
  HANDLE r, event = CreateEventW(NULL, TRUE, FALSE, NULL);
  WANT(make(&r, 0, 0, NULL), OK);
  HANDLE c = client();
  WANT(get(r, event, 16), PENDING_);
  HANDLE t = CreateThread(NULL, 0, later, c, 0, NULL);
  check("a message ends it",
        WaitForSingleObject(event, 10000) == WAIT_OBJECT_0);
  check("the message",
        io.Status == OK && io.Information == 4 && !memcmp(text, "late", 4));
  WaitForSingleObject(t, INFINITE);
  CloseHandle(t);
  WANT(set_timeout(r, -500000), OK);
  WANT(get(r, event, 16), PENDING_);
  check("its time ends it",
        WaitForSingleObject(event, 10000) == WAIT_OBJECT_0 &&
            io.Status == E_TIMEOUT);
  LONGLONG forever = (LONGLONG)0x8000000000000000;
  WANT(set_timeout(r, forever), OK);
  WANT(get(r, event, 16), PENDING_);
  check("a cancel ends it",
        CancelIoEx(r, NULL) &&
            WaitForSingleObject(event, 10000) == WAIT_OBJECT_0 &&
            io.Status == E_CANCELLED);
  CloseHandle(c);
  CloseHandle(r);
  CloseHandle(event);
}

int main(void) {
  const char *const names[] = {"CreateMailslotFile"};
  twins(names, 1);
  wcscpy(name, L"\\??\\MAILSLOT\\P05\\Slot");
  synchronous();
  asynchronous();
  HANDLE h;
  wcscpy(name, L"\\??\\MAILSLOT\\");
  observe("no name", (ULONG)make(&h, 0x20, 0, NULL));
  printf("failures: %d\n", fails);
  return fails != 0;
}
