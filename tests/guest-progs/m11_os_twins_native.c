// level: crt
// cflags: -Wno-deprecated-declarations
//
// The case m11_os_twins on Windows (D1463), where it ends with an access violation
// (native run C9): each of its parts in a thread of its own, which a fault ends, and
// nothing kept back in stdout's buffer. A call that is to fail and faults instead is
// named, and the part goes on behind it. A FAIL line is an expectation of the case
// that Windows does not meet.
#include <windows.h>
static __thread CONTEXT behind;
static __thread volatile int guarded, faulted;
#define GUARDED(n, call) \
    do { \
        faulted = 0; \
        guarded = 1; \
        RtlCaptureContext(&behind); \
        if (!faulted) \
            (void)(call); \
        else \
            printf("faults %s\n", #n); \
        guarded = 0; \
    } while (0)
#define main case_main
#include "m11_os_twins.c"
#undef main

static const char *part;

static LONG CALLBACK fault(EXCEPTION_POINTERS *p) {
    DWORD code = p->ExceptionRecord->ExceptionCode;
    if (code >> 30 != 3 || code == 0xE06D7363)
        return EXCEPTION_CONTINUE_SEARCH;
    if (guarded && !faulted) {
        faulted = 1;
        *p->ContextRecord = behind;
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    printf("%s ends with 0x%08lX after %d checks\n", part, code, checks);
    ExitThread(1);
}

static DWORD WINAPI run(void *f) {
    P(SetHandler, _set_thread_local_invalid_parameter_handler)(app_handler);
    O(SetHandler, _set_thread_local_invalid_parameter_handler)(os_handler);
    ((void (*)(void))f)();
    printf("%s done\n", part);
    return 0;
}

#define PART(name) \
    { #name, (void *)name }

static const struct {
    const char *name;
    void *run;
} parts[] = {
    PART(time_zone), PART(environment), PART(locales), PART(k1), PART(convert), PART(strings),
    PART(sorts_paths_time_heap), PART(invalid_and_threads), PART(descriptors), PART(streams),
    PART(shared_process), PART(shared_streams), PART(new_handlers), PART(own_copies),
    PART(terminate_handlers), PART(signal_table), PART(fmodes), PART(mbcs), PART(mbstates), PART(printfs),
    PART(wide_streams), PART(narrow_names), PART(strftimes), PART(narrow_argv), PART(abort_behavior),
    PART(end_threads), PART(thread_locales), PART(slice3_group1), PART(slice3_group2), PART(slice3_group3),
    PART(slice3_group4), PART(slice3_group5), PART(r3_twins), PART(exits),
};

int main(int argc, char **argv) {
    if (argc > 1)
        return case_main(argc, argv);
    setvbuf(stdout, NULL, _IONBF, 0);
    ucrt = LoadLibraryW(L"ucrtbase.dll");
    GetTempPathW(MAX_PATH, tmp);
    GetTempPathA(MAX_PATH, tmpa);
    resolve_all();
    app_errno = (ErrnoFn)sym("_errno");
    os_errno = (ErrnoFn)sym("_o__errno");
    app_get_dos = (GetDos)sym("_get_doserrno");
    os_get_dos = (GetDos)sym("_o__get_doserrno");
    app_set_dos = (SetDos)sym("_set_doserrno");
    os_set_dos = (SetDos)sym("_o__set_doserrno");
    AddVectoredExceptionHandler(1, fault);
    for (size_t i = 0; i < sizeof parts / sizeof *parts; i++) {
        part = parts[i].name;
        HANDLE t = CreateThread(NULL, 0, run, parts[i].run, 0, NULL);
        if (WaitForSingleObject(t, 30000)) {
            printf("%s does not come back after %d checks\n", part, checks);
            break;
        }
        CloseHandle(t);
    }
    printf("%d checks, %d failures\n", checks, failures);
    return 0;
}
