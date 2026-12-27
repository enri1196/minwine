// level: crt
//
// M11, D1305: the communication functions. The last argument is a serial port
// that sends back what it gets, a pseudoterminal the runner made; without one
// only what needs none is checked. It has no modem lines, so what drives or
// reads them must fail. Rules are Learn's and, for the definition strings,
// native run 52106714478's (D1416); the ones neither states are "observe"
// lines.
#include "m11_b_p07.h"

static HANDLE event(void) { return CreateEventW(NULL, TRUE, FALSE, NULL); }

// What a definition does with a DCB whose members are all set, as in that run.
static void definition(const char *def, DWORD baud, int bits, int parity, int stop, const char *flow) {
    char got[8];
    DCB d;
    memset(&d, 0xFF, sizeof d);
    d.DCBlength = 0;
    d.BaudRate = 300, d.ByteSize = 5, d.Parity = SPACEPARITY, d.StopBits = ONE5STOPBITS;
    d.fDtrControl = DTR_CONTROL_HANDSHAKE;
    SetLastError(12345);
    BOOL done = BuildCommDCBA(def, &d);
    sprintf(got, "%d%d%d%d%d%d%d", d.fDtrControl, d.fRtsControl, d.fOutxCtsFlow, d.fOutxDsrFlow, d.fDsrSensitivity, d.fOutX, d.fInX);
    if (!baud) {
        printf("\"%s\" is none: ", def);
        check("refused", !done && GetLastError() == ERROR_INVALID_PARAMETER && d.BaudRate == 300 && d.ByteSize == 5 && d.StopBits == ONE5STOPBITS && !strcmp(got, "2311111"));
        return;
    }
    if (strcmp(got, flow)) printf("%s: ", got);
    printf("\"%s\": ", def);
    check("its members", done && GetLastError() == 12345 && d.BaudRate == baud && d.ByteSize == bits && d.Parity == parity && d.StopBits == stop && !strcmp(got, flow) && d.fParity && !d.DCBlength);
}

static void definitions(void) {
    static const char *const none[] = {"COM1", "COM1:", "COM1: 9600,n,8,1", "COM1:9600,n,8,1", "COM1: baud=9600", "  9600,n,8,1", "  baud=9600", "baud = 9600", "dtr=hs", "rts=hs", "rts=tg", "9600,n,8,1 dtr=off", "9600,n,4,1", "9600,n,9,1"};
    // Only what is named changes, and the stop bits: one, or two for 110 baud.
    const char *same = "2311111";
    definition("baud=19", 19200, 5, SPACEPARITY, ONESTOPBIT, same);
    definition("baud=96", 9600, 5, SPACEPARITY, ONESTOPBIT, same);
    definition("baud=115", 115, 5, SPACEPARITY, ONESTOPBIT, same);
    definition("baud=110 stop=1", 110, 5, SPACEPARITY, ONESTOPBIT, same);
    definition("baud=9600 baud=1200", 1200, 5, SPACEPARITY, ONESTOPBIT, same);
    definition("baud=9600  ", 9600, 5, SPACEPARITY, ONESTOPBIT, same);
    definition("stop=1.5", 300, 5, SPACEPARITY, ONE5STOPBITS, same);
    definition("dtr=off", 300, 5, SPACEPARITY, ONESTOPBIT, "0311111");
    definition("rts=on", 300, 5, SPACEPARITY, ONESTOPBIT, "2111111");
    definition("xon=off", 300, 5, SPACEPARITY, ONESTOPBIT, "2311100");
    definition("to=on", 300, 5, SPACEPARITY, ONESTOPBIT, same);
    definition("", 300, 5, SPACEPARITY, ONESTOPBIT, same);
    // The older form turns the flow control off, but for idsr.
    definition("9600", 9600, 5, SPACEPARITY, ONESTOPBIT, "1100100");
    definition("9600,n,8", 9600, 8, NOPARITY, ONESTOPBIT, "1100100");
    definition("9600,,8,1", 9600, 8, SPACEPARITY, ONESTOPBIT, "1100100");
    definition("110,n,8", 110, 8, NOPARITY, TWOSTOPBITS, "1100100");
    definition("9600,n,8,1,", 9600, 8, NOPARITY, ONESTOPBIT, "1100100");
    definition("9600,n,8,1,x", 9600, 8, NOPARITY, ONESTOPBIT, "1100111");
    definition("9600,n,8,1,p", 9600, 8, NOPARITY, ONESTOPBIT, "2211100");
    for (int i = 0; i < (int)(sizeof none / sizeof *none); i++) definition(none[i], 0, 0, 0, 0, "");
}

static void strings(void) {
    DCB d, was;
    COMMTIMEOUTS t;
    memset(&d, 0, sizeof d);
    d.DCBlength = sizeof d;
    d.XonChar = 7;
    // Learn's example.
    DOES(BuildCommDCBA("baud=1200 parity=N data=8 stop=1", &d));
    check("baud=1200", d.BaudRate == 1200 && d.Parity == NOPARITY && d.ByteSize == 8 && d.StopBits == ONESTOPBIT);
    check("no flow control", !d.fOutX && !d.fInX && !d.fOutxCtsFlow && !d.fOutxDsrFlow);
    check("the rest stays", d.XonChar == 7 && d.DCBlength == sizeof d);
    DOES(BuildCommDCBW(L"9600,e,7,2", &d));
    check("9600,e,7,2", d.BaudRate == 9600 && d.Parity == EVENPARITY && d.ByteSize == 7 && d.StopBits == TWOSTOPBITS);
    check("DTR and RTS are on", d.fDtrControl == DTR_CONTROL_ENABLE && d.fRtsControl == RTS_CONTROL_ENABLE);
    DOES(BuildCommDCBA("96,n,8,1,x", &d));
    check("x", d.BaudRate == 9600 && d.fInX && d.fOutX && !d.fOutxCtsFlow);
    DOES(BuildCommDCBA("9600,n,8,1,p", &d));
    check("p", !d.fInX && !d.fOutX && d.fOutxCtsFlow && d.fOutxDsrFlow && d.fDtrControl == DTR_CONTROL_HANDSHAKE &&
                   d.fRtsControl == RTS_CONTROL_HANDSHAKE);
    DOES(BuildCommDCBA("baud=110", &d));
    check("110 baud has two stop bits", d.StopBits == TWOSTOPBITS);
    was = d;
    FAILS(BuildCommDCBA("baud=fast", &d), ERROR_INVALID_PARAMETER);
    check("a bad string changes nothing", !memcmp(&d, &was, sizeof d));

    memset(&t, 0x11, sizeof t);
    DOES(BuildCommDCBAndTimeoutsA("baud=1200 to=on", &d, &t));
    check("to=on", t.WriteTotalTimeoutConstant == 60000 && !t.ReadIntervalTimeout && !t.ReadTotalTimeoutConstant &&
                       !t.ReadTotalTimeoutMultiplier && !t.WriteTotalTimeoutMultiplier);
    DOES(BuildCommDCBAndTimeoutsW(L"baud=1200 to=off", &d, &t));
    check("to=off", !t.WriteTotalTimeoutConstant);
    memset(&t, 0x11, sizeof t);
    DOES(BuildCommDCBAndTimeoutsW(L"baud=1200", &d, &t));
    check("without to", t.WriteTotalTimeoutConstant == 0x11111111);
}

/// The first name from COM<n> on that this machine has not defined.
static const char *undefined_port(int n) {
    static char name[2][16];
    static int turn;
    char target[300];
    char *path = name[turn++ & 1];
    do sprintf(path, "\\\\.\\COM%d", n++);
    while (n < 256 && (QueryDosDeviceA(path + 4, target, sizeof target) || GetLastError() != ERROR_FILE_NOT_FOUND));
    return path;
}

static void no_port(void) {
    // COM1 and COM23 here; a machine may have ports of these names, which are
    // not to be opened, nor their dialog shown.
    const char *low = undefined_port(1), *high = undefined_port(23);
    WCHAR wide[16];
    swprintf(wide, 16, L"%hs", low);
    DCB d;
    DWORD v = 0;
    COMMCONFIG c;
    DWORD size = sizeof c;
    // A COM name is there only if something points it at a port.
    BAD(CreateFileW(wide, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL), ERROR_FILE_NOT_FOUND);
    BAD(CreateFileA(high, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL), ERROR_FILE_NOT_FOUND);
    FAILS(GetCommState(NULL, &d), ERROR_INVALID_HANDLE);
    FAILS(SetCommMask((HANDLE)(ULONG_PTR)0x7FFC, EV_RXCHAR), ERROR_INVALID_HANDLE);
    wchar_t self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    HANDLE f = CreateFileW(self, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    SetLastError(0);
    check("a file is no port", !GetCommState(f, &d) && !GetCommMask(f, &v));
    observe("its error", GetLastError());
    CloseHandle(f);
    SetLastError(0);
    check("no default configuration", !GetDefaultCommConfigW(wide + 4, &c, &size) && !SetDefaultCommConfigA(low + 4, &c, sizeof c));
    check("no configuration dialog", !CommConfigDialogW(wide + 4, NULL, &c));
    SAME(GetLastError(), ERROR_INVALID_PARAMETER);
}

static HANDLE port(const char *name, DWORD flags) {
    return CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, flags, NULL);
}

static void settings(HANDLE h) {
    DCB d, e;
    COMMTIMEOUTS t = {1, 2, 3, 4, 5}, u;
    COMMPROP p;
    COMMCONFIG c;
    DWORD v = 9, size;
    SAME(GetFileType(h), FILE_TYPE_CHAR);
    DOES(GetCommState(h, &d));
    check("a DCB", d.DCBlength == sizeof d && d.fBinary && d.ByteSize >= 5 && d.ByteSize <= 8);
    check("BuildCommDCB for it", BuildCommDCBA("115200,n,8,1", &d));
    d.EvtChar = '!';
    DOES(SetCommState(h, &d));
    DOES(GetCommState(h, &e));
    check("115200,n,8,1 reads back", e.BaudRate == 115200 && e.ByteSize == 8 && e.Parity == NOPARITY && e.StopBits == ONESTOPBIT &&
                                         e.EvtChar == '!' && e.fDtrControl == DTR_CONTROL_ENABLE);
    d.BaudRate = 9600;
    d.XoffChar = d.XonChar;
    FAILS(SetCommState(h, &d), ERROR_INVALID_PARAMETER);
    d = e;
    d.BaudRate = 9600;
    d.ByteSize = 9;
    FAILS(SetCommState(h, &d), ERROR_INVALID_PARAMETER);
    d = e;
    d.BaudRate = 9600;
    d.fDsrSensitivity = 1;
    FAILS(SetCommState(h, &d), ERROR_NOT_SUPPORTED);
    GetCommState(h, &d);
    check("a refused DCB changes nothing", !memcmp(&d, &e, sizeof d));
    d.fOutX = d.fInX = 1;
    d.StopBits = TWOSTOPBITS;
    DOES(SetCommState(h, &d));
    DOES(SetCommState(h, &e));
    GetCommState(h, &d);
    check("and back", !memcmp(&d, &e, sizeof d));

    DOES(SetCommTimeouts(h, &t));
    DOES(GetCommTimeouts(h, &u));
    check("the timeouts", !memcmp(&t, &u, sizeof t));
    memset(&t, 0, sizeof t);
    DOES(SetCommTimeouts(h, &t));
    DOES(SetCommMask(h, EV_RXCHAR | EV_TXEMPTY));
    DOES(GetCommMask(h, &v));
    SAME(v, EV_RXCHAR | EV_TXEMPTY);
    FAILS(SetCommMask(h, 0x10000), ERROR_INVALID_PARAMETER);
    DOES(SetupComm(h, 1200, 1200));

    memset(&p, 0, sizeof p);
    DOES(GetCommProperties(h, &p));
    check("COMMPROP", p.wPacketLength == sizeof p && p.dwServiceMask == SP_SERIALCOMM && p.dwProvSubType == PST_RS232 &&
                          (p.dwSettableParams & SP_BAUD) && (p.wSettableData & DATABITS_8));
    size = 4;
    FAILS(GetCommConfig(h, &c, &size), ERROR_INSUFFICIENT_BUFFER);
    SAME(size, sizeof c);
    DOES(GetCommConfig(h, &c, &size));
    check("COMMCONFIG", c.dwSize == sizeof c && c.dwProviderSubType == PST_RS232 && c.dcb.BaudRate == 115200);
    c.dcb.BaudRate = 38400;
    DOES(SetCommConfig(h, &c, sizeof c));
    GetCommState(h, &d);
    SAME(d.BaudRate, 38400);
    DWORD baud = 0;
    DOES(DeviceIoControl(h, 0x1B0050, NULL, 0, &baud, sizeof baud, &size, NULL)); // IOCTL_SERIAL_GET_BAUD_RATE
    check("the device's own code", baud == 38400 && size == 4);
}

static void lines(HANDLE h) {
    DWORD v;
    FAILS(GetCommModemStatus(h, &v), ERROR_INVALID_FUNCTION);
    FAILS(EscapeCommFunction(h, SETDTR), ERROR_INVALID_FUNCTION);
    FAILS(EscapeCommFunction(h, CLRRTS), ERROR_INVALID_FUNCTION);
    FAILS(EscapeCommFunction(h, 99), ERROR_INVALID_PARAMETER);
    FAILS(SetCommBreak(h), ERROR_INVALID_FUNCTION);
    FAILS(ClearCommBreak(h), ERROR_INVALID_FUNCTION);
    FAILS(PurgeComm(h, 0), ERROR_INVALID_PARAMETER);
}

// The result of an overlapped request within 5 seconds: its error, or 0.
static DWORD result(HANDLE h, OVERLAPPED *o, DWORD *n) {
    *n = 0;
    if (WaitForSingleObject(o->hEvent, 5000)) return WAIT_TIMEOUT;
    return GetOverlappedResult(h, o, n, FALSE) ? 0 : GetLastError();
}

// WaitCommEvent without an OVERLAPPED on a handle opened for overlapped
// requests lasts until its event, whatever its file's others do (D1415).
static DWORD CALLBACK wait_event(void *h) {
    DWORD mask = 9;
    return WaitCommEvent(h, &mask, NULL) ? mask : 99;
}
static void without_overlapped(HANDLE h) {
    OVERLAPPED w = {0};
    DWORD n, mask = 0;
    w.hEvent = event();
    DOES(SetCommMask(h, EV_RXFLAG));
    HANDLE t = CreateThread(NULL, 0, wait_event, h, 0, NULL);
    Sleep(100);
    check("another request", WriteFile(h, "x", 1, NULL, &w) || GetLastError() == ERROR_IO_PENDING);
    SAME(result(h, &w, &n), 0);
    SAME(WaitForSingleObject(t, 100), WAIT_TIMEOUT);
    DOES(TransmitCommChar(h, '!'));
    SAME(WaitForSingleObject(t, 5000), 0);
    GetExitCodeThread(t, &mask);
    SAME(mask, EV_RXFLAG);
    DOES(PurgeComm(h, PURGE_RXCLEAR));
}

static void overlapped(HANDLE h) {
    OVERLAPPED a = {0}, b = {0}, w = {0};
    DWORD mask = 9, other = 9, n, errors = 9;
    char got[16] = {0};
    COMSTAT s;
    a.hEvent = event();
    b.hEvent = event();
    w.hEvent = event();
    // The thread that waits is the one that writes.
    DOES(SetCommMask(h, EV_RXCHAR));
    FAILS(WaitCommEvent(h, &mask, &a), ERROR_IO_PENDING);
    FAILS(ReadFile(h, got, 5, NULL, &b), ERROR_IO_PENDING);
    SAME(WaitForSingleObject(a.hEvent, 50), WAIT_TIMEOUT);
    FAILS(WaitCommEvent(h, &other, &w), ERROR_INVALID_PARAMETER);
    SAME(other, 0);
    check("a write", WriteFile(h, "hello", 5, NULL, &w) || GetLastError() == ERROR_IO_PENDING);
    SAME(result(h, &w, &n), 0);
    SAME(n, 5);
    SAME(result(h, &a, &n), 0);
    SAME(mask, EV_RXCHAR);
    SAME(result(h, &b, &n), 0);
    check("hello comes back", n == 5 && !memcmp(got, "hello", 5));

    // What ends a request.
    FAILS(WaitCommEvent(h, &mask, &a), ERROR_IO_PENDING);
    DOES(SetCommMask(h, EV_RXCHAR | EV_RXFLAG));
    SAME(result(h, &a, &n), 0);
    SAME(mask, 0);
    FAILS(ReadFile(h, got, 5, NULL, &b), ERROR_IO_PENDING);
    DOES(PurgeComm(h, PURGE_RXABORT | PURGE_RXCLEAR));
    SAME(result(h, &b, &n), ERROR_OPERATION_ABORTED);
    FAILS(ReadFile(h, got, 5, NULL, &b), ERROR_IO_PENDING);
    FAILS(WaitCommEvent(h, &mask, &a), ERROR_IO_PENDING);
    DOES(CancelIoEx(h, &b));
    SAME(result(h, &b, &n), ERROR_OPERATION_ABORTED);
    SAME(WaitForSingleObject(a.hEvent, 0), WAIT_TIMEOUT);
    DOES(CancelIo(h));
    SAME(result(h, &a, &n), ERROR_OPERATION_ABORTED);

    // The event character, and what is in the queue.
    FAILS(WaitCommEvent(h, &mask, &a), ERROR_IO_PENDING);
    DOES(TransmitCommChar(h, '!'));
    SAME(result(h, &a, &n), 0);
    SAME(mask, EV_RXCHAR | EV_RXFLAG);
    DOES(ClearCommError(h, &errors, &s));
    check("one character waits, without an error", !errors && s.cbInQue == 1 && !s.cbOutQue && !s.fXoffHold);
    DOES(ClearCommError(h, NULL, NULL));
    DOES(PurgeComm(h, PURGE_RXCLEAR));
    DOES(ClearCommError(h, &errors, &s));
    SAME(s.cbInQue, 0);

    // Sending stopped and started.
    DOES(EscapeCommFunction(h, SETXOFF));
    FAILS(WriteFile(h, "later", 5, NULL, &w), ERROR_IO_PENDING);
    SAME(WaitForSingleObject(w.hEvent, 100), WAIT_TIMEOUT);
    ClearCommError(h, &errors, &s);
    check("it is held", s.fXoffHold && s.cbOutQue == 5);
    DOES(EscapeCommFunction(h, SETXON));
    SAME(result(h, &w, &n), 0);
    check("a read of it", ReadFile(h, got, 5, NULL, &b) || GetLastError() == ERROR_IO_PENDING);
    SAME(result(h, &b, &n), 0);
    check("later comes back", n == 5 && !memcmp(got, "later", 5));

    // By a completion port.
    HANDLE port = CreateIoCompletionPort(h, NULL, 42, 0);
    ULONG_PTR key = 0;
    OVERLAPPED *done = NULL;
    FAILS(ReadFile(h, got, 1, NULL, &b), ERROR_IO_PENDING);
    w.hEvent = (HANDLE)((ULONG_PTR)w.hEvent | 1); // no packet
    check("a write for the port", WriteFile(h, "p", 1, NULL, &w) || GetLastError() == ERROR_IO_PENDING);
    check("its packet", GetQueuedCompletionStatus(port, &n, &key, &done, 5000) && done == &b && key == 42 && n == 1 && got[0] == 'p');

    // The close ends them.
    FAILS(ReadFile(h, got, 5, NULL, &b), ERROR_IO_PENDING);
    CloseHandle(h);
    SAME(WaitForSingleObject(b.hEvent, 5000), 0);
    SAME(b.Internal, 0xC0000120);
    CloseHandle(port);
}

static void synchronous(const char *name) {
    HANDLE h = port(name, 0);
    COMMTIMEOUTS t = {0, 0, 60, 0, 0};
    DWORD n = 9, mask = 0;
    char got[8] = {0};
    check("the port is free again", h != INVALID_HANDLE_VALUE);
    BAD(port(name, 0), ERROR_ACCESS_DENIED);
    DOES(SetCommMask(h, EV_RXCHAR));
    DOES(WriteFile(h, "\r\n\x1a\x03", 4, &n, NULL));
    SAME(n, 4);
    DOES(FlushFileBuffers(h));
    DOES(WaitCommEvent(h, &mask, NULL));
    SAME(mask, EV_RXCHAR);
    DOES(ReadFile(h, got, 4, &n, NULL));
    check("raw bytes", n == 4 && !memcmp(got, "\r\n\x1a\x03", 4));
    DOES(SetCommTimeouts(h, &t));
    ULONGLONG from = GetTickCount64();
    DOES(ReadFile(h, got, 4, &n, NULL));
    check("nothing in time", !n && GetTickCount64() - from >= 45);
    t.ReadIntervalTimeout = MAXDWORD;
    t.ReadTotalTimeoutConstant = 0;
    DOES(SetCommTimeouts(h, &t));
    DOES(ReadFile(h, got, 4, &n, NULL));
    SAME(n, 0);
    CloseHandle(h);
}

// A COM name a program defines for the port (D1304), and one that stands for
// that name. The port itself is a file of drive Z.
static void defined(const char *name) {
    DCB d;
    DOES(DefineDosDeviceA(0, "COM77", name + 4));
    DOES(DefineDosDeviceA(DDD_RAW_TARGET_PATH, "P07PORT", "\\??\\COM77"));
    HANDLE h = port("\\\\.\\COM77", 0);
    check("a defined COM name opens it", h != INVALID_HANDLE_VALUE);
    SAME(GetFileType(h), FILE_TYPE_CHAR);
    DOES(GetCommState(h, &d));
    BAD(port("\\\\.\\P07PORT", 0), ERROR_ACCESS_DENIED);
    CloseHandle(h);
    h = port("\\\\.\\P07PORT", 0);
    check("and so does a name of the name", h != INVALID_HANDLE_VALUE);
    DOES(GetCommState(h, &d));
    CloseHandle(h);
    DOES(DefineDosDeviceA(DDD_REMOVE_DEFINITION, "P07PORT", NULL));
    DOES(DefineDosDeviceA(DDD_REMOVE_DEFINITION, "COM77", NULL));
    BAD(port("\\\\.\\COM77", 0), ERROR_FILE_NOT_FOUND);
}

// The end of the program with the port open, its settings changed and requests
// that wait: the runner looks whether the settings came back.
static void left_open(const char *name) {
    static OVERLAPPED a, b;
    static DWORD mask;
    static char got[8];
    DCB d;
    HANDLE h = port(name, FILE_FLAG_OVERLAPPED);
    check("the port opens a third time", h != INVALID_HANDLE_VALUE);
    DOES(GetCommState(h, &d));
    d.BaudRate = 19200;
    DOES(SetCommState(h, &d));
    DOES(SetCommMask(h, EV_RXCHAR));
    FAILS(ReadFile(h, got, 5, NULL, &a), ERROR_IO_PENDING);
    FAILS(WaitCommEvent(h, &mask, &b), ERROR_IO_PENDING);
}

int main(int argc, char **argv) {
    guard();
    strings();
    definitions();
    no_port();
    if (argc < 2) {
        printf("no port\n");
        return leave();
    }
    HANDLE h = port(argv[argc - 1], FILE_FLAG_OVERLAPPED);
    check("the port opens", h != INVALID_HANDLE_VALUE);
    if (h == INVALID_HANDLE_VALUE) return leave();
    settings(h);
    lines(h);
    without_overlapped(h);
    overlapped(h);
    synchronous(argv[argc - 1]);
    defined(argv[argc - 1]);
    left_open(argv[argc - 1]);
    return leave();
}
