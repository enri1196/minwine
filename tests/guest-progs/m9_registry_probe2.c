// level: kernel32-only
// link: advapi32 ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 19: follow-ups to m9_registry_probe's native run r3
// (docs/m9-evidence/task19-probe-r3-windows/), observe lines only, each
// family bounded as there:
// - upcase: RtlUpcaseUnicodeChar of every UTF-16 unit that changes (r3's
//   registry folding differs from Unicode for U+0131, U+03C2 and U+01C5);
// - notify: each case on a fresh key and handle (r3 armed every case on one
//   handle, so changes made between them completed the next request at
//   once); changes made between a completion and the next request; the
//   identical re-set of a value; rename, write time, flags, volatile child;
//   NtNotifyChangeMultipleKeys with a subordinate in another hive;
// - order: volatile and persistent subkeys mixed (r3 listed a volatile key
//   after the persistent ones); HKCR values and subkeys merged from both
//   halves, with names in both;
// - fullinfo: KeyValueFullInformation's DataOffset for names of odd lengths;
// - lastwrite: a renamed key's own time, again, with a longer pause;
// - wait: WaitForSingleObject on a key handle with SYNCHRONIZE.
// Its keys are under HKCU\Software\mwprobe2-<pid> and
// HKLM\SOFTWARE\mwprobe2-<pid>, with no link keys; removed at the end.

#include "regprobe.h"

typedef WCHAR(NTAPI *upcase_fn)(WCHAR);

static void upcase_family(void) {
    upcase_fn up = (upcase_fn)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlUpcaseUnicodeChar");
    if (!up)
        return;
    int n = 0, total = 0;
    for (unsigned c = 0; c < 0x10000; c++) {
        WCHAR u = up((WCHAR)c);
        if (u == c)
            continue;
        if (n == 0)
            out("observe upcase");
        out(" ");
        hex(c);
        out(":");
        hex(u);
        total++;
        if (++n == 16) {
            out("\n");
            n = 0;
        }
    }
    if (n)
        out("\n");
    obs("upcase-count", "", total);
}

// ------------------------------------------------------------ notify

static HKEY fresh(const WCHAR *name) {
    HKEY k = mk(cu_root, name);
    if (k)
        close_key(mk(k, L"sub"));
    return k;
}

/// Arm a notification on a fresh handle to `k`, run `act`, report.
static void notify_case(const char *label, HKEY k, DWORD filter, BOOL tree, void (*act)(HKEY)) {
    HKEY h = 0;
    RegOpenKeyExW(k, L"", 0, KEY_NOTIFY | KEY_READ, &h);
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    LONG r = RegNotifyChangeKeyValue(h, tree, filter, e, TRUE);
    DWORD before = WaitForSingleObject(e, 0);
    act(k);
    DWORD after = WaitForSingleObject(e, 300);
    head("notify", label);
    dec(r);
    out(" before=");
    dec(before == WAIT_OBJECT_0);
    out(" after=");
    dec(after == WAIT_OBJECT_0);
    out("\n");
    CloseHandle(e);
    close_key(h);
}

static void act_set_value(HKEY k) {
    set_dw(k, L"x", GetTickCount());
}
static void act_same_value(HKEY k) {
    set_dw(k, L"same", 7);
}
static void act_create_sub(HKEY k) {
    close_key(mk(k, L"newsub"));
}
static void act_delete_sub(HKEY k) {
    RegDeleteKeyW(k, L"sub");
}
static void act_sub_value(HKEY k) {
    HKEY s = mk(k, L"sub");
    set_dw(s, L"y", 1);
    close_key(s);
}
static void act_under_sub(HKEY k) {
    HKEY s = mk(k, L"sub");
    close_key(mk(s, L"deeper"));
    close_key(s);
}
static void act_delete_value(HKEY k) {
    RegDeleteValueW(k, L"pre");
}
static void act_rename_sub(HKEY k) {
    HKEY s = 0;
    RegOpenKeyExW(k, L"sub", 0, KEY_WRITE, &s);
    UNICODE_STRING u;
    us(&u, L"renamed");
    if (s)
        NtRenameKey(s, &u);
    close_key(s);
}
static void act_rename_self(HKEY k) {
    UNICODE_STRING u;
    us(&u, L"selfrenamed");
    NtRenameKey(k, &u);
}
static void act_write_time(HKEY k) {
    LARGE_INTEGER t;
    t.QuadPart = 0x01D0000000000000LL;
    NtSetInformationKey(k, KeyWriteTimeInformation, &t, 8);
}
static void act_user_flags(HKEY k) {
    ULONG f = 1;
    NtSetInformationKey(k, (KEY_SET_INFORMATION_CLASS)1, &f, 4);
}
static void act_security(HKEY k) {
    DWORD n = sizeof big;
    if (RegGetKeySecurity(k, DACL_SECURITY_INFORMATION, big, &n) == 0)
        RegSetKeySecurity(k, DACL_SECURITY_INFORMATION, big);
}
static void act_volatile_sub(HKEY k) {
    HKEY v = 0;
    RegCreateKeyExW(k, L"vol", 0, 0, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, 0, &v, 0);
    close_key(v);
}
static void act_failed_delete(HKEY k) {
    RegDeleteValueW(k, L"absent");
}
static void act_flush(HKEY k) {
    RegFlushKey(k);
}
static void act_nothing(HKEY k) {
    (void)k;
}

static HKEY backstop_key;
static DWORD WINAPI backstop(void *p) {
    (void)p;
    Sleep(500);
    set_dw(backstop_key, L"backstop", 1);
    return 0;
}

static void notify_family(void) {
    struct {
        const char *label;
        DWORD filter;
        BOOL tree;
        void (*act)(HKEY);
    } cases[] = {
        {"lastset-own-value", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_set_value},
        {"name-own-value", REG_NOTIFY_CHANGE_NAME, FALSE, act_set_value},
        {"attributes-own-value", REG_NOTIFY_CHANGE_ATTRIBUTES, FALSE, act_set_value},
        {"security-own-value", REG_NOTIFY_CHANGE_SECURITY, FALSE, act_set_value},
        {"lastset-same-value", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_same_value},
        {"lastset-delete-value", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_delete_value},
        {"lastset-failed-delete", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_failed_delete},
        {"name-create-sub", REG_NOTIFY_CHANGE_NAME, FALSE, act_create_sub},
        {"lastset-create-sub", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_create_sub},
        {"name-delete-sub", REG_NOTIFY_CHANGE_NAME, FALSE, act_delete_sub},
        {"lastset-delete-sub", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_delete_sub},
        {"name-rename-sub", REG_NOTIFY_CHANGE_NAME, FALSE, act_rename_sub},
        {"lastset-rename-sub", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_rename_sub},
        {"name-rename-self", REG_NOTIFY_CHANGE_NAME, FALSE, act_rename_self},
        {"lastset-rename-self", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_rename_self},
        {"lastset-sub-value", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_sub_value},
        {"lastset-sub-value-tree", REG_NOTIFY_CHANGE_LAST_SET, TRUE, act_sub_value},
        {"name-under-sub", REG_NOTIFY_CHANGE_NAME, FALSE, act_under_sub},
        {"name-under-sub-tree", REG_NOTIFY_CHANGE_NAME, TRUE, act_under_sub},
        {"lastset-write-time", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_write_time},
        {"attributes-user-flags", REG_NOTIFY_CHANGE_ATTRIBUTES, FALSE, act_user_flags},
        {"lastset-user-flags", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_user_flags},
        {"security-set-dacl", REG_NOTIFY_CHANGE_SECURITY, FALSE, act_security},
        {"lastset-set-dacl", REG_NOTIFY_CHANGE_LAST_SET, FALSE, act_security},
        {"name-volatile-sub", REG_NOTIFY_CHANGE_NAME, FALSE, act_volatile_sub},
        {"all-flush", 0xF, TRUE, act_flush},
        {"all-nothing", 0xF, TRUE, act_nothing},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        WCHAR n[16] = {L'n', (WCHAR)(L'a' + i / 26), (WCHAR)(L'a' + i % 26), 0};
        HKEY k = fresh(n);
        set_dw(k, L"pre", 1);
        set_dw(k, L"same", 7);
        notify_case(cases[i].label, k, cases[i].filter, cases[i].tree, cases[i].act);
        close_key(k);
    }
    // Changes between a completion and the next request on one handle.
    HKEY k = fresh(L"queued");
    HKEY h = 0;
    RegOpenKeyExW(k, L"", 0, KEY_NOTIFY | KEY_READ, &h);
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    RegNotifyChangeKeyValue(h, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
    set_dw(k, L"a", 1);
    obs("notify-queued-first", "", WaitForSingleObject(e, 300) == WAIT_OBJECT_0);
    ResetEvent(e);
    set_dw(k, L"b", 2); // no request armed
    Sleep(50);
    RegNotifyChangeKeyValue(h, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
    obs("notify-queued-rearm-immediate", "", WaitForSingleObject(e, 0) == WAIT_OBJECT_0);
    ResetEvent(e);
    // Another filter on re-arm: is the queued change filtered?
    set_dw(k, L"c", 3);
    Sleep(50);
    WaitForSingleObject(e, 300);
    ResetEvent(e);
    set_dw(k, L"d", 4);
    Sleep(50);
    RegNotifyChangeKeyValue(h, FALSE, REG_NOTIFY_CHANGE_NAME, e, TRUE);
    obs("notify-queued-other-filter-immediate", "", WaitForSingleObject(e, 0) == WAIT_OBJECT_0);
    close_key(h);
    // A queued change on a fresh handle to the same key: not seen.
    h = 0;
    RegOpenKeyExW(k, L"", 0, KEY_NOTIFY | KEY_READ, &h);
    ResetEvent(e);
    RegNotifyChangeKeyValue(h, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
    obs("notify-fresh-handle-immediate", "", WaitForSingleObject(e, 0) == WAIT_OBJECT_0);
    set_dw(k, L"e", 5);
    obs("notify-fresh-handle-after", "", WaitForSingleObject(e, 300) == WAIT_OBJECT_0);
    close_key(h);
    // Change through the watching handle itself.
    h = 0;
    RegOpenKeyExW(k, L"", 0, KEY_NOTIFY | KEY_ALL_ACCESS, &h);
    ResetEvent(e);
    RegNotifyChangeKeyValue(h, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
    set_dw(h, L"f", 6);
    obs("notify-own-handle-change", "", WaitForSingleObject(e, 300) == WAIT_OBJECT_0);
    close_key(h);
    // NtNotifyChangeKey: the status of a queued completion.
    h = 0;
    RegOpenKeyExW(k, L"", 0, KEY_NOTIFY | KEY_READ, &h);
    IO_STATUS_BLOCK io;
    ResetEvent(e);
    NTSTATUS s = NtNotifyChangeKey(h, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
    set_dw(k, L"g", 7);
    WaitForSingleObject(e, 300);
    set_dw(k, L"h", 8);
    Sleep(50);
    fill(&io, sizeof io, 0xCC);
    ResetEvent(e);
    s = NtNotifyChangeKey(h, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
    head("notify-nt-queued", "");
    hex((unsigned)s);
    out(" ");
    put_bytes((unsigned char *)&io, sizeof io);
    out("\n");
    // Synchronous NtNotifyChangeKey with a queued change: returns at once.
    set_dw(k, L"i", 9);
    Sleep(50);
    WaitForSingleObject(e, 0);
    // A backstop change after 500 ms, so the call returns either way.
    backstop_key = k;
    HANDLE bt = CreateThread(0, 0, backstop, 0, 0, 0);
    DWORD t0 = GetTickCount();
    s = NtNotifyChangeKey(h, 0, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, FALSE);
    DWORD waited = GetTickCount() - t0;
    if (bt) {
        WaitForSingleObject(bt, 2000);
        CloseHandle(bt);
    }
    head("notify-nt-sync-queued", "");
    out(waited < 250 ? "at-once " : "after-backstop ");
    hex((unsigned)s);
    out(" ");
    put_bytes((unsigned char *)&io, sizeof io);
    out("\n");
    close_key(h);
    // NtNotifyChangeMultipleKeys with a subordinate in another hive.
    typedef NTSTATUS(NTAPI * multi_fn)(HANDLE, ULONG, OBJECT_ATTRIBUTES *, HANDLE, PVOID, PVOID, PIO_STATUS_BLOCK,
                                       ULONG, BOOLEAN, PVOID, ULONG, BOOLEAN);
    multi_fn mf = (multi_fn)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtNotifyChangeMultipleKeys");
    if (mf && lm_root) {
        WCHAR np[160];
        WCHAR *q = wput(np, L"\\Registry\\Machine\\SOFTWARE\\");
        wput(q, probe_name);
        UNICODE_STRING u;
        us(&u, np);
        OBJECT_ATTRIBUTES o;
        oa(&o, 0, &u, OBJ_CI);
        h = 0;
        RegOpenKeyExW(k, L"", 0, KEY_NOTIFY | KEY_READ, &h);
        ResetEvent(e);
        fill(&io, sizeof io, 0xCC);
        s = mf(h, 1, &o, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
        set_dw(lm_root, L"m", 1);
        DWORD w = WaitForSingleObject(e, 300);
        head("notify-multiple-other-hive", "");
        hex((unsigned)s);
        out(" ");
        dec(w == WAIT_OBJECT_0);
        out(" ");
        put_bytes((unsigned char *)&io, sizeof io);
        out("\n");
        close_key(h);
        // The same hive as the master.
        WCHAR np2[400];
        q = wput(np2, L"\\Registry\\User\\");
        q = wput(q, user_sid);
        q = wput(q, L"\\Software\\");
        q = wput(q, probe_name);
        wput(q, L"\\queued\\sub");
        us(&u, np2);
        oa(&o, 0, &u, OBJ_CI);
        h = 0;
        RegOpenKeyExW(k, L"", 0, KEY_NOTIFY | KEY_READ, &h);
        s = mf(h, 1, &o, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
        obs_hex("notify-multiple-same-hive", "", (unsigned)s);
        close_key(h);
        s = mf(k, 0, 0, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
        obs_hex("notify-multiple-count-0", "", (unsigned)s);
    }
    CloseHandle(e);
    close_key(k);
}

// ------------------------------------------------------------ order

static void order_family(void) {
    HKEY t = mk(cu_root, L"order");
    if (!t)
        return;
    const WCHAR *names[] = {L"b", L"a", L"c", L"a2", L"B1", L"0"};
    DWORD opts[] = {REG_OPTION_VOLATILE, 0, 0, REG_OPTION_VOLATILE, 0, REG_OPTION_VOLATILE};
    for (int i = 0; i < 6; i++) {
        HKEY k = 0;
        RegCreateKeyExW(t, names[i], 0, 0, opts[i], KEY_ALL_ACCESS, 0, &k, 0);
        close_key(k);
    }
    obs_subkeys("order-mixed-volatile", "", t);
    for (ULONG i = 0; i < 7; i++) {
        ULONG rl = 0;
        NTSTATUS s = NtEnumerateKey(t, i, 0, buf2, sizeof buf2, &rl);
        head("order-ntenum", "");
        dec(i);
        out(" ");
        hex((unsigned)s);
        out(" ");
        if (s == 0)
            put_name((WCHAR *)(buf2 + 16), *(ULONG *)(buf2 + 12) / 2);
        out("\n");
    }
    {
        ULONG rl = 0;
        NtQueryKey(t, 2, buf2, sizeof buf2, &rl);
        obs_bytes("order-full-info", "", buf2 + 8, rl > 8 ? rl - 8 : 0);
    }
    // HKCR merging with names in both halves.
    WCHAR up[128], mp[128], rel[64];
    WCHAR *e = wput(up, L"Software\\Classes\\.");
    wput(e, probe_name);
    e = wput(mp, L"SOFTWARE\\Classes\\.");
    wput(e, probe_name);
    e = wput(rel, L".");
    wput(e, probe_name);
    HKEY u = mk(HKEY_CURRENT_USER, up);
    HKEY m = mk(HKEY_LOCAL_MACHINE, mp);
    if (u && m) {
        set_dw(u, L"b", 1);
        set_dw(u, L"a", 2);
        set_dw(u, L"shared", 3);
        set_dw(m, L"d", 4);
        set_dw(m, L"c", 5);
        set_dw(m, L"shared", 6);
        set_dw(m, L"A", 7);
        close_key(mk(u, L"y"));
        close_key(mk(u, L"x"));
        close_key(mk(m, L"z"));
        close_key(mk(m, L"X"));
        close_key(mk(m, L"w"));
        HKEY c = 0;
        if (RegOpenKeyExW(HKEY_CLASSES_ROOT, rel, 0, KEY_ALL_ACCESS, &c) == 0) {
            obs_values("order-hkcr-values", "", c, 1);
            obs_subkeys("order-hkcr-subkeys", "", c);
            DWORD sk = 0, vals = 0, msk = 0, mvn = 0;
            RegQueryInfoKeyW(c, 0, 0, 0, &sk, &msk, 0, &vals, &mvn, 0, 0, 0);
            head("order-hkcr-info", "");
            dec(sk);
            out(" ");
            dec(msk);
            out(" ");
            dec(vals);
            out(" ");
            dec(mvn);
            out("\n");
            for (ULONG i = 0; i < 9; i++) {
                ULONG rl = 0;
                NTSTATUS s = NtEnumerateValueKey(c, i, 0, buf2, sizeof buf2, &rl);
                head("order-hkcr-ntenumvalue", "");
                dec(i);
                out(" ");
                hex((unsigned)s);
                out(" ");
                if (s == 0)
                    put_name((WCHAR *)(buf2 + 12), *(ULONG *)(buf2 + 8) / 2);
                out("\n");
            }
            // Delete a value in both halves through HKCR, then one only in the machine's.
            obs("order-hkcr-delete-shared", "", RegDeleteValueW(c, L"shared"));
            obs_value("order-hkcr-shared-user-after", "", u, L"shared");
            obs_value("order-hkcr-shared-machine-after", "", m, L"shared");
            obs_value("order-hkcr-shared-merged-after", "", c, L"shared");
            // Delete a subkey in the machine half only through HKCR.
            obs("order-hkcr-delete-machine-sub", "", RegDeleteKeyW(c, L"z"));
            HKEY z = 0;
            obs("order-hkcr-machine-sub-after", "", RegOpenKeyExW(m, L"z", 0, KEY_READ, &z));
            close_key(z);
            // A subkey in both: HKCR deletes which?
            close_key(mk(u, L"both"));
            close_key(mk(m, L"both"));
            obs("order-hkcr-delete-both-sub", "", RegDeleteKeyW(c, L"both"));
            z = 0;
            obs("order-hkcr-both-user-after", "", RegOpenKeyExW(u, L"both", 0, KEY_READ, &z));
            close_key(z);
            z = 0;
            obs("order-hkcr-both-machine-after", "", RegOpenKeyExW(m, L"both", 0, KEY_READ, &z));
            close_key(z);
            RegCloseKey(c);
        }
        // HKCR itself: a top-level key only in the user half.
        WCHAR rel2[64];
        e = wput(rel2, L".");
        e = wput(e, probe_name);
        wput(e, L"-useronly");
        WCHAR up2[128];
        e = wput(up2, L"Software\\Classes\\");
        wput(e, rel2);
        HKEY uo = mk(HKEY_CURRENT_USER, up2);
        close_key(uo);
        HKEY c2 = 0;
        if (RegOpenKeyExW(HKEY_CLASSES_ROOT, rel2, 0, KEY_ALL_ACCESS, &c2) == 0) {
            HKEY n = 0;
            DWORD d = 0;
            LONG r = RegCreateKeyExW(c2, L"child", 0, 0, 0, KEY_ALL_ACCESS, 0, &n, &d);
            obs2("order-hkcr-useronly-create-child", "", r, d);
            if (n)
                obs_key_name("order-hkcr-useronly-child-name", "", n);
            close_key(n);
            RegCloseKey(c2);
        }
        RegDeleteTreeW(HKEY_CURRENT_USER, up2);
        RegDeleteKeyW(HKEY_CURRENT_USER, up2);
        RegDeleteTreeW(u, 0);
        RegDeleteTreeW(m, 0);
    }
    close_key(u);
    close_key(m);
    RegDeleteKeyW(HKEY_CURRENT_USER, up);
    RegDeleteKeyW(HKEY_LOCAL_MACHINE, mp);
    RegCloseKey(t);
}

// ------------------------------------------------------------ fullinfo

static void fullinfo_family(void) {
    HKEY t = mk(cu_root, L"full");
    if (!t)
        return;
    const WCHAR *names[] = {L"", L"a", L"ab", L"abc", L"abcd", L"abcde"};
    for (int i = 0; i < 6; i++) {
        set_dw(t, names[i], 0x11223344);
        for (ULONG cls = 1; cls <= 3; cls += 2) {
            UNICODE_STRING u;
            us(&u, names[i]);
            ULONG rl = 0;
            fill(buf2, 64, 0xCC);
            NTSTATUS s = NtQueryValueKey(t, &u, cls, buf2, sizeof buf2, &rl);
            head("fullinfo", "");
            dec(cls);
            out(" ");
            dec(wlen(names[i]));
            out(" ");
            hex((unsigned)s);
            out(" rl=");
            dec(rl);
            out(" off=");
            dec(*(ULONG *)(buf2 + 8));
            out(" ");
            put_bytes(buf2, rl < 48 ? rl : 48);
            out("\n");
        }
        ULONG rl = 0;
        NTSTATUS s = NtEnumerateValueKey(t, i, 1, buf2, sizeof buf2, &rl);
        head("fullinfo-enum", "");
        dec(wlen(names[i]));
        out(" ");
        hex((unsigned)s);
        out(" rl=");
        dec(rl);
        out(" off=");
        dec(*(ULONG *)(buf2 + 8));
        out("\n");
    }
    // Node and full key information with odd name and class lengths.
    for (int i = 1; i < 6; i++) {
        HKEY k = 0;
        RegCreateKeyExW(t, names[i], 0, (LPWSTR)names[i], 0, KEY_ALL_ACCESS, 0, &k, 0);
        for (ULONG cls = 1; cls <= 2; cls++) {
            ULONG rl = 0;
            NTSTATUS s = NtQueryKey(k, cls, buf2, sizeof buf2, &rl);
            head("fullinfo-key", "");
            dec(cls);
            out(" ");
            dec(i);
            out(" ");
            hex((unsigned)s);
            out(" rl=");
            dec(rl);
            out(" classoff=");
            dec(*(ULONG *)(buf2 + 12));
            out("\n");
        }
        close_key(k);
    }
    RegCloseKey(t);
}

// ------------------------------------------------------------ lastwrite

static void lastwrite_family(void) {
    HKEY p = mk(cu_root, L"lw2");
    if (!p)
        return;
    HKEY c = mk(p, L"child");
    Sleep(1100);
    FILETIME t0 = last_write(p), c0 = last_write(c);
    Sleep(1100);
    UNICODE_STRING u;
    us(&u, L"renamed");
    obs_hex("lastwrite2-rename", "", (unsigned)NtRenameKey(c, &u));
    obs("lastwrite2-parent-after-rename", "", !ft_eq(t0, last_write(p)));
    obs("lastwrite2-child-after-rename", "", !ft_eq(c0, last_write(c)));
    c0 = last_write(c);
    Sleep(1100);
    set_dw(c, L"v", 1);
    c0 = last_write(c);
    Sleep(1100);
    set_dw(c, L"v", 1);
    obs("lastwrite2-same-value", "", !ft_eq(c0, last_write(c)));
    RegSetValueExW(c, L"v", 0, REG_BINARY, (const BYTE *)"\1\0\0\0", 4);
    obs("lastwrite2-same-bytes-other-type", "", !ft_eq(c0, last_write(c)));
    c0 = last_write(c);
    Sleep(1100);
    LARGE_INTEGER t;
    t.QuadPart = 0x01D0000000000000LL;
    NtSetInformationKey(c, KeyWriteTimeInformation, &t, 8);
    ULONG f = 1;
    NtSetInformationKey(c, (KEY_SET_INFORMATION_CLASS)1, &f, 4);
    FILETIME ft = last_write(c);
    obs_hex("lastwrite2-after-user-flags", "", ((unsigned long long)ft.dwHighDateTime << 32) | ft.dwLowDateTime);
    close_key(c);
    RegCloseKey(p);
}

// ------------------------------------------------------------ wait

static void wait_family(void) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(cu_root, L"", 0, KEY_READ | SYNCHRONIZE, &k);
    obs("wait-open-synchronize", "", r);
    if (k) {
        obs_hex("wait-granted", "", granted(k));
        DWORD w = WaitForSingleObject(k, 0);
        obs_hex("wait-result", "", w);
        obs("wait-error", "", w == WAIT_FAILED ? (long long)GetLastError() : 0);
        RegCloseKey(k);
    }
}

void entry(void) {
    HANDLE tok;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok)) {
        DWORD n = 0;
        if (GetTokenInformation(tok, TokenUser, big, sizeof big, &n)) {
            LPWSTR s = 0;
            if (ConvertSidToStringSidW(((TOKEN_USER *)big)->User.Sid, &s)) {
                wput(user_sid, s);
                LocalFree(s);
            }
        }
        CloseHandle(tok);
    }
    WCHAR *d = wput(probe_name, L"mwprobe2-");
    wnum(d, GetCurrentProcessId());
    WCHAR p[128];
    WCHAR *e = wput(p, L"Software\\");
    wput(e, probe_name);
    cu_root = mk(HKEY_CURRENT_USER, p);
    WCHAR q[128];
    e = wput(q, L"SOFTWARE\\");
    wput(e, probe_name);
    lm_root = mk(HKEY_LOCAL_MACHINE, q);
    obs("env-roots", "", (cu_root != 0) + 2 * (lm_root != 0));
    int ok = family("upcase", upcase_family);
    if (ok && cu_root)
        ok = family("notify", notify_family) && family("order", order_family) &&
             family("fullinfo", fullinfo_family) && family("lastwrite", lastwrite_family) &&
             family("wait", wait_family);
    if (!ok) {
        out("m9 registry probe2: incomplete\n");
        ExitProcess(0);
    }
    if (cu_root)
        RegCloseKey(cu_root);
    if (lm_root)
        RegCloseKey(lm_root);
    obs("cleanup-hkcu-tree", "", RegDeleteTreeW(HKEY_CURRENT_USER, p));
    obs("cleanup-hkcu-key", "", RegDeleteKeyW(HKEY_CURRENT_USER, p));
    obs("cleanup-hklm-tree", "", RegDeleteTreeW(HKEY_LOCAL_MACHINE, q));
    obs("cleanup-hklm-key", "", RegDeleteKeyW(HKEY_LOCAL_MACHINE, q));
    out("m9 registry probe2: done\n");
    ExitProcess(0);
}
