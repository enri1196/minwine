// level: crt
// link: ntdll
//
// M11, D1326, self-checking (D49, oracle = no): DbgPrint and its family, whose
// text a debugger gets as OUTPUT_DEBUG_STRING_EVENT, and the filters. From
// Learn: DbgPrintEx's levels below 32 are bit numbers, and only errors are
// shown by default. From native run 52106714478 (D1417): DbgPrint is never
// filtered, a text has 512 bytes with its NUL and ends in a newline if it was
// cut, a component there is not shows nothing, and DbgPrompt is a breakpoint.
#include "m11_b_p18.h"
#include <stdarg.h>

ULONG __cdecl DbgPrint(PCSTR format, ...);
ULONG __cdecl DbgPrintEx(ULONG component, ULONG level, PCSTR format, ...);
ULONG __cdecl DbgPrintReturnControlC(PCSTR format, ...);
ULONG NTAPI vDbgPrintEx(ULONG component, ULONG level, PCSTR format, va_list args);
ULONG NTAPI vDbgPrintExWithPrefix(PCSTR prefix, ULONG component, ULONG level, PCSTR format, va_list args);
ULONG NTAPI DbgPrompt(PCSTR prompt, PSTR response, ULONG length);
NTSTATUS NTAPI DbgQueryDebugFilterState(ULONG component, ULONG level);
NTSTATUS NTAPI DbgSetDebugFilterState(ULONG component, ULONG level, BOOLEAN state);
NTSTATUS NTAPI NtQueryDebugFilterState(ULONG component, ULONG level);
NTSTATUS NTAPI NtSetDebugFilterState(ULONG component, ULONG level, BOOLEAN state);

#define IHVDRIVER 77

static ULONG with(PCSTR prefix, ULONG level, PCSTR format, ...) {
    va_list args;
    va_start(args, format);
    ULONG s = prefix ? vDbgPrintExWithPrefix(prefix, IHVDRIVER, level, format, args)
                     : vDbgPrintEx(IHVDRIVER, level, format, args);
    va_end(args);
    return s;
}

/// The texts, all of which report success with a debugger and without.
static ULONG texts(void) {
    char filler[700];
    memset(filler, 'x', sizeof filler - 1);
    filler[sizeof filler - 1] = 0;
    ULONG bad = DbgPrint("plain\n");
    bad |= DbgPrint("%s %d %c %#x %ls %I64d", "text", -5, 'z', 0x1F, L"wide", 1234567890123LL);
    bad |= DbgPrintEx(IHVDRIVER, 3, "hidden");
    bad |= DbgPrintEx(IHVDRIVER, 0, "%d%d%d%d", 1, 2, 3, 4);
    bad |= DbgPrintReturnControlC("%u", 7u);
    bad |= with(NULL, 0, "%s", "v");
    bad |= with("prefix: ", 0, "%s", "v");
    bad |= with("hidden: ", 2, "%s", "v");
    bad |= DbgPrint("%s", filler);
    return bad;
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "prompt")) return DbgPrompt("? ", (char[4]){0}, 4);
    if (argc > 1) return texts() == 0 && IsDebuggerPresent() ? 0x77 : 1;
    is("quiet", texts(), 0);
    // Nobody handles its breakpoint.
    is("prompt", start("prompt", 0) ? finish() : 0, STATUS_BREAKPOINT);
    is("error-shown", NtQueryDebugFilterState(IHVDRIVER, 0), 1);
    is("info-hidden", NtQueryDebugFilterState(IHVDRIVER, 3), 0);
    is("bits-shown", DbgQueryDebugFilterState(IHVDRIVER, 0x80000001), 1);
    is("no-component", (DWORD)DbgQueryDebugFilterState(0x10000, 0), 0);
    // An administrator may (the run), who puts it back here.
    DWORD s = NtSetDebugFilterState(IHVDRIVER, 3, TRUE);
    check("set", s == 0 || s == 0xC0000022);
    is("is-set", NtQueryDebugFilterState(IHVDRIVER, 3), s == 0);
    is("dbg-set", (DWORD)DbgSetDebugFilterState(IHVDRIVER, 3, FALSE), s);

    static const char *want[] = {"plain\n", "text -5 z 0x1f wide 1234567890123", "1234", "7", "v", "prefix: v", NULL};
    DEBUG_EVENT e;
    check("start", start("texts", DEBUG_ONLY_THIS_PROCESS));
    if (!to_breakpoint(&e)) return 1;
    go_on(&e, DBG_CONTINUE);
    for (int i = 0; i < 7 && until(&e, OUTPUT_DEBUG_STRING_EVENT); i++) {
        char text[600] = {0}, cut[512] = {0}, name[16];
        memset(cut, 'x', 510);
        cut[510] = '\n';
        const char *expected = want[i] ? want[i] : cut;
        ReadProcessMemory(child_.hProcess, e.u.DebugString.lpDebugStringData, text, strlen(expected), NULL);
        sprintf(name, "text-%d", i);
        check(name, !strcmp(text, expected));
        sprintf(name, "length-%d", i);
        is(name, e.u.DebugString.nDebugStringLength, strlen(expected) + 1);
        // What the debugger makes of it does not matter to the program.
        go_on(&e, i % 2 ? DBG_CONTINUE : DBG_EXCEPTION_NOT_HANDLED);
    }
    if (!until(&e, EXIT_PROCESS_DEBUG_EVENT)) return 1;
    go_on(&e, DBG_CONTINUE);
    is("exit", finish(), 0x77);
    printf("failures: %d\n", failures);
    return failures != 0;
}
