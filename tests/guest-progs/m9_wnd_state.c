// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 04 follow-up (D344): window state, text, parents and class longs,
// self-checking. It runs the native probe (m9_wnd_state_probe.exe, beside
// it) and compares every line it prints with the line of the same name
// native run r2 printed on Windows Server 2025 (run 44079918869, built from
// 6a56425), embedded unedited from
// docs/m9-evidence/task04-wnd-state-probe-r2-windows/m9_wnd_state_probe-stdout.txt.
// So every expected value is one a native run printed. The lines D344
// records as differences are left out (SKIP):
// - a handle truncated to 32 bits or with other upper bits: Windows'
//   HWNDs are 32-bit values, minwine's are not (D234), so IsWindow and
//   GetWindowLong refuse the truncated forms;
// - the desktop window's thread and process: another process's on Windows,
//   none here;
// - owned and child windows, GetAncestor and SetParent to a real parent:
//   the child-window model is Task 26's; minwine refuses them;
// - SetParent's hide-and-show of a visible window and its activation
//   messages, and the style after it (WS_CLIPSIBLINGS): minwine changes
//   nothing for a top-level window set to the desktop.
// Output: "FAIL <line> | want <r2 line>" for a difference, "<family>:
// ok|fail" per family, "m9 wnd state: pass|fail"; the exit code is the
// failures (at most 255).

#define PROBE_EXE L"m9_wnd_state_probe.exe"

static const struct {
    const char *prefix;
    int rule;
} RULES[] = {
    {"iswindow-low32 ", 1},
    {"iswindow-low16-ffff ", 1},
    {"iswindow-high-bits ", 1},
    {"handle-upper32-zero ", 1},
    {"getlong-low32 ", 1},
    {"thread-desktop ", 1},
    {"ancestor-", 1},
    {"create-owned-", 1},
    {"parent-owned-", 1},
    {"create-child ", 1},
    {"parent-child ", 1},
    {"visible-child-hidden-parent ", 1},
    {"setparent-null-trace ", 1},
    {"setparent-desktop-trace ", 1},
    {"setparent-desktop-style ", 1},
    {"setparent-other ", 1},
    {"setparent-other-trace ", 1},
    {"setparent-back ", 1},
    {"setparent-other-thread-", 1},
    {0, 0},
};

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn);

/// Native run r2's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task04-wnd-state-probe-r2-windows/m9_wnd_state_probe-stdout.txt"
    , 0};

#include "probecmp.h"

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn) {
    (void)rule;
    return same_n(g, gn, w, wn);
}

void entry(void) {
    probe_fixture("m9 wnd state");
}
