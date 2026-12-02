// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 41 (the user's decision of 2026-12-02: probe and implement
// ntdll's undocumented RtlGetFileMUIPath): an observation-only probe of it
// on native Windows, side by side with GetFileMUIPath on the same files.
// It reuses m9_mui_probe.c's satellite writer and output helpers by
// including that file with its entry renamed; m9_mui_probe itself is
// unchanged.
//
// The calls use the public phnt declaration (ntrtl.h):
//   NTSTATUS RtlGetFileMUIPath(ULONG Flags, PCWSTR FilePath,
//       PWSTR Language, PULONG LanguageLength, PWSTR FileMUIPath,
//       PULONG FileMUIPathLength, PULONGLONG Enumerator)
// Every call runs under __try; the language and path buffers start as
// 0xAAAA units and the lengths as given, so what the call writes shows.
//
// Lines:
//   observe rmp-<file>-<flags>-<setting> <i> st=<NTSTATUS>|exc:<code> lang=<text> lcch=<n> path=<path> pcch=<n> en=<n|large>
//   observe gmp-<file>-<flags>-<setting> <i> r= e= lang= lcch= path= pcch= en=   (GetFileMUIPath, same arguments)
//   observe rmp-<file>-sizeq-<setting> ...   (NULL path buffer, length 0)
//   observe rmp-<file>-shortlang-<setting> ... (language buffer of 2 units)
//   observe rmp-<file>-nulllen-<setting> st=|exc:  (NULL language length)
// Files: exe (no RT_MUI), missing, kernelbase (Windows' own satellite),
// int and ext (the generated language-neutral files of m9_mui_probe's
// satellite family) and int-it (an it-IT satellite). Settings: default and
// thread-it (thread list it-IT). Paths print relative to <sat>, <work> or
// %SystemRoot%. The program exits 0.

// The entry's name is kept across the include, so a program that
// compiles this probe in under another name (m9_rtlmuipath.c's
// "#define entry probe_entry") renames this file's entry, not
// m9_mui_probe's.
#pragma push_macro("entry")
#undef entry
#define entry m9_mui_probe_entry
#include "m9_mui_probe.c"
#undef entry
#pragma pop_macro("entry")

typedef LONG(NTAPI *rtl_mui_path_fn)(ULONG, PCWSTR, PWSTR, PULONG, PWSTR, PULONG, PULONGLONG);
static rtl_mui_path_fn RtlGetFileMUIPath_;

static void rmp_line(const char *k, int i, LONG st, DWORD exc, ULONG cl, ULONG cp, ULONGLONG en) {
    head("rmp", k);
    if (i >= 0) {
        out(num(i));
        out(" ");
    }
    put_st(st, exc);
    out(" lang=");
    put_wz(mp_lang, 64);
    out(" lcch=");
    out(cl == SENT_U32 ? "sentinel" : num(cl));
    out(" path=");
    put_pathz(mp_path, 1024);
    out(" pcch=");
    out(cp == SENT_U32 ? "sentinel" : num(cp));
    put_en(en);
    out("\n");
}

static LONG rmp_call(DWORD flags, const WCHAR *file, ULONG *cl, WCHAR *path, ULONG *cp, ULONGLONG *en, DWORD *exc) {
    LONG st = 0;
    *exc = 0;
    __try {
        st = RtlGetFileMUIPath_(flags, file, mp_lang, cl, path, cp, en);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        *exc = GetExceptionCode();
    }
    return st;
}

static void rmp_enum(const char *k, const WCHAR *file, DWORD flags) {
    ULONGLONG en = 0;
    for (int i = 0; i < 8; i++) {
        wfill(mp_lang, 64);
        mp_lang[0] = 0;
        wfill(mp_path, 1024);
        ULONG cl = 64, cp = 1024;
        DWORD exc;
        LONG st = rmp_call(flags, file, &cl, mp_path, &cp, &en, &exc);
        rmp_line(k, i, st, exc, cl, cp, en);
        if (exc || st < 0)
            break;
    }
}

static void gmp_enum(const char *k, const WCHAR *file, DWORD flags) {
    mp_fam = "gmp";
    mp_enum(k, 0, file, flags, 0);
    mp_fam = "muipath";
}

static void rmp_file(const char *fk, const WCHAR *file, const char *sk) {
    static const DWORD flags[] = {0x0, 0x4, 0x8, 0xc, 0x18, 0x28, 0x48, 0x208, 0x1008};
    static const char *const fkey[] = {"0x0", "0x4", "0x8", "0xc", "0x18", "0x28", "0x48", "0x208", "0x1008"};
    for (unsigned f = 0; f < sizeof flags / sizeof flags[0]; f++) {
        const char *k = key3(fk, fkey[f], sk);
        rmp_enum(k, file, flags[f]);
        gmp_enum(k, file, flags[f]);
    }
    // A size query: no path buffer, length 0.
    {
        wfill(mp_lang, 64);
        mp_lang[0] = 0;
        wfill(mp_path, 1024);
        ULONG cl = 64, cp = 0;
        ULONGLONG en = 0;
        DWORD exc;
        LONG st = rmp_call(0x8, file, &cl, 0, &cp, &en, &exc);
        rmp_line(key3(fk, "sizeq", sk), -1, st, exc, cl, cp, en);
    }
    // A language buffer of 2 units.
    {
        wfill(mp_lang, 64);
        mp_lang[0] = 0;
        wfill(mp_path, 1024);
        ULONG cl = 2, cp = 1024;
        ULONGLONG en = 0;
        DWORD exc;
        LONG st = rmp_call(0x8, file, &cl, mp_path, &cp, &en, &exc);
        rmp_line(key3(fk, "shortlang", sk), -1, st, exc, cl, cp, en);
    }
    // A NULL language length.
    {
        wfill(mp_lang, 64);
        mp_lang[0] = 0;
        wfill(mp_path, 1024);
        ULONG cp = 1024;
        ULONGLONG en = 0;
        DWORD exc;
        LONG st = rmp_call(0x8, file, 0, mp_path, &cp, &en, &exc);
        rmp_line(key3(fk, "nulllen", sk), -1, st, exc, SENT_U32, cp, en);
    }
}

static void family_rtlmuipath(void) {
    if (IS_MISSING(RtlGetFileMUIPath_)) {
        obs_s("rmp", 0, "missing");
        return;
    }
    CreateDirectoryW(satdir, 0);
    for (unsigned l = 0; l < 2; l++) {
        WCHAR *p = wput(sat_sub[l], satdir);
        p = wput(p, L"\\");
        wput(p, SAT_LANG[l]);
        CreateDirectoryW(sat_sub[l], 0);
    }
    for (unsigned v = 0; v < 2; v++) {
        WCHAR *p = wput(sat_ln[v], satdir);
        p = wput(p, L"\\");
        wput(p, SAT_NAME[v]);
        for (unsigned l = 0; l < 2; l++) {
            p = wput(sat_mui[v][l], sat_sub[l]);
            p = wput(p, L"\\");
            p = wput(p, SAT_NAME[v]);
            wput(p, L".mui");
        }
        obs("rmp", kcat(SAT_VK[v], "write"), sat_write(v));
    }
    static const char *const SK[2] = {"default", "thread-it"};
    for (unsigned s = 0; s < 2; s++) {
        if (s == 1) {
            ULONG n = SENT_U32;
            BOOL r = SetThreadPreferredUILanguages_(MUI_LANGUAGE_NAME, L"it-IT\0", &n);
            obs("rmp", "set-thread-it", r);
        }
        rmp_file("exe", exe_path, SK[s]);
        rmp_file("missing", missing_path, SK[s]);
        rmp_file("kernelbase", kb_path, SK[s]);
        rmp_file("int", sat_ln[0], SK[s]);
        rmp_file("ext", sat_ln[1], SK[s]);
        rmp_file("int-it", sat_mui[0][0], SK[s]);
    }
    SetThreadPreferredUILanguages_(MUI_LANGUAGE_NAME, 0, 0);
    for (unsigned v = 0; v < 2; v++) {
        for (unsigned l = 0; l < 2; l++)
            DeleteFileW(sat_mui[v][l]);
        DeleteFileW(sat_ln[v]);
    }
    for (unsigned l = 0; l < 2; l++)
        RemoveDirectoryW(sat_sub[l]);
    obs("rmp", "cleanup", RemoveDirectoryW(satdir));
}

void entry(void) {
    k32_ = GetModuleHandleW(L"kernel32.dll");
    nt_ = GetModuleHandleW(L"ntdll.dll");
    kb_ = LoadLibraryW(L"kernelbase.dll");
    SetThreadPreferredUILanguages_ = K(k32_, set_langs_fn, "SetThreadPreferredUILanguages");
    GetFileMUIPath_ = K(k32_, mui_path_fn, "GetFileMUIPath");
    RtlGetFileMUIPath_ = K(nt_, rtl_mui_path_fn, "RtlGetFileMUIPath");

    sysroot_n = GetWindowsDirectoryW(sysroot, MAX_PATH);
    if (sysroot_n >= MAX_PATH)
        sysroot_n = 0;
    GetSystemDirectoryW(sysdir, MAX_PATH);
    WCHAR *p = wput(kb_path, sysdir);
    wput(p, L"\\kernelbase.dll");
    p = wput(missing_path, sysdir);
    wput(p, L"\\m9-missing.dll");
    GetModuleFileNameW(0, exe_path, MAX_PATH);
    unsigned n = GetCurrentDirectoryW(MAX_PATH - 40, satdir);
    if (n && satdir[n - 1] == '\\')
        satdir[--n] = 0;
    wcat(satdir + n, L"\\m9_rtlmuipath_probe.sat");
    satdir_n = wlen(satdir);
    // The exe lives in the work directory: print it relative to it.
    n = GetCurrentDirectoryW(MAX_PATH, workdir);
    if (n && workdir[n - 1] == '\\')
        workdir[--n] = 0;
    workdir_n = n;

    if (fam("rtlmuipath", family_rtlmuipath))
        obs_s("end", 0, "ok");
    ExitProcess(0);
}
