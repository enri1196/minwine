// level: crt
// link: user32
//
// M11, self-checking (P13, D1316): Dynamic Data Exchange by the messages
// themselves: the functions that pack an lParam, and a conversation with this
// program again ("peer", and "dies" for one that ends without a word), or with
// the program named in the second argument: of the other width in the
// 32-bit case. Who frees what is Microsoft Learn's. Native run r2
// (52106714478, D1419) confirms all but the lines marked as minwine's own.
#include "m11_b_p13.h"
#include <dde.h>

static HWND peer, self;
static int initiated, terminated, acks, datas;
static WORD ack_bits, data_bits;
static UINT_PTR ack_high;
static WORD data_format;
static char data_text[64];
static HGLOBAL data_block;
static ATOM app, topic, item;

static HGLOBAL block(WORD bits, WORD format, const char *s) {
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE | GMEM_DDESHARE, 4 + strlen(s) + 1);
    WORD *p = GlobalLock(h);
    p[0] = bits, p[1] = format;
    strcpy((char *)(p + 2), s);
    GlobalUnlock(h);
    return h;
}
static int named(ATOM a, const char *want) {
    char b[64] = "";
    return GlobalGetAtomNameA(a, b, sizeof b) && !_stricmp(b, want);
}

// ------------------------------------------------------------ the server

static char s_value[64] = "seven";
static LRESULT CALLBACK server_proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    UINT_PTR lo, hi;
    HWND from = (HWND)wp;
    switch (m) {
    case WM_DDE_INITIATE:
        if (!named(LOWORD(lp), "P13raw") || !named(HIWORD(lp), "T")) return 0;
        SendMessageW(from, WM_DDE_ACK, (WPARAM)w, MAKELPARAM(GlobalAddAtomA("P13raw"), GlobalAddAtomA("T")));
        return 0;
    case WM_DDE_REQUEST: {
        UnpackDDElParam(m, lp, &lo, &hi);
        if (named(hi, "die")) TerminateProcess(GetCurrentProcess(), 9);
        if (named(hi, "value") && lo == CF_TEXT) {
            // fResponse, fRelease and fAckReq.
            PostMessageW(from, WM_DDE_DATA, (WPARAM)w, PackDDElParam(WM_DDE_DATA, (UINT_PTR)block(0xB000, CF_TEXT, s_value), hi));
        } else {
            PostMessageW(from, WM_DDE_ACK, (WPARAM)w, PackDDElParam(WM_DDE_ACK, 0, hi));
        }
        return 0;
    }
    case WM_DDE_POKE: {
        UnpackDDElParam(m, lp, &lo, &hi);
        WORD *p = GlobalLock((HGLOBAL)lo);
        int ok = p && p[1] == RegisterClipboardFormatA("P13 raw") && named(hi, "value");
        WORD bits = p ? p[0] : 0;
        if (ok) strcpy(s_value, (char *)(p + 2));
        GlobalUnlock((HGLOBAL)lo);
        if (ok && bits & 0x2000) GlobalFree((HGLOBAL)lo);
        PostMessageW(from, WM_DDE_ACK, (WPARAM)w, ReuseDDElParam(lp, m, WM_DDE_ACK, ok ? 0x8005 : 0, hi));
        return 0;
    }
    case WM_DDE_EXECUTE: {
        char *p = GlobalLock((HGLOBAL)lp);
        int ok = p && !(IsWindowUnicode(from) ? wcscmp((WCHAR *)p, L"[go]") : strcmp(p, "[go]"));
        GlobalUnlock((HGLOBAL)lp);
        PostMessageW(from, WM_DDE_ACK, (WPARAM)w, PackDDElParam(WM_DDE_ACK, ok ? 0x8000 : 0, lp));
        return 0;
    }
    case WM_DDE_ACK:
        UnpackDDElParam(m, lp, &lo, &hi);
        FreeDDElParam(m, lp);
        GlobalDeleteAtom(hi);
        return 0;
    case WM_DDE_TERMINATE:
        PostMessageW(from, WM_DDE_TERMINATE, (WPARAM)w, 0);
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

// ------------------------------------------------------------ the client

static LRESULT CALLBACK client_proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    UINT_PTR lo = 0, hi = 0;
    switch (m) {
    case WM_DDE_ACK:
        if (!peer) {
            initiated = named(LOWORD(lp), "P13raw") && named(HIWORD(lp), "T") && InSendMessage();
            peer = (HWND)wp;
            GlobalDeleteAtom(LOWORD(lp)), GlobalDeleteAtom(HIWORD(lp));
            return 0;
        }
        UnpackDDElParam(m, lp, &lo, &hi);
        FreeDDElParam(m, lp);
        ack_bits = lo, ack_high = hi, acks++;
        return 0;
    case WM_DDE_DATA: {
        UnpackDDElParam(m, lp, &lo, &hi);
        WORD *p = GlobalLock(data_block = (HGLOBAL)lo);
        data_bits = p[0], data_format = p[1];
        strcpy(data_text, (char *)(p + 2));
        GlobalUnlock(data_block);
        GlobalFree(data_block);
        PostMessageW((HWND)wp, WM_DDE_ACK, (WPARAM)w, ReuseDDElParam(lp, m, WM_DDE_ACK, 0x8000, hi));
        datas++;
        return 0;
    }
    case WM_DDE_TERMINATE: terminated++; return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}
static HWND window(WNDPROC proc, const WCHAR *name) {
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = name};
    RegisterClassW(&c);
    return CreateWindowExW(0, name, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, c.hInstance, NULL);
}

static void helpers(void) {
    UINT_PTR lo = 1, hi = 2;
    static const UINT blocks[] = {WM_DDE_ADVISE, WM_DDE_ACK, WM_DDE_DATA, WM_DDE_POKE};
    int ok = 1;
    for (int i = 0; i < 4; i++) {
        LPARAM l = PackDDElParam(blocks[i], 0x1234567, 0x89AB);
        ok &= l && GlobalSize((HGLOBAL)l) >= 2 * sizeof(UINT_PTR);
        ok &= UnpackDDElParam(blocks[i], l, &lo, &hi) && lo == 0x1234567 && hi == 0x89AB;
        ok &= FreeDDElParam(blocks[i], l);
    }
    check("pack-block", ok);
    // Sign-extended in 64 bits: run r2 has not MAKELPARAM's value (D1419).
    check("pack-words", PackDDElParam(WM_DDE_REQUEST, CF_TEXT, 0xC123) == (LPARAM)(LONG)MAKELONG(CF_TEXT, 0xC123));
    check("unpack-words", UnpackDDElParam(WM_DDE_UNADVISE, MAKELPARAM(7, 0xC123), &lo, &hi) && lo == 7 && hi == 0xC123);
    check("pack-execute", PackDDElParam(WM_DDE_EXECUTE, 0, 0x76543210) == 0x76543210);
    check("unpack-execute", UnpackDDElParam(WM_DDE_EXECUTE, 0x76543210, &lo, &hi) && !lo && hi == 0x76543210);
    check("free-words", FreeDDElParam(WM_DDE_REQUEST, 5));
    LPARAM l = PackDDElParam(WM_DDE_DATA, 1, 2), r = ReuseDDElParam(l, WM_DDE_DATA, WM_DDE_ACK, 3, 4);
    check("reuse-same", r == l && UnpackDDElParam(WM_DDE_ACK, r, &lo, &hi) && lo == 3 && hi == 4);
    check("reuse-other", ReuseDDElParam(r, WM_DDE_ACK, WM_DDE_REQUEST, 3, 4) == MAKELPARAM(3, 4));
    check("unpack-null", !UnpackDDElParam(WM_DDE_ACK, 0, &lo, &hi));
    SECURITY_QUALITY_OF_SERVICE q = {sizeof q, SecurityIdentification, SECURITY_DYNAMIC_TRACKING, TRUE}, old = {0};
    // Learn's; run r2 has another answer to each.
    minwine_own("quality", DdeSetQualityOfService(self, &q, &old) && old.ImpersonationLevel == SecurityImpersonation);
    minwine_own("quality-kept", DdeSetQualityOfService(self, &q, &old) && old.ImpersonationLevel == SecurityIdentification && old.ContextTrackingMode);
    minwine_own("quality-window", !DdeSetQualityOfService(NULL, &q, &old) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
}

static HANDLE start(const char *program) {
    char dir[MAX_PATH], line[2 * MAX_PATH];
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, L"P13raw ready");
    GetModuleFileNameA(NULL, dir, sizeof dir);
    if (program) strcpy(strrchr(dir, '\\') + 1, program);
    snprintf(line, sizeof line, "\"%s\" peer", dir);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return NULL;
    CloseHandle(pi.hThread);
    WaitForSingleObject(ready, 20000);
    CloseHandle(ready);
    return pi.hProcess;
}
static HANDLE meet(const char *program) {
    HANDLE p = start(program);
    HWND w = FindWindowExW(HWND_MESSAGE, NULL, L"P13 raw server", NULL);
    peer = NULL, initiated = terminated = 0;
    app = GlobalAddAtomA("P13raw"), topic = GlobalAddAtomA("T");
    SendMessageW(w, WM_DDE_INITIATE, (WPARAM)self, MAKELPARAM(app, topic));
    check("still-my-atoms", named(app, "P13raw") && named(topic, "T"));
    GlobalDeleteAtom(app), GlobalDeleteAtom(topic);
    check("initiate", initiated && peer == w);
    return p;
}

int main(int argc, char **argv) {
    const char *program = NULL;
    if (argc > 1 && !strcmp(argv[1], "peer")) {
        window(server_proc, L"P13 raw server");
        HANDLE e = CreateEventW(NULL, FALSE, FALSE, L"P13raw ready");
        SetEvent(e);
        MSG m;
        while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
        return 0;
    }
    if (argc > 1) program = argv[1];
    self = window(client_proc, L"P13 raw client");
    helpers();
    HANDLE p = meet(program);

    // A request, its data; the atom is the receiver's to delete.
    item = GlobalAddAtomA("value");
    check("request", PostMessageW(peer, WM_DDE_REQUEST, (WPARAM)self, PackDDElParam(WM_DDE_REQUEST, CF_TEXT, item)));
    run_for(5000, &datas);
    check("data", datas == 1 && data_format == CF_TEXT && !strcmp(data_text, "seven") && (data_bits & 0xF000) == 0xB000);
    // A refused one.
    item = GlobalAddAtomA("nothing");
    PostMessageW(peer, WM_DDE_REQUEST, (WPARAM)self, PackDDElParam(WM_DDE_REQUEST, CF_TEXT, item));
    run_for(5000, &acks);
    check("refused", acks == 1 && !(ack_bits & 0x8000) && named(ack_high, "nothing"));
    GlobalDeleteAtom(ack_high);
    // A poke in a registered format, freed by its receiver; then its value.
    acks = datas = 0, item = GlobalAddAtomA("value");
    HGLOBAL h = block(0x2000, RegisterClipboardFormatA("P13 raw"), "eight");
    PostMessageW(peer, WM_DDE_POKE, (WPARAM)self, PackDDElParam(WM_DDE_POKE, (UINT_PTR)h, item));
    run_for(5000, &acks);
    check("poke", acks == 1 && ack_bits == 0x8005 && named(ack_high, "value"));
    // Run r2 had a block at the handle: the poke's, or another one since.
    minwine_own("poke-freed", GlobalFlags(h) == GMEM_INVALID_HANDLE);
    PostMessageW(peer, WM_DDE_REQUEST, (WPARAM)self, PackDDElParam(WM_DDE_REQUEST, CF_TEXT, ack_high));
    run_for(5000, &datas);
    check("poked", datas == 1 && !strcmp(data_text, "eight"));
    // Commands come back with the block that was sent, still the sender's.
    acks = 0;
    h = GlobalAlloc(GMEM_MOVEABLE | GMEM_DDESHARE, 32);
    wcscpy(GlobalLock(h), L"[go]"), GlobalUnlock(h);
    PostMessageW(peer, WM_DDE_EXECUTE, (WPARAM)self, PackDDElParam(WM_DDE_EXECUTE, 0, (UINT_PTR)h));
    run_for(5000, &acks);
    check("execute", acks == 1 && ack_bits == 0x8000 && ack_high == (UINT_PTR)h);
    check("execute-mine", !GlobalFree(h));
    // A handle format does not cross (minwine; the message fails. Windows posts
    // it, run r2).
    h = block(0x2000, CF_BITMAP, "x"), item = GlobalAddAtomA("value");
    LPARAM l = PackDDElParam(WM_DDE_POKE, (UINT_PTR)h, item);
    if (!PostMessageW(peer, WM_DDE_POKE, (WPARAM)self, l)) {
        minwine_own("bitmap-still-mine", GetLastError() == ERROR_NOT_SUPPORTED && !GlobalFree(h) && FreeDDElParam(WM_DDE_POKE, l));
    }
    GlobalDeleteAtom(item);
    check("terminate", PostMessageW(peer, WM_DDE_TERMINATE, (WPARAM)self, 0));
    run_for(5000, &terminated);
    check("terminated", terminated == 1 && WaitForSingleObject(p, 5000) == WAIT_OBJECT_0);
    CloseHandle(p);

    // One that dies: nothing comes, and its window is gone.
    p = meet(program);
    acks = datas = 0, item = GlobalAddAtomA("die");
    PostMessageW(peer, WM_DDE_REQUEST, (WPARAM)self, PackDDElParam(WM_DDE_REQUEST, CF_TEXT, item));
    check("died", WaitForSingleObject(p, 5000) == WAIT_OBJECT_0);
    run_for(200, NULL);
    check("nothing-came", !acks && !datas && !terminated && !IsWindow(peer));
    minwine_own("post-to-the-dead", !PostMessageW(peer, WM_DDE_TERMINATE, (WPARAM)self, 0) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    printf("%d failures\n", failures);
    return failures;
}
