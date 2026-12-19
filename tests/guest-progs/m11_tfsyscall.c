// level: crt
//
// M11, D982: a raw `syscall` executed with the trap flag (TF) set, checked
// against native run 50469788426 of m11_tfsyscall_probe (Windows 26100,
// docs/m11-evidence/tfsyscall/run-50469788426/). Runs m11_tfsyscall_probe.exe
// (beside this program) with its output in a pipe and compares it line by
// line with the run's stdout:
//   - raw.*: the `syscall` steps as one instruction: the single step after
//     it is at the next instruction with RAX the service's status, and no
//     step is taken anywhere else. Number 0xFFFFFFFF without user32.dll is
//     the access violation of D977, which reaches the program's top-level
//     filter.
//   - stub.*: ntdll's own ZwClose called with TF set completes with its
//     status and the caller gets its step once back in its own code.
//     minwine's stubs are not Windows' (D953): the steps inside ntdll are
//     not compared, only that they are all in ntdll and that the last one is
//     the caller's, with the status.
// The ZwClose number in raw.close.null's sequence is the position of ZwClose
// among the Zw* exports of the ntdll this program runs on (D953), which the
// checker computes as the probe does; Windows' own was 0xF.
//
// Self-checking: prints "<line> ok" or "<line> FAIL (Windows <line>)" for
// each line and exits with the number of failures. The probe prints no
// address, handle or pointer value.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// docs/m11-evidence/tfsyscall/run-50469788426/m11_tfsyscall_probe-stdout.txt;
// %s marks the ZwClose number, "*" a line checked by rule (above).
static const char *const WINDOWS[] = {
    "raw.close.null.status: 0xC0000008",
    "raw.close.null.steps: 5",
    "raw.close.null.sequence: mov_eax(rax=0x0) syscall(rax=0x%lX) after(rax=0xC0000008) ret(rax=0xC0000008) "
    "other(rax=0xC0000008)",
    "raw.close.null.exit: 0x00000000",
    "raw.fff.status: 0xC000001C",
    "raw.fff.steps: 5",
    "raw.fff.sequence: mov_eax(rax=0xFFF) syscall(rax=0xFFF) after(rax=0xC000001C) ret(rax=0xC000001C) "
    "other(rax=0xC000001C)",
    "raw.fff.exit: 0x00000000",
    "unhandled: 0xC0000005",
    "raw.ffffffff.exit: 0xE0000001",
    "stub.close.null.status: 0xC0000008",
    "*steps",
    "*sequence",
    "stub.close.null.exit: 0x00000000",
    "done",
};
#define COUNT (sizeof WINDOWS / sizeof WINDOWS[0])

static char out[64 * 1024];

typedef struct {
    DWORD rva;
    const char *name;
} ZW;
static ZW zw[4096];

static int by_rva(const void *a, const void *b) {
    DWORD x = ((const ZW *)a)->rva, y = ((const ZW *)b)->rva;
    return x < y ? -1 : x > y;
}

// ZwClose's position among ntdll's Zw* exports sorted by address (D953).
static unsigned long zw_close_number(void) {
    BYTE *nt = (BYTE *)GetModuleHandleW(L"ntdll.dll");
    IMAGE_NT_HEADERS64 *h = (IMAGE_NT_HEADERS64 *)(nt + ((IMAGE_DOS_HEADER *)nt)->e_lfanew);
    IMAGE_DATA_DIRECTORY d = h->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    IMAGE_EXPORT_DIRECTORY *ex = (IMAGE_EXPORT_DIRECTORY *)(nt + d.VirtualAddress);
    DWORD *names = (DWORD *)(nt + ex->AddressOfNames);
    WORD *ords = (WORD *)(nt + ex->AddressOfNameOrdinals);
    DWORD *funcs = (DWORD *)(nt + ex->AddressOfFunctions);
    int n = 0;
    for (DWORD i = 0; i < ex->NumberOfNames && n < 4096; i++) {
        const char *s = (const char *)(nt + names[i]);
        DWORD rva = funcs[ords[i]];
        if (s[0] == 'Z' && s[1] == 'w' && !(rva >= d.VirtualAddress && rva < d.VirtualAddress + d.Size))
            zw[n++] = (ZW){rva, s};
    }
    qsort(zw, n, sizeof zw[0], by_rva);
    for (int i = 0; i < n; i++)
        if (!strcmp(zw[i].name, "ZwClose"))
            return (unsigned long)i;
    return 0xFFF;
}

static int stub_steps = -1;

// stub.close.null.sequence: every step in ntdll, the last one the caller's
// with the status; the count matches the steps line.
static int stub_sequence_ok(const char *line) {
    const char *prefix = "stub.close.null.sequence: ";
    if (strncmp(line, prefix, strlen(prefix)))
        return 0;
    // Items are "<point>(<values>)", separated by one space.
    int items = 0, caller_last = 0;
    for (const char *item = line + strlen(prefix); *item;) {
        const char *end = strchr(item, ')');
        if (!end || caller_last)
            return 0;
        items++;
        if (!strncmp(item, "caller(rax=0xC0000008)", (size_t)(end + 1 - item)) && end + 1 - item == 22)
            caller_last = 1;
        else if (strncmp(item, "ntdll_", 6))
            return 0;
        item = end[1] == ' ' ? end + 2 : end + 1;
    }
    return caller_last && items == stub_steps;
}

int main(void) {
    char cmd[MAX_PATH + 32];
    GetModuleFileNameA(NULL, cmd + 1, MAX_PATH);
    cmd[0] = '"';
    char *slash = strrchr(cmd, '\\');
    if (!slash) {
        printf("own path: FAIL\n");
        return 1;
    }
    strcpy(slash + 1, "m11_tfsyscall_probe.exe\"");
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0) || !SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0)) {
        printf("pipe: FAIL (error %lu)\n", (unsigned long)GetLastError());
        return 1;
    }
    STARTUPINFOA si = {sizeof si};
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        printf("probe started: FAIL (error %lu)\n", (unsigned long)GetLastError());
        return 1;
    }
    CloseHandle(wr);
    DWORD len = 0, got;
    while (len < sizeof out - 1 && ReadFile(rd, out + len, (DWORD)(sizeof out - 1 - len), &got, NULL) && got)
        len += got;
    out[len] = 0;
    DWORD code = 1;
    WaitForSingleObject(pi.hProcess, 600000);
    GetExitCodeProcess(pi.hProcess, &code);
    printf("probe exit: 0x%08lX %s\n", (unsigned long)code, code == 0 ? "ok" : "FAIL (Windows 0x00000000)");
    int failures = code != 0;
    unsigned long number = zw_close_number();
    char *line = out;
    for (size_t i = 0; i < COUNT; i++) {
        char *next = line ? strchr(line, '\n') : NULL;
        if (next) {
            *next = 0;
            if (next > line && next[-1] == '\r')
                next[-1] = 0;
        }
        const char *have = line && *line ? line : "(no line)";
        char want[512];
        int ok;
        if (!strcmp(WINDOWS[i], "*steps")) {
            snprintf(want, sizeof want, "stub.close.null.steps: the sequence's count");
            ok = sscanf(have, "stub.close.null.steps: %d", &stub_steps) == 1 && stub_steps > 0;
        } else if (!strcmp(WINDOWS[i], "*sequence")) {
            snprintf(want, sizeof want, "stub.close.null.sequence: steps in ntdll, then caller(rax=0xC0000008)");
            ok = stub_sequence_ok(have);
        } else {
            snprintf(want, sizeof want, WINDOWS[i], number);
            ok = !strcmp(have, want);
        }
        if (ok && WINDOWS[i][0] == '*')
            printf("%s ok\n", want); // minwine's own stub: no values printed
        else if (ok)
            printf("%s ok\n", have);
        else
            printf("%s FAIL (Windows %s)\n", have, want);
        failures += !ok;
        line = next ? next + 1 : NULL;
    }
    if (line && *line) {
        printf("extra output: FAIL\n");
        failures++;
    }
    return failures;
}
