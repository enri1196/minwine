// What an NTSTATUS or an HRESULT means, as text, for programs whose stdout
// must carry no absolute values (m9-check's rule: no `0x` word of eight or
// more hex digits). A value in the tables prints as its SDK name. Any other
// prints as its fields, which still identify it in a native run's output:
//
//   NTSTATUS  "<severity> facility 0x<f> code 0x<c>", with "customer " first
//             when the customer bit is set (severity: success,
//             informational, warning or error);
//   HRESULT   "HRESULT_FROM_WIN32(<n>)" for 0x8007xxxx, else
//             "<success|failure> facility 0x<f> code 0x<c>", with
//             "customer " first when the customer bit is set.
//
// No CRT: kernel32-only programs include it too. Each call returns one of
// eight rotating buffers, so up to eight results fit in one printf.
#ifndef STATUSNAME_H
#define STATUSNAME_H

struct statusname_entry_ {
    unsigned long value;
    const char *name;
};

static const struct statusname_entry_ statusname_nt_[] = {
    {0x00000000, "STATUS_SUCCESS"},
    {0x00000102, "STATUS_TIMEOUT"},
    {0x00000103, "STATUS_PENDING"},
    {0x40000003, "STATUS_IMAGE_NOT_AT_BASE"},
    {0x4000000E, "STATUS_IMAGE_MACHINE_TYPE_MISMATCH"},
    {0x80000002, "STATUS_DATATYPE_MISALIGNMENT"},
    {0x80000003, "STATUS_BREAKPOINT"},
    {0x80000005, "STATUS_BUFFER_OVERFLOW"},
    {0x80000006, "STATUS_NO_MORE_FILES"},
    {0x8000001A, "STATUS_NO_MORE_ENTRIES"},
    {0xC0000001, "STATUS_UNSUCCESSFUL"},
    {0xC0000002, "STATUS_NOT_IMPLEMENTED"},
    {0xC0000003, "STATUS_INVALID_INFO_CLASS"},
    {0xC0000004, "STATUS_INFO_LENGTH_MISMATCH"},
    {0xC0000005, "STATUS_ACCESS_VIOLATION"},
    {0xC0000008, "STATUS_INVALID_HANDLE"},
    {0xC000000D, "STATUS_INVALID_PARAMETER"},
    {0xC0000010, "STATUS_INVALID_DEVICE_REQUEST"},
    {0xC0000017, "STATUS_NO_MEMORY"},
    {0xC0000018, "STATUS_CONFLICTING_ADDRESSES"},
    {0xC000001D, "STATUS_ILLEGAL_INSTRUCTION"},
    {0xC0000022, "STATUS_ACCESS_DENIED"},
    {0xC0000023, "STATUS_BUFFER_TOO_SMALL"},
    {0xC0000024, "STATUS_OBJECT_TYPE_MISMATCH"},
    {0xC0000034, "STATUS_OBJECT_NAME_NOT_FOUND"},
    {0xC0000049, "STATUS_SECTION_NOT_IMAGE"},
    {0xC0000094, "STATUS_INTEGER_DIVIDE_BY_ZERO"},
    {0xC0000096, "STATUS_PRIVILEGED_INSTRUCTION"},
    {0xC00000BB, "STATUS_NOT_SUPPORTED"},
    {0xC00000FD, "STATUS_STACK_OVERFLOW"},
    {0xC0000135, "STATUS_DLL_NOT_FOUND"},
    {0xC0000139, "STATUS_ENTRYPOINT_NOT_FOUND"},
    {0xC0000225, "STATUS_NOT_FOUND"},
    {0xC0000374, "STATUS_HEAP_CORRUPTION"},
    {0xC0000409, "STATUS_STACK_BUFFER_OVERRUN"},
    {0xC000041D, "STATUS_FATAL_USER_CALLBACK_EXCEPTION"},
};

static const struct statusname_entry_ statusname_hr_[] = {
    {0x00000000, "S_OK"},
    {0x00000001, "S_FALSE"},
    {0x8000FFFF, "E_UNEXPECTED"},
    {0x80004001, "E_NOTIMPL"},
    {0x80004002, "E_NOINTERFACE"},
    {0x80004003, "E_POINTER"},
    {0x80004004, "E_ABORT"},
    {0x80004005, "E_FAIL"},
    {0x80020008, "DISP_E_BADVARTYPE"},
    {0x80030057, "STG_E_INVALIDPARAMETER"},
    {0x80040154, "REGDB_E_CLASSNOTREG"},
    {0x80070005, "E_ACCESSDENIED"},
    {0x80070006, "E_HANDLE"},
    {0x8007000E, "E_OUTOFMEMORY"},
    {0x80070057, "E_INVALIDARG"},
    {0x800704C7, "HRESULT_FROM_WIN32(ERROR_CANCELLED)"},
    {0x887A0001, "DXGI_ERROR_INVALID_CALL"},
    {0x887A0002, "DXGI_ERROR_NOT_FOUND"},
    {0x887A0003, "DXGI_ERROR_MORE_DATA"},
    {0x887A0004, "DXGI_ERROR_UNSUPPORTED"},
    {0x887A0005, "DXGI_ERROR_DEVICE_REMOVED"},
    {0x887A0006, "DXGI_ERROR_DEVICE_HUNG"},
    {0x887A0007, "DXGI_ERROR_DEVICE_RESET"},
    {0x887A000A, "DXGI_ERROR_WAS_STILL_DRAWING"},
    {0x887A0020, "DXGI_ERROR_DRIVER_INTERNAL_ERROR"},
    {0x887A0022, "DXGI_ERROR_NOT_CURRENTLY_AVAILABLE"},
    {0x8876086C, "D3DERR_INVALIDCALL"},
    {0x8876086A, "D3DERR_NOTAVAILABLE"},
    {0x8876017C, "D3DERR_OUTOFVIDEOMEMORY"},
};

static char statusname_buf_[8][48];
static unsigned statusname_next_;

static char *statusname_put_(char *p, const char *s) {
    while (*s)
        *p++ = *s++;
    return p;
}

static char *statusname_hex_(char *p, unsigned long v) {
    *p++ = '0';
    *p++ = 'x';
    int started = 0;
    for (int i = 7; i >= 0; i--) {
        unsigned d = (v >> (4 * i)) & 15;
        if (d || started || i == 0) {
            *p++ = "0123456789abcdef"[d];
            started = 1;
        }
    }
    return p;
}

static char *statusname_dec_(char *p, unsigned long v) {
    char t[12];
    int n = 0;
    do {
        t[n++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        *p++ = t[--n];
    return p;
}

static const char *statusname_find_(const struct statusname_entry_ *t, unsigned n, unsigned long v) {
    for (unsigned i = 0; i < n; i++)
        if (t[i].value == v)
            return t[i].name;
    return 0;
}

/// An NTSTATUS (or an exception code) as its name or its fields.
__attribute__((unused)) static const char *nt_status_name(long status) {
    unsigned long v = (unsigned long)status & 0xFFFFFFFFul;
    const char *name = statusname_find_(statusname_nt_, sizeof statusname_nt_ / sizeof *statusname_nt_, v);
    if (name)
        return name;
    static const char *const severity[4] = {"success", "informational", "warning", "error"};
    char *b = statusname_buf_[statusname_next_++ & 7], *p = b;
    if (v & 0x20000000ul)
        p = statusname_put_(p, "customer ");
    p = statusname_put_(p, severity[v >> 30]);
    p = statusname_put_(p, " facility ");
    p = statusname_hex_(p, (v >> 16) & 0xFFF);
    p = statusname_put_(p, " code ");
    p = statusname_hex_(p, v & 0xFFFF);
    *p = 0;
    return b;
}

/// An HRESULT as its name or its fields.
__attribute__((unused)) static const char *hresult_name(long hr) {
    unsigned long v = (unsigned long)hr & 0xFFFFFFFFul;
    const char *name = statusname_find_(statusname_hr_, sizeof statusname_hr_ / sizeof *statusname_hr_, v);
    if (name)
        return name;
    char *b = statusname_buf_[statusname_next_++ & 7], *p = b;
    unsigned long facility = (v >> 16) & 0x7FF;
    if ((v & 0xFFFF0000ul) == 0x80070000ul) {
        p = statusname_put_(p, "HRESULT_FROM_WIN32(");
        p = statusname_dec_(p, v & 0xFFFF);
        p = statusname_put_(p, ")");
    } else {
        if (v & 0x20000000ul)
            p = statusname_put_(p, "customer ");
        p = statusname_put_(p, v & 0x80000000ul ? "failure" : "success");
        p = statusname_put_(p, " facility ");
        p = statusname_hex_(p, facility);
        p = statusname_put_(p, " code ");
        p = statusname_hex_(p, v & 0xFFFF);
    }
    *p = 0;
    return b;
}

#endif
