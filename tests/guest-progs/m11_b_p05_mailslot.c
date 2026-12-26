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

/// The lengths a writer thread sends to a reader that is slower than it: both
/// ends of the 2000 byte limit, and records that hold their own number.
static const DWORD lengths[] = {2000, 4, 1999, 40, 400, 8, 1200, 4};
#define RECORDS (sizeof lengths / sizeof *lengths)

static DWORD WINAPI writer(void *h) {
  char record[2001];
  for (DWORD i = 0; i < RECORDS; i++) {
    memset(record, 'A' + i, sizeof record);
    memcpy(record, &i, 4);
    if (!put(h, record, lengths[i]))
      return 0;
  }
  return !put(h, record, sizeof record) ? GetLastError() : 0;
}

/// One thread writes while this one reads, with a buffer that only grows when
/// a record does not fit: every record comes whole, once and in order.
static void pipeline(HANDLE r, HANDLE w) {
  LONGLONG second = -10000000;
  QUERY q;
  DWORD last, seen = 0, grew = 0, right = 0, room = 4;
  WANT(set_timeout(r, second), OK);
  HANDLE t = CreateThread(NULL, 0, writer, w, 0, NULL);
  while (seen < RECORDS) {
    ST s = get(r, NULL, room);
    if (s == E_BUFFER_TOO_SMALL) {
      if (query(r, &q) != OK || q.next <= room || q.next > 2000)
        break;
      room = q.next, grew++;
      continue;
    }
    if (s != OK)
      break;
    right += io.Information == lengths[seen] && !memcmp(text, &seen, 4) &&
             (lengths[seen] == 4 ||
              text[lengths[seen] - 1] == (char)('A' + seen));
    // From one full record on, everything fits; start small again once.
    room = seen++ == 3 ? 5 : room;
  }
  check("every record", seen == RECORDS && right == RECORDS);
  check("grown to fit", grew == 3);
  WaitForSingleObject(t, INFINITE);
  GetExitCodeThread(t, &last);
  check("one byte too many", last != 0);
  observe("its error", last);
  CloseHandle(t);
  WANT(query(r, &q), OK);
  check("nothing left", q.next == NO_MESSAGE && q.count == 0);
  // A record of no bytes is one too.
  check("no bytes", put(w, NULL, 0));
  WANT(get(r, NULL, 0), OK);
  check("read", io.Information == 0);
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
  HANDLE b = client();
  pipeline(r, b);
  // 50 ms.
  WANT(set_timeout(r, -500000), OK);
  ULONGLONG start = GetTickCount64();
  WANT(get(r, NULL, 16), E_TIMEOUT);
  check("it waited", GetTickCount64() - start >= 30);
  WANT(query(r, &q), OK);
  check("the new time", q.timeout.QuadPart == -500000);
  // That a client may ask is known only from Wine; the contents are inferred.
  memset(&q, 0, sizeof q);
  WANT(query(b, &q), OK);
  observe("a client's maximum", q.max_message);
  observe("a client's count", q.count);
  observe("a client's change", (ULONG)set_timeout(b, 0));
  CloseHandle(r);
  // The error is run 51923981536's (D1331).
  check("closed", !put(b, "x", 1) && GetLastError() == ERROR_HANDLE_EOF);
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
