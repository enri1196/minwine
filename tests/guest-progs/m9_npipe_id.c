// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 follow-up (D347): GetNamedPipeClientProcessId,
// GetNamedPipeClientSessionId, GetNamedPipeServerProcessId and
// GetNamedPipeServerSessionId, self-checking. It runs the native probe
// (m9_npipe_id_probe.exe, beside it; it starts copies of itself as the
// client, the inheriting child and the server) and compares every line it
// prints with the line of the same name native run r2 printed on Windows
// Server 2025 (run 44079918869, built from 6a56425), embedded unedited from
// docs/m9-evidence/task15-npipe-id-probe-r2-windows/m9_npipe_id_probe-stdout.txt.
// Process ids are relations ("self", "child"), session ids relations to the
// PEB's. Rules instead of an exact match (D347):
// - SKIP: the session values themselves (minwine's session is 0, the
//   PEB's; Windows' the logon session) and ProcessIdToSessionId (a post-M9
//   row); a reconnected server end queried before its overlapped listen
//   completed (Windows: no client yet); a second client open with
//   FILE_READ_ATTRIBUTES only (Task 15's open rules, not these rows); the
//   FSCTL with a NULL output of length 4 (Windows: STATUS_BUFFER_TOO_SMALL,
//   minwine's decoder: an access violation); the standard output's ids,
//   which depend on what the runner made it (a file natively, the fixture's
//   pipe here, whose ids a received end does not know, D347);
// - IOSB: the FSCTL lines by their IO_STATUS_BLOCK only: Windows returns
//   STATUS_PENDING on the overlapped server end where minwine completes at
//   once, and the output bytes are a process id or a session id.
// Output: "FAIL <line> | want <r2 line>" for a difference, "<family>:
// ok|fail" per family, "m9 npipe id: pass|fail"; the exit code is the
// failures (at most 255).

#define PROBE_EXE L"m9_npipe_id_probe.exe"
#define R_IOSB 2

static const struct {
    const char *prefix;
    int rule;
} RULES[] = {
    {"session-of-self", 1},
    {"session-peb-zero ", 1},
    {"ids-server-reconnected ", 1},
    {"client-attributes-only ", 1},
    {"ids-client-attributes-only ", 1},
    {"fsctl-client-pid-null-out ", 1},
    {"ids-console-out ", 1},
    {"fsctl-", R_IOSB},
    {0, 0},
};

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn);

/// Native run r2's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task15-npipe-id-probe-r2-windows/m9_npipe_id_probe-stdout.txt"
    , 0};

#include "probecmp.h"

/// The "iosb=..." token of a value.
static const char *iosb(const char *s, unsigned n, unsigned *len) {
    for (unsigned i = 0; i + 5 <= n; i++)
        if (same_n(s + i, 5, "iosb=", 5)) {
            unsigned j = i;
            while (j < n && s[j] != ' ')
                j++;
            *len = j - i;
            return s + i;
        }
    *len = 0;
    return s;
}

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn) {
    if (rule == R_IOSB) {
        unsigned a, b;
        const char *x = iosb(g, gn, &a), *y = iosb(w, wn, &b);
        return a && same_n(x, a, y, b);
    }
    return same_n(g, gn, w, wn);
}

void entry(void) {
    probe_fixture("m9 npipe id");
}
