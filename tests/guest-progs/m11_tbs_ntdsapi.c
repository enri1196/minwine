// level: crt
// link: tbs ntdsapi
//
// M11 (D955, D956): tbs.dll's TPM Base Services and ntdsapi.dll's SPN
// functions, statically imported as God of War Ragnarok's PS PC SDK
// runtime imports them.
//
//   tbs.args    argument checks that need no TPM
//   tbs.state   the category: "TPM usable" or "no TPM" (TBS_E_TPM_NOT_FOUND,
//               a PC without a TPM, or one this user may not open); both
//               pass, and the checks after it follow the category
//   tbs.ctx.*   with a TPM: device info, the event log's size protocol,
//               TPM2_GetRandom through Tbsip_Submit_Command, close twice
//   spn.make.*  DsMakeSpnA on the cases Windows answered in Wine's ntdsapi
//               tests (recorded there), and its size protocol
//   spn.get.*   DsGetSpnA as PsPcSdk.dll calls it (DS_SPN_NB_HOST, "Host",
//               no instance names) and with two instance names and ports
//
// "check" lines are Learn's rules or the recorded Windows answers; "observe"
// lines print what D955 and D956 mark inferred without failing. No
// addresses, names of this computer or log bytes are printed.
#define _WIN32_WINNT 0x0A00
#define NTDDI_VERSION 0x0A000000
#include <windows.h>
#include <tbs.h>
#include <ntdsapi.h>
#include <stdio.h>
#include <string.h>

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    if (!ok)
        failures++;
}

// winerror.h's TBS_E_* codes, some as HRESULTs: compared as TBS_RESULT.
#ifndef TBS_E_INVALID_CONTEXT
#define TBS_E_INVALID_CONTEXT 0x80284004u
#endif

static void tbs_args(void) {
    TBS_HCONTEXT h = 0;
    check(Tbsi_Context_Create(NULL, &h) == (TBS_RESULT)TBS_E_BAD_PARAMETER, "tbs.args.null-params");
    TBS_CONTEXT_PARAMS2 p = {0};
    p.version = TBS_CONTEXT_VERSION_TWO;
    p.includeTpm20 = 1;
    check(Tbsi_Context_Create((PCTBS_CONTEXT_PARAMS)&p, NULL) == (TBS_RESULT)TBS_E_INVALID_OUTPUT_POINTER,
          "tbs.args.null-out");
    TPM_DEVICE_INFO info;
    check(Tbsi_GetDeviceInfo(sizeof info - 1, &info) == (TBS_RESULT)TBS_E_BAD_PARAMETER, "tbs.args.info-short");
    check(Tbsi_GetDeviceInfo(sizeof info, NULL) == (TBS_RESULT)TBS_E_BAD_PARAMETER, "tbs.args.info-null");
    UINT32 len = 0;
    check(Tbsi_Get_TCG_Log((TBS_HCONTEXT)0x1234, NULL, &len) == (TBS_RESULT)TBS_E_INVALID_CONTEXT, "tbs.args.log-bad-context");
    check(Tbsip_Context_Close((TBS_HCONTEXT)0x1234) == (TBS_RESULT)TBS_E_INVALID_CONTEXT, "tbs.args.close-bad-context");
    BYTE cmd[12] = {0}, out[64];
    UINT32 out_len = sizeof out;
    check(Tbsip_Submit_Command((TBS_HCONTEXT)0x1234, TBS_COMMAND_LOCALITY_ZERO, TBS_COMMAND_PRIORITY_NORMAL, cmd,
                               sizeof cmd, out, &out_len) == (TBS_RESULT)TBS_E_INVALID_CONTEXT,
          "tbs.args.submit-bad-context");
}

/// `TPM2_GetRandom(8)`.
static const BYTE GET_RANDOM[12] = {0x80, 0x01, 0, 0, 0, 12, 0, 0, 0x01, 0x7B, 0, 8};

static void tbs_with_tpm(TBS_HCONTEXT h) {
    TPM_DEVICE_INFO info = {0};
    check(Tbsi_GetDeviceInfo(sizeof info, &info) == TBS_SUCCESS, "tbs.ctx.info");
    check(info.tpmVersion == TPM_VERSION_20, "tbs.ctx.info-version-20");
    printf("observe tbs.ctx.info-struct-version %u\n", info.structVersion);
    // The log: its size for a zero length, a short buffer refused with the
    // length untouched, then the whole log.
    UINT32 size = 0;
    TBS_RESULT r = Tbsi_Get_TCG_Log(h, NULL, &size);
    printf("observe tbs.ctx.log-size-result %s\n", r == TBS_SUCCESS ? "success" : "failure");
    if (r == TBS_SUCCESS && size > 1) {
        BYTE *log = (BYTE *)HeapAlloc(GetProcessHeap(), 0, size);
        UINT32 shorter = size - 1;
        check(Tbsi_Get_TCG_Log(h, log, &shorter) == (TBS_RESULT)TBS_E_INSUFFICIENT_BUFFER, "tbs.ctx.log-short");
        check(shorter == size - 1, "tbs.ctx.log-short-length-untouched");
        UINT32 whole = size;
        check(Tbsi_Get_TCG_Log(h, log, &whole) == TBS_SUCCESS && whole == size, "tbs.ctx.log-whole");
        HeapFree(GetProcessHeap(), 0, log);
    }
    // A command: a TPM 2.0 response header (tag 0x8001, its size, code 0),
    // then a short buffer answered with the size needed.
    BYTE out[64];
    UINT32 out_len = sizeof out;
    r = Tbsip_Submit_Command(h, TBS_COMMAND_LOCALITY_ZERO, TBS_COMMAND_PRIORITY_NORMAL, GET_RANDOM, sizeof GET_RANDOM,
                             out, &out_len);
    check(r == TBS_SUCCESS, "tbs.ctx.submit");
    if (r == TBS_SUCCESS) {
        UINT32 rsize = (UINT32)out[2] << 24 | (UINT32)out[3] << 16 | (UINT32)out[4] << 8 | out[5];
        UINT32 rcode = (UINT32)out[6] << 24 | (UINT32)out[7] << 16 | (UINT32)out[8] << 8 | out[9];
        check(out_len >= 10 && rsize == out_len, "tbs.ctx.submit-size");
        check(out[0] == 0x80 && out[1] == 0x01 && rcode == 0, "tbs.ctx.submit-success-header");
        UINT32 small = 4;
        check(Tbsip_Submit_Command(h, TBS_COMMAND_LOCALITY_ZERO, TBS_COMMAND_PRIORITY_NORMAL, GET_RANDOM,
                                   sizeof GET_RANDOM, out, &small) == (TBS_RESULT)TBS_E_INSUFFICIENT_BUFFER,
              "tbs.ctx.submit-short");
        check(small == out_len, "tbs.ctx.submit-short-needs");
    }
    out_len = sizeof out;
    check(Tbsip_Submit_Command(h, 1, TBS_COMMAND_PRIORITY_NORMAL, GET_RANDOM, sizeof GET_RANDOM, out, &out_len) ==
              TBS_E_BAD_PARAMETER,
          "tbs.ctx.submit-locality");
    check(Tbsip_Context_Close(h) == TBS_SUCCESS, "tbs.ctx.close");
    check(Tbsip_Context_Close(h) == (TBS_RESULT)TBS_E_INVALID_CONTEXT, "tbs.ctx.close-twice");
    UINT32 len = 0;
    check(Tbsi_Get_TCG_Log(h, NULL, &len) == (TBS_RESULT)TBS_E_INVALID_CONTEXT, "tbs.ctx.closed-log");
}

static void tbs(void) {
    tbs_args();
    // PsPcSdk.dll's parameters: version 2, includeTpm12 | includeTpm20.
    TBS_CONTEXT_PARAMS2 p = {0};
    p.version = TBS_CONTEXT_VERSION_TWO;
    p.includeTpm12 = 1;
    p.includeTpm20 = 1;
    TBS_HCONTEXT h = 0;
    TBS_RESULT r = Tbsi_Context_Create((PCTBS_CONTEXT_PARAMS)&p, &h);
    check(r == TBS_SUCCESS || r == (TBS_RESULT)TBS_E_TPM_NOT_FOUND, "tbs.state.known");
    if (r == TBS_SUCCESS) {
        printf("tbs.state TPM usable\n");
        tbs_with_tpm(h);
    } else if (r == (TBS_RESULT)TBS_E_TPM_NOT_FOUND) {
        printf("tbs.state no TPM (TBS_E_TPM_NOT_FOUND)\n");
        TPM_DEVICE_INFO info;
        check(Tbsi_GetDeviceInfo(sizeof info, &info) == (TBS_RESULT)TBS_E_TPM_NOT_FOUND, "tbs.none.info");
    }
}

static void make(const char *name, const char *instance, USHORT port, const char *referrer, const char *want,
                 const char *what) {
    char buf[128];
    DWORD len = sizeof buf;
    DWORD r = DsMakeSpnA("class", name, instance, port, referrer, &len, buf);
    char label[64];
    snprintf(label, sizeof label, "spn.make.%s", what);
    check(r == ERROR_SUCCESS && strcmp(buf, want) == 0 && len == strlen(want) + 1, label);
}

static void spn_make(void) {
    make("host", NULL, 0, NULL, "class/host", "plain");
    make("host", "instance", 0, NULL, "class/instance/host", "instance");
    make("host", "instance", 555, NULL, "class/instance:555/host", "instance-port");
    make("host", "instance", 555, "referrer", "class/instance:555/host", "referrer-ignored");
    make("host", NULL, 555, "referrer", "class/host:555", "name-port");
    make("127.0.0.1", NULL, 555, "referrer", "class/127.0.0.1:555/referrer", "ipv4-referrer");
    make("127.0.0.1:22", NULL, 555, "referrer", "class/127.0.0.1:22:555/referrer", "ipv4-port-referrer");
    make("127.0.0.1garbage", NULL, 555, "referrer", "class/127.0.0.1garbage:555", "not-an-address");
    // The size protocol: a NULL buffer, then a short one.
    DWORD len = 0;
    check(DsMakeSpnA("class", "host", NULL, 0, NULL, &len, NULL) == ERROR_BUFFER_OVERFLOW && len == 11,
          "spn.make.size-null");
    char small[4];
    len = sizeof small;
    check(DsMakeSpnA("class", "host", NULL, 0, NULL, &len, small) == ERROR_BUFFER_OVERFLOW && len == 11,
          "spn.make.size-short");
    len = 64;
    char buf[64];
    check(DsMakeSpnA(NULL, "host", NULL, 0, NULL, &len, buf) == ERROR_INVALID_PARAMETER, "spn.make.null-class");
    check(DsMakeSpnA("class", NULL, NULL, 0, NULL, &len, buf) == ERROR_INVALID_PARAMETER, "spn.make.null-name");
}

static void spn_get(void) {
    // As PsPcSdk.dll calls it.
    DWORD count = 0;
    LPSTR *spns = NULL;
    DWORD r = DsGetSpnA(DS_SPN_NB_HOST, "Host", NULL, 0, 0, NULL, NULL, &count, &spns);
    check(r == ERROR_SUCCESS && count == 1 && spns != NULL, "spn.get.nb-host");
    if (r == ERROR_SUCCESS && count == 1) {
        char name[MAX_COMPUTERNAME_LENGTH + 1], want[64];
        DWORD n = sizeof name;
        GetComputerNameA(name, &n);
        snprintf(want, sizeof want, "Host/%s", name);
        check(strcmp(spns[0], want) == 0, "spn.get.nb-host-is-netbios-name");
        DsFreeSpnArrayA(count, spns);
    }
    // Two instances with ports, a service type.
    LPCSTR names[2] = {"a.example", "b.example"};
    USHORT ports[2] = {80, 0};
    r = DsGetSpnA(DS_SPN_SERVICE, "http", "svc", 0, 2, names, ports, &count, &spns);
    check(r == ERROR_SUCCESS && count == 2, "spn.get.service");
    if (r == ERROR_SUCCESS && count == 2) {
        check(strcmp(spns[0], "http/a.example:80/svc") == 0, "spn.get.service-0");
        check(strcmp(spns[1], "http/b.example/svc") == 0, "spn.get.service-1");
        DsFreeSpnArrayA(count, spns);
    }
    // A host type takes no service name; a service type needs one.
    check(DsGetSpnA(DS_SPN_DNS_HOST, "Host", "svc", 0, 0, NULL, NULL, &count, &spns) == ERROR_INVALID_PARAMETER,
          "spn.get.host-with-name");
    check(DsGetSpnA(DS_SPN_SERVICE, "http", NULL, 0, 0, NULL, NULL, &count, &spns) == ERROR_INVALID_PARAMETER,
          "spn.get.service-without-name");
    DsFreeSpnArrayA(0, NULL);
}

int main(void) {
    tbs();
    spn_make();
    spn_get();
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
