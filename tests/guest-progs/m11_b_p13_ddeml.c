// level: crt
// link: user32
//
// M11, self-checking (P13, D1316): the Dynamic Data Exchange Management
// Library between two threads, and between two processes: this program again
// with "server <name>". The rules are Microsoft Learn's; what only the real
// library could say is in docs of the decision, not here.
#include "m11_b_p13.h"
#include <ddeml.h>

// ------------------------------------------------------------ the server

static DWORD srv;
static HSZ s_service, s_topic, s_second, s_refuse, s_value, s_log, s_slow, s_custom, s_refused, s_busy;
static char value[64] = "one";
static WCHAR did[600];
static UINT custom;
static HCONV s_conv;
static int blocked, stop_server;
static char *place;
enum { WM_UNBLOCK = WM_APP, WM_LEAVE, WM_CHANGE };

static void note(const WCHAR *w) {
    if (wcslen(did) + wcslen(w) + 2 < 600) wcscat(wcscat(did, w), L" ");
}
static HDDEDATA text(const char *s, HSZ item, UINT format) {
    return DdeCreateDataHandle(srv, (LPBYTE)s, strlen(s) + 1, 0, item, format, 0);
}
static HDDEDATA CALLBACK serve(UINT type, UINT format, HCONV conv, HSZ h1, HSZ h2, HDDEDATA data, ULONG_PTR d1, ULONG_PTR d2) {
    // The callback takes its eight arguments off the stack in a 32-bit
    // program: from the same loop it must always be at the same place.
    (void)d2;
    char b[128] = "";
    if (type == XTYP_REQUEST && !DdeCmpStringHandles(h2, s_value)) {
        if (place && place != (char *)&type) note(L"moved");
        place = (char *)&type;
    }
    switch (type) {
    case XTYP_CONNECT:
        note(L"connect");
        if (((CONVCONTEXT *)d1)->cb != sizeof(CONVCONTEXT)) note(L"bad-context");
        return (HDDEDATA)(UINT_PTR)(!DdeCmpStringHandles(h2, s_service) &&
                                    (!DdeCmpStringHandles(h1, s_topic) || !DdeCmpStringHandles(h1, s_second)));
    case XTYP_WILDCONNECT: {
        HSZPAIR p[3] = {{s_service, s_topic}, {s_service, s_second}, {0, 0}};
        note(L"wild");
        return DdeCreateDataHandle(srv, (LPBYTE)p, sizeof p, 0, 0, 0, 0);
    }
    case XTYP_CONNECT_CONFIRM: note(L"confirm"), s_conv = conv; return 0;
    case XTYP_DISCONNECT: note(L"disconnect"); return 0;
    case XTYP_REQUEST:
        if (!DdeCmpStringHandles(h2, s_log)) {
            HDDEDATA r = DdeCreateDataHandle(srv, (LPBYTE)did, 2 * wcslen(did) + 2, 0, h2, format, 0);
            did[0] = 0;
            return r;
        }
        if (!DdeCmpStringHandles(h2, s_slow)) {
            Sleep(500);
            return text("slow", h2, format);
        }
        if (!DdeCmpStringHandles(h2, s_custom) && format == custom) return text("mine", h2, format);
        if (!DdeCmpStringHandles(h2, s_value) && format == CF_TEXT) return text(value, h2, format);
        return 0;
    case XTYP_POKE:
        if (!DdeCmpStringHandles(h2, s_refused)) return DDE_FNOTPROCESSED;
        if (!DdeCmpStringHandles(h2, s_busy)) return (HDDEDATA)DDE_FBUSY;
        if (DdeGetData(data, NULL, 0, 0) > sizeof value) {
            // A big one: its sum.
            DWORD n, sum = 0;
            BYTE *p = DdeAccessData(data, &n);
            for (DWORD i = 0; i < n; i++) sum += p[i];
            DdeUnaccessData(data);
            WCHAR w[32];
            swprintf(w, 32, L"sum=%lu", sum);
            note(w);
        } else {
            DdeGetData(data, (LPBYTE)value, sizeof value, 0);
        }
        return (HDDEDATA)(DDE_FACK | 0x21);
    case XTYP_EXECUTE:
        if (blocked == 0) DdeGetData(data, (LPBYTE)b, sizeof b, 0);
        if (blocked == 1) DdeGetData(data, (LPBYTE)b, sizeof b, 0), blocked = 2;
        // This server is ANSI: so are the commands.
        if (!strcmp(b, "[change]")) {
            PostThreadMessageW(GetCurrentThreadId(), WM_CHANGE, 0, 0);
        } else if (!strcmp(b, "[block]")) {
            if (!blocked) {
                blocked = 1;
                note(L"blocked");
                PostThreadMessageW(GetCurrentThreadId(), WM_UNBLOCK, 0, 0);
                return CBR_BLOCK;
            }
            blocked = 0;
            note(L"unblocked");
        } else if (!strcmp(b, "[leave]")) {
            PostThreadMessageW(GetCurrentThreadId(), WM_LEAVE, 0, 0);
        } else if (!strcmp(b, "[die]")) {
            ExitProcess(7);
        } else if (!strcmp(b, "[user]")) {
            if (!DdeImpersonateClient(conv) || !RevertToSelf()) return DDE_FNOTPROCESSED;
        } else if (strcmp(b, "[nothing]")) {
            return DDE_FNOTPROCESSED;
        }
        return (HDDEDATA)DDE_FACK;
    case XTYP_ADVSTART: note(format == CF_TEXT ? L"start" : L"start?"); return (HDDEDATA)(UINT_PTR)!DdeCmpStringHandles(h2, s_value);
    case XTYP_ADVSTOP: note(L"stop"); return 0;
    case XTYP_ADVREQ:
        note(LOWORD(d1) == CADV_LATEACK ? L"late" : LOWORD(d1) ? L"advreq+" : L"advreq");
        return text(value, h2, format);
    }
    return 0;
}
static HDDEDATA CALLBACK placed(UINT type, UINT format, HCONV conv, HSZ h1, HSZ h2, HDDEDATA data, ULONG_PTR d1, ULONG_PTR d2) {
    return serve(type, format, conv, h1, h2, data, d1, d2);
}
static HSZ str(DWORD i, const WCHAR *s) { return DdeCreateStringHandleW(i, s, CP_WINUNICODE); }

static DWORD WINAPI server(void *name) {
    WCHAR ready[80];
    if (DdeInitializeA(&srv, placed, APPCLASS_STANDARD, 0)) return 1;
    s_service = str(srv, name), s_topic = str(srv, L"Topic"), s_second = str(srv, L"Second"), s_refuse = str(srv, L"Refuse");
    s_value = str(srv, L"value"), s_log = str(srv, L"log"), s_slow = str(srv, L"slow"), s_custom = str(srv, L"custom");
    s_refused = str(srv, L"refused"), s_busy = str(srv, L"busy");
    custom = RegisterClipboardFormatW(L"P13 format");
    if (!DdeNameService(srv, s_service, 0, DNS_REGISTER)) return 2;
    swprintf(ready, 80, L"%ls ready", (WCHAR *)name);
    HANDLE e = CreateEventW(NULL, TRUE, FALSE, ready);
    SetEvent(e);
    MSG m;
    while (!stop_server && GetMessageW(&m, NULL, 0, 0) > 0) {
        if (m.hwnd == NULL && m.message == WM_UNBLOCK) {
            // Time for others to queue behind the blocked one.
            Sleep(100);
            note(DdeEnableCallback(srv, 0, EC_QUERYWAITING) ? L"waiting" : L"nothing-waits");
            DdeEnableCallback(srv, 0, EC_ENABLEALL);
        } else if (m.hwnd == NULL && m.message == WM_CHANGE) {
            value[0]++;
            DdePostAdvise(srv, s_topic, s_value);
        } else if (m.hwnd == NULL && m.message == WM_LEAVE) {
            DdeDisconnect(s_conv);
        }
        DispatchMessageW(&m);
    }
    DdeUninitialize(srv);
    CloseHandle(e);
    return 0;
}

// ------------------------------------------------------------ the client

static DWORD cli;
static HSZ c_service, c_topic, c_value;
static struct {
    int data, empty, complete, gone, came, went;
    char last[64];
    char all[200];
    DWORD id, status;
    HDDEDATA result;
    HCONV again;
    HSZ base, own;
    int reconnect, slow, refuse;
} got;

static HDDEDATA CALLBACK client(UINT type, UINT format, HCONV conv, HSZ h1, HSZ h2, HDDEDATA data, ULONG_PTR d1, ULONG_PTR d2) {
    (void)h1, (void)h2;
    switch (type) {
    case XTYP_ADVDATA:
        if (!data) {
            got.empty++;
        } else {
            got.data++;
            DdeGetData(data, (LPBYTE)got.last, sizeof got.last, 0);
            // Its owner is the library.
            DdeFreeDataHandle(data);
            if (!DdeGetData(data, NULL, 0, 0)) got.last[0] = 0;
            if (strlen(got.all) < 150) strcat(strcat(got.all, got.last), " ");
        }
        if (got.slow) Sleep(got.slow);
        return format == CF_TEXT && !got.refuse ? (HDDEDATA)DDE_FACK : DDE_FNOTPROCESSED;
    case XTYP_XACT_COMPLETE: {
        CONVINFO i = {sizeof i};
        got.complete++, got.id = d1, got.status = d2, got.result = data;
        if (data && data != (HDDEDATA)TRUE) DdeGetData(data, (LPBYTE)got.last, sizeof got.last, 0);
        if (!DdeQueryConvInfo(conv, d1, &i) || i.hUser != 77) got.status |= 0x80000000;
        return 0;
    }
    case XTYP_DISCONNECT:
        got.gone++;
        if (got.reconnect) got.again = DdeReconnect(conv);
        return 0;
    case XTYP_REGISTER:
    case XTYP_UNREGISTER:
        if (DdeCmpStringHandles(h1, c_service)) return 0;
        got.came += type == XTYP_REGISTER, got.went += type == XTYP_UNREGISTER;
        if (type == XTYP_REGISTER) DdeKeepStringHandle(cli, got.own = h2);
        return 0;
    }
    return 0;
}

static HDDEDATA ask(HCONV c, const WCHAR *item, UINT format, DWORD ms) {
    HSZ h = str(cli, item);
    HDDEDATA d = DdeClientTransaction(NULL, 0, c, h, format, XTYP_REQUEST, ms, NULL);
    DdeFreeStringHandle(cli, h);
    return d;
}
static int gives(HCONV c, const WCHAR *item, UINT format, const char *want) {
    char b[64] = "";
    HDDEDATA d = ask(c, item, format, 5000);
    DWORD n = DdeGetData(d, (LPBYTE)b, sizeof b, 0);
    int ok = d && n >= strlen(want) + 1 && !strcmp(b, want) && DdeFreeDataHandle(d) && !DdeFreeDataHandle(d);
    if (!ok) printf("  %ls is \"%s\" (error %#x)\n", item, b, DdeGetLastError(cli));
    return ok;
}
static int logged(HCONV c, const WCHAR *want) {
    WCHAR b[600] = L"";
    HDDEDATA d = ask(c, L"log", CF_UNICODETEXT, 5000);
    DdeGetData(d, (LPBYTE)b, sizeof b, 0);
    DdeFreeDataHandle(d);
    int ok = !wcscmp(b, want);
    if (!ok) printf("  the server did \"%ls\"\n", b);
    return ok;
}
static HDDEDATA execute(HCONV c, const WCHAR *what, DWORD ms, DWORD *r) {
    return DdeClientTransaction((LPBYTE)what, 2 * wcslen(what) + 2, c, 0, 0, XTYP_EXECUTE, ms, r);
}
static const char *who;
#define T(name) (snprintf(label, sizeof label, "%s-%s", who, name), label)
static char label[100];

static void conversation(HANDLE process) {
    DWORD r = 0;
    memset(&got, 0, sizeof got);
    HSZ refuse = str(cli, L"Refuse"), nobody = str(cli, L"P13 nobody");
    check(T("nobody"), !DdeConnect(cli, nobody, c_topic, NULL));
    is(T("nobody-error"), DdeGetLastError(cli), DMLERR_NO_CONV_ESTABLISHED);
    is(T("error-once"), DdeGetLastError(cli), DMLERR_NO_ERROR);
    check(T("refused-topic"), !DdeConnect(cli, c_service, refuse, NULL));

    HCONV c = DdeConnect(cli, c_service, c_topic, NULL);
    check(T("connect"), c != 0);
    check(T("connect-log"), logged(c, L"connect connect confirm "));
    CONVINFO i = {sizeof i};
    is(T("info-size"), DdeQueryConvInfo(c, QID_SYNC, &i), sizeof i);
    check(T("info-names"), !DdeCmpStringHandles(i.hszSvcPartner, c_service) && !DdeCmpStringHandles(i.hszTopic, c_topic));
    is(T("info-status"), i.wStatus, ST_CONNECTED | ST_CLIENT | ST_ISLOCAL);
    is(T("info-state"), i.wConvst, XST_CONNECTED);
    check(T("info-windows"), IsWindow(i.hwnd) && IsWindow(i.hwndPartner) && i.hwnd != i.hwndPartner);
    check(T("info-context"), i.ConvCtxt.cb == sizeof(CONVCONTEXT) && i.ConvCtxt.iCodePage == CP_WINUNICODE);
    check(T("user"), DdeSetUserHandle(c, QID_SYNC, 5) && DdeQueryConvInfo(c, QID_SYNC, &i) && i.hUser == 5);

    check(T("request"), gives(c, L"value", CF_TEXT, "one"));
    check(T("request-any-case"), gives(c, L"VALUE", CF_TEXT, "one"));
    check(T("request-registered-format"), gives(c, L"custom", RegisterClipboardFormatW(L"P13 format"), "mine"));
    check(T("request-refused"), !ask(c, L"other", CF_TEXT, 5000));
    is(T("request-refused-error"), DdeGetLastError(cli), DMLERR_NOTPROCESSED);
    check(T("request-no-format"), !ask(c, L"value", 0, 5000) && DdeGetLastError(cli) == DMLERR_INVALIDPARAMETER);

    // Poke: bytes, a data handle, a refusal, busy.
    check(T("poke"), DdeClientTransaction((LPBYTE) "two", 4, c, c_value, CF_TEXT, XTYP_POKE, 5000, &r) == (HDDEDATA)TRUE);
    is(T("poke-status"), r, DDE_FACK | 0x21);
    check(T("poke-arrived"), gives(c, L"value", CF_TEXT, "two"));
    HDDEDATA d = DdeCreateDataHandle(cli, (LPBYTE) "three", 6, 0, c_value, CF_TEXT, 0);
    check(T("poke-handle"), DdeClientTransaction((LPBYTE)d, -1, c, c_value, CF_TEXT, XTYP_POKE, 5000, NULL) != 0);
    check(T("poke-handle-gone"), !DdeFreeDataHandle(d));
    d = DdeCreateDataHandle(cli, (LPBYTE) "three", 6, 0, c_value, CF_TEXT, HDATA_APPOWNED);
    check(T("poke-owned"), DdeClientTransaction((LPBYTE)d, -1, c, c_value, CF_TEXT, XTYP_POKE, 5000, NULL) != 0);
    check(T("poke-owned-again"), DdeClientTransaction((LPBYTE)d, -1, c, c_value, CF_TEXT, XTYP_POKE, 5000, NULL) != 0);
    check(T("poke-owned-read-only"), !DdeAddData(d, (LPBYTE) "x", 1, 0));
    check(T("poke-owned-stays"), DdeFreeDataHandle(d));
    check(T("poke-handle-arrived"), gives(c, L"value", CF_TEXT, "three"));
    HSZ h = str(cli, L"refused");
    check(T("poke-refused"), !DdeClientTransaction((LPBYTE) "x", 2, c, h, CF_TEXT, XTYP_POKE, 5000, &r) && r == 0);
    is(T("poke-refused-error"), DdeGetLastError(cli), DMLERR_NOTPROCESSED);
    DdeFreeStringHandle(cli, h), h = str(cli, L"busy");
    check(T("poke-busy"), !DdeClientTransaction((LPBYTE) "x", 2, c, h, CF_TEXT, XTYP_POKE, 5000, &r) && r == DDE_FBUSY);
    is(T("poke-busy-error"), DdeGetLastError(cli), DMLERR_BUSY);
    DdeFreeStringHandle(cli, h);
    static BYTE big[60000];
    memset(big, 3, sizeof big);
    check(T("poke-60000"), DdeClientTransaction(big, sizeof big, c, c_value, CF_TEXT, XTYP_POKE, 5000, NULL) != 0);
    check(T("poke-60000-arrived"), logged(c, L"sum=180000 "));

    // Execute: the client is Unicode, the server ANSI.
    check(T("execute"), execute(c, L"[nothing]", 5000, &r) == (HDDEDATA)TRUE && r == DDE_FACK);
    check(T("execute-refused"), !execute(c, L"[what]", 5000, &r) && DdeGetLastError(cli) == DMLERR_NOTPROCESSED);
    check(T("impersonate"), execute(c, L"[user]", 5000, NULL) != 0);

    // Hot loop, the server's changes, the end.
    got.data = 0;
    check(T("hot"), DdeClientTransaction(NULL, 0, c, c_value, CF_TEXT, XTYP_ADVSTART, 5000, NULL) != 0);
    DdeQueryConvInfo(c, QID_SYNC, &i);
    check(T("hot-status"), (i.wStatus & ST_ADVISE) != 0);
    execute(c, L"[change]", 5000, NULL);
    run_for(3000, &got.data);
    check(T("hot-data"), got.data == 1 && !strcmp(got.last, "uhree"));
    check(T("hot-stop"), DdeClientTransaction(NULL, 0, c, c_value, CF_TEXT, XTYP_ADVSTOP, 5000, NULL) != 0);
    execute(c, L"[change]", 5000, NULL);
    check(T("hot-log"), logged(c, L"start advreq stop "));
    run_for(100, NULL);
    is(T("hot-stopped"), got.data, 1);
    check(T("stop-again"), !DdeClientTransaction(NULL, 0, c, c_value, CF_TEXT, XTYP_ADVSTOP, 5000, NULL));
    HSZ other = str(cli, L"other");
    check(T("start-refused"), !DdeClientTransaction(NULL, 0, c, other, CF_TEXT, XTYP_ADVSTART, 5000, NULL));
    DdeFreeStringHandle(cli, other);
    logged(c, L"start ");
    // Warm loop.
    check(T("warm"), DdeClientTransaction(NULL, 0, c, c_value, CF_TEXT, XTYP_ADVSTART | XTYPF_NODATA, 5000, NULL) != 0);
    execute(c, L"[change]", 5000, NULL);
    run_for(3000, &got.empty);
    check(T("warm-data"), got.empty == 1 && got.data == 1);
    check(T("warm-log"), logged(c, L"start "));
    // One at a time: three changes while the client is slow are two pieces of
    // data, the second told "late".
    check(T("ack"), DdeClientTransaction(NULL, 0, c, c_value, CF_TEXT, XTYP_ADVSTART | XTYPF_ACKREQ, 5000, NULL) != 0);
    got.data = 0, got.all[0] = 0;
    check(T("ack-off"), DdeEnableCallback(cli, c, EC_DISABLE));
    for (int k = 0; k < 3; k++) execute(c, L"[change]", 5000, NULL);
    check(T("ack-one"), logged(c, L"start advreq "));
    run_for(100, NULL);
    is(T("ack-queued"), got.data, 0);
    check(T("ack-waits"), DdeEnableCallback(cli, c, EC_QUERYWAITING));
    DdeQueryConvInfo(c, QID_SYNC, &i);
    check(T("ack-blocked"), (i.wStatus & ST_BLOCKED) != 0);
    DdeEnableCallback(cli, c, EC_ENABLEALL);
    run_for(500, NULL);
    is(T("ack-two"), got.data, 2);
    check(T("ack-values"), !strcmp(got.all, "xhree zhree "));
    check(T("ack-nothing-waits"), !DdeEnableCallback(cli, c, EC_QUERYWAITING));
    check(T("ack-log"), logged(c, L"late "));
    check(T("ack-stop"), DdeClientTransaction(NULL, 0, c, c_value, CF_TEXT, XTYP_ADVSTOP, 5000, NULL) != 0);
    logged(c, L"stop ");

    // Asynchronous, with its user handle and data.
    got.complete = 0;
    check(T("async"), DdeClientTransaction(NULL, 0, c, c_value, CF_TEXT, XTYP_REQUEST, TIMEOUT_ASYNC, &r) && r);
    check(T("async-user"), DdeSetUserHandle(c, r, 77));
    check(T("async-info"), DdeQueryConvInfo(c, r, &i) && i.wType == XTYP_REQUEST && i.hUser == 77 && i.wConvst == XST_REQSENT);
    run_for(3000, &got.complete);
    check(T("async-done"), got.complete == 1 && got.id == r && got.status == DDE_FACK && !strcmp(got.last, "zhree"));
    check(T("async-data-gone"), !DdeGetData(got.result, NULL, 0, 0));
    // One at once of each kind: they end in their order.
    DdeClientTransaction((LPBYTE) "four", 5, c, c_value, CF_TEXT, XTYP_POKE, TIMEOUT_ASYNC, &r);
    DdeSetUserHandle(c, r, 77), got.complete = 0;
    check(T("async-then-sync"), gives(c, L"value", CF_TEXT, "four"));
    run_for(3000, &got.complete);
    check(T("async-poke"), got.id == r && got.result == (HDDEDATA)TRUE && got.status == (DDE_FACK | 0x21));
    // Abandoned: nothing comes.
    got.complete = 0;
    DdeClientTransaction(NULL, 0, c, c_value, CF_TEXT, XTYP_REQUEST, TIMEOUT_ASYNC, &r);
    check(T("abandon"), DdeAbandonTransaction(cli, c, r));
    check(T("abandon-again"), !DdeAbandonTransaction(cli, c, r) && DdeGetLastError(cli) == DMLERR_UNFOUND_QUEUE_ID);
    check(T("abandon-then-sync"), gives(c, L"value", CF_TEXT, "four"));
    run_for(100, NULL);
    is(T("abandoned"), got.complete, 0);

    // Too slow, and the late answer is not the next one's.
    DWORD start = GetTickCount();
    check(T("timeout"), !ask(c, L"slow", CF_TEXT, 100));
    is(T("timeout-error"), DdeGetLastError(cli), DMLERR_DATAACKTIMEOUT);
    check(T("timeout-in-time"), GetTickCount() - start < 450);
    check(T("timeout-then-sync"), gives(c, L"slow", CF_TEXT, "slow"));

    // The server blocks one; those behind it keep their order.
    logged(c, L"");
    check(T("block"), execute(c, L"[block]", 5000, NULL) != 0);
    check(T("block-log"), logged(c, L"blocked waiting unblocked "));

    // The instance's own name reaches it alone.
    if (got.own) {
        HCONV one = DdeConnect(cli, got.own, c_topic, NULL);
        check(T("own-name"), one != 0);
        check(T("own-name-end"), DdeDisconnect(one));
    }
    run_for(100, NULL);
    check(T("end-log"), logged(c, L"connect confirm disconnect ") || !got.own);

    // All servers and topics.
    HCONVLIST l = DdeConnectList(cli, c_service, 0, 0, NULL);
    HCONV l1 = DdeQueryNextServer(l, 0), l2 = DdeQueryNextServer(l, l1);
    check(T("list"), l && l1 && l2 && l1 != l2 && !DdeQueryNextServer(l, l2));
    DdeQueryConvInfo(l2, QID_SYNC, &i);
    check(T("list-info"), i.hConvList == l && (i.wStatus & ST_INLIST));
    check(T("list-request"), gives(l1, L"value", CF_TEXT, "four") && gives(l2, L"value", CF_TEXT, "four"));
    HCONVLIST again_list = DdeConnectList(cli, c_service, 0, l, NULL);
    check(T("list-again"), again_list && DdeQueryNextServer(again_list, 0) == l1 && DdeQueryNextServer(again_list, l1) == l2 &&
                               !DdeQueryNextServer(again_list, l2));
    check(T("list-end"), DdeDisconnectList(again_list) && !gives(l1, L"value", CF_TEXT, "four"));

    // The server leaves; the client comes back with its loop.
    check(T("loop-before"), DdeClientTransaction(NULL, 0, c, c_value, CF_TEXT, XTYP_ADVSTART, 5000, NULL) != 0);
    HCONV c2 = DdeConnect(cli, c_service, c_topic, NULL);
    got.reconnect = 1, got.gone = 0, got.data = 0;
    check(T("leave"), execute(c2, L"[leave]", 5000, NULL) != 0);
    run_for(3000, &got.gone);
    check(T("left"), got.gone == 1 && got.again && got.again != c2);
    check(T("left-handle"), !DdeDisconnect(c2));
    check(T("left-again"), gives(got.again, L"value", CF_TEXT, "four"));
    got.reconnect = 0;
    check(T("disconnect"), DdeDisconnect(got.again) && !DdeDisconnect(got.again));
    is(T("disconnect-error"), DdeGetLastError(cli), DMLERR_NO_CONV_ESTABLISHED);

    if (process) {
        got.gone = 0;
        check(T("die"), !execute(c, L"[die]", 5000, NULL));
        is(T("die-error"), DdeGetLastError(cli), DMLERR_SERVER_DIED);
        WaitForSingleObject(process, 5000);
        run_for(3000, &got.gone);
        is(T("died"), got.gone, 1);
        check(T("dead-handle"), !DdeDisconnect(c));
    } else {
        check(T("end"), DdeDisconnect(c));
    }
    DdeFreeStringHandle(cli, refuse), DdeFreeStringHandle(cli, nobody);
}

static void strings(void) {
    WCHAR w[64];
    char a[64];
    HSZ h = str(cli, L"P13 Name"), same = DdeCreateStringHandleA(cli, "p13 nAME", CP_WINANSI), o = str(cli, L"P13 other");
    check("string-same", h && !DdeCmpStringHandles(h, same) && DdeCmpStringHandles(h, o) == -DdeCmpStringHandles(o, h));
    check("string-null", DdeCmpStringHandles(0, h) == -1 && !DdeCmpStringHandles(0, 0));
    is("string-length", DdeQueryStringW(cli, h, NULL, 0, CP_WINUNICODE), 8);
    is("string-copied", DdeQueryStringW(cli, h, w, 64, CP_WINUNICODE), 8);
    check("string-text", !_wcsicmp(w, L"P13 name"));
    is("string-cut", DdeQueryStringA(cli, h, a, 4, CP_WINANSI), 3);
    check("string-cut-text", !_stricmp(a, "p13"));
    check("string-free", DdeFreeStringHandle(cli, h) && DdeQueryStringW(cli, same, NULL, 0, CP_WINUNICODE) == 8);
    check("string-keep", DdeKeepStringHandle(cli, o) && DdeFreeStringHandle(cli, o) && DdeFreeStringHandle(cli, o));
    check("string-gone", !DdeFreeStringHandle(cli, o) && DdeGetLastError(cli) == DMLERR_INVALIDPARAMETER);
    DdeFreeStringHandle(cli, same);
    wmemset(w, L'x', 63), w[63] = 0;
    WCHAR big[300];
    wmemset(big, L'x', 299), big[299] = 0;
    check("string-too-long", !str(cli, big));
    big[255] = 0;
    HSZ longest = str(cli, big);
    check("string-255", longest && DdeFreeStringHandle(cli, longest));
}

static void objects(void) {
    char b[32] = "";
    DWORD n = 9;
    HDDEDATA d = DdeCreateDataHandle(cli, (LPBYTE) "0123456789", 4, 3, 0, CF_TEXT, 0);
    is("data-size", DdeGetData(d, NULL, 0, 0), 4);
    check("data-offset", DdeGetData(d, (LPBYTE)b, 32, 1) == 3 && !memcmp(b, "456", 3));
    check("data-add", DdeAddData(d, (LPBYTE) "ab", 2, 6) == d && DdeGetData(d, NULL, 0, 0) == 8);
    BYTE *p = DdeAccessData(d, &n);
    check("data-access", p && n == 8 && !memcmp(p, "3456\0\0ab", 8) && DdeUnaccessData(d));
    check("data-past", !DdeGetData(d, (LPBYTE)b, 32, 100));
    check("data-free", DdeFreeDataHandle(d) && !DdeFreeDataHandle(d) && !DdeAccessData(d, &n));
    d = DdeCreateDataHandle(cli, NULL, 5, 0, 0, CF_TEXT, 0);
    check("data-empty", d && DdeGetData(d, NULL, 0, 0) == 5 && DdeFreeDataHandle(d));
}

/// One instance that is client and server.
static HDDEDATA CALLBACK both(UINT type, UINT format, HCONV conv, HSZ h1, HSZ h2, HDDEDATA data, ULONG_PTR d1, ULONG_PTR d2) {
    (void)format, (void)conv, (void)h1, (void)h2, (void)data, (void)d1;
    if (type == XTYP_CONNECT) return (HDDEDATA)(UINT_PTR)(d2 == 1);
    return 0;
}
static DWORD WINAPI wrong_thread(void *id) { return DdeUninitialize(*(DWORD *)id) || DdeCreateStringHandleW(*(DWORD *)id, L"x", 0); }
static void instances(void) {
    DWORD id = 0, zero = 0;
    HANDLE t;
    is("init-null", DdeInitializeW(NULL, client, 0, 0), DMLERR_INVALIDPARAMETER);
    is("init-reserved", DdeInitializeW(&zero, client, 0, 1), DMLERR_INVALIDPARAMETER);
    is("init-monitor", DdeInitializeW(&zero, client, APPCLASS_MONITOR | MF_CONV, 0), DMLERR_SYS_ERROR);
    is("init", DdeInitializeW(&id, both, APPCLASS_STANDARD, 0), DMLERR_NO_ERROR);
    HSZ s = str(id, L"P13 self"), topic = str(id, L"t");
    check("self-filtered", !DdeConnect(id, s, topic, NULL));
    check("self-register", DdeNameService(id, s, 0, DNS_REGISTER) != 0);
    HCONV c = DdeConnect(id, s, topic, NULL);
    CONVINFO i = {sizeof i};
    check("self-connect", c && DdeQueryConvInfo(c, QID_SYNC, &i) && (i.wStatus & ST_ISSELF) && i.hConvPartner);
    is("self-again", DdeInitializeW(&id, both, CBF_FAIL_SELFCONNECTIONS, 0), DMLERR_NO_ERROR);
    check("self-refused", !DdeConnect(id, s, topic, NULL));
    DdeInitializeW(&id, both, APPCMD_CLIENTONLY, 0);
    check("client-only", !DdeConnect(id, s, topic, NULL) && !DdeNameService(id, topic, 0, DNS_REGISTER));
    is("client-only-error", DdeGetLastError(id), DMLERR_DLL_USAGE);
    WaitForSingleObject(t = CreateThread(NULL, 0, wrong_thread, &id, 0, NULL), INFINITE);
    DWORD code = 1;
    GetExitCodeThread(t, &code), CloseHandle(t);
    is("other-thread", code, 0);
    check("uninit", DdeUninitialize(id) && !DdeUninitialize(id));
}

// ------------------------------------------------------------ odd moments

// Threads that make a process's first instances all at once.
static DWORD WINAPI first_instance(void *gate) {
    DWORD id = 0;
    WaitForSingleObject(gate, 10000);
    return DdeInitializeW(&id, both, APPCMD_CLIENTONLY, 0) == DMLERR_NO_ERROR && DdeUninitialize(id);
}
static int first_instances(void) {
    HANDLE gate = CreateEventW(NULL, TRUE, FALSE, NULL), t[8];
    DWORD ok = 1, v;
    for (int i = 0; i < 8; i++) t[i] = CreateThread(NULL, 0, first_instance, gate, 0, NULL);
    Sleep(50), SetEvent(gate);
    for (int i = 0; i < 8; i++) WaitForSingleObject(t[i], 10000), GetExitCodeThread(t[i], &v), CloseHandle(t[i]), ok &= v;
    CloseHandle(gate);
    return ok;
}

// A server whose callback ends the conversation (1) or itself (2) at `end_at`.
// The last part: native run r2 (52106714478, D1419) answered the first of it
// otherwise and then stood still, before anything else here was asked.
static DWORD ender;
static UINT end_at;
static int end_how;
static HDDEDATA CALLBACK ends(UINT type, UINT format, HCONV conv, HSZ h1, HSZ h2, HDDEDATA data, ULONG_PTR d1, ULONG_PTR d2) {
    (void)h1, (void)data, (void)d1, (void)d2;
    HDDEDATA r = (HDDEDATA)DDE_FACK;
    if (type == XTYP_REQUEST || type == XTYP_ADVREQ) r = DdeCreateDataHandle(ender, (LPBYTE) "x", 2, 0, h2, format, 0);
    if (type == end_at) {
        end_at = 0;
        if (end_how == 1) DdeDisconnect(conv);
        if (end_how == 2) DdeUninitialize(ender), ender = 0;
    }
    return r;
}
static int busy_blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    int n = 0;
    while (HeapWalk(GetProcessHeap(), &e)) n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    return n;
}
static void end_once(DWORD id, UINT at, int how, DWORD ms) {
    DWORD r;
    HSZ s = str(id, L"P13 ends"), item = str(id, L"P13 item");
    if (!ender) {
        DdeInitializeW(&ender, ends, 0, 0);
        DdeNameService(ender, s, 0, DNS_REGISTER);
    }
    end_at = at, end_how = how;
    HCONV c = DdeConnect(id, s, s, NULL);
    if (at == XTYP_CONNECT && how == 2) minwine_own("end-in-connect", !c && DdeGetLastError(id) == DMLERR_NO_CONV_ESTABLISHED);
    DdeClientTransaction(NULL, 0, c, item, CF_TEXT, XTYP_ADVSTART | XTYPF_ACKREQ, ms, &r);
    if (ender) DdePostAdvise(ender, 0, 0);
    DdeClientTransaction((LPBYTE) "poke", 5, c, item, CF_TEXT, XTYP_POKE, ms, &r);
    DdeClientTransaction((LPBYTE)L"run", 8, c, 0, 0, XTYP_EXECUTE, ms, &r);
    run_for(20, NULL);
    DdeDisconnect(c);
    run_for(20, NULL);
    DdeFreeStringHandle(id, s), DdeFreeStringHandle(id, item);
}
static void odd_ends(void) {
    static const UINT at[] = {XTYP_CONNECT_CONFIRM, XTYP_ADVSTART, XTYP_ADVREQ, XTYP_POKE, XTYP_EXECUTE, XTYP_DISCONNECT};
    DWORD id = 0;
    DdeInitializeW(&id, client, APPCMD_CLIENTONLY, 0);
    end_once(id, XTYP_CONNECT, 2, 1000);
    // What each side sent is given back once: nothing stays, nothing goes
    // twice.
    int grown = 0;
    for (int how = 1; how < 3; how++)
        for (int i = 0; i < 6; i++) {
            for (int k = 0; k < 3; k++) end_once(id, at[i], how, k & 1 ? 1000 : TIMEOUT_ASYNC);
            int before = busy_blocks();
            for (int k = 0; k < 4; k++) end_once(id, at[i], how, k & 1 ? 1000 : TIMEOUT_ASYNC);
            int n = busy_blocks() - before;
            if (n > 2) printf("  end %d in %#x leaves %d blocks\n", how, at[i], n), grown++;
        }
    check("end-in-callback", !grown && HeapValidate(GetProcessHeap(), 0, NULL));
    if (ender) DdeUninitialize(ender);
    DdeUninitialize(id);
    check("end-atoms", !GlobalFindAtomW(L"P13 item") && !GlobalFindAtomW(L"P13 ends"));
}

int main(int argc, char **argv) {
    if (argc > 2 && !strcmp(argv[1], "server")) {
        WCHAR name[64];
        MultiByteToWideChar(CP_ACP, 0, argv[2], -1, name, 64);
        return server(name);
    }
    check("first-instances-at-once", first_instances());
    is("init-client", DdeInitializeW(&cli, client, APPCMD_CLIENTONLY, 0), DMLERR_NO_ERROR);
    strings();
    objects();
    instances();
    c_topic = str(cli, L"Topic"), c_value = str(cli, L"value");

    who = "thread";
    c_service = str(cli, L"P13thread");
    DWORD tid;
    HANDLE e = CreateEventW(NULL, TRUE, FALSE, L"P13thread ready");
    HANDLE t = CreateThread(NULL, 0, server, L"P13thread", 0, &tid);
    WaitForSingleObject(e, 10000);
    got.came = 0;
    run_for(1000, &got.came);
    is("thread-registered", got.came, 1);
    HSZ own = got.own;
    WCHAR w[64] = L"";
    DdeQueryStringW(cli, own, w, 64, CP_WINUNICODE);
    check("thread-own-name", !_wcsnicmp(w, L"P13thread:(", 11));
    conversation(NULL);
    got.went = 0, stop_server = 1;
    PostThreadMessageW(tid, WM_NULL, 0, 0);
    WaitForSingleObject(t, 10000);
    run_for(1000, &got.went);
    is("thread-unregistered", got.went, 1);

    who = "process";
    c_service = str(cli, L"P13process");
    e = CreateEventW(NULL, TRUE, FALSE, L"P13process ready");
    HANDLE p = again("server P13process");
    check("process-ready", WaitForSingleObject(e, 20000) == WAIT_OBJECT_0);
    got.came = 0;
    run_for(1000, &got.came);
    is("process-registered", got.came, 1);
    conversation(p);
    check("uninit-client", DdeUninitialize(cli));
    odd_ends();
    printf("%d failures\n", failures);
    return failures;
}
