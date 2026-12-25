// What the observation programs m11_waves_*_probe.c share: they ask Windows
// what the broad API packages (D1270 to D1323) infer or know only from Wine.
// They check nothing. A program prints "[section]" and named result lines,
// and never an address, a pid, a path, or a name or measure of the machine.
//
// Each section runs in a child process of the program, with a time limit, so
// that one that crashes, corrupts its stack or hangs loses only its own rest:
// the parent prints how it ended. `program section` runs one section alone.
// `P` makes a call whose exception is an answer. Functions are looked up at
// run time: one that is missing is a line, and its questions are not asked.
#pragma once
#pragma clang diagnostic ignored "-Wunused-function"
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define COUNT(a) ((int)(sizeof(a) / sizeof *(a)))

// ---------------------------------------------------------------- exceptions

static DWORD raised;

#ifdef _WIN64
#define GUARD(statement)                                                                                               \
    do {                                                                                                               \
        raised = 0;                                                                                                    \
        __try {                                                                                                        \
            statement;                                                                                                 \
        } __except (raised = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                          \
        }                                                                                                              \
    } while (0)
#else
// The toolchain has no __try for this width: a frame of the thread's own list
// (fs:[0]) whose handler goes back to GUARD.
struct seh {
    struct seh *next;
    void *handler;
    void *back[5];
};
static inline struct seh *frames(void) {
    struct seh *p;
    __asm__ volatile("movl %%fs:0, %0" : "=r"(p));
    return p;
}
static inline void set_frames(struct seh *p) {
    __asm__ volatile("movl %0, %%fs:0" : : "r"(p) : "memory");
}
__attribute__((noreturn, noinline)) static void go_back(struct seh *s) {
    __builtin_longjmp(s->back, 1);
}
static int __cdecl on_exception(EXCEPTION_RECORD *r, void *frame, CONTEXT *c, void *d) {
    (void)c, (void)d;
    if (r->ExceptionFlags & 6) // Unwinding.
        return 1;
    raised = r->ExceptionCode;
    set_frames(frame);
    go_back(frame);
}
#define GUARD(statement)                                                                                               \
    do {                                                                                                               \
        struct seh seh_;                                                                                               \
        raised = 0;                                                                                                    \
        seh_.next = frames();                                                                                          \
        seh_.handler = (void *)on_exception;                                                                           \
        if (!__builtin_setjmp(seh_.back)) {                                                                            \
            set_frames(&seh_);                                                                                         \
            statement;                                                                                                 \
        }                                                                                                              \
        set_frames(seh_.next);                                                                                         \
    } while (0)
#endif

// The last call's result and error.
static volatile long long result;
static DWORD error;

/// `name: <result> error <last error>`, 12345 being one the call left alone,
/// without the end of the line; or the exception. True when the call returned.
#define P_(name, format, expr)                                                                                         \
    ({                                                                                                                 \
        result = 0;                                                                                                    \
        SetLastError(12345);                                                                                           \
        GUARD(result = (long long)(expr));                                                                             \
        error = GetLastError();                                                                                        \
        printf("%s: ", name);                                                                                          \
        if (raised)                                                                                                    \
            printf("exception %lx", raised);                                                                           \
        else                                                                                                           \
            printf(format " error %lu", result, error);                                                                \
        !raised;                                                                                                       \
    })
/// The result in decimal, or in hexadecimal: the end of the line is not printed.
#define P(name, expr) P_(name, "%lld", expr)
#define X(name, expr)                                                                                                  \
    ({                                                                                                                 \
        result = 0;                                                                                                    \
        GUARD(result = (unsigned)(expr));                                                                              \
        printf("%s: ", name);                                                                                          \
        raised ? printf("exception %lx", raised) : printf("%llx", result);                                             \
        !raised;                                                                                                       \
    })
/// The same with the end of the line.
#define PL(name, expr) ((void)P(name, expr), (void)putchar('\n'))
#define XL(name, expr) ((void)X(name, expr), (void)putchar('\n'))
/// Whether a pointer or handle came back, never which.
#define NL(name, expr) PL(name, (expr) != 0)

// ---------------------------------------------------------------- functions

/// `F(NTSTATUS NTAPI, NtClose, (HANDLE h))` declares the pointer pNtClose, and
/// `HAS(module, NtClose)` fills it, or prints that it is missing.
#define F(type, name, args)                                                                                            \
    typedef type name##_t args;                                                                                        \
    static name##_t *p##name
#define HAS(module, name) ((p##name = (name##_t *)(void *)GetProcAddress(module, #name)) != NULL || missing(#name))
static inline int missing(const char *name) {
    printf("missing %s\n", name);
    return 0;
}

static HMODULE nt, base, k32;

// ---------------------------------------------------------------- text

static inline void put_a(const char *s, int n) {
    putchar('"');
    for (int i = 0; n < 0 ? s[i] != 0 : i < n; i++)
        if (s[i] >= 0x20 && s[i] < 0x7F)
            putchar(s[i]);
        else
            printf("<%x>", (unsigned char)s[i]);
    putchar('"');
}
static inline void put_w(const WCHAR *s, int n) {
    putchar('"');
    for (int i = 0; n < 0 ? s[i] != 0 : i < n; i++)
        if (s[i] >= 0x20 && s[i] < 0x7F)
            putchar((char)s[i]);
        else
            printf("<%x>", s[i]);
    putchar('"');
}
static inline void put_bytes(const void *p, int n) {
    for (int i = 0; i < n; i++)
        printf("%s%02x", i ? " " : "", ((const BYTE *)p)[i]);
}

// ---------------------------------------------------------------- arguments

#ifdef __i386__
/// How many bytes of arguments a function of the 32-bit system takes off the
/// stack, that is, how many it declares (stdcall), when called with `n` words.
/// -1 when it raises: the arguments given were none it can take.
static __attribute__((noinline)) int popped_of(void *f, const DWORD *args, int n) {
    int before = 0, after = 0;
    DWORD block[20] = {0};
    memcpy(block, args, 4 * n);
    __asm__ volatile("movl %%esp, %%ebx\n\t"
                     "subl $80, %%esp\n\t"
                     "movl %%esp, %%edi\n\t"
                     "movl $20, %%ecx\n\t"
                     "cld\n\t"
                     "rep movsl\n\t"
                     "movl %%esp, %%edi\n\t"
                     "call *%%eax\n\t"
                     "movl %%esp, %%eax\n\t"
                     "movl %%ebx, %%esp\n\t"
                     : "=a"(after), "=D"(before)
                     : "a"(f), "S"(block)
                     : "ebx", "ecx", "edx", "memory", "cc");
    return after - before;
}
static inline void popped(HMODULE m, const char *name, const DWORD *args, int n) {
    void *f = (void *)GetProcAddress(m, name);
    volatile int bytes = -1;
    if (!f) {
        missing(name);
        return;
    }
    GUARD(bytes = popped_of(f, args, n));
    printf("%s takes ", name);
    raised ? printf("exception %lx\n", raised) : printf("%d bytes\n", bytes);
}
#endif

// ---------------------------------------------------------------- sections

typedef struct {
    const char *name; // One that starts with '-' runs only when a section starts it.
    void (*run)(void);
    int each;    // Above 0: that many children, one for each value of `which`.
    int seconds; // 0: 30
} Section;

/// Which question of a section that has a child for each.
static int which;
/// The last argument of every child: a pattern that no file matches at its start.
#define WILD "w?ld*.txt"

/// Its own folder, made by `in_own_folder` and removed by `main_of`.
static inline void own_folder(char *path, const char *program) {
    char temp[MAX_PATH];
    GetTempPathA(sizeof temp, temp);
    sprintf(path, "%.200s%s", temp, program);
}
static inline void empty_folder(const char *path) {
    char pattern[MAX_PATH + 8], file[2 * MAX_PATH];
    WIN32_FIND_DATAA d;
    sprintf(pattern, "%.250s\\*", path);
    HANDLE h = FindFirstFileA(pattern, &d);
    if (h == INVALID_HANDLE_VALUE)
        return;
    do {
        if (!strcmp(d.cFileName, ".") || !strcmp(d.cFileName, ".."))
            continue;
        sprintf(file, "%.250s\\%.250s", path, d.cFileName);
        if (d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY && !(d.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT))
            empty_folder(file);
        else
            DeleteFileA(file);
    } while (FindNextFileA(h, &d));
    FindClose(h);
    RemoveDirectoryA(path);
}

/// Runs `line` in `folder` for at most `seconds`, and says when it did not end well.
static void child(char *line, const char *folder, DWORD seconds) {
    STARTUPINFOA si = {.cb = sizeof si, .dwFlags = STARTF_USESTDHANDLES};
    PROCESS_INFORMATION pi;
    DWORD code = 0;
    // What a section leaves running ends with its job.
    HANDLE job = CreateJobObjectA(NULL, NULL);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limit = {0};
    limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limit, sizeof limit);
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, CREATE_SUSPENDED, NULL, folder, &si, &pi)) {
        printf("  not started, error %lu\n", GetLastError());
        CloseHandle(job);
        return;
    }
    AssignProcessToJobObject(job, pi.hProcess);
    ResumeThread(pi.hThread);
    if (WaitForSingleObject(pi.hProcess, 1000 * seconds)) {
        TerminateProcess(pi.hProcess, 3);
        WaitForSingleObject(pi.hProcess, 5000);
        printf("\n  stopped after its time\n");
    } else if (GetExitCodeProcess(pi.hProcess, &code) && code) {
        printf("\n  ended with %lx\n", code);
    }
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(job);
}

/// Every section in turn as a child, or the one the command line names. The
/// current directory of a child is an empty folder of the program's own.
static int main_of(const char *program, const Section *s, int n, int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    nt = GetModuleHandleA("ntdll.dll");
    base = GetModuleHandleA("kernelbase.dll");
    k32 = GetModuleHandleA("kernel32.dll");
    if (argc > 1) {
        for (int i = 0; i < n; i++)
            if (!strcmp(argv[1], s[i].name)) {
                which = argc > 2 ? atoi(argv[2]) : 0;
                s[i].run();
                return 0;
            }
        return 2;
    }
    char exe[MAX_PATH], folder[MAX_PATH], line[2 * MAX_PATH];
    GetModuleFileNameA(NULL, exe, sizeof exe);
    own_folder(folder, program);
    for (int i = 0; i < n; i++) {
        if (s[i].name[0] == '-')
            continue;
        printf("[%s]\n", s[i].name);
        for (int k = 0; k < (s[i].each ? s[i].each : 1); k++) {
            CreateDirectoryA(folder, NULL);
            sprintf(line, "\"%s\" %s %d " WILD, exe, s[i].name, k);
            child(line, folder, s[i].seconds ? s[i].seconds : 30);
            empty_folder(folder);
        }
    }
    printf("END\n");
    return 0;
}
