// level: kernel32-only
// cflags: -fno-builtin
//
// How C++ and structured exceptions leave the program's code (D1462): runs the
// four probes of its width (m11_cxxeh_probe2 and _async over vcruntime140,
// m11_ucrt_eh_probe and m11_msvcrt_eh_probe) and compares each line they print
// with what the same programs printed on Windows, native run C4
// (docs/m11-evidence/typed/C4). Checked by the program itself (D49): a line for
// each difference, and their number is the exit code.
//
// Left out: a STATUS_LONGJUMP that leaves a catch block in 64 bits. longjmp may
// not do that (Learn, "longjmp"), and Windows ends the process there.

typedef unsigned long DWORD;
typedef void *HANDLE;

typedef struct {
    DWORD size;
    void *reserved, *desktop, *title;
    DWORD place[7], flags;
    unsigned short show, more;
    void *bytes;
    HANDLE input, output, error;
} Startup;

typedef struct {
    HANDLE process, thread;
    DWORD ids[2];
} Started;

typedef struct {
    DWORD size;
    void *descriptor;
    int inherit;
} Security;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) int __stdcall ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
__declspec(dllimport) int __stdcall CreatePipe(HANDLE *, HANDLE *, Security *, DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD);
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *,
                                                   const char *, Startup *, Started *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);

/// Not printed.
#define NONE 0xFFFFFFFFu

static const struct {
    const char *name;
    DWORD values[8];
} rows[] = {
#include "m11_cxxeh_unwinds.inc"
};
#define ROWS ((int)(sizeof rows / sizeof *rows))

#ifdef __i386__
#define FIRST 4
#define PREFIX "m11_wow64_"
#else
#define FIRST 0
#define PREFIX "m11_"
#endif
static const char *const programs[] = {PREFIX "cxxeh_probe2.exe", PREFIX "cxxeh_probe2_async.exe",
                                       PREFIX "ucrt_eh_probe.exe", PREFIX "msvcrt_eh_probe.exe"};

static int failures;
static char text[65536];

static int length(const char *s) {
    int n = 0;
    while (s[n])
        n++;
    return n;
}

static void out(const char *s) {
    DWORD written;
    WriteFile(GetStdHandle((DWORD)-11), s, (DWORD)length(s), &written, 0);
}

static void wrong(const char *program, const char *name, const char *what) {
    out(program), out(": "), out(name), out(": "), out(what), out("\n");
    failures++;
}

/// Whether `s` begins with `start`: what follows it, or 0.
static const char *after(const char *s, const char *start) {
    while (*start)
        if (*s++ != *start++)
            return 0;
    return s;
}

/// What `program` prints, in `text`.
static void run(const char *program) {
    static char path[1024];
    int n = (int)GetModuleFileNameA(0, path, 900), used = 0;
    while (n && path[n - 1] != '\\')
        n--;
    for (int i = 0; (path[n + i] = program[i]); i++)
        ;
    HANDLE from, to;
    Security inherited = {sizeof inherited, 0, 1};
    CreatePipe(&from, &to, &inherited, 0);
    Startup startup = {.size = sizeof startup, .flags = 0x100 /* STARTF_USESTDHANDLES */, .output = to, .error = to};
    Started started;
    text[0] = 0;
    if (CreateProcessA(path, 0, 0, 0, 1, 0, 0, 0, &startup, &started)) {
        CloseHandle(to);
        DWORD got;
        while (used < (int)sizeof text - 1 && ReadFile(from, text + used, (DWORD)sizeof text - 1 - (DWORD)used, &got, 0) &&
               got)
            used += (int)got;
        text[used] = 0;
        WaitForSingleObject(started.process, 0xFFFFFFFF);
        CloseHandle(started.process);
        CloseHandle(started.thread);
    } else {
        CloseHandle(to);
    }
    CloseHandle(from);
}

/// The number a line ends with, decimal or 0x and hexadecimal.
static DWORD number(const char *s) {
    DWORD v = 0;
    int hexadecimal = after(s, "0x") != 0;
    for (s += hexadecimal ? 2 : 0; *s; s++)
        v = v * (hexadecimal ? 16 : 10) + (DWORD)(*s > '9' ? *s - 'A' + 10 : *s - '0');
    return v;
}

static int left_out(const char *name, int column) {
    const char *rest = after(name, "child.longjump ");
    return column < 4 && rest && !after(rest, "code.80000026.object") && !after(rest, "code.80000026.try");
}

static void compare(const char *program, int column) {
    static char seen[ROWS], name[256];
    char child[64] = "";
    for (int r = 0; r < ROWS; r++)
        seen[r] = 0;
    for (char *line = text, *next; *line; line = next) {
        for (next = line; *next && *next != '\n'; next++)
            ;
        if (*next)
            *next++ = 0;
        const char *rest;
        if ((rest = after(line, "-- "))) {
            int n = 0;
            for (; rest[n] && n < 62; n++)
                child[n] = rest[n];
            child[n++] = ' ';
            child[n] = 0;
            continue;
        }
        // "child name=value", "child exit 0xvalue", or a text, which counts 1.
        DWORD value = 1;
        int n = 0;
        for (; child[n]; n++)
            name[n] = child[n];
        int at_exit = after(line, "exit 0x") != 0;
        for (int i = 0; line[i] && n < 255; i++, n++) {
            if (at_exit ? line[i] == ' ' : line[i] == '=') {
                value = number(line + i + 1);
                break;
            }
            name[n] = line[i];
        }
        name[n] = 0;
        if (at_exit)
            child[0] = 0;
        int r = 0;
        while (r < ROWS && ((rest = after(name, rows[r].name)) == 0 || *rest))
            r++;
        if (left_out(name, column))
            continue;
        if (r == ROWS || rows[r].values[column] == NONE)
            wrong(program, name, "not printed on Windows");
        else if (seen[r]++)
            wrong(program, name, "twice");
        else if (rows[r].values[column] != value)
            wrong(program, name, "another value on Windows");
    }
    for (int r = 0; r < ROWS; r++)
        if (rows[r].values[column] != NONE && !seen[r] && !left_out(rows[r].name, column))
            wrong(program, rows[r].name, "missing");
}

void entry(void) {
    for (int p = 0; p < 4; p++) {
        run(programs[p]);
        compare(programs[p], FIRST + p);
    }
    out(failures ? "different\n" : "as on Windows\n");
    ExitProcess((unsigned)failures);
}
