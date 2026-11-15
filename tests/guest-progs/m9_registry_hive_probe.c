// level: kernel32-only
// link: advapi32 ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 19: the registry probe's hive-file part and its other risky
// calls, on their own (r3: the whole probe hung native runs 43700954994
// and 43703196297 so hard that no step timeout or cancel ended them, so
// these calls, which take hive-wide or system-wide locks, run in a program
// of their own, after m9_registry_probe has given its evidence). Observe
// lines only, as m9_registry_probe. Each step runs in its own thread, at
// most 60 s, after an "observe begin-<step>" line, and the probe stops at
// the first step that does not end. Steps, least risky first:
// - values: data of 16 MiB, 64 MiB and 64 MiB + 1 byte;
// - save: RegSaveKey(Ex) of a varied tree in each format, with hex dumps of
//   the files; without and with SeBackupPrivilege; existing files, bad
//   flags, a volatile key, a read-only handle;
// - app: RegLoadAppKey of the saved file (twice, REG_PROCESS_APPKEY, write
//   through it), of a missing file (created: dumped) and of a non-hive;
// - restore: RegRestoreKey with each flag, a missing file, a read handle;
// - load: RegLoadKey under HKLM, NtQueryOpenSubKeys, RegUnLoadKey (and
//   again), loads under HKCU and nested, unloading SOFTWARE;
// - compact: NtCompressKey of a non-root key, NtCompactKeys;
// - replace: RegReplaceKey of a loaded hive and of a non-root key;
// - busy-root: with a handle open in a loaded hive, RegUnLoadKey, deleting
//   the hive's root, then NtCompressKey of the root.
// Its keys are under HKCU\Software\mwprobe-<pid>; its files under %TEMP%.

#include "regprobe.h"

// Each part runs only some of the steps.
#pragma clang diagnostic ignored "-Wunused-function"


static void dump_file(const char *label, const WCHAR *path, int full) {
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE) {
        obs("hive-dump-open", label, GetLastError());
        return;
    }
    LARGE_INTEGER sz;
    GetFileSizeEx(f, &sz);
    obs("hive-dump-size", label, sz.QuadPart);
    unsigned long long off = 0;
    unsigned long long h = 0xcbf29ce484222325ull;
    while (off < (unsigned long long)sz.QuadPart) {
        DWORD got = 0;
        if (!ReadFile(f, big, 4096, &got, 0) || got == 0)
            break;
        for (DWORD i = 0; i < got; i++) {
            h ^= big[i];
            h *= 0x100000001b3ull;
        }
        if (full) {
            for (DWORD i = 0; i < got; i += 64) {
                // Skip all-zero lines to keep the output short.
                int nz = 0;
                DWORD n = got - i < 64 ? got - i : 64;
                for (DWORD j = 0; j < n; j++)
                    nz |= big[i + j];
                if (!nz)
                    continue;
                head("hive-hex", label);
                hex(off + i);
                out(" ");
                put_hexbytes(big + i, n);
                out("\n");
            }
        } else {
            head("hive-page", label);
            hex(off);
            out(" ");
            put_hexbytes(big, 64);
            out("\n");
        }
        off += got;
    }
    obs_hex("hive-dump-fnv", label, h);
    CloseHandle(f);
}

static WCHAR hive_paths[8][MAX_PATH];

static const WCHAR *hpath(int i, const WCHAR *name) {
    WCHAR *d = wput(hive_paths[i], tmpdir);
    d = wput(d, probe_name);
    d = wput(d, L"-");
    wput(d, name);
    DeleteFileW(hive_paths[i]);
    return hive_paths[i];
}

static void fill_save_tree(HKEY t) {
    set_sz(t, 0, L"root default");
    set_dw(t, L"dw", 0x01020304);
    RegSetValueExW(t, L"tiny", 0, REG_BINARY, (const BYTE *)"ab", 2);
    RegSetValueExW(t, L"zero", 0, REG_BINARY, 0, 0);
    RegSetValueExW(t, L"qw", 0, REG_QWORD, (const BYTE *)"12345678", 8);
    set_sz(t, L"\u00c9t\u00e9", L"unicode name");
    for (unsigned i = 0; i < 3000; i++)
        big[i] = (unsigned char)(i * 7);
    RegSetValueExW(t, L"medium", 0, REG_BINARY, big, 3000);
    for (unsigned i = 0; i < 20000; i++)
        big[i] = (unsigned char)(i * 13 + 1);
    RegSetValueExW(t, L"bigdata", 0, REG_BINARY, big, 20000);
    HKEY a = 0;
    RegCreateKeyExW(t, L"Alpha", 0, (LPWSTR)L"AlphaClass", 0, KEY_ALL_ACCESS, 0, &a, 0);
    set_dw(a, L"a", 1);
    HKEY b = mk(a, L"beta");
    set_sz(b, L"s", L"deep");
    close_key(b);
    close_key(a);
    HKEY v = 0;
    RegCreateKeyExW(t, L"VolatileOne", 0, 0, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, 0, &v, 0);
    close_key(v);
    for (int i = 0; i < 30; i++) {
        WCHAR n[8] = {L'k', (WCHAR)(L'0' + i / 10), (WCHAR)(L'0' + i % 10), 0};
        close_key(mk(t, n));
    }
    HKEY l = 0;
    RegCreateKeyExW(t, L"LinkKey", 0, 0, REG_OPTION_CREATE_LINK, KEY_ALL_ACCESS | KEY_CREATE_LINK, 0, &l, 0);
    if (l) {
        RegSetValueExW(l, L"SymbolicLinkValue", 0, REG_LINK, (const BYTE *)L"\\Registry\\Machine\\SOFTWARE", 52);
        close_key(l);
    }
}


static HKEY t;
static WCHAR mount[64];

static void step_values(void) {
    HKEY k = mk(cu_root, L"big");
    if (!k)
        return;
    unsigned long long sizes[] = {16ull << 20, 64ull << 20, (64ull << 20) + 1};
    unsigned char *mem = (unsigned char *)VirtualAlloc(0, (65u << 20) + 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    for (unsigned i = 0; i < 3 && mem; i++) {
        for (unsigned long long j = 0; j < sizes[i]; j += 4096)
            mem[j] = (unsigned char)(j >> 12);
        LONG r = RegSetValueExW(k, L"data", 0, REG_BINARY, mem, (DWORD)sizes[i]);
        DWORD sz = 0, ty = 0;
        LONG q = RegQueryValueExW(k, L"data", 0, &ty, 0, &sz);
        head("values-data", "");
        dec((long long)sizes[i]);
        out(" ");
        dec(r);
        out(" ");
        dec(q);
        out(" ");
        dec(sz);
        out("\n");
        RegDeleteValueW(k, L"data");
    }
    if (mem)
        VirtualFree(mem, 0, MEM_RELEASE);
    RegCloseKey(k);
    RegDeleteKeyW(cu_root, L"big");
}

static void step_save(void) {
    fill_save_tree(t);
    LONG r = RegSaveKeyW(t, hpath(0, L"nopriv.hiv"), 0);
    obs("hive-save-without-privilege", "", r);
    obs("hive-enable-backup", "", enable_privilege(L"SeBackupPrivilege"));
    obs("hive-enable-restore", "", enable_privilege(L"SeRestorePrivilege"));
    r = RegSaveKeyW(t, hpath(1, L"std.hiv"), 0);
    obs("hive-save", "", r);
    dump_file("std", hive_paths[1], 1);
    r = RegSaveKeyW(t, hive_paths[1], 0);
    obs("hive-save-existing", "", r);
    r = RegSaveKeyExW(t, hpath(2, L"latest.hiv"), 0, REG_LATEST_FORMAT);
    obs("hive-save-latest", "", r);
    dump_file("latest", hive_paths[2], 1);
    r = RegSaveKeyExW(t, hpath(3, L"nocomp.hiv"), 0, REG_NO_COMPRESSION);
    obs("hive-save-nocompression", "", r);
    dump_file("nocomp", hive_paths[3], 0);
    r = RegSaveKeyExW(t, hpath(4, L"bad.hiv"), 0, 3);
    obs("hive-save-flags-3", "", r);
    r = RegSaveKeyExW(t, hpath(4, L"bad.hiv"), 0, 8);
    obs("hive-save-flags-8", "", r);
    HKEY v = 0;
    RegOpenKeyExW(t, L"VolatileOne", 0, KEY_READ, &v);
    r = RegSaveKeyW(v, hpath(5, L"vol.hiv"), 0);
    obs("hive-save-volatile-key", "", r);
    close_key(v);
    HKEY ro = 0;
    RegOpenKeyExW(t, L"Alpha", 0, KEY_READ, &ro);
    r = RegSaveKeyW(ro, hpath(6, L"ro.hiv"), 0);
    obs("hive-save-read-handle", "", r);
    close_key(ro);
}

static void step_app(void) {
    HKEY app = 0;
    LONG r = RegLoadAppKeyW(hive_paths[1], &app, KEY_ALL_ACCESS, 0, 0);
    obs("hive-load-app", "", r);
    if (app) {
        obs_values("hive-load-app-values", "", app, 0);
        obs_subkeys("hive-load-app-subkeys", "", app);
        obs_key_name("hive-load-app-name-len", "", app);
        HKEY a = 0;
        if (RegOpenKeyExW(app, L"Alpha", 0, KEY_READ, &a) == 0) {
            DWORD cl = 64;
            RegQueryInfoKeyW(a, wbuf, &cl, 0, 0, 0, 0, 0, 0, 0, 0, 0);
            obs_name("hive-load-app-class", "", wbuf, cl);
            RegCloseKey(a);
        }
        a = 0;
        obs("hive-load-app-link", "", RegOpenKeyExW(app, L"LinkKey", REG_OPTION_OPEN_LINK_, KEY_READ, &a));
        if (a) {
            obs_values("hive-load-app-link-values", "", a, 1);
            RegCloseKey(a);
        }
        HKEY w = mk(app, L"written");
        obs("hive-load-app-write", "", w != 0);
        close_key(w);
        HKEY app2 = 0;
        r = RegLoadAppKeyW(hive_paths[1], &app2, KEY_READ, 0, 0);
        obs("hive-load-app-twice", "", r);
        close_key(app2);
        app2 = 0;
        r = RegLoadAppKeyW(hive_paths[1], &app2, KEY_READ, REG_PROCESS_APPKEY, 0);
        obs("hive-load-app-twice-process", "", r);
        close_key(app2);
        RegCloseKey(app);
        dump_file("after-app-write", hive_paths[1], 0);
    }
    app = 0;
    r = RegLoadAppKeyW(hpath(7, L"new-app.hiv"), &app, KEY_ALL_ACCESS, 0, 0);
    obs("hive-load-app-new", "", r);
    if (app) {
        obs_subkeys("hive-load-app-new-subkeys", "", app);
        RegCloseKey(app);
        dump_file("new-app", hive_paths[7], 1);
    }
    app = 0;
    r = RegLoadAppKeyW(L"C:\\Windows\\win.ini", &app, KEY_READ, 0, 0);
    obs("hive-load-app-not-a-hive", "", r);
    close_key(app);
}

static void step_restore(void) {
    HKEY rt = mk(t, L"restored");
    set_dw(rt, L"old", 1);
    close_key(mk(rt, L"oldkey"));
    LONG r = RegRestoreKeyW(rt, hive_paths[1], 0);
    obs("hive-restore", "", r);
    obs_values("hive-restore-values", "", rt, 0);
    obs_subkeys("hive-restore-subkeys", "", rt);
    r = RegRestoreKeyW(rt, hive_paths[1], REG_FORCE_RESTORE);
    obs("hive-restore-force", "", r);
    r = RegRestoreKeyW(rt, hive_paths[1], REG_WHOLE_HIVE_VOLATILE);
    obs("hive-restore-volatile-nonroot", "", r);
    r = RegRestoreKeyW(rt, hpath(5, L"missing.hiv"), 0);
    obs("hive-restore-missing-file", "", r);
    HKEY rro = 0;
    RegOpenKeyExW(t, L"restored", 0, KEY_READ, &rro);
    r = RegRestoreKeyW(rro, hive_paths[1], 0);
    obs("hive-restore-read-handle", "", r);
    close_key(rro);
    close_key(rt);
}

static void step_load(void) {
    LONG r = RegLoadKeyW(HKEY_LOCAL_MACHINE, mount, hive_paths[2]);
    obs("hive-load", "", r);
    if (r == 0) {
        HKEY m = 0;
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, mount, 0, KEY_ALL_ACCESS, &m);
        if (m) {
            obs_values("hive-load-values", "", m, 0);
            obs_subkeys("hive-load-subkeys", "", m);
            obs_key_name("hive-load-name", "", m);
            UNICODE_STRING u;
            WCHAR np[128];
            WCHAR *q = wput(np, L"\\Registry\\Machine\\");
            wput(q, mount);
            us(&u, np);
            OBJECT_ATTRIBUTES o;
            oa(&o, 0, &u, OBJ_CI);
            ULONG cnt = 0;
            NTSTATUS s = NtQueryOpenSubKeys(&o, &cnt);
            obs2("hive-open-subkeys", "", (long long)(unsigned)s, cnt);
            RegCloseKey(m);
        }
        r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, mount);
        obs("hive-unload", "", r);
        r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, mount);
        obs("hive-unload-again", "", r);
    }
    r = RegLoadKeyW(HKEY_CURRENT_USER, mount, hive_paths[2]);
    obs("hive-load-under-hkcu", "", r);
    r = RegLoadKeyW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\x", hive_paths[2]);
    obs("hive-load-nested", "", r);
    r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, L"SOFTWARE");
    obs("hive-unload-software", "", r);
}

static void step_compact(void) {
    obs_hex("hive-compress-nonroot", "", (unsigned)NtCompressKey(t));
    HANDLE ks[1] = {t};
    obs_hex("hive-compact", "", (unsigned)NtCompactKeys(1, ks));
}

static void step_replace(void) {
    LONG r = RegLoadKeyW(HKEY_LOCAL_MACHINE, mount, hive_paths[2]);
    obs("hive-replace-load", "", r);
    if (r == 0) {
        r = RegReplaceKeyW(HKEY_LOCAL_MACHINE, mount, hive_paths[3], hpath(6, L"replaced-old.hiv"));
        obs("hive-replace", "", r);
        r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, mount);
        obs("hive-unload-after-replace", "", r);
    }
    r = RegReplaceKeyW(t, 0, hive_paths[3], hpath(6, L"replaced-old2.hiv"));
    obs("hive-replace-nonroot", "", r);
}

static void step_busy_root(void) {
    LONG r = RegLoadKeyW(HKEY_LOCAL_MACHINE, mount, hive_paths[2]);
    obs("hive-busy-load", "", r);
    if (r != 0)
        return;
    HKEY m = 0;
    RegOpenKeyExW(HKEY_LOCAL_MACHINE, mount, 0, KEY_ALL_ACCESS, &m);
    r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, mount);
    obs("hive-unload-while-open", "", r);
    r = RegDeleteKeyW(HKEY_LOCAL_MACHINE, mount);
    obs("hive-delete-root", "", r);
    if (m) {
        obs_hex("hive-compress-root", "", (unsigned)NtCompressKey(m));
        RegCloseKey(m);
    }
    r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, mount);
    obs("hive-busy-unload", "", r);
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    NtCompactKeys_ = (compact_fn)GetProcAddress(nt, "NtCompactKeys");
    NtCompressKey_ = (compress_fn)GetProcAddress(nt, "NtCompressKey");
    NtQueryOpenSubKeys_ = (open_subkeys_fn)GetProcAddress(nt, "NtQueryOpenSubKeys");
    GetTempPathW(MAX_PATH, tmpdir);
    WCHAR *d = wput(probe_name, L"mwprobe-");
    wnum(d, GetCurrentProcessId());
    d = wput(mount, probe_name);
    wput(d, L"-load");
    WCHAR p[128];
    WCHAR *e = wput(p, L"Software\\");
    wput(e, probe_name);
    cu_root = mk(HKEY_CURRENT_USER, p);
    t = cu_root ? mk(cu_root, L"hive") : 0;
    obs("env-roots", "", t != 0);
#ifndef PART_B
    int ok = t && family("values", step_values) && family("save", step_save) && family("app", step_app) &&
             family("restore", step_restore);
#elif PART_B == 1
    // Part B needs saved files of its own: the save step again, then one of
    // the calls that take hive-wide locks per program (r5: run 43706554804 of
    // part B with all four wedged its machine).
    int ok = t && family("save", step_save) && family("load", step_load);
#elif PART_B == 2
    int ok = t && family("save", step_save) && family("compact", step_compact);
#elif PART_B == 3
    int ok = t && family("save", step_save) && family("replace", step_replace);
#else
    int ok = t && family("save", step_save) && family("busy-root", step_busy_root);
#endif
    if (!ok) {
        out("m9 registry hive probe: incomplete\n");
        ExitProcess(0);
    }
    for (int i = 0; i < 8; i++)
        DeleteFileW(hive_paths[i]);
    RegCloseKey(t);
    RegCloseKey(cu_root);
    obs("cleanup-hkcu-tree", "", RegDeleteTreeW(HKEY_CURRENT_USER, p));
    obs("cleanup-hkcu-key", "", RegDeleteKeyW(HKEY_CURRENT_USER, p));
    out("m9 registry hive probe: done\n");
    ExitProcess(0);
}
