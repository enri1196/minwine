// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 30 (D459): an observation-only probe of DirectInput on native
// Windows: dinput8.dll and the legacy dinput.dll (their exports, Windows'
// own joystick data format, their COM registration), object creation and
// COM identity, device enumeration, the system keyboard and mouse as
// devices (capabilities, objects, data formats, cooperative levels,
// properties), and, through SendInput into the probe's own window,
// immediate and buffered data, sequence numbers, buffer overflow, event
// notification, acquisition loss and exclusive modes. No verdict and no
// golden: every line is "observe <name> <value...>" and the program exits 0.
//
// Line conventions:
// - HRESULTs print in hex, sizes and counts in decimal, flags in hex.
// - Pointers and handles never print. An out-pointer is filled with a
//   pattern before the call and prints as "null", "untouched" or "set";
//   two interfaces print as "same" or "other".
// - A GUID prints as the name of the known GUID it equals
//   ("GUID_SysKeyboard", "IID_IDirectInput8W", ...), "GUID_NULL",
//   "untouched" (still the 0xcc pattern) or "other". A non-system
//   product GUID also prints its last 8 bytes as text ("PIDVID").
// - Out-structures are filled with 0xcc and given the size Microsoft
//   documents (the current one, the DirectX 3 one, a bad one), so a field
//   the call leaves alone prints as 0xcccccccc ("untouched" for names).
// - Device paths print only their part before the first '#', the number
//   of '#'-separated parts, whether they contain "IG_", and a trailing
//   interface GUID; never an instance id. Registry paths print only their
//   lower-case file name.
// - Sequence numbers print as a relation to the previous event read
//   ("first", "+1", "same", "+<gap>", "other"), time stamps as "in" or
//   "out" of the interval around the injection.
//
// dinput8.dll and dinput.dll are loaded at run time: where one is missing
// the probe prints "observe missing ..." and the families that need it
// print "skipped". user32 and ole32 functions are resolved at run time too.
// The standard data formats (keyboard, mouse, mouse2, joystick, joystick2)
// are built here from Microsoft's documentation; no import library's data
// is linked.
//
// Safeguards. The probe never calls RunControlPanel; ConfigureDevices is
// called once, with null arguments only, on its own thread, last. Injected
// input (D459 item 6) follows Task 28 (D428): before each event the
// probe's process must own the foreground window and, for a mouse event,
// the window under the point; otherwise it prints "sendinput-refused
// <why>" once and sends nothing. Only A, B, C, Right Ctrl and Left Shift
// are ever pressed, and the left and right buttons; never Windows, Alt,
// F10, Escape or anything that opens UI. The data families run only after
// `si-check` saw an injected key and an injected move reach the probe's
// window A, and every key and button pressed is released before the
// windows go.
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught): dlls, registry, create8, create-legacy, enum,
// semantics, device, format, coop, props, moved, legacy-objects,
// si-check, then data-keyboard, data-overflow, data-mouse, data-notify,
// data-focus, data-exclusive, data-moved, legacy-data and data-lost
// (injected input), data-acquire, joystick, lifetime and configure.
//
// Run r3 adds: readable `props` names ("pr-<dev>-<prop>-<how>-<phase>",
// r2's were mangled by the name builder, as were the last two EnumObjects
// filter names); formats that move objects away from their native offsets
// (`moved`, `data-moved`); BUFFERSIZE 1, 2, 3 and 8 against N + 2 events
// (`do-cap-*`); the DirectX 3 and 7 keyboards' objects and data
// (`legacy-objects`, `legacy-data`); DIERR_INPUTLOST without a re-Acquire
// and a destroyed cooperative window (`data-lost`); the exclusive mouse's
// cursor against A's centres; the wheel's and button 0's properties and
// the mouse in absolute mode; SendDeviceData, Escape and a count of 0 on
// acquired devices.

#define DIRECTINPUT_VERSION 0x0800
#include "m9probe.h"
#include <dinput.h>

#pragma clang diagnostic ignored "-Wunused-function"

static HMODULE user32_, ole32_, di8_, di_;
static DWORD di8_err_, di_err_;
static HINSTANCE inst_;

#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))
#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define ShowWindow(...) UF(ShowWindow)(__VA_ARGS__)
#define UpdateWindow(...) UF(UpdateWindow)(__VA_ARGS__)
#define SetForegroundWindow(...) UF(SetForegroundWindow)(__VA_ARGS__)
#define GetForegroundWindow(...) UF(GetForegroundWindow)(__VA_ARGS__)
#define SetFocus(...) UF(SetFocus)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define TranslateMessage(...) UF(TranslateMessage)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define MsgWaitForMultipleObjects(...) UF(MsgWaitForMultipleObjects)(__VA_ARGS__)
#define GetWindowThreadProcessId(...) UF(GetWindowThreadProcessId)(__VA_ARGS__)
#define GetWindowRect(...) UF(GetWindowRect)(__VA_ARGS__)
#define GetClientRect(...) UF(GetClientRect)(__VA_ARGS__)
#define ClientToScreen(...) UF(ClientToScreen)(__VA_ARGS__)
#define ScreenToClient(...) UF(ScreenToClient)(__VA_ARGS__)
#define WindowFromPoint(...) UF(WindowFromPoint)(__VA_ARGS__)
#define ChildWindowFromPointEx(...) UF(ChildWindowFromPointEx)(__VA_ARGS__)
#define GetAncestor(...) UF(GetAncestor)(__VA_ARGS__)
#define GetCursorPos(...) UF(GetCursorPos)(__VA_ARGS__)
#define SetCursorPos(...) UF(SetCursorPos)(__VA_ARGS__)
#define GetClipCursor(...) UF(GetClipCursor)(__VA_ARGS__)
#define GetCursorInfo(...) UF(GetCursorInfo)(__VA_ARGS__)
#define SendInput(...) UF(SendInput)(__VA_ARGS__)
#define GetSystemMetrics(...) UF(GetSystemMetrics)(__VA_ARGS__)
#define GetDesktopWindow(...) UF(GetDesktopWindow)(__VA_ARGS__)
#define LoadCursorW(...) UF(LoadCursorW)(__VA_ARGS__)
#define ValidateRect(...) UF(ValidateRect)(__VA_ARGS__)
#define GetAsyncKeyState(...) UF(GetAsyncKeyState)(__VA_ARGS__)
#define IsWindow(...) UF(IsWindow)(__VA_ARGS__)

#define OF(name) ((__typeof__(&name))(void *)resolve(ole32_, #name))
#define CoInitializeEx(...) OF(CoInitializeEx)(__VA_ARGS__)
#define CoUninitialize(...) OF(CoUninitialize)(__VA_ARGS__)
#define CoCreateInstance(...) OF(CoCreateInstance)(__VA_ARGS__)

#define N(a) (sizeof(a) / sizeof((a)[0]))
/// A method call through a COM vtable.
#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
/// DIPROP_* values are small integers passed as GUID pointers.
#define PROP(n) ((const GUID *)(ULONG_PTR)(n))
/// The pattern an out-pointer holds before a call.
#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
/// What a wrapper answers when the DLL or its export is missing.
#define MISSING_HR ((HRESULT)0xDEAD0001)

typedef IDirectInput8W DI8;
typedef IDirectInputDevice8W DEV;

// ------------------------------------------------------------ GUIDs
// Values from Microsoft's public headers and documentation.

#define DG(n, l, w1, w2, ...) static const GUID n = {l, w1, w2, {__VA_ARGS__}}
#define B_DI 0xBF, 0xC7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00
#define B_D7 0x8E, 0x9D, 0x00, 0xC0, 0x4F, 0x68, 0x44, 0xAE
#define B_D8 0xAA, 0x99, 0x5D, 0x64, 0xED, 0x36, 0x97, 0x00
#define B_DV8 0xA4, 0x1B, 0x74, 0x8F, 0x73, 0xA3, 0x81, 0x79
#define B_FF 0x9A, 0xD0, 0x00, 0xA0, 0xC9, 0xA0, 0x6E, 0x35
#define B_OLE 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46
#define B_DC 0xBF, 0xC1, 0x08, 0x00, 0x2B, 0xE1, 0x03, 0x18
#define B_DIF 0xBC, 0x8C, 0x00, 0xA0, 0xC9, 0x14, 0x05, 0xDD

DG(g_clsid_di, 0x25E609E0, 0xB259, 0x11CF, B_DI);
DG(g_clsid_didev, 0x25E609E1, 0xB259, 0x11CF, B_DI);
DG(g_clsid_di8, 0x25E609E4, 0xB259, 0x11CF, B_DI);
DG(g_clsid_didev8, 0x25E609E5, 0xB259, 0x11CF, B_DI);
DG(g_iid_dia, 0x89521360, 0xAA8A, 0x11CF, B_DI);
DG(g_iid_diw, 0x89521361, 0xAA8A, 0x11CF, B_DI);
DG(g_iid_di2a, 0x5944E662, 0xAA8A, 0x11CF, B_DI);
DG(g_iid_di2w, 0x5944E663, 0xAA8A, 0x11CF, B_DI);
DG(g_iid_di7a, 0x9A4CB684, 0x236D, 0x11D3, B_D7);
DG(g_iid_di7w, 0x9A4CB685, 0x236D, 0x11D3, B_D7);
DG(g_iid_di8a, 0xBF798030, 0x483A, 0x4DA2, B_D8);
DG(g_iid_di8w, 0xBF798031, 0x483A, 0x4DA2, B_D8);
DG(g_iid_deva, 0x5944E680, 0xC92E, 0x11CF, B_DI);
DG(g_iid_devw, 0x5944E681, 0xC92E, 0x11CF, B_DI);
DG(g_iid_dev2a, 0x5944E682, 0xC92E, 0x11CF, B_DI);
DG(g_iid_dev2w, 0x5944E683, 0xC92E, 0x11CF, B_DI);
DG(g_iid_dev7a, 0x57D7C6BC, 0x2356, 0x11D3, B_D7);
DG(g_iid_dev7w, 0x57D7C6BD, 0x2356, 0x11D3, B_D7);
DG(g_iid_dev8a, 0x54D41080, 0xDC15, 0x4833, B_DV8);
DG(g_iid_dev8w, 0x54D41081, 0xDC15, 0x4833, B_DV8);
DG(g_iid_effect, 0xE7E1F7C0, 0x88D2, 0x11D0, B_FF);
DG(g_iid_unknown, 0x00000000, 0x0000, 0x0000, B_OLE);
DG(g_iid_cf, 0x00000001, 0x0000, 0x0000, B_OLE);
DG(g_xaxis, 0xA36D02E0, 0xC9F3, 0x11CF, B_DI);
DG(g_yaxis, 0xA36D02E1, 0xC9F3, 0x11CF, B_DI);
DG(g_zaxis, 0xA36D02E2, 0xC9F3, 0x11CF, B_DI);
DG(g_rxaxis, 0xA36D02F4, 0xC9F3, 0x11CF, B_DI);
DG(g_ryaxis, 0xA36D02F5, 0xC9F3, 0x11CF, B_DI);
DG(g_rzaxis, 0xA36D02E3, 0xC9F3, 0x11CF, B_DI);
DG(g_slider, 0xA36D02E4, 0xC9F3, 0x11CF, B_DI);
DG(g_button, 0xA36D02F0, 0xC9F3, 0x11CF, B_DI);
DG(g_key, 0x55728220, 0xD33C, 0x11CF, B_DI);
DG(g_pov, 0xA36D02F2, 0xC9F3, 0x11CF, B_DI);
DG(g_unknown, 0xA36D02F3, 0xC9F3, 0x11CF, B_DI);
DG(g_sysmouse, 0x6F1D2B60, 0xD5A0, 0x11CF, B_DI);
DG(g_syskbd, 0x6F1D2B61, 0xD5A0, 0x11CF, B_DI);
DG(g_joystick, 0x6F1D2B70, 0xD5A0, 0x11CF, B_DI);
DG(g_sysmouse_em, 0x6F1D2B80, 0xD5A0, 0x11CF, B_DI);
DG(g_sysmouse_em2, 0x6F1D2B81, 0xD5A0, 0x11CF, B_DI);
DG(g_syskbd_em, 0x6F1D2B82, 0xD5A0, 0x11CF, B_DI);
DG(g_syskbd_em2, 0x6F1D2B83, 0xD5A0, 0x11CF, B_DI);
DG(g_constant, 0x13541C20, 0x8E33, 0x11D0, B_FF);
DG(g_ramp, 0x13541C21, 0x8E33, 0x11D0, B_FF);
DG(g_square, 0x13541C22, 0x8E33, 0x11D0, B_FF);
DG(g_sine, 0x13541C23, 0x8E33, 0x11D0, B_FF);
DG(g_triangle, 0x13541C24, 0x8E33, 0x11D0, B_FF);
DG(g_sawup, 0x13541C25, 0x8E33, 0x11D0, B_FF);
DG(g_sawdown, 0x13541C26, 0x8E33, 0x11D0, B_FF);
DG(g_spring, 0x13541C27, 0x8E33, 0x11D0, B_FF);
DG(g_damper, 0x13541C28, 0x8E33, 0x11D0, B_FF);
DG(g_inertia, 0x13541C29, 0x8E33, 0x11D0, B_FF);
DG(g_friction, 0x13541C2A, 0x8E33, 0x11D0, B_FF);
DG(g_custom, 0x13541C2B, 0x8E33, 0x11D0, B_FF);
DG(g_hid_iface, 0x4D1E55B2, 0xF16F, 0x11CF, 0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30);
DG(g_class_kbd, 0x4D36E96B, 0xE325, 0x11CE, B_DC);
DG(g_class_mouse, 0x4D36E96F, 0xE325, 0x11CE, B_DC);
DG(g_class_hid, 0x745A17A0, 0x74D3, 0x11D0, 0xB6, 0xFE, 0x00, 0xA0, 0xC9, 0x0F, 0x57, 0xDA);
DG(g_iface_kbd, 0x884B96C3, 0x56EF, 0x11D1, B_DIF);
DG(g_iface_mouse, 0x378DE44C, 0x56EF, 0x11D1, B_DIF);
// Not a DirectInput GUID: the "random" one every table tries.
DG(g_random, 0x6D770000, 0x1234, 0x4D77, 0x80, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07);
static const GUID g_zero = {0, 0, 0, {0}};

static const struct {
    const GUID *g;
    const char *n;
} gnames_[] = {
    {&g_clsid_di, "CLSID_DirectInput"},
    {&g_clsid_didev, "CLSID_DirectInputDevice"},
    {&g_clsid_di8, "CLSID_DirectInput8"},
    {&g_clsid_didev8, "CLSID_DirectInputDevice8"},
    {&g_iid_dia, "IID_IDirectInputA"},
    {&g_iid_diw, "IID_IDirectInputW"},
    {&g_iid_di2a, "IID_IDirectInput2A"},
    {&g_iid_di2w, "IID_IDirectInput2W"},
    {&g_iid_di7a, "IID_IDirectInput7A"},
    {&g_iid_di7w, "IID_IDirectInput7W"},
    {&g_iid_di8a, "IID_IDirectInput8A"},
    {&g_iid_di8w, "IID_IDirectInput8W"},
    {&g_iid_deva, "IID_IDirectInputDeviceA"},
    {&g_iid_devw, "IID_IDirectInputDeviceW"},
    {&g_iid_dev2a, "IID_IDirectInputDevice2A"},
    {&g_iid_dev2w, "IID_IDirectInputDevice2W"},
    {&g_iid_dev7a, "IID_IDirectInputDevice7A"},
    {&g_iid_dev7w, "IID_IDirectInputDevice7W"},
    {&g_iid_dev8a, "IID_IDirectInputDevice8A"},
    {&g_iid_dev8w, "IID_IDirectInputDevice8W"},
    {&g_iid_effect, "IID_IDirectInputEffect"},
    {&g_iid_unknown, "IID_IUnknown"},
    {&g_iid_cf, "IID_IClassFactory"},
    {&g_xaxis, "GUID_XAxis"},
    {&g_yaxis, "GUID_YAxis"},
    {&g_zaxis, "GUID_ZAxis"},
    {&g_rxaxis, "GUID_RxAxis"},
    {&g_ryaxis, "GUID_RyAxis"},
    {&g_rzaxis, "GUID_RzAxis"},
    {&g_slider, "GUID_Slider"},
    {&g_button, "GUID_Button"},
    {&g_key, "GUID_Key"},
    {&g_pov, "GUID_POV"},
    {&g_unknown, "GUID_Unknown"},
    {&g_sysmouse, "GUID_SysMouse"},
    {&g_syskbd, "GUID_SysKeyboard"},
    {&g_joystick, "GUID_Joystick"},
    {&g_sysmouse_em, "GUID_SysMouseEm"},
    {&g_sysmouse_em2, "GUID_SysMouseEm2"},
    {&g_syskbd_em, "GUID_SysKeyboardEm"},
    {&g_syskbd_em2, "GUID_SysKeyboardEm2"},
    {&g_constant, "GUID_ConstantForce"},
    {&g_ramp, "GUID_RampForce"},
    {&g_square, "GUID_Square"},
    {&g_sine, "GUID_Sine"},
    {&g_triangle, "GUID_Triangle"},
    {&g_sawup, "GUID_SawtoothUp"},
    {&g_sawdown, "GUID_SawtoothDown"},
    {&g_spring, "GUID_Spring"},
    {&g_damper, "GUID_Damper"},
    {&g_inertia, "GUID_Inertia"},
    {&g_friction, "GUID_Friction"},
    {&g_custom, "GUID_CustomForce"},
    {&g_hid_iface, "GUID_DEVINTERFACE_HID"},
    {&g_class_kbd, "GUID_DEVCLASS_KEYBOARD"},
    {&g_class_mouse, "GUID_DEVCLASS_MOUSE"},
    {&g_class_hid, "GUID_DEVCLASS_HIDCLASS"},
    {&g_iface_kbd, "GUID_DEVINTERFACE_KEYBOARD"},
    {&g_iface_mouse, "GUID_DEVINTERFACE_MOUSE"},
    {&g_random, "random"},
};

static int geq(const GUID *a, const GUID *b) {
    const unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    for (int i = 0; i < 16; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

/// The known GUID's index, or -1.
static int gknown(const GUID *g) {
    for (unsigned i = 0; i < N(gnames_); i++)
        if (geq(g, gnames_[i].g))
            return (int)i;
    return -1;
}

static const char *gname(const GUID *g) {
    if (!g)
        return "null";
    int k = gknown(g);
    if (k >= 0)
        return gnames_[k].n;
    const unsigned char *b = (const unsigned char *)g;
    int zero = 1, pat = 1;
    for (int i = 0; i < 16; i++) {
        if (b[i])
            zero = 0;
        if (b[i] != 0xcc)
            pat = 0;
    }
    return zero ? "GUID_NULL" : pat ? "untouched" : "other";
}

/// A product GUID's last 8 bytes as text ("PIDVID" for HID devices).
static void put_tail(const GUID *g) {
    char t[8];
    for (int i = 0; i < 8; i++) {
        unsigned char c = g->Data4[i];
        t[i] = c > 0x20 && c < 0x7f ? (char)c : '.';
    }
    out_n(t, 8);
}

// ------------------------------------------------------------ names and lines

static char jb_[16][160];
static unsigned jn_;
/// "<a>-<b>" in a rotating buffer.
static const char *J(const char *a, const char *b) {
    char *d = jb_[jn_++ & 15];
    unsigned k = 0;
    for (unsigned i = 0; a && a[i] && k < 150; i++)
        d[k++] = a[i];
    if (b && *b && k < 150)
        d[k++] = '-';
    for (unsigned i = 0; b && b[i] && k < 158; i++)
        d[k++] = b[i];
    d[k] = 0;
    return d;
}
#define J3(a, b, c) J(J(a, b), c)
#define J4(a, b, c, d) J(J(J(a, b), c), d)
/// J's buffers rotate: a prefix used across more than a few J calls (a
/// loop) is first copied into a local buffer (run r2's props and
/// EnumObjects names were mangled without it).
#define KEEP(b)                                                                                                        \
    char keep_##b[160];                                                                                                \
    {                                                                                                                  \
        unsigned k_ = 0;                                                                                               \
        for (; b && b[k_] && k_ < 159; k_++)                                                                           \
            keep_##b[k_] = b[k_];                                                                                      \
        keep_##b[k_] = 0;                                                                                              \
    }                                                                                                                  \
    b = keep_##b

static const char *outrel(const void *p) {
    return !p ? "null" : p == PAT ? "untouched" : "set";
}
static int live(const void *p) {
    return p && p != PAT;
}
static const char *ident(const void *p, const void *base) {
    return !live(p) ? "-" : p == base ? "same" : "other";
}

static void hrl(const char *n, HRESULT h) {
    head(n, "");
    hex((unsigned)h);
    out("\n");
}
static void hro(const char *n, HRESULT h, const void *p) {
    head(n, "");
    hex((unsigned)h);
    out(" ");
    out(outrel(p));
    out("\n");
}
static void hrn(const char *n, HRESULT h, long long v) {
    head(n, "");
    hex((unsigned)h);
    out(" ");
    dec(v);
    out("\n");
}

/// As hrn, with `call` evaluated before `val` (a count the call fills).
#define HRN(name, call, val)                                                                                           \
    do {                                                                                                               \
        HRESULT h__ = (call);                                                                                          \
        hrn(name, h__, val);                                                                                           \
    } while (0)

/// An HRESULT call under __try: "<name> <hr>" or "<name> exception <code>".
#define GH(n, expr)                                                                                                    \
    do {                                                                                                               \
        __try {                                                                                                        \
            HRESULT h_ = (expr);                                                                                       \
            hrl(n, h_);                                                                                                \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
            head(n, "");                                                                                               \
            out("exception ");                                                                                         \
            hex(GetExceptionCode());                                                                                   \
            out("\n");                                                                                                 \
        }                                                                                                              \
    } while (0)

static unsigned wlen_n(const WCHAR *s, unsigned max) {
    unsigned n = 0;
    while (n < max && s[n])
        n++;
    return n;
}
/// A WCHAR name of at most `max` units, or "untouched" while still 0xcccc.
static void put_wn(const WCHAR *s, unsigned max) {
    if (s[0] == 0xcccc) {
        out("untouched");
        return;
    }
    put_name(s, wlen_n(s, max));
}
/// A CHAR name: ASCII as is, other bytes as \xNN.
static void put_an(const char *s, unsigned max) {
    static const char d[] = "0123456789abcdef";
    if ((unsigned char)s[0] == 0xcc) {
        out("untouched");
        return;
    }
    unsigned n = 0;
    while (n < max && s[n])
        n++;
    if (!n)
        out("(empty)");
    for (unsigned i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c > 0x20 && c < 0x7f && c != '\\')
            out_n((const char *)&c, 1);
        else {
            char t[4] = {'\\', 'x', d[c >> 4], d[c & 15]};
            out_n(t, 4);
        }
    }
}

/// A device path: its part before the first '#', the number of
/// '#'-separated parts, "IG_" or not, and a trailing interface GUID.
static void put_path(const WCHAR *p, unsigned max) {
    if (p[0] == 0xcccc) {
        out("path=untouched");
        return;
    }
    unsigned n = wlen_n(p, max), i = 0, parts = n ? 1 : 0, last = 0;
    while (i < n && p[i] != '#')
        i++;
    out("prefix=");
    put_name(p, i);
    int ig = 0;
    for (unsigned k = 0; k < n; k++) {
        if (p[k] == '#') {
            parts++;
            last = k + 1;
        }
        if (k + 2 < n && (p[k] == 'I' || p[k] == 'i') && (p[k + 1] == 'G' || p[k + 1] == 'g') && p[k + 2] == '_')
            ig = 1;
    }
    out(" parts=");
    dec(parts);
    out(ig ? " ig=yes" : " ig=no");
    out(" iface=");
    if (last && last < n && p[last] == '{')
        put_name(p + last, n - last);
    else
        out("-");
}

// ------------------------------------------------------------ COM helpers

static ULONG urel(void *p) {
    IUnknown *u = (IUnknown *)p;
    return u->lpVtbl->Release(u);
}
static ULONG addref(void *p) {
    IUnknown *u = (IUnknown *)p;
    return u->lpVtbl->AddRef(u);
}
static HRESULT qi(void *p, const GUID *iid, void *outp) {
    IUnknown *u = (IUnknown *)p;
    return u->lpVtbl->QueryInterface(u, iid, (void **)outp);
}

/// An outer unknown for the aggregation cases: it counts its calls and
/// answers no interface.
static volatile LONG outer_calls_;
static HRESULT STDMETHODCALLTYPE outer_qi(IUnknown *t, REFIID r, void **p) {
    (void)t;
    (void)r;
    outer_calls_++;
    if (p)
        *p = 0;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE outer_addref(IUnknown *t) {
    (void)t;
    outer_calls_++;
    return 2;
}
static ULONG STDMETHODCALLTYPE outer_release(IUnknown *t) {
    (void)t;
    outer_calls_++;
    return 1;
}
static IUnknownVtbl outer_vtbl_ = {outer_qi, outer_addref, outer_release};
static IUnknown outer_ = {&outer_vtbl_};

/// Release under __try (an aggregated object may call back into outer_).
static void rel_guarded(void *p) {
    if (!live(p))
        return;
    __try {
        urel(p);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("release-exception", "", GetExceptionCode());
    }
}

// ------------------------------------------------------------ the DLLs

typedef HRESULT(WINAPI *create_ex_fn)(HINSTANCE, DWORD, REFIID, LPVOID *, LPUNKNOWN);
typedef HRESULT(WINAPI *create_fn)(HINSTANCE, DWORD, void *, LPUNKNOWN);
typedef HRESULT(WINAPI *getco_fn)(REFCLSID, REFIID, LPVOID *);
typedef HRESULT(WINAPI *unload_fn)(void);
typedef const DIDATAFORMAT *(WINAPI *getdf_fn)(void);

static create_ex_fn di8create_, dicreateex_;
static create_fn dicreatea_, dicreatew_;
static getco_fn di8gco_, digco_;
static unload_fn di8unload_, diunload_;
static getdf_fn getdf_;

/// An export, or null after one "observe missing <dll>:<name>" line.
static FARPROC opt(HMODULE m, const char *dll, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (!p) {
        out("observe missing ");
        out(dll);
        out(":");
        out(n);
        out("\n");
    }
    return p;
}

static HRESULT di8c(HINSTANCE h, DWORD v, const GUID *r, void *o, IUnknown *u) {
    return di8create_ ? di8create_(h, v, r, (LPVOID *)o, u) : MISSING_HR;
}
static HRESULT di8gco(const GUID *c, const GUID *i, void *o) {
    return di8gco_ ? di8gco_(c, i, (LPVOID *)o) : MISSING_HR;
}
static HRESULT di8unload(void) {
    return di8unload_ ? di8unload_() : MISSING_HR;
}
static HRESULT dicex(HINSTANCE h, DWORD v, const GUID *r, void *o, IUnknown *u) {
    return dicreateex_ ? dicreateex_(h, v, r, (LPVOID *)o, u) : MISSING_HR;
}
static HRESULT dica(HINSTANCE h, DWORD v, void *o, IUnknown *u) {
    return dicreatea_ ? dicreatea_(h, v, o, u) : MISSING_HR;
}
static HRESULT dicw(HINSTANCE h, DWORD v, void *o, IUnknown *u) {
    return dicreatew_ ? dicreatew_(h, v, o, u) : MISSING_HR;
}
static HRESULT digco(const GUID *c, const GUID *i, void *o) {
    return digco_ ? digco_(c, i, (LPVOID *)o) : MISSING_HR;
}
static HRESULT diunload(void) {
    return diunload_ ? diunload_() : MISSING_HR;
}

static HINSTANCE bogus_inst(void) {
    return (HINSTANCE)(ULONG_PTR)0x12340000;
}

/// A fresh IDirectInput8W (version 0x0800, this module), or 0 after a
/// "<fam>-skipped" line.
static DI8 *mk8w(const char *fam) {
    DI8 *p = PAT;
    HRESULT h = di8c(inst_, 0x0800, &g_iid_di8w, &p, 0);
    if (SUCCEEDED(h) && live(p))
        return p;
    head(fam, "skipped");
    out("no-dinput8 ");
    hex((unsigned)h);
    out("\n");
    return 0;
}
static DEV *mkdev(DI8 *di, const GUID *g) {
    DEV *d = PAT;
    HRESULT h = M(di, CreateDevice, g, &d, 0);
    return SUCCEEDED(h) && live(d) ? d : 0;
}

// ------------------------------------------------------------ data formats
// Built from Microsoft's documentation of c_dfDIKeyboard, c_dfDIMouse,
// c_dfDIMouse2, c_dfDIJoystick and c_dfDIJoystick2.

#define ANYI DIDFT_ANYINSTANCE
#define OPT DIDFT_OPTIONAL

static DIOBJECTDATAFORMAT kbd_objs_[256], mouse_objs_[7], mouse2_objs_[11], joy_objs_[44], joy2_objs_[164];
static DIDATAFORMAT df_kbd_, df_mouse_, df_mouse2_, df_joy_, df_joy2_;

static void set_obj(DIOBJECTDATAFORMAT *o, const GUID *g, DWORD ofs, DWORD type, DWORD flags) {
    o->pguid = g;
    o->dwOfs = ofs;
    o->dwType = type;
    o->dwFlags = flags;
}
static void set_df(DIDATAFORMAT *f, DWORD flags, DWORD size, DWORD n, DIOBJECTDATAFORMAT *o) {
    f->dwSize = sizeof(DIDATAFORMAT);
    f->dwObjSize = sizeof(DIOBJECTDATAFORMAT);
    f->dwFlags = flags;
    f->dwDataSize = size;
    f->dwNumObjs = n;
    f->rgodf = o;
}

/// Eight axes (X, Y, Z, Rx, Ry, Rz, two sliders) at `ofs` with `aspect`.
static unsigned joy_axes(DIOBJECTDATAFORMAT *o, DWORD ofs, DWORD aspect) {
    static const GUID *const g[8] = {&g_xaxis, &g_yaxis, &g_zaxis, &g_rxaxis, &g_ryaxis, &g_rzaxis, &g_slider, &g_slider};
    for (unsigned i = 0; i < 8; i++)
        set_obj(&o[i], g[i], ofs + 4 * i, OPT | DIDFT_AXIS | ANYI, aspect);
    return 8;
}

static void build_formats(void) {
    for (unsigned i = 0; i < 256; i++)
        set_obj(&kbd_objs_[i], &g_key, i, OPT | DIDFT_BUTTON | DIDFT_MAKEINSTANCE(i), 0);
    set_df(&df_kbd_, DIDF_RELAXIS, 256, 256, kbd_objs_);

    set_obj(&mouse_objs_[0], &g_xaxis, 0, DIDFT_AXIS | ANYI, 0);
    set_obj(&mouse_objs_[1], &g_yaxis, 4, DIDFT_AXIS | ANYI, 0);
    set_obj(&mouse_objs_[2], &g_zaxis, 8, OPT | DIDFT_AXIS | ANYI, 0);
    for (unsigned i = 0; i < 4; i++)
        set_obj(&mouse_objs_[3 + i], 0, 12 + i, (i < 2 ? 0 : OPT) | DIDFT_BUTTON | ANYI, 0);
    set_df(&df_mouse_, DIDF_RELAXIS, sizeof(DIMOUSESTATE), 7, mouse_objs_);

    for (unsigned i = 0; i < 3; i++)
        mouse2_objs_[i] = mouse_objs_[i];
    for (unsigned i = 0; i < 8; i++)
        set_obj(&mouse2_objs_[3 + i], 0, 12 + i, (i < 2 ? 0 : OPT) | DIDFT_BUTTON | ANYI, 0);
    set_df(&df_mouse2_, DIDF_RELAXIS, sizeof(DIMOUSESTATE2), 11, mouse2_objs_);

    unsigned n = joy_axes(joy_objs_, 0, DIDOI_ASPECTPOSITION);
    for (unsigned i = 0; i < 4; i++)
        set_obj(&joy_objs_[n++], &g_pov, 32 + 4 * i, OPT | DIDFT_POV | ANYI, 0);
    for (unsigned i = 0; i < 32; i++)
        set_obj(&joy_objs_[n++], 0, 48 + i, OPT | DIDFT_BUTTON | ANYI, 0);
    set_df(&df_joy_, DIDF_ABSAXIS, sizeof(DIJOYSTATE), n, joy_objs_);

    n = joy_axes(joy2_objs_, 0, DIDOI_ASPECTPOSITION);
    for (unsigned i = 0; i < 4; i++)
        set_obj(&joy2_objs_[n++], &g_pov, 32 + 4 * i, OPT | DIDFT_POV | ANYI, 0);
    for (unsigned i = 0; i < 128; i++)
        set_obj(&joy2_objs_[n++], 0, 48 + i, OPT | DIDFT_BUTTON | ANYI, 0);
    n += joy_axes(joy2_objs_ + n, 176, DIDOI_ASPECTVELOCITY);
    n += joy_axes(joy2_objs_ + n, 208, DIDOI_ASPECTACCEL);
    n += joy_axes(joy2_objs_ + n, 240, DIDOI_ASPECTFORCE);
    set_df(&df_joy2_, DIDF_ABSAXIS, sizeof(DIJOYSTATE2), n, joy2_objs_);
}

// ------------------------------------------------------------ windows and input

enum { C_KEYDOWN, C_KEYUP, C_CHAR, C_MOVE, C_LDOWN, C_LUP, C_RDOWN, C_WHEEL, C_N };
static volatile LONG cnt_[2][C_N];
static HWND A_, B_;

static void cnt_reset(void) {
    for (int w = 0; w < 2; w++)
        for (int c = 0; c < C_N; c++)
            cnt_[w][c] = 0;
}

/// Counts what reaches A and B; never passes on what could open a menu
/// or close a window.
static LRESULT CALLBACK wproc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    int w = h && h == A_ ? 0 : h && h == B_ ? 1 : -1;
    if (w >= 0) {
        int c = -1;
        switch (m) {
        case WM_KEYDOWN: c = C_KEYDOWN; break;
        case WM_KEYUP: c = C_KEYUP; break;
        case WM_CHAR: c = C_CHAR; break;
        case WM_MOUSEMOVE: c = C_MOVE; break;
        case WM_LBUTTONDOWN: c = C_LDOWN; break;
        case WM_LBUTTONUP: c = C_LUP; break;
        case WM_RBUTTONDOWN: c = C_RDOWN; break;
        case WM_MOUSEWHEEL: c = C_WHEEL; break;
        }
        if (c >= 0)
            cnt_[w][c]++;
    }
    switch (m) {
    case WM_SYSKEYDOWN:
    case WM_SYSKEYUP:
    case WM_SYSCHAR:
    case WM_SYSCOMMAND:
    case WM_CONTEXTMENU:
    case WM_CLOSE:
        return 0;
    case WM_PAINT:
        ValidateRect(h, 0);
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void register_class(void) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = wproc;
    wc.hInstance = inst_;
    wc.hCursor = LoadCursorW(0, (LPCWSTR)IDC_ARROW);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.lpszClassName = L"M9DiW";
    RegisterClassExW(&wc);
}

static HWND make_top(const WCHAR *title, int x, int y, int w, int h) {
    return CreateWindowExW(0, L"M9DiW", title, WS_OVERLAPPEDWINDOW, x, y, w, h, 0, 0, inst_, 0);
}

static void pump_w(DWORD ms) {
    DWORD end = GetTickCount() + ms;
    MSG m;
    for (;;) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        DWORD now = GetTickCount();
        if ((int)(end - now) <= 0)
            break;
        MsgWaitForMultipleObjects(0, 0, FALSE, end - now, QS_ALLINPUT);
    }
}

/// Wait for `h` at most `ms`, dispatching messages meanwhile: 0 when
/// signalled, else WAIT_TIMEOUT (or the wait's own answer).
static DWORD wait_pump(HANDLE h, DWORD ms) {
    DWORD end = GetTickCount() + ms;
    MSG m;
    for (;;) {
        DWORD now = GetTickCount();
        DWORD left = (int)(end - now) > 0 ? end - now : 0;
        DWORD w = MsgWaitForMultipleObjects(1, &h, FALSE, left, QS_ALLINPUT);
        if (w == WAIT_OBJECT_0)
            return 0;
        if (w != WAIT_OBJECT_0 + 1)
            return w;
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if (!left)
            return WAIT_TIMEOUT;
    }
}

static int ours(HWND h) {
    DWORD pid = 0;
    if (!h)
        return 0;
    GetWindowThreadProcessId(h, &pid);
    return pid == GetCurrentProcessId();
}
static const char *wtag(HWND h) {
    return !h ? "0" : h == A_ ? "A" : h == B_ ? "B" : ours(h) ? "ours" : "x";
}

static POINT cursor(void) {
    POINT p = {0, 0};
    GetCursorPos(&p);
    return p;
}
static POINT origin(HWND h) {
    POINT p = {0, 0};
    ClientToScreen(h, &p);
    return p;
}
/// Put the cursor at client point (x, y) of A.
static void cursor_to(int x, int y) {
    POINT o = origin(A_);
    SetCursorPos(o.x + x, o.y + y);
    pump_w(100);
}

/// Make `w` the foreground window (the probe owns the foreground).
static void fg(HWND w) {
    SetForegroundWindow(w);
    SetFocus(w);
    pump_w(250);
}

// SendInput, guarded (Task 28's rules, D428, D459 item 6).

static int si_ok_;
static int si_refused_;

static int refuse(const char *why) {
    if (!si_refused_++)
        obs_s("sendinput-refused", "", why);
    return 0;
}
static const char *owner_of(HWND h) {
    return !h ? "none" : ours(h) ? "ours" : "other";
}
/// May an event acting at screen point `p` be injected? The foreground
/// window and the top-level window at `p` must be the process's own.
static int safe_at(POINT p) {
    if (!ours(GetForegroundWindow()))
        return refuse("not-foreground");
    HWND w = WindowFromPoint(p);
    if (w && ours(GetAncestor(w, GA_ROOT)))
        return 1;
    HWND d = GetDesktopWindow();
    POINT q = p;
    ScreenToClient(d, &q);
    HWND top = ChildWindowFromPointEx(d, q, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
    if (top && top != d && ours(top))
        return 1;
    if (!si_refused_) {
        head("sendinput-refused-detail", "");
        out("wfp-");
        out(owner_of(w ? GetAncestor(w, GA_ROOT) : 0));
        out(" top-");
        out(top == d ? "desktop" : owner_of(top));
        out("\n");
    }
    return refuse("outside");
}

// The only keys the probe presses.
enum { KA, KB, KC, KRC, KLS };
static const WORD kvk_[5] = {'A', 'B', 'C', VK_RCONTROL, VK_LSHIFT};
static const WORD ksc_[5] = {0x1E, 0x30, 0x2E, 0x1D, 0x2A};
static const int kext_[5] = {0, 0, 0, 1, 0};
static int kheld_[5]; // the mode + 1 while pressed

/// One key event: mode 0 virtual key and scan code, 1 scan code only
/// (KEYEVENTF_SCANCODE), 2 virtual key only. A press needs the probe's
/// window in the foreground; a release of a held key always goes.
static int key(int k, int up, int mode) {
    if (!up && !ours(GetForegroundWindow()))
        return refuse("not-foreground");
    if (up && !kheld_[k])
        return 0;
    INPUT in;
    zero(&in, sizeof in);
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = mode == 1 ? 0 : kvk_[k];
    in.ki.wScan = mode == 2 ? 0 : ksc_[k];
    in.ki.dwFlags = (mode == 1 ? KEYEVENTF_SCANCODE : 0) | (kext_[k] ? KEYEVENTF_EXTENDEDKEY : 0) |
                    (up ? KEYEVENTF_KEYUP : 0);
    UINT r = SendInput(1, &in, sizeof in);
    if (r)
        kheld_[k] = up ? 0 : mode + 1;
    return (int)r;
}
static void tap(int k, int mode) {
    key(k, 0, mode);
    pump_w(30);
    key(k, 1, mode);
}

static int mheld_; // bit 0 left, bit 1 right

/// One mouse event, guarded at the point it acts at; a release alone
/// always goes.
static UINT send_mouse(DWORD flags, DWORD data, LONG dx, LONG dy) {
    POINT p = cursor();
    if (flags & MOUSEEVENTF_MOVE) {
        p.x += dx;
        p.y += dy;
    }
    const DWORD ups = MOUSEEVENTF_LEFTUP | MOUSEEVENTF_RIGHTUP;
    int only_up = (flags & ups) && !(flags & ~ups);
    if (!only_up && !safe_at(p))
        return 0;
    INPUT in;
    zero(&in, sizeof in);
    in.type = INPUT_MOUSE;
    in.mi.dx = dx;
    in.mi.dy = dy;
    in.mi.mouseData = data;
    in.mi.dwFlags = flags;
    UINT r = SendInput(1, &in, sizeof in);
    if (r) {
        if (flags & MOUSEEVENTF_LEFTDOWN)
            mheld_ |= 1;
        if (flags & MOUSEEVENTF_RIGHTDOWN)
            mheld_ |= 2;
        if (flags & MOUSEEVENTF_LEFTUP)
            mheld_ &= ~1;
        if (flags & MOUSEEVENTF_RIGHTUP)
            mheld_ &= ~2;
    }
    return r;
}
/// An absolute move to screen point `p` over the virtual desktop.
static UINT send_abs(POINT p) {
    if (!safe_at(p))
        return 0;
    int vx = GetSystemMetrics(SM_XVIRTUALSCREEN), vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
    int vw = GetSystemMetrics(SM_CXVIRTUALSCREEN), vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    if (vw <= 0 || vh <= 0)
        return 0;
    INPUT in;
    zero(&in, sizeof in);
    in.type = INPUT_MOUSE;
    in.mi.dx = (LONG)(((long long)(p.x - vx) * 65536 + vw / 2) / vw);
    in.mi.dy = (LONG)(((long long)(p.y - vy) * 65536 + vh / 2) / vh);
    in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    return SendInput(1, &in, sizeof in);
}

/// Every key and button the probe pressed goes up.
static void release_all(void) {
    for (int k = 0; k < 5; k++)
        if (kheld_[k])
            key(k, 1, kheld_[k] - 1);
    if (mheld_ & 1)
        send_mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    if (mheld_ & 2)
        send_mouse(MOUSEEVENTF_RIGHTUP, 0, 0, 0);
}
/// The probe's keys and buttons still down (GetAsyncKeyState), as bits.
static int keys_down(void) {
    static const int vk[7] = {'A', 'B', 'C', VK_RCONTROL, VK_LSHIFT, VK_LBUTTON, VK_RBUTTON};
    int m = 0;
    for (int i = 0; i < 7; i++)
        if (GetAsyncKeyState(vk[i]) < 0)
            m |= 1 << i;
    return m;
}

/// A and B (both the probe's, on this thread), A foreground.
static void make_windows(void) {
    A_ = make_top(L"m9 dinput probe A", 60, 60, 360, 280);
    B_ = make_top(L"m9 dinput probe B", 460, 60, 360, 280);
    ShowWindow(B_, SW_SHOW);
    ShowWindow(A_, SW_SHOW);
    UpdateWindow(A_);
    UpdateWindow(B_);
    fg(A_);
    pump_w(100);
    cnt_reset();
    si_refused_ = 0;
}
static void end_windows(void) {
    release_all();
    pump_w(100);
    obs("keys-down-at-end", "", keys_down());
    DestroyWindow(A_);
    DestroyWindow(B_);
    A_ = B_ = 0;
    pump_w(50);
}

/// A family that injects input: absent where user32 has no SendInput,
/// skipped until si-check saw input arrive.
static int fam_si(const char *name, void (*f)(void), int needs_check) {
    if (!has_export(user32_, "SendInput")) {
        obs_s("family-absent", name, "sendinput");
        return 1;
    }
    if (needs_check && !si_ok_) {
        obs_s("family-skipped", name, "si-check");
        return 1;
    }
    return fam(name, f);
}

// ------------------------------------------------------------ device helpers

static HRESULT setdw(DEV *d, int prop, DWORD how, DWORD obj, DWORD v) {
    DIPROPDWORD p;
    p.diph.dwSize = sizeof p;
    p.diph.dwHeaderSize = sizeof p.diph;
    p.diph.dwObj = obj;
    p.diph.dwHow = how;
    p.dwData = v;
    return M(d, SetProperty, PROP(prop), &p.diph);
}
static HRESULT getdw(DEV *d, int prop, DWORD how, DWORD obj, DWORD *v) {
    DIPROPDWORD p;
    p.diph.dwSize = sizeof p;
    p.diph.dwHeaderSize = sizeof p.diph;
    p.diph.dwObj = obj;
    p.diph.dwHow = how;
    p.dwData = 0xcccccccc;
    HRESULT h = M(d, GetProperty, PROP(prop), &p.diph);
    *v = p.dwData;
    return h;
}

/// GetDeviceData with a null buffer and INFINITE: "<name> <hr> <count>".
static void flush_line(const char *name, DEV *d, DWORD flags) {
    DWORD n = INFINITE;
    HRESULT h = M(d, GetDeviceData, sizeof(DIDEVICEOBJECTDATA), 0, &n, flags);
    HRN(name, h, n);
}
static void flush_quiet(DEV *d) {
    DWORD n = INFINITE;
    M(d, GetDeviceData, sizeof(DIDEVICEOBJECTDATA), 0, &n, 0);
}

/// A keyboard or mouse with a standard format, a cooperative level on
/// `w` and a buffer size: "<name>-setup <format> <coop> <buffer>".
static DEV *setup_dev(const char *name, DI8 *di, int mouse, HWND w, DWORD coop, DWORD buf) {
    DEV *d = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
    if (!d) {
        obs_s(name, "setup", "no-device");
        return 0;
    }
    HRESULT a = M(d, SetDataFormat, mouse ? &df_mouse_ : &df_kbd_);
    HRESULT b = M(d, SetCooperativeLevel, w, coop);
    HRESULT c = buf ? setdw(d, 1, DIPH_DEVICE, 0, buf) : 0;
    head(name, "setup");
    hex((unsigned)a);
    out(" ");
    hex((unsigned)b);
    out(" ");
    hex((unsigned)c);
    out("\n");
    return d;
}

// Events.

static DWORD seq_prev_;
static int seq_have_;
static const char *seq_rel(DWORD s) {
    const char *r;
    if (!seq_have_)
        r = "first";
    else if (s == seq_prev_ + 1)
        r = "+1";
    else if (s == seq_prev_)
        r = "same";
    else if (s - seq_prev_ < 1000) {
        static char g[4][16];
        static unsigned gk;
        char *t = g[gk++ & 3];
        const char *v = num(s - seq_prev_);
        unsigned k = 0;
        t[k++] = '+';
        while (*v && k < 15)
            t[k++] = *v++;
        t[k] = 0;
        r = t;
    }
    else
        r = "other";
    seq_prev_ = s;
    seq_have_ = 1;
    return r;
}
static const char *mofs(DWORD o) {
    static const char *const b[8] = {"B0", "B1", "B2", "B3", "B4", "B5", "B6", "B7"};
    if (o == 0)
        return "X";
    if (o == 4)
        return "Y";
    if (o == 8)
        return "Z";
    if (o >= 12 && o < 20)
        return b[o - 12];
    return numx(o);
}

static unsigned char evbuf_[64 * 32] __attribute__((aligned(16)));

/// One line per record of `cb` bytes: offset (DIK code or mouse object;
/// `mouse` 2: the offset in hex and the data signed, for moved formats),
/// data, sequence relation, time stamp in [t0, t1] ("-" when both are 0),
/// application data.
static void ev_lines(const char *name, DWORD cb, DWORD n, int mouse, DWORD t0, DWORD t1) {
    for (DWORD i = 0; i < n && i < 64; i++) {
        const unsigned char *r = evbuf_ + i * cb;
        const DWORD *e = (const DWORD *)r;
        head(name, num(i));
        out("ofs=");
        out(mouse == 1 ? mofs(e[0]) : numx(e[0]));
        out(" data=");
        out(mouse == 2 || (mouse == 1 && e[0] < 12) ? num((LONG)e[1]) : numx(e[1]));
        out(" seq=");
        out(seq_rel(e[3]));
        out(!t0 && !t1 ? " ts=-" : e[2] - t0 <= t1 - t0 ? " ts=in" : " ts=out");
        if (cb >= 24) {
            out(" app=");
            hex(*(const unsigned long long *)(r + 16));
        } else if (cb >= 20) {
            out(" app32=");
            hex(e[4]);
        }
        out("\n");
    }
}

/// GetDeviceData into evbuf_: "<name> <hr> <count>", then the records.
static DWORD read_ev(const char *name, DEV *d, DWORD cb, DWORD flags, DWORD cap, int mouse, DWORD t0, DWORD t1) {
    fill(evbuf_, sizeof evbuf_, 0xcc);
    DWORD n = cap;
    HRESULT h = M(d, GetDeviceData, cb, (LPDIDEVICEOBJECTDATA)evbuf_, &n, flags);
    HRN(name, h, n);
    if (SUCCEEDED(h))
        ev_lines(name, cb, n, mouse, t0, t1);
    return SUCCEEDED(h) ? n : 0;
}
#define READ_KB(name, d, t0, t1) read_ev(name, d, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, t0, t1)
#define READ_MS(name, d, t0, t1) read_ev(name, d, sizeof(DIDEVICEOBJECTDATA), 0, 32, 1, t0, t1)

static BYTE ks_[256 + 16];
/// GetDeviceState of a standard keyboard: "<name> <hr> <byte at idx>".
static void kstate(const char *name, DEV *d, int idx) {
    fill(ks_, sizeof ks_, 0xcc);
    HRESULT h = M(d, GetDeviceState, 256, ks_);
    head(name, "");
    hex((unsigned)h);
    out(" ");
    hex(ks_[idx]);
    out("\n");
}
static DIMOUSESTATE ms_;
/// GetDeviceState of a standard mouse: "<name> <hr> <x> <y> <z> <b0..b3>".
static HRESULT mstate(const char *name, DEV *d) {
    fill(&ms_, sizeof ms_, 0xcc);
    HRESULT h = M(d, GetDeviceState, sizeof ms_, &ms_);
    head(name, "");
    hex((unsigned)h);
    out(" ");
    dec(ms_.lX);
    out(" ");
    dec(ms_.lY);
    out(" ");
    dec(ms_.lZ);
    for (int i = 0; i < 4; i++) {
        out(" ");
        hex(ms_.rgbButtons[i]);
    }
    out("\n");
    return h;
}

// Structure dumps.

static void put_dev_w(const DIDEVICEINSTANCEW *d) {
    out("size=");
    dec(d->dwSize);
    out(" inst=");
    out(gname(&d->guidInstance));
    out(" prod=");
    out(gname(&d->guidProduct));
    if (gknown(&d->guidProduct) < 0) {
        out(" prodtail=");
        put_tail(&d->guidProduct);
    }
    out(" type=");
    hex(d->dwDevType);
    out(" iname=");
    put_wn(d->tszInstanceName, MAX_PATH);
    out(" pname=");
    put_wn(d->tszProductName, MAX_PATH);
    if (d->dwSize >= sizeof(DIDEVICEINSTANCEW)) {
        out(" ff=");
        out(gname(&d->guidFFDriver));
        out(" usage=");
        hex(d->wUsagePage);
        out(",");
        hex(d->wUsage);
    }
}
static void put_dev_a(const DIDEVICEINSTANCEA *d) {
    out("size=");
    dec(d->dwSize);
    out(" inst=");
    out(gname(&d->guidInstance));
    out(" prod=");
    out(gname(&d->guidProduct));
    if (gknown(&d->guidProduct) < 0) {
        out(" prodtail=");
        put_tail(&d->guidProduct);
    }
    out(" type=");
    hex(d->dwDevType);
    out(" iname=");
    put_an(d->tszInstanceName, MAX_PATH);
    out(" pname=");
    put_an(d->tszProductName, MAX_PATH);
    if (d->dwSize >= sizeof(DIDEVICEINSTANCEA)) {
        out(" ff=");
        out(gname(&d->guidFFDriver));
        out(" usage=");
        hex(d->wUsagePage);
        out(",");
        hex(d->wUsage);
    }
}
static void put_obj_w(const DIDEVICEOBJECTINSTANCEW *o, DWORD size) {
    out(gname(&o->guidType));
    out(" ofs=");
    dec(o->dwOfs);
    out(" type=");
    hex(o->dwType);
    out(" flags=");
    hex(o->dwFlags);
    out(" name=");
    put_wn(o->tszName, MAX_PATH);
    if (size >= sizeof(DIDEVICEOBJECTINSTANCEW)) {
        out(" ffmax=");
        dec(o->dwFFMaxForce);
        out(" ffres=");
        dec(o->dwFFForceResolution);
        out(" coll=");
        dec(o->wCollectionNumber);
        out(" desig=");
        dec(o->wDesignatorIndex);
        out(" usage=");
        hex(o->wUsagePage);
        out(",");
        hex(o->wUsage);
        out(" dim=");
        hex(o->dwDimension);
        out(" exp=");
        dec(o->wExponent);
        out(" report=");
        dec(o->wReportId);
    }
    out(" size=");
    dec(o->dwSize);
}

/// Bytes of `p` from `from` to `to` that are no longer 0xcc.
static unsigned written(const unsigned char *p, unsigned from, unsigned to) {
    unsigned n = 0;
    for (unsigned i = from; i < to; i++)
        if (p[i] != 0xcc)
            n++;
    return n;
}

// Enumeration callbacks.

struct enum_ctx {
    const char *line; // detail lines, or 0
    int stop;         // DIENUM_STOP after the first
    int n;
};
static BOOL CALLBACK enum_w(LPCDIDEVICEINSTANCEW d, LPVOID r) {
    struct enum_ctx *c = (struct enum_ctx *)r;
    if (c->line) {
        head(c->line, num(c->n));
        put_dev_w(d);
        out("\n");
    }
    c->n++;
    return c->stop ? DIENUM_STOP : DIENUM_CONTINUE;
}
static BOOL CALLBACK enum_a(LPCDIDEVICEINSTANCEA d, LPVOID r) {
    struct enum_ctx *c = (struct enum_ctx *)r;
    if (c->line) {
        head(c->line, num(c->n));
        put_dev_a(d);
        out("\n");
    }
    c->n++;
    return c->stop ? DIENUM_STOP : DIENUM_CONTINUE;
}

static DWORD kbd_a_id_ = 0xFFFFFFFF, mouse_x_id_ = 0xFFFFFFFF;
struct eo_ctx {
    const char *line;
    int n;
};
static BOOL CALLBACK eo_w(LPCDIDEVICEOBJECTINSTANCEW o, LPVOID r) {
    struct eo_ctx *c = (struct eo_ctx *)r;
    if (c->line) {
        head(c->line, num(c->n));
        put_obj_w(o, o->dwSize);
        out("\n");
    }
    if (geq(&o->guidType, &g_key) && DIDFT_GETINSTANCE(o->dwType) == DIK_A)
        kbd_a_id_ = o->dwType;
    if (geq(&o->guidType, &g_xaxis) && mouse_x_id_ == 0xFFFFFFFF)
        mouse_x_id_ = o->dwType;
    c->n++;
    return DIENUM_CONTINUE;
}
static BOOL CALLBACK eo_a(LPCDIDEVICEOBJECTINSTANCEA o, LPVOID r) {
    struct eo_ctx *c = (struct eo_ctx *)r;
    if (c->line && c->n == 0) {
        head(c->line, "first");
        out(gname(&o->guidType));
        out(" name=");
        put_an(o->tszName, MAX_PATH);
        out(" size=");
        dec(o->dwSize);
        out("\n");
    }
    c->n++;
    return DIENUM_CONTINUE;
}
static BOOL CALLBACK eff_w(LPCDIEFFECTINFOW e, LPVOID r) {
    (void)e;
    (*(int *)r)++;
    return DIENUM_CONTINUE;
}
static BOOL CALLBACK created_eff(LPDIRECTINPUTEFFECT e, LPVOID r) {
    (void)e;
    (*(int *)r)++;
    return DIENUM_CONTINUE;
}

/// EnumDevices on `di`: "<name> <hr> <count>".
static int enum_count(const char *name, DI8 *di, DWORD type, DWORD flags) {
    struct enum_ctx c = {0, 0, 0};
    HRESULT h = M(di, EnumDevices, type, enum_w, &c, flags);
    HRN(name, h, c.n);
    return c.n;
}

static DWORD dlls_canunload_line(const char *name) {
    hrl(J(name, "dinput8"), di8unload());
    hrl(J(name, "dinput"), diunload());
    return 0;
}

// ------------------------------------------------------------ dlls

/// The export directory of a loaded module (as m9_xinput_probe does):
/// "exports-<dll> <base> <functions> <names> <dll name>", then one line
/// per ordinal with an entry: "export-<dll> <ordinal> <name or -> [same
/// <ordinal>] [fwd <target>]".
static void exports(const char *dll, HMODULE m) {
    const unsigned char *b = (const unsigned char *)m;
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)b;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(b + dos->e_lfanew);
    const IMAGE_DATA_DIRECTORY *dd = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (!dd->VirtualAddress) {
        obs_s("exports", dll, "none");
        return;
    }
    const IMAGE_EXPORT_DIRECTORY *ed = (const IMAGE_EXPORT_DIRECTORY *)(b + dd->VirtualAddress);
    const DWORD *fns = (const DWORD *)(b + ed->AddressOfFunctions);
    const DWORD *names = (const DWORD *)(b + ed->AddressOfNames);
    const WORD *ords = (const WORD *)(b + ed->AddressOfNameOrdinals);
    head("exports", dll);
    dec(ed->Base);
    out(" ");
    dec(ed->NumberOfFunctions);
    out(" ");
    dec(ed->NumberOfNames);
    out(" ");
    out((const char *)(b + ed->Name));
    out("\n");
    for (DWORD i = 0; i < ed->NumberOfFunctions && i < 4096; i++) {
        if (!fns[i])
            continue;
        head("export", dll);
        dec(ed->Base + i);
        out(" ");
        const char *nm = 0;
        for (DWORD j = 0; j < ed->NumberOfNames; j++)
            if (ords[j] == i)
                nm = (const char *)(b + names[j]);
        out(nm ? nm : "-");
        for (DWORD k = 0; k < i; k++)
            if (fns[k] == fns[i]) {
                out(" same ");
                dec(ed->Base + k);
                break;
            }
        if (fns[i] >= dd->VirtualAddress && fns[i] < dd->VirtualAddress + dd->Size) {
            out(" fwd ");
            out((const char *)(b + fns[i]));
        }
        out("\n");
    }
}

/// Is the module's file in System32? (A relation, never the path.)
static void location(const char *tag, HMODULE m) {
    WCHAR path[MAX_PATH], sys[MAX_PATH];
    DWORD n = GetModuleFileNameW(m, path, MAX_PATH);
    UINT s = GetSystemDirectoryW(sys, MAX_PATH);
    int in_sys = n > s && s > 0;
    for (UINT k = 0; in_sys && k < s; k++) {
        WCHAR a = path[k], c = sys[k];
        if (a >= 'a' && a <= 'z')
            a -= 32;
        if (c >= 'a' && c <= 'z')
            c -= 32;
        if (a != c)
            in_sys = 0;
    }
    obs_s("location", tag, in_sys && path[s] == '\\' ? "system32" : "elsewhere");
}

static void df_dump(const char *name, const DIDATAFORMAT *f) {
    head(name, "head");
    dec(f->dwSize);
    out(" ");
    dec(f->dwObjSize);
    out(" ");
    hex(f->dwFlags);
    out(" ");
    dec(f->dwDataSize);
    out(" ");
    dec(f->dwNumObjs);
    out(" ");
    out(f->rgodf ? "set" : "null");
    out("\n");
    for (DWORD i = 0; f->rgodf && i < f->dwNumObjs && i < 512; i++) {
        const DIOBJECTDATAFORMAT *o = &f->rgodf[i];
        head(name, num(i));
        out(gname(o->pguid));
        out(" ");
        dec(o->dwOfs);
        out(" ");
        hex(o->dwType);
        out(" ");
        hex(o->dwFlags);
        out("\n");
    }
}

/// Windows' format against the one built here: "same" or the first
/// difference.
static void df_compare(const char *name, const DIDATAFORMAT *f, const DIDATAFORMAT *mine) {
    head(name, "");
    if (f->dwSize != mine->dwSize || f->dwObjSize != mine->dwObjSize || f->dwFlags != mine->dwFlags ||
        f->dwDataSize != mine->dwDataSize || f->dwNumObjs != mine->dwNumObjs) {
        out("differs head\n");
        return;
    }
    for (DWORD i = 0; i < f->dwNumObjs; i++) {
        const DIOBJECTDATAFORMAT *a = &f->rgodf[i], *b = &mine->rgodf[i];
        int ga = a->pguid ? gknown(a->pguid) : -2, gb = b->pguid ? gknown(b->pguid) : -2;
        if (ga != gb || a->dwOfs != b->dwOfs || a->dwType != b->dwType || a->dwFlags != b->dwFlags) {
            out("differs ");
            dec(i);
            out("\n");
            return;
        }
    }
    out("same\n");
}

static void family_dlls(void) {
    head("load", "dinput8");
    out(di8_ ? "loaded " : "absent ");
    dec(di8_err_);
    out("\n");
    head("load", "dinput");
    out(di_ ? "loaded " : "absent ");
    dec(di_err_);
    out("\n");
    if (di8_) {
        exports("dinput8", di8_);
        location("dinput8", di8_);
    }
    if (di_) {
        exports("dinput", di_);
        location("dinput", di_);
    }
    // Windows' own joystick format, dumped in full.
    if (!getdf_) {
        obs_s("dfjoy", "", "absent");
        return;
    }
    const DIDATAFORMAT *f = 0;
    __try {
        f = getdf_();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("dfjoy-exception", "", GetExceptionCode());
        return;
    }
    if (!f) {
        obs_s("dfjoy", "", "null");
        return;
    }
    df_dump("dfjoy", f);
    df_compare("dfjoy-vs-documented", f, &df_joy_);
    obs_s("dfjoy-again", "", getdf_() == f ? "same" : "other");
}

// ------------------------------------------------------------ registry

static WCHAR rv_[2048];

/// A string value: "<name> <error> type=<t> text=<..>", or for a path its
/// lower-case file name and whether it is a full path.
static void reg_sz(const char *name, HKEY k, const WCHAR *v, int path) {
    DWORD t = 0, sz = sizeof rv_ - 2;
    fill(rv_, sizeof rv_, 0);
    LONG r = RegQueryValueExW(k, v, 0, &t, (BYTE *)rv_, &sz);
    head(name, "");
    dec(r);
    if (r == 0) {
        out(" type=");
        dec(t);
        if (t == REG_SZ || t == REG_EXPAND_SZ) {
            unsigned n = wlen_n(rv_, sz / 2);
            if (path) {
                unsigned b = 0, full = 0, env = 0;
                for (unsigned i = 0; i < n; i++) {
                    if (rv_[i] == '\\' || rv_[i] == '/') {
                        b = i + 1;
                        full = 1;
                    }
                    if (rv_[i] == '%')
                        env = 1;
                }
                for (unsigned i = b; i < n; i++)
                    if (rv_[i] >= 'A' && rv_[i] <= 'Z')
                        rv_[i] += 32;
                out(" file=");
                put_name(rv_ + b, n - b);
                out(full ? " full-path yes" : " full-path no");
                out(env ? " env yes" : " env no");
            } else {
                out(" text=");
                put_name(rv_, n);
            }
        }
    }
    out("\n");
}
/// The names and types of a key's values: "<name> <name>:<type> ...".
static void reg_names(const char *name, HKEY k) {
    head(name, "");
    for (DWORD i = 0; i < 64; i++) {
        DWORD n = 256, t = 0;
        LONG r = RegEnumValueW(k, i, rv_, &n, 0, &t, 0, 0);
        if (r != 0) {
            out("end=");
            dec(r);
            break;
        }
        if (n)
            put_name(rv_, n);
        else
            out("(default)");
        out(":");
        dec(t);
        out(" ");
    }
    out("\n");
}
static void reg_subkeys(const char *name, HKEY k) {
    head(name, "");
    for (DWORD i = 0; i < 64; i++) {
        DWORD n = 256;
        LONG r = RegEnumKeyExW(k, i, rv_, &n, 0, 0, 0, 0);
        if (r != 0) {
            out("end=");
            dec(r);
            break;
        }
        put_name(rv_, n);
        out(" ");
    }
    out("\n");
}

static void reg_class(const char *tag, const WCHAR *path) {
    const char *b = J("reg", tag);
    KEEP(b);
    HKEY k = 0;
    LONG r = RegOpenKeyExW(HKEY_CLASSES_ROOT, path, 0, KEY_READ, &k);
    obs(b, "open", r);
    if (r)
        return;
    reg_sz(J(b, "default"), k, 0, 0);
    reg_names(J(b, "values"), k);
    reg_subkeys(J(b, "subkeys"), k);
    HKEY s = 0;
    r = RegOpenKeyExW(k, L"InprocServer32", 0, KEY_READ, &s);
    obs(b, "inproc-open", r);
    if (!r) {
        reg_sz(J(b, "inproc-default"), s, 0, 1);
        reg_sz(J(b, "threading"), s, L"ThreadingModel", 0);
        reg_names(J(b, "inproc-values"), s);
        RegCloseKey(s);
    }
    RegCloseKey(k);
}

static void family_registry(void) {
    reg_class("DirectInput8", L"CLSID\\{25E609E4-B259-11CF-BFC7-444553540000}");
    reg_class("DirectInputDevice8", L"CLSID\\{25E609E5-B259-11CF-BFC7-444553540000}");
    reg_class("DirectInput", L"CLSID\\{25E609E0-B259-11CF-BFC7-444553540000}");
    reg_class("DirectInputDevice", L"CLSID\\{25E609E1-B259-11CF-BFC7-444553540000}");
}

// ------------------------------------------------------------ create8

static const DWORD vers_[] = {0, 0x0300, 0x0500, 0x0700, 0x07FF, 0x0800, 0x0801, 0x0900, 0xFFFF};

/// Methods of an object that was never initialized.
static void uninit_methods(const char *b, DI8 *u) {
    struct enum_ctx c = {0, 0, 0};
    GH(J(b, "enum"), M(u, EnumDevices, 0, enum_w, &c, 0));
    DEV *d = PAT;
    HRESULT h = M(u, CreateDevice, &g_syskbd, &d, 0);
    hro(J(b, "createdevice"), h, d);
    if (live(d))
        urel(d);
    GH(J(b, "status"), M(u, GetDeviceStatus, &g_syskbd));
    GUID g;
    fill(&g, sizeof g, 0xcc);
    GH(J(b, "finddevice"), M(u, FindDevice, &g_hid_iface, L"x", &g));
}

static DWORD WINAPI cocreate_thread(void *arg) {
    int mode = (int)(ULONG_PTR)arg;
    const char *b = J("cocreate", mode == 0 ? "none" : mode == 1 ? "sta" : "mta");
    KEEP(b);
    if (mode)
        hrl(J(b, "init"), CoInitializeEx(0, mode == 1 ? COINIT_APARTMENTTHREADED : COINIT_MULTITHREADED));
    DI8 *p = PAT;
    HRESULT h = CoCreateInstance(&g_clsid_di8, 0, CLSCTX_INPROC_SERVER, &g_iid_di8w, (void **)&p);
    hro(J(b, "di8"), h, p);
    if (live(p)) {
        struct enum_ctx c = {0, 0, 0};
        hrl(J(b, "di8-enum-uninit"), M(p, EnumDevices, 0, enum_w, &c, 0));
        hrl(J(b, "di8-init"), M(p, Initialize, inst_, 0x0800));
        enum_count(J(b, "di8-enum"), p, 0, 0);
        obs(b, "di8-release", urel(p));
    }
    DEV *d = PAT;
    h = CoCreateInstance(&g_clsid_didev8, 0, CLSCTX_INPROC_SERVER, &g_iid_dev8w, (void **)&d);
    hro(J(b, "dev8"), h, d);
    if (live(d)) {
        DIDEVCAPS caps;
        fill(&caps, sizeof caps, 0xcc);
        caps.dwSize = sizeof caps;
        hrl(J(b, "dev8-caps-uninit"), M(d, GetCapabilities, &caps));
        hrl(J(b, "dev8-init"), M(d, Initialize, inst_, 0x0800, &g_syskbd));
        caps.dwSize = sizeof caps;
        hrl(J(b, "dev8-caps"), M(d, GetCapabilities, &caps));
        obs(b, "dev8-release", urel(d));
    }
    if (mode)
        CoUninitialize();
    return 0;
}

/// Run `f(arg)` on a thread of its own and wait at most `ms`.
static void run_thread(const char *name, LPTHREAD_START_ROUTINE f, void *arg, DWORD ms) {
    HANDLE t = CreateThread(0, 0, f, arg, 0, 0);
    if (!t) {
        obs(name, "thread-error", GetLastError());
        return;
    }
    if (WaitForSingleObject(t, ms) != WAIT_OBJECT_0)
        obs_s(name, "", "timeout");
    CloseHandle(t);
}

static void family_create8(void) {
    if (!di8create_) {
        obs_s("create8", "skipped", "no-dinput8");
        return;
    }
    hrl("create8-canunload-start", di8unload());
    // DirectInput8Create: module handle x version x interface.
    static const char *const hn[3] = {"self", "null", "bogus"};
    HINSTANCE hs[3] = {inst_, 0, bogus_inst()};
    static const GUID *const iids[] = {&g_iid_di8w, &g_iid_di8a, &g_iid_unknown, &g_iid_di7w, &g_iid_dev8w, &g_random};
    for (unsigned i = 0; i < 3; i++)
        for (unsigned v = 0; v < N(vers_); v++)
            for (unsigned k = 0; k < N(iids); k++) {
                void *p = PAT;
                HRESULT h = di8c(hs[i], vers_[v], iids[k], &p, 0);
                hro(J4("create8", hn[i], numx(vers_[v]), gname(iids[k])), h, p);
                if (live(p))
                    urel(p);
            }
    GH("create8-null-out", di8c(inst_, 0x0800, &g_iid_di8w, 0, 0));
    for (int u = 0; u < 2; u++) {
        void *p = PAT;
        outer_calls_ = 0;
        HRESULT h = E_FAIL;
        __try {
            h = di8c(inst_, 0x0800, u ? &g_iid_unknown : &g_iid_di8w, &p, &outer_);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("create8-outer-exception", "", GetExceptionCode());
        }
        head(u ? "create8-outer-unknown" : "create8-outer-di8w", "");
        hex((unsigned)h);
        out(" ");
        out(outrel(p));
        out(" outer-calls=");
        dec(outer_calls_);
        out("\n");
        rel_guarded(p);
    }
    hrl("create8-canunload-after-creates", di8unload());

    // QueryInterface from IDirectInput8W.
    DI8 *di = mk8w("create8");
    if (!di)
        return;
    hrl("create8-canunload-alive", di8unload());
    static const GUID *const qiids[] = {&g_iid_di8w, &g_iid_di8a, &g_iid_unknown, &g_iid_di7w, &g_iid_di7a,
                                        &g_iid_di2w, &g_iid_di2a, &g_iid_diw, &g_iid_dia, &g_iid_dev8w,
                                        &g_iid_cf, &g_random};
    for (unsigned k = 0; k < N(qiids); k++) {
        void *q = PAT;
        HRESULT h = qi(di, qiids[k], &q);
        head(J("qi8", gname(qiids[k])), "");
        hex((unsigned)h);
        out(" ");
        out(outrel(q));
        out(" ");
        out(ident(q, di));
        out("\n");
        if (live(q))
            urel(q);
    }
    void *pa = PAT, *ua = PAT, *uw = PAT;
    qi(di, &g_iid_di8a, &pa);
    qi(di, &g_iid_unknown, &uw);
    if (live(pa))
        qi(pa, &g_iid_unknown, &ua);
    obs_s("qi8-a-vs-w", "", ident(pa, di));
    obs_s("qi8-unknown-a-vs-w", "", live(ua) && live(uw) ? (ua == uw ? "same" : "other") : "-");
    obs_s("qi8-unknown-vs-w", "", ident(uw, di));
    if (live(pa))
        urel(pa);
    if (live(ua))
        urel(ua);
    if (live(uw))
        urel(uw);
    {
        ULONG a1 = addref(di), a2 = addref(di), r1 = urel(di), r2 = urel(di), r3 = urel(di);
        head("refs8", "");
        dec(a1);
        out(" ");
        dec(a2);
        out(" ");
        dec(r1);
        out(" ");
        dec(r2);
        out(" ");
        dec(r3);
        out("\n");
    }

    // DllGetClassObject and the class factories.
    static const GUID *const cls[] = {&g_clsid_di8, &g_clsid_didev8, &g_clsid_di, &g_random};
    static const GUID *const cfi[] = {&g_iid_cf, &g_iid_unknown, &g_random};
    for (unsigned c = 0; c < N(cls); c++)
        for (unsigned k = 0; k < N(cfi); k++) {
            void *f = PAT;
            HRESULT h = di8gco(cls[c], cfi[k], &f);
            hro(J3("gco8", gname(cls[c]), gname(cfi[k])), h, f);
            if (live(f))
                urel(f);
        }
    GH("gco8-null-out", di8gco(&g_clsid_di8, &g_iid_cf, 0));
    IClassFactory *cf = PAT;
    di8gco(&g_clsid_di8, &g_iid_cf, &cf);
    if (live(cf)) {
        hrl("cf8-canunload-factory", di8unload());
        DI8 *u = PAT;
        HRESULT h = M(cf, CreateInstance, 0, &g_iid_di8w, (void **)&u);
        hro("cf8-create-di8w", h, u);
        if (live(u)) {
            uninit_methods("cf8-uninit", u);
            urel(u);
        }
        void *p = PAT;
        h = M(cf, CreateInstance, 0, &g_iid_di8a, &p);
        hro("cf8-create-di8a", h, p);
        if (live(p))
            urel(p);
        p = PAT;
        h = M(cf, CreateInstance, 0, &g_iid_dev8w, &p);
        hro("cf8-create-dev8w", h, p);
        if (live(p))
            urel(p);
        for (int g = 0; g < 2; g++) {
            p = PAT;
            outer_calls_ = 0;
            h = E_FAIL;
            __try {
                h = M(cf, CreateInstance, &outer_, g ? &g_iid_di8w : &g_iid_unknown, &p);
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                obs_hex("cf8-outer-exception", "", GetExceptionCode());
            }
            head(g ? "cf8-create-outer-di8w" : "cf8-create-outer-unknown", "");
            hex((unsigned)h);
            out(" ");
            out(outrel(p));
            out(" outer-calls=");
            dec(outer_calls_);
            out("\n");
            rel_guarded(p);
        }
        hrl("cf8-lock", M(cf, LockServer, TRUE));
        hrl("cf8-canunload-locked", di8unload());
        hrl("cf8-unlock", M(cf, LockServer, FALSE));
        hrl("cf8-canunload-unlocked", di8unload());
        // Initialize: versions, module handles, twice.
        for (unsigned v = 0; v < N(vers_); v++) {
            u = PAT;
            if (FAILED(M(cf, CreateInstance, 0, &g_iid_di8w, (void **)&u)) || !live(u))
                continue;
            hrl(J("init8", numx(vers_[v])), M(u, Initialize, inst_, vers_[v]));
            urel(u);
        }
        for (int i = 0; i < 2; i++) {
            u = PAT;
            if (FAILED(M(cf, CreateInstance, 0, &g_iid_di8w, (void **)&u)) || !live(u))
                continue;
            hrl(i ? "init8-bogus-hinst" : "init8-null-hinst", M(u, Initialize, i ? bogus_inst() : 0, 0x0800));
            urel(u);
        }
        u = PAT;
        if (SUCCEEDED(M(cf, CreateInstance, 0, &g_iid_di8w, (void **)&u)) && live(u)) {
            hrl("init8-twice-1", M(u, Initialize, inst_, 0x0800));
            hrl("init8-twice-2", M(u, Initialize, inst_, 0x0800));
            hrl("init8-twice-0700", M(u, Initialize, inst_, 0x0700));
            enum_count("init8-twice-enum", u, 0, 0);
            urel(u);
        }
        obs("cf8-release", "", urel(cf));
    }
    IClassFactory *dcf = PAT;
    di8gco(&g_clsid_didev8, &g_iid_cf, &dcf);
    if (live(dcf)) {
        DEV *d = PAT;
        HRESULT h = M(dcf, CreateInstance, 0, &g_iid_dev8w, (void **)&d);
        hro("cfdev8-create", h, d);
        if (live(d)) {
            DIDEVCAPS caps;
            fill(&caps, sizeof caps, 0xcc);
            caps.dwSize = sizeof caps;
            hrl("cfdev8-caps-uninit", M(d, GetCapabilities, &caps));
            hrl("cfdev8-acquire-uninit", M(d, Acquire));
            hrl("cfdev8-init-0", M(d, Initialize, inst_, 0, &g_syskbd));
            hrl("cfdev8-init", M(d, Initialize, inst_, 0x0800, &g_syskbd));
            caps.dwSize = sizeof caps;
            hrl("cfdev8-caps", M(d, GetCapabilities, &caps));
            hrl("cfdev8-init-again", M(d, Initialize, inst_, 0x0800, &g_syskbd));
            hrl("cfdev8-init-other", M(d, Initialize, inst_, 0x0800, &g_sysmouse));
            hrl("cfdev8-init-random", M(d, Initialize, inst_, 0x0800, &g_random));
            urel(d);
        }
        urel(dcf);
    }
    hrl("create8-canunload-end", di8unload());
    // CoCreateInstance without COM, from an STA and from the MTA.
    for (int mode = 0; mode < 3; mode++)
        run_thread("cocreate", cocreate_thread, (void *)(ULONG_PTR)mode, 20000);
    hrl("create8-canunload-final", di8unload());
}

// ------------------------------------------------------------ create-legacy

static const DWORD lvers_[] = {0x0300, 0x0500, 0x0700, 0x0800};

static void legacy_dx3(void) {
    IDirectInputW *w = PAT;
    HRESULT h = dicw(inst_, 0x0300, &w, 0);
    if (FAILED(h) || !live(w))
        return;
    void *q = PAT;
    hro("qi3-di7w", qi(w, &g_iid_di7w, &q), q);
    if (live(q))
        urel(q);
    q = PAT;
    hro("qi3-di2w", qi(w, &g_iid_di2w, &q), q);
    if (live(q))
        urel(q);
    DEV *d = PAT;
    h = M(w, CreateDevice, &g_syskbd, (IDirectInputDeviceW **)&d, 0);
    hro("dx3-createdevice", h, d);
    if (live(d)) {
        static DWORD cb[16];
        static const DWORD sizes[] = {sizeof(DIDEVCAPS_DX3), sizeof(DIDEVCAPS)};
        for (unsigned i = 0; i < N(sizes); i++) {
            fill(cb, sizeof cb, 0xcc);
            cb[0] = sizes[i];
            HRESULT r = M(d, GetCapabilities, (LPDIDEVCAPS)cb);
            head("dx3-caps", num(sizes[i]));
            hex((unsigned)r);
            for (int k = 0; k < 12; k++) {
                out(" ");
                hex(cb[k]);
            }
            out("\n");
        }
        static unsigned char ib[sizeof(DIDEVICEINSTANCEW) + 32];
        static const DWORD isz[] = {sizeof(DIDEVICEINSTANCE_DX3W), sizeof(DIDEVICEINSTANCEW)};
        for (unsigned i = 0; i < N(isz); i++) {
            fill(ib, sizeof ib, 0xcc);
            ((DIDEVICEINSTANCEW *)ib)->dwSize = isz[i];
            HRESULT r = M(d, GetDeviceInfo, (DIDEVICEINSTANCEW *)ib);
            head("dx3-info", num(isz[i]));
            hex((unsigned)r);
            out(" beyond=");
            dec(written(ib, isz[i], sizeof ib));
            out("\n");
        }
        struct eo_ctx c = {0, 0};
        HRN("dx3-enumobjects", M(d, EnumObjects, eo_w, &c, DIDFT_ALL), c.n);
        obs("dx3-release", "", urel(d));
    }
    // Enumeration through a DirectX 3 object: DIDEVTYPE_* values and the
    // DX3 DIDEVICEINSTANCE size.
    static const DWORD types[] = {0, DIDEVTYPE_DEVICE, DIDEVTYPE_MOUSE, DIDEVTYPE_KEYBOARD, DIDEVTYPE_JOYSTICK, 0x12, 0xFF};
    for (unsigned t = 0; t < N(types); t++) {
        struct enum_ctx c = {0, 0, 0};
        HRN(J("enum3", numx(types[t])), M(w, EnumDevices, types[t], enum_w, &c, 0), c.n);
    }
    struct enum_ctx c = {"enum3-dev", 0, 0};
    HRN("enum3-detail", M(w, EnumDevices, 0, enum_w, &c, 0), c.n);
    obs("dx3-di-release", "", urel(w));
}

static void family_create_legacy(void) {
    if (!dicreatew_ && !dicreateex_) {
        obs_s("create-legacy", "skipped", "no-dinput");
        return;
    }
    hrl("legacy-canunload-start", diunload());
    for (unsigned v = 0; v < N(lvers_); v++) {
        void *p = PAT;
        HRESULT h = dica(inst_, lvers_[v], &p, 0);
        hro(J("dicreate-a", numx(lvers_[v])), h, p);
        if (live(p))
            urel(p);
        p = PAT;
        h = dicw(inst_, lvers_[v], &p, 0);
        hro(J("dicreate-w", numx(lvers_[v])), h, p);
        if (live(p))
            urel(p);
    }
    GH("dicreate-w-null-out", dicw(inst_, 0x0700, 0, 0));
    {
        void *p = PAT;
        HRESULT h = dicw(0, 0x0700, &p, 0);
        hro("dicreate-w-null-hinst", h, p);
        if (live(p))
            urel(p);
    }
    static const GUID *const iids[] = {&g_iid_dia, &g_iid_diw, &g_iid_di2a, &g_iid_di2w, &g_iid_di7a,
                                       &g_iid_di7w, &g_iid_di8w, &g_iid_di8a, &g_random};
    for (unsigned v = 0; v < N(lvers_); v++)
        for (unsigned k = 0; k < N(iids); k++) {
            void *p = PAT;
            HRESULT h = dicex(inst_, lvers_[v], iids[k], &p, 0);
            hro(J3("dicreateex", numx(lvers_[v]), gname(iids[k])), h, p);
            if (live(p))
                urel(p);
        }
    // QI among the legacy interfaces, from IDirectInput7W.
    IDirectInput7W *d7 = PAT;
    HRESULT h = dicex(inst_, 0x0700, &g_iid_di7w, &d7, 0);
    if (SUCCEEDED(h) && live(d7)) {
        static const GUID *const qiids[] = {&g_iid_dia, &g_iid_diw, &g_iid_di2a, &g_iid_di2w, &g_iid_di7a,
                                            &g_iid_di7w, &g_iid_di8a, &g_iid_di8w, &g_iid_unknown};
        for (unsigned k = 0; k < N(qiids); k++) {
            void *q = PAT;
            HRESULT r = qi(d7, qiids[k], &q);
            head(J("qi7", gname(qiids[k])), "");
            hex((unsigned)r);
            out(" ");
            out(outrel(q));
            out(" ");
            out(ident(q, d7));
            out("\n");
            if (live(q))
                urel(q);
        }
        // Devices from IDirectInput7W.
        IDirectInputDeviceW *dv = PAT;
        HRESULT r = M(d7, CreateDevice, &g_syskbd, &dv, 0);
        hro("dev7-create", r, dv);
        static const GUID *const div[] = {&g_iid_deva, &g_iid_devw, &g_iid_dev2a, &g_iid_dev2w, &g_iid_dev7a,
                                          &g_iid_dev7w, &g_iid_dev8a, &g_iid_dev8w, &g_iid_unknown, &g_iid_effect,
                                          &g_random};
        for (unsigned k = 0; k < N(div); k++) {
            void *p = PAT;
            r = M(d7, CreateDeviceEx, &g_syskbd, div[k], &p, 0);
            hro(J("dev7-createex", gname(div[k])), r, p);
            if (live(p))
                urel(p);
        }
        if (live(dv)) {
            for (unsigned k = 0; k < N(div); k++) {
                void *q = PAT;
                r = qi(dv, div[k], &q);
                head(J("qidev7", gname(div[k])), "");
                hex((unsigned)r);
                out(" ");
                out(outrel(q));
                out(" ");
                out(ident(q, dv));
                out("\n");
                if (live(q))
                    urel(q);
            }
            obs("dev7-release", "", urel(dv));
        }
        // Enumeration through IDirectInput7W.
        static const DWORD types[] = {0, DIDEVTYPE_DEVICE, DIDEVTYPE_MOUSE, DIDEVTYPE_KEYBOARD, DIDEVTYPE_JOYSTICK,
                                      DIDEVTYPE_HID, 0x12, 0xFF};
        static const DWORD flags[] = {0, DIEDFL_ATTACHEDONLY, 2};
        for (unsigned t = 0; t < N(types); t++)
            for (unsigned f = 0; f < N(flags); f++) {
                struct enum_ctx c = {0, 0, 0};
                HRN(J3("enum7", numx(types[t]), numx(flags[f])), M(d7, EnumDevices, types[t], enum_w, &c, flags[f]),
                    c.n);
            }
        struct enum_ctx c = {"enum7-dev", 0, 0};
        HRN("enum7-detail", M(d7, EnumDevices, 0, enum_w, &c, 0), c.n);
        obs("di7-release", "", urel(d7));
    }
    // Does an IDirectInput8 device answer the legacy interfaces?
    DI8 *d8 = mk8w("create-legacy");
    if (d8) {
        DEV *k = mkdev(d8, &g_syskbd);
        if (k) {
            static const GUID *const div[] = {&g_iid_devw, &g_iid_dev2w, &g_iid_dev7w, &g_iid_dev8a, &g_iid_dev8w};
            for (unsigned i = 0; i < N(div); i++) {
                void *q = PAT;
                HRESULT r = qi(k, div[i], &q);
                head(J("qidev8", gname(div[i])), "");
                hex((unsigned)r);
                out(" ");
                out(outrel(q));
                out(" ");
                out(ident(q, k));
                out("\n");
                if (live(q))
                    urel(q);
            }
            urel(k);
        }
        urel(d8);
    }
    legacy_dx3();
    // dinput.dll's class objects.
    static const GUID *const cls[] = {&g_clsid_di, &g_clsid_didev, &g_clsid_di8, &g_clsid_didev8, &g_random};
    for (unsigned c = 0; c < N(cls); c++)
        for (int u = 0; u < 2; u++) {
            void *f = PAT;
            HRESULT r = digco(cls[c], u ? &g_iid_unknown : &g_iid_cf, &f);
            hro(J3("gco", gname(cls[c]), u ? "IID_IUnknown" : "IID_IClassFactory"), r, f);
            if (live(f))
                urel(f);
        }
    IClassFactory *cf = PAT;
    digco(&g_clsid_di, &g_iid_cf, &cf);
    if (live(cf)) {
        hrl("legacy-canunload-factory", diunload());
        static const GUID *const ci[] = {&g_iid_diw, &g_iid_di7w, &g_iid_di8w};
        for (unsigned i = 0; i < N(ci); i++) {
            IDirectInputW *u = PAT;
            HRESULT r = M(cf, CreateInstance, 0, ci[i], (void **)&u);
            hro(J("cf-create", gname(ci[i])), r, u);
            if (!live(u))
                continue;
            struct enum_ctx c = {0, 0, 0};
            GH(J("cf-enum-uninit", gname(ci[i])), M(u, EnumDevices, 0, enum_w, &c, 0));
            hrl(J("cf-init-0700", gname(ci[i])), M(u, Initialize, inst_, 0x0700));
            hrl(J("cf-init-0800", gname(ci[i])), M(u, Initialize, inst_, 0x0800));
            urel(u);
        }
        urel(cf);
    }
    cf = PAT;
    digco(&g_clsid_didev, &g_iid_cf, &cf);
    if (live(cf)) {
        DEV *d = PAT;
        HRESULT r = M(cf, CreateInstance, 0, &g_iid_devw, (void **)&d);
        hro("cfdev-create", r, d);
        if (live(d)) {
            hrl("cfdev-init-0700", M(d, Initialize, inst_, 0x0700, &g_syskbd));
            urel(d);
        }
        urel(cf);
    }
    hrl("legacy-canunload-end", diunload());
}

// ------------------------------------------------------------ enum

static void family_enum(void) {
    DI8 *di = mk8w("enum");
    if (!di)
        return;
    IDirectInput8A *da = PAT;
    di8c(inst_, 0x0800, &g_iid_di8a, &da, 0);
    static const DWORD types[] = {0,
                                  DI8DEVCLASS_DEVICE,
                                  DI8DEVCLASS_POINTER,
                                  DI8DEVCLASS_KEYBOARD,
                                  DI8DEVCLASS_GAMECTRL,
                                  DI8DEVTYPE_MOUSE,
                                  DI8DEVTYPE_KEYBOARD,
                                  DI8DEVTYPE_GAMEPAD,
                                  DI8DEVTYPE_JOYSTICK,
                                  0xFF};
    static const char *const tn[] = {"all",     "device",   "pointer",   "keyboard",   "gamectrl",
                                     "t-mouse", "t-keyboard", "t-gamepad", "t-joystick", "t-0xff"};
    // DIEDFL_ALLDEVICES is 0.
    static const DWORD flags[] = {0,
                                  DIEDFL_ATTACHEDONLY,
                                  DIEDFL_FORCEFEEDBACK,
                                  DIEDFL_INCLUDEALIASES,
                                  DIEDFL_INCLUDEPHANTOMS,
                                  DIEDFL_INCLUDEHIDDEN,
                                  DIEDFL_ATTACHEDONLY | DIEDFL_FORCEFEEDBACK | DIEDFL_INCLUDEALIASES |
                                      DIEDFL_INCLUDEPHANTOMS | DIEDFL_INCLUDEHIDDEN,
                                  0x2,
                                  0x80000000};
    static const char *const fnm[] = {"0", "attached", "ff", "aliases", "phantoms", "hidden", "valid-all", "bad-2",
                                      "bad-hi"};
    for (unsigned t = 0; t < N(types); t++)
        for (unsigned f = 0; f < N(flags); f++) {
            struct enum_ctx c = {0, 0, 0};
            HRN(J3("enum8w", tn[t], fnm[f]), M(di, EnumDevices, types[t], enum_w, &c, flags[f]), c.n);
            if (live(da)) {
                struct enum_ctx ca = {0, 0, 0};
                HRN(J3("enum8a", tn[t], fnm[f]), M(da, EnumDevices, types[t], enum_a, &ca, flags[f]), ca.n);
            }
        }
    // Per device, for the main combinations.
    {
        struct enum_ctx c = {"enum8w-dev-all-0", 0, 0};
        HRN("enum8w-detail-all-0", M(di, EnumDevices, 0, enum_w, &c, 0), c.n);
        struct enum_ctx h = {"enum8w-dev-all-hidden", 0, 0};
        HRN("enum8w-detail-all-hidden",
            M(di, EnumDevices, 0, enum_w, &h,
              DIEDFL_INCLUDEALIASES | DIEDFL_INCLUDEPHANTOMS | DIEDFL_INCLUDEHIDDEN),
            h.n);
        struct enum_ctx g = {"enum8w-dev-gamectrl-attached", 0, 0};
        HRN("enum8w-detail-gamectrl-attached", M(di, EnumDevices, DI8DEVCLASS_GAMECTRL, enum_w, &g, DIEDFL_ATTACHEDONLY),
            g.n);
        if (live(da)) {
            struct enum_ctx a = {"enum8a-dev-all-0", 0, 0};
            HRN("enum8a-detail-all-0", M(da, EnumDevices, 0, enum_a, &a, 0), a.n);
        }
        struct enum_ctx s = {0, 1, 0};
        HRN("enum8w-stop", M(di, EnumDevices, 0, enum_w, &s, 0), s.n);
        GH("enum8w-null-callback", M(di, EnumDevices, 0, 0, 0, 0));
    }
    // GetDeviceStatus and FindDevice.
    static const GUID *const st[] = {&g_syskbd, &g_sysmouse, &g_joystick, &g_syskbd_em, &g_random, &g_zero};
    for (unsigned i = 0; i < N(st); i++)
        hrl(J("status", gname(st[i])), M(di, GetDeviceStatus, st[i]));
    GH("status-null", M(di, GetDeviceStatus, 0));
    GH("find-null", M(di, FindDevice, 0, 0, 0));
    {
        GUID g;
        fill(&g, sizeof g, 0xcc);
        GH("find-hid-null-name", M(di, FindDevice, &g_hid_iface, 0, &g));
        GH("find-hid-empty", M(di, FindDevice, &g_hid_iface, L"", &g));
        GH("find-hid-bogus", M(di, FindDevice, &g_hid_iface, L"\\\\?\\hid#m9probe#0#{4d1e55b2-f16f-11cf-88cb-001111000030}", &g));
        obs_s("find-hid-bogus-out", "", gname(&g));
        GH("find-hid-null-out", M(di, FindDevice, &g_hid_iface, L"x", 0));
    }
    // EnumDevicesBySemantics: the semantics family; ConfigureDevices: the
    // configure family; RunControlPanel: never.
    if (live(da))
        urel(da);
    urel(di);
}

/// EnumDevicesBySemantics' callback: one line per device.
static int edbs_n_;
static BOOL CALLBACK edbs_cb(LPCDIDEVICEINSTANCEW d, LPDIRECTINPUTDEVICE8W dev, DWORD flags, DWORD remaining, LPVOID r) {
    (void)r;
    head("edbs-dev", num(edbs_n_++));
    out("inst=");
    out(gname(&d->guidInstance));
    out(" device=");
    out(outrel(dev));
    out(" flags=");
    hex(flags);
    out(" remaining=");
    dec(remaining);
    out("\n");
    return DIENUM_CONTINUE;
}
static DIACTIONW edbs_actions_[1];
static DIACTIONFORMATW edbs_fmt_;
static void family_semantics(void) {
    DI8 *di = mk8w("semantics");
    if (!di)
        return;
    zero(edbs_actions_, sizeof edbs_actions_);
    edbs_actions_[0].dwSemantic = DIKEYBOARD_A;
    edbs_actions_[0].lptszActionName = L"m9a";
    zero(&edbs_fmt_, sizeof edbs_fmt_);
    edbs_fmt_.dwSize = sizeof edbs_fmt_;
    edbs_fmt_.dwActionSize = sizeof(DIACTIONW);
    edbs_fmt_.dwDataSize = 4;
    edbs_fmt_.dwNumActions = 1;
    edbs_fmt_.rgoAction = edbs_actions_;
    cp_(&edbs_fmt_.guidActionMap, &g_random, sizeof(GUID));
    edbs_fmt_.dwGenre = 0x01000000; // DIVIRTUAL_DRIVING_RACE
    edbs_fmt_.dwBufferSize = 16;
    edbs_fmt_.tszActionMap[0] = 'm';
    edbs_n_ = 0;
    GH("edbs-null-format", M(di, EnumDevicesBySemantics, 0, 0, edbs_cb, 0, 0));
    GH("edbs-null-callback", M(di, EnumDevicesBySemantics, 0, &edbs_fmt_, 0, 0, 0));
    edbs_n_ = 0;
    GH("edbs-minimal", M(di, EnumDevicesBySemantics, 0, &edbs_fmt_, edbs_cb, 0, DIEDBSFL_ATTACHEDONLY));
    edbs_n_ = 0;
    GH("edbs-minimal-available", M(di, EnumDevicesBySemantics, 0, &edbs_fmt_, edbs_cb, 0, DIEDBSFL_AVAILABLEDEVICES));
    GH("edbs-minimal-badflags", M(di, EnumDevicesBySemantics, 0, &edbs_fmt_, edbs_cb, 0, 0x80000000));
    urel(di);
}

// ------------------------------------------------------------ device

static DWORD capbuf_[16];
static void caps_line(const char *name, DEV *d, DWORD size) {
    fill(capbuf_, sizeof capbuf_, 0xcc);
    capbuf_[0] = size;
    HRESULT h = M(d, GetCapabilities, (LPDIDEVCAPS)capbuf_);
    head(name, num(size));
    hex((unsigned)h);
    for (int i = 0; i < 12; i++) {
        out(" ");
        hex(capbuf_[i]);
    }
    out("\n");
}

static unsigned char dibuf_[sizeof(DIDEVICEINSTANCEW) + 32] __attribute__((aligned(8)));
static void info_line(const char *name, DEV *d, DWORD size) {
    fill(dibuf_, sizeof dibuf_, 0xcc);
    DIDEVICEINSTANCEW *i = (DIDEVICEINSTANCEW *)dibuf_;
    i->dwSize = size;
    HRESULT h = M(d, GetDeviceInfo, i);
    head(name, num(size));
    hex((unsigned)h);
    if (SUCCEEDED(h)) {
        out(" ");
        put_dev_w(i);
    }
    out(" beyond=");
    dec(size < sizeof dibuf_ ? written(dibuf_, size, sizeof dibuf_) : 0);
    out("\n");
}

static unsigned char oibuf_[sizeof(DIDEVICEOBJECTINSTANCEW) + 32] __attribute__((aligned(8)));
static void oi_line(const char *name, DEV *d, DWORD size, DWORD obj, DWORD how) {
    fill(oibuf_, sizeof oibuf_, 0xcc);
    DIDEVICEOBJECTINSTANCEW *o = (DIDEVICEOBJECTINSTANCEW *)oibuf_;
    o->dwSize = size;
    HRESULT h = M(d, GetObjectInfo, o, obj, how);
    head(name, "");
    hex((unsigned)h);
    if (SUCCEEDED(h)) {
        out(" ");
        put_obj_w(o, size);
    }
    out(" beyond=");
    dec(size < sizeof oibuf_ ? written(oibuf_, size, sizeof oibuf_) : 0);
    out("\n");
}

static const DWORD eof_[] = {DIDFT_ALL,        DIDFT_AXIS,      DIDFT_RELAXIS,  DIDFT_ABSAXIS,       DIDFT_BUTTON,
                             DIDFT_PSHBUTTON,  DIDFT_TGLBUTTON, DIDFT_POV,      DIDFT_NODATA,        DIDFT_FFACTUATOR,
                             DIDFT_FFEFFECTTRIGGER, DIDFT_OUTPUT, DIDFT_COLLECTION, DIDFT_ALIAS, DIDFT_VENDORDEFINED,
                             0x20,             0x40000000};
static const char *const eofn_[] = {"all",        "axis",       "relaxis", "absaxis",    "button",       "pshbutton",
                                    "tglbutton",  "pov",        "nodata",  "ffactuator", "fftrigger",    "output",
                                    "collection", "alias",      "vendordefined", "bad-0x20", "bad-0x40000000"};

static void enum_objects(const char *b, DEV *d, int detail) {
    KEEP(b);
    for (unsigned f = 0; f < N(eof_); f++) {
        struct eo_ctx c = {detail && f == 0 ? J(b, "obj") : 0, 0};
        HRN(J(b, eofn_[f]), M(d, EnumObjects, eo_w, &c, eof_[f]), c.n);
    }
}

/// The force-feedback, action-map and other methods' codes.
static void other_methods(const char *b, DEV *d) {
    GH(J(b, "poll"), M(d, Poll));
    {
        DIDEVICEOBJECTDATA od;
        zero(&od, sizeof od);
        od.dwOfs = DIK_A;
        od.dwData = 0x80;
        DWORD n = 1;
        HRESULT h = M(d, SendDeviceData, sizeof od, &od, &n, 0);
        HRN(J(b, "senddevicedata"), h, n);
    }
    {
        DWORD s = 0xcccccccc;
        HRESULT h = M(d, GetForceFeedbackState, &s);
        head(J(b, "ffstate"), "");
        hex((unsigned)h);
        out(" ");
        hex(s);
        out("\n");
    }
    GH(J(b, "ffcommand-reset"), M(d, SendForceFeedbackCommand, DISFFC_RESET));
    {
        LPDIRECTINPUTEFFECT e = PAT;
        HRESULT h = M(d, CreateEffect, &g_constant, 0, &e, 0);
        hro(J(b, "createeffect-constant"), h, e);
        if (live(e))
            urel(e);
    }
    {
        int n = 0;
        HRESULT h = M(d, EnumEffects, eff_w, &n, DIEFT_ALL);
        HRN(J(b, "enumeffects"), h, n);
    }
    {
        static DIEFFECTINFOW ei;
        fill(&ei, sizeof ei, 0xcc);
        ei.dwSize = sizeof ei;
        HRESULT h = M(d, GetEffectInfo, &ei, &g_constant);
        hrl(J(b, "effectinfo-constant"), h);
    }
    {
        int n = 0;
        HRESULT h = M(d, EnumCreatedEffectObjects, created_eff, &n, 0);
        HRN(J(b, "enumcreatedeffects"), h, n);
    }
    {
        DIEFFESCAPE esc;
        zero(&esc, sizeof esc);
        esc.dwSize = sizeof esc;
        GH(J(b, "escape"), M(d, Escape, &esc));
    }
    GH(J(b, "buildactionmap-null"), M(d, BuildActionMap, 0, 0, 0));
    GH(J(b, "setactionmap-null"), M(d, SetActionMap, 0, 0, 0));
    GH(J(b, "getimageinfo-null"), M(d, GetImageInfo, 0));
}

/// GetDeviceState and GetDeviceData while not acquired.
static void unacquired_reads(const char *b, DEV *d) {
    fill(ks_, sizeof ks_, 0xcc);
    hrl(J(b, "getdevicestate"), M(d, GetDeviceState, 16, ks_));
    fill(evbuf_, sizeof evbuf_, 0xcc);
    DWORD n = 4;
    HRESULT h = M(d, GetDeviceData, sizeof(DIDEVICEOBJECTDATA), (LPDIDEVICEOBJECTDATA)evbuf_, &n, 0);
    HRN(J(b, "getdevicedata"), h, n);
}

static void device_kind(DI8 *di, IDirectInput8A *da, int mouse) {
    const char *b = mouse ? "mouse" : "kbd";
    DEV *d = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
    if (!d) {
        obs_s("device", b, "no-device");
        return;
    }
    static const DWORD csz[] = {0, sizeof(DIDEVCAPS_DX3), sizeof(DIDEVCAPS), sizeof(DIDEVCAPS) + 1};
    for (unsigned i = 0; i < N(csz); i++)
        caps_line(J(b, "caps"), d, csz[i]);
    static const DWORD isz[] = {sizeof(DIDEVICEINSTANCEW), sizeof(DIDEVICEINSTANCE_DX3W), 0,
                                sizeof(DIDEVICEINSTANCEW) + 4, sizeof(DIDEVICEINSTANCEA)};
    for (unsigned i = 0; i < N(isz); i++)
        info_line(J(b, "info"), d, isz[i]);
    if (live(da)) {
        IDirectInputDevice8A *a = PAT;
        if (SUCCEEDED(M(da, CreateDevice, mouse ? &g_sysmouse : &g_syskbd, &a, 0)) && live(a)) {
            // dibuf_ holds a W-sized structure, so the W size is a bad size here.
            DIDEVICEINSTANCEA *ia = (DIDEVICEINSTANCEA *)dibuf_;
            static const DWORD asz[] = {sizeof(DIDEVICEINSTANCEA), sizeof(DIDEVICEINSTANCE_DX3A), sizeof(DIDEVICEINSTANCEW)};
            for (unsigned i = 0; i < N(asz); i++) {
                fill(dibuf_, sizeof dibuf_, 0xcc);
                ia->dwSize = asz[i];
                HRESULT h = M(a, GetDeviceInfo, ia);
                head(J3(b, "info-a", num(asz[i])), "");
                hex((unsigned)h);
                if (SUCCEEDED(h)) {
                    out(" ");
                    put_dev_a(ia);
                }
                out(" beyond=");
                dec(written(dibuf_, asz[i], sizeof dibuf_));
                out("\n");
            }
            struct eo_ctx c = {J(b, "eo-a"), 0};
            HRN(J(b, "eo-a-all"), M(a, EnumObjects, eo_a, &c, DIDFT_ALL), c.n);
            urel(a);
        }
    }
    unacquired_reads(J(b, "noformat"), d);
    enum_objects(J(b, "eo-native"), d, 1);
    DWORD ofs = mouse ? DIMOFS_X : DIK_A, id = mouse ? mouse_x_id_ : kbd_a_id_;
    DWORD usage = mouse ? DIMAKEUSAGEDWORD(1, 0x30) : DIMAKEUSAGEDWORD(7, 4);
    oi_line(J(b, "oi-native-byoffset"), d, sizeof(DIDEVICEOBJECTINSTANCEW), ofs, DIPH_BYOFFSET);
    hrl(J(b, "setformat"), M(d, SetDataFormat, mouse ? &df_mouse_ : &df_kbd_));
    enum_objects(J(b, "eo-std"), d, 1);
    oi_line(J(b, "oi-std-byoffset"), d, sizeof(DIDEVICEOBJECTINSTANCEW), ofs, DIPH_BYOFFSET);
    oi_line(J(b, "oi-std-byoffset-dx3"), d, sizeof(DIDEVICEOBJECTINSTANCE_DX3W), ofs, DIPH_BYOFFSET);
    oi_line(J(b, "oi-std-byoffset-size0"), d, 0, ofs, DIPH_BYOFFSET);
    oi_line(J(b, "oi-std-byoffset-big"), d, sizeof(DIDEVICEOBJECTINSTANCEW) + 4, ofs, DIPH_BYOFFSET);
    oi_line(J(b, "oi-std-byid"), d, sizeof(DIDEVICEOBJECTINSTANCEW), id, DIPH_BYID);
    oi_line(J(b, "oi-std-byusage"), d, sizeof(DIDEVICEOBJECTINSTANCEW), usage, DIPH_BYUSAGE);
    oi_line(J(b, "oi-std-device"), d, sizeof(DIDEVICEOBJECTINSTANCEW), 0, DIPH_DEVICE);
    oi_line(J(b, "oi-std-badhow"), d, sizeof(DIDEVICEOBJECTINSTANCEW), ofs, 7);
    oi_line(J(b, "oi-std-absent-offset"), d, sizeof(DIDEVICEOBJECTINSTANCEW), 0x400, DIPH_BYOFFSET);
    oi_line(J(b, "oi-std-absent-id"), d, sizeof(DIDEVICEOBJECTINSTANCEW), DIDFT_BUTTON | DIDFT_MAKEINSTANCE(0xFE00),
            DIPH_BYID);
    unacquired_reads(J(b, "format"), d);
    other_methods(b, d);
    obs(b, "release", urel(d));
}

static void family_device(void) {
    DI8 *di = mk8w("device");
    if (!di)
        return;
    IDirectInput8A *da = PAT;
    di8c(inst_, 0x0800, &g_iid_di8a, &da, 0);
    static const GUID *const gs[] = {&g_syskbd, &g_sysmouse, &g_syskbd_em, &g_syskbd_em2, &g_sysmouse_em,
                                     &g_sysmouse_em2, &g_joystick, &g_random, &g_zero};
    for (unsigned i = 0; i < N(gs); i++) {
        DEV *d = PAT;
        HRESULT h = M(di, CreateDevice, gs[i], &d, 0);
        hro(J("cd8w", gname(gs[i])), h, d);
        if (live(d)) {
            fill(dibuf_, sizeof dibuf_, 0xcc);
            DIDEVICEINSTANCEW *in = (DIDEVICEINSTANCEW *)dibuf_;
            in->dwSize = sizeof *in;
            h = M(d, GetDeviceInfo, in);
            head(J3("cd8w", gname(gs[i]), "info"), "");
            hex((unsigned)h);
            out(" inst=");
            out(gname(&in->guidInstance));
            out(" prod=");
            out(gname(&in->guidProduct));
            out(" type=");
            hex(in->dwDevType);
            out("\n");
            urel(d);
        }
        if (live(da)) {
            IDirectInputDevice8A *a = PAT;
            h = M(da, CreateDevice, gs[i], &a, 0);
            hro(J("cd8a", gname(gs[i])), h, a);
            if (live(a))
                urel(a);
        }
    }
    {
        DEV *d = PAT;
        GH("cd8w-null-guid", M(di, CreateDevice, 0, &d, 0));
        if (live(d))
            urel(d);
    }
    GH("cd8w-null-out", M(di, CreateDevice, &g_syskbd, 0, 0));
    {
        DEV *d = PAT;
        outer_calls_ = 0;
        HRESULT h = E_FAIL;
        __try {
            h = M(di, CreateDevice, &g_syskbd, &d, &outer_);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("cd8w-outer-exception", "", GetExceptionCode());
        }
        head("cd8w-outer", "");
        hex((unsigned)h);
        out(" ");
        out(outrel(d));
        out(" outer-calls=");
        dec(outer_calls_);
        out("\n");
        rel_guarded(d);
    }
    device_kind(di, da, 0);
    device_kind(di, da, 1);
    if (live(da))
        urel(da);
    urel(di);
}

// ------------------------------------------------------------ format

static DIOBJECTDATAFORMAT tobjs_[8];
static DIDATAFORMAT tdf_;

static void tdf_copy(const DIDATAFORMAT *f) {
    cp_(&tdf_, f, sizeof tdf_);
}
/// A format of `n` objects from tobjs_ into `size` bytes.
static void tdf_custom(DWORD flags, DWORD size, DWORD n) {
    set_df(&tdf_, flags, size, n, tobjs_);
}

/// GetDeviceState with `size` bytes: "<name> <hr> <bytes up to size+4>".
static void state_bytes(const char *name, DEV *d, DWORD size) {
    static unsigned char sb[320];
    fill(sb, sizeof sb, 0xcc);
    HRESULT h = M(d, GetDeviceState, size, sb);
    head(name, num(size));
    hex((unsigned)h);
    out(" ");
    unsigned n = size + 4 < sizeof sb ? size + 4 : sizeof sb;
    if (n <= 40)
        put_hexbytes(sb, n);
    else {
        out("nonzero=");
        unsigned nz = 0;
        for (unsigned i = 0; i < size && i < sizeof sb; i++)
            if (sb[i] && sb[i] != 0xcc)
                nz++;
        dec(nz);
        out(" untouched=");
        unsigned un = 0;
        for (unsigned i = 0; i < size && i < sizeof sb; i++)
            if (sb[i] == 0xcc)
                un++;
        dec(un);
        out(" tail=");
        put_hexbytes(sb + size, 4);
    }
    out("\n");
}

static void format_kind(DI8 *di, int mouse) {
    const char *b = mouse ? "fmt-mouse" : "fmt-kbd";
    DEV *d = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
    if (!d) {
        obs_s(b, "", "no-device");
        return;
    }
    const DIDATAFORMAT *base = mouse ? &df_mouse_ : &df_kbd_;
    hrl(J(b, "kbd"), M(d, SetDataFormat, &df_kbd_));
    hrl(J(b, "mouse"), M(d, SetDataFormat, &df_mouse_));
    hrl(J(b, "mouse2"), M(d, SetDataFormat, &df_mouse2_));
    hrl(J(b, "joystick"), M(d, SetDataFormat, &df_joy_));
    hrl(J(b, "joystick2"), M(d, SetDataFormat, &df_joy2_));
    GH(J(b, "null"), M(d, SetDataFormat, 0));
    tdf_copy(base);
    tdf_.dwSize = 0;
    hrl(J(b, "size0"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.dwSize = sizeof(DIDATAFORMAT) + 4;
    hrl(J(b, "size-big"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.dwSize = 24; // the 32-bit size
    hrl(J(b, "size-24"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.dwObjSize = 16; // the 32-bit size
    hrl(J(b, "objsize-16"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.dwObjSize = sizeof(DIOBJECTDATAFORMAT) + 4;
    hrl(J(b, "objsize-big"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.dwDataSize += 2;
    hrl(J(b, "datasize-not4"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.dwNumObjs = 0;
    hrl(J(b, "numobjs0"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.rgodf = 0;
    GH(J(b, "rgodf-null"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.dwFlags = DIDF_ABSAXIS | DIDF_RELAXIS;
    hrl(J(b, "abs-and-rel"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.dwFlags = 4;
    hrl(J(b, "flags-bad"), M(d, SetDataFormat, &tdf_));
    tdf_copy(base);
    tdf_.dwFlags = 0;
    hrl(J(b, "flags-0"), M(d, SetDataFormat, &tdf_));
    // Custom formats of a few objects.
    const GUID *g = mouse ? 0 : &g_key;
    DWORD t1 = mouse ? DIDFT_BUTTON | ANYI : DIDFT_BUTTON | DIDFT_MAKEINSTANCE(DIK_A);
    DWORD t2 = mouse ? DIDFT_BUTTON | ANYI : DIDFT_BUTTON | DIDFT_MAKEINSTANCE(DIK_B);
    set_obj(&tobjs_[0], g, 8, t1, 0);
    tdf_custom(DIDF_RELAXIS, 8, 1);
    hrl(J(b, "offset-beyond"), M(d, SetDataFormat, &tdf_));
    set_obj(&tobjs_[0], g, 7, t1, 0);
    tdf_custom(DIDF_RELAXIS, 8, 1);
    hrl(J(b, "offset-last-byte"), M(d, SetDataFormat, &tdf_));
    if (mouse) {
        set_obj(&tobjs_[0], &g_xaxis, 0, DIDFT_AXIS | ANYI, 0);
        set_obj(&tobjs_[1], &g_yaxis, 0, DIDFT_AXIS | ANYI, 0);
    } else {
        set_obj(&tobjs_[0], g, 0, t1, 0);
        set_obj(&tobjs_[1], g, 0, t2, 0);
    }
    tdf_custom(DIDF_RELAXIS, 8, 2);
    hrl(J(b, "overlap"), M(d, SetDataFormat, &tdf_));
    set_obj(&tobjs_[0], mouse ? &g_xaxis : 0, 1, (mouse ? 0 : OPT) | DIDFT_AXIS | ANYI, 0);
    tdf_custom(DIDF_RELAXIS, 8, 1);
    hrl(J(b, "axis-unaligned"), M(d, SetDataFormat, &tdf_));
    set_obj(&tobjs_[0], mouse ? &g_xaxis : 0, 4, (mouse ? 0 : OPT) | DIDFT_AXIS | ANYI, 0);
    tdf_custom(DIDF_RELAXIS, 8, 1);
    hrl(J(b, "axis-aligned"), M(d, SetDataFormat, &tdf_));
    if (mouse)
        set_obj(&tobjs_[0], &g_pov, 0, DIDFT_POV | ANYI, 0);
    else
        set_obj(&tobjs_[0], &g_xaxis, 0, DIDFT_AXIS | ANYI, 0);
    tdf_custom(DIDF_RELAXIS, 8, 1);
    hrl(J(b, "required-missing"), M(d, SetDataFormat, &tdf_));
    tobjs_[0].dwType |= OPT;
    hrl(J(b, "optional-missing"), M(d, SetDataFormat, &tdf_));
    set_obj(&tobjs_[0], g, 0, DIDFT_BUTTON | DIDFT_MAKEINSTANCE(0x3F0), 0);
    tdf_custom(DIDF_RELAXIS, 8, 1);
    hrl(J(b, "required-instance-missing"), M(d, SetDataFormat, &tdf_));
    // While acquired (the default cooperative level).
    hrl(J(b, "std"), M(d, SetDataFormat, base));
    hrl(J(b, "acquire-default-coop"), M(d, Acquire));
    hrl(J(b, "while-acquired"), M(d, SetDataFormat, base));
    DWORD ds = base->dwDataSize;
    state_bytes(J(b, "std-state"), d, ds);
    state_bytes(J(b, "std-state-smaller"), d, ds - 4);
    state_bytes(J(b, "std-state-larger"), d, ds + 4);
    if (mouse) {
        state_bytes(J(b, "std-state-mouse2-size"), d, sizeof(DIMOUSESTATE2));
    }
    hrl(J(b, "unacquire"), M(d, Unacquire));
    // The two custom formats of the brief.
    if (mouse) {
        set_obj(&tobjs_[0], 0, 0, DIDFT_BUTTON | ANYI, 0);
        set_obj(&tobjs_[1], 0, 1, DIDFT_BUTTON | ANYI, 0);
        set_obj(&tobjs_[2], 0, 4, DIDFT_AXIS | DIDFT_MAKEINSTANCE(1), 0);
        tdf_custom(DIDF_RELAXIS, 8, 3);
    } else {
        set_obj(&tobjs_[0], &g_key, 0, DIDFT_BUTTON | DIDFT_MAKEINSTANCE(DIK_A), 0);
        set_obj(&tobjs_[1], &g_key, 1, DIDFT_BUTTON | DIDFT_MAKEINSTANCE(DIK_B), 0);
        tdf_custom(DIDF_RELAXIS, 8, 2);
    }
    hrl(J(b, "custom"), M(d, SetDataFormat, &tdf_));
    {
        struct eo_ctx c = {J(b, "custom-obj"), 0};
        HRN(J(b, "custom-eo"), M(d, EnumObjects, eo_w, &c, DIDFT_ALL), c.n);
    }
    hrl(J(b, "custom-acquire"), M(d, Acquire));
    state_bytes(J(b, "custom-state"), d, 8);
    state_bytes(J(b, "custom-state-smaller"), d, 4);
    state_bytes(J(b, "custom-state-larger"), d, 12);
    hrl(J(b, "custom-unacquire"), M(d, Unacquire));
    obs(b, "release", urel(d));
}

static void family_format(void) {
    DI8 *di = mk8w("format");
    if (!di)
        return;
    format_kind(di, 0);
    format_kind(di, 1);
    urel(di);
}

// ------------------------------------------------------------ coop

#define FG_ DISCL_FOREGROUND
#define BG_ DISCL_BACKGROUND
#define EX_ DISCL_EXCLUSIVE
#define NE_ DISCL_NONEXCLUSIVE
#define NW_ DISCL_NOWINKEY

static const DWORD coops_[] = {0,         FG_,           BG_,           EX_,           NE_,          NW_,
                               FG_ | BG_, FG_ | EX_,     FG_ | NE_,     FG_ | NW_,     BG_ | EX_,    BG_ | NE_,
                               BG_ | NW_, EX_ | NE_,     EX_ | NW_,     NE_ | NW_,     FG_ | EX_ | NW_,
                               FG_ | NE_ | NW_,          BG_ | EX_ | NW_,              BG_ | NE_ | NW_,
                               FG_ | BG_ | EX_ | NE_,    FG_ | NE_ | 0x20};

/// "fg+ne+nowin" for a set of DISCL_* bits.
static const char *coop_name(DWORD f) {
    static char b[8][48];
    static unsigned k;
    char *s = b[k++ & 7];
    unsigned n = 0;
    static const DWORD bits[6] = {FG_, BG_, EX_, NE_, NW_, 0x20};
    static const char *const names[6] = {"fg", "bg", "ex", "ne", "nowin", "0x20"};
    for (int i = 0; i < 6; i++)
        if (f & bits[i]) {
            if (n)
                s[n++] = '+';
            for (const char *c = names[i]; *c; c++)
                s[n++] = *c;
        }
    if (!n)
        s[n++] = '0';
    s[n] = 0;
    return s;
}

static HANDLE tw_ready_, tw_quit_;
static HWND tw_;
static DWORD WINAPI tw_thread(void *a) {
    (void)a;
    tw_ = make_top(L"m9 dinput probe T", 100, 420, 200, 150);
    SetEvent(tw_ready_);
    DWORD end = GetTickCount() + 50000;
    MSG m;
    for (;;) {
        DWORD w = MsgWaitForMultipleObjects(1, &tw_quit_, FALSE, 1000, QS_ALLINPUT);
        if (w == WAIT_OBJECT_0 || (int)(end - GetTickCount()) <= 0)
            break;
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
            DispatchMessageW(&m);
    }
    DestroyWindow(tw_);
    return 0;
}

static void family_coop(void) {
    DI8 *di = mk8w("coop");
    if (!di)
        return;
    make_windows();
    HWND child = CreateWindowExW(0, L"M9DiW", L"", WS_CHILD | WS_VISIBLE, 10, 10, 100, 80, A_, 0, inst_, 0);
    HWND dead = make_top(L"m9 dinput probe D", 0, 0, 100, 100);
    DestroyWindow(dead);
    tw_ready_ = CreateEventW(0, TRUE, FALSE, 0);
    tw_quit_ = CreateEventW(0, TRUE, FALSE, 0);
    tw_ = 0;
    HANDLE tt = CreateThread(0, 0, tw_thread, 0, 0, 0);
    WaitForSingleObject(tw_ready_, 5000);
    obs_s("coop-foreground", "", wtag(GetForegroundWindow()));
    obs_s("coop-thread-window", "", tw_ ? "yes" : "no");
    obs_s("coop-dead-window", "", IsWindow(dead) ? "alive" : "gone");
    HWND hw[6] = {0, A_, child, tw_, dead, GetDesktopWindow()};
    static const char *const hn[6] = {"null", "top", "child", "thread", "destroyed", "desktop"};
    for (int mouse = 0; mouse < 2; mouse++) {
        const char *b = mouse ? "coop-mouse" : "coop-kbd";
        DEV *d = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
        if (!d)
            continue;
        M(d, SetDataFormat, mouse ? &df_mouse_ : &df_kbd_);
        for (int w = 0; w < 6; w++)
            for (unsigned f = 0; f < N(coops_); f++)
                hrl(J3(b, hn[w], coop_name(coops_[f])), M(d, SetCooperativeLevel, hw[w], coops_[f]));
        // Acquire, with A foreground and not.
        static const DWORD valid[] = {FG_ | NE_, FG_ | EX_, BG_ | NE_, BG_ | EX_, FG_ | NE_ | NW_, FG_ | EX_ | NW_,
                                      BG_ | NE_ | NW_, BG_ | EX_ | NW_};
        for (unsigned v = 0; v < N(valid); v++) {
            const char *c = J3(b, "acq", coop_name(valid[v]));
            HRESULT h = M(d, SetCooperativeLevel, A_, valid[v]);
            hrl(J(c, "set"), h);
            if (FAILED(h))
                continue;
            hrl(J(c, "fg"), M(d, Acquire));
            M(d, Unacquire);
            fg(B_);
            obs_s(J(c, "foreground"), "", wtag(GetForegroundWindow()));
            hrl(J(c, "notfg"), M(d, Acquire));
            M(d, Unacquire);
            fg(A_);
        }
        // Two devices of the same kind both exclusive (and a third
        // nonexclusive one).
        DEV *e = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
        DEV *f = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
        if (e && f) {
            M(e, SetDataFormat, mouse ? &df_mouse_ : &df_kbd_);
            M(f, SetDataFormat, mouse ? &df_mouse_ : &df_kbd_);
            M(d, SetCooperativeLevel, A_, FG_ | EX_);
            M(e, SetCooperativeLevel, A_, FG_ | EX_);
            M(f, SetCooperativeLevel, A_, FG_ | NE_);
            hrl(J(b, "two-ex-first"), M(d, Acquire));
            hrl(J(b, "two-ex-second"), M(e, Acquire));
            hrl(J(b, "two-ex-nonex-third"), M(f, Acquire));
            M(d, Unacquire);
            hrl(J(b, "two-ex-second-after-first-unacquired"), M(e, Acquire));
            M(e, Unacquire);
            M(f, Unacquire);
        }
        if (e)
            urel(e);
        if (f)
            urel(f);
        // Exclusive and background.
        hrl(J(b, "ex-bg-set"), M(d, SetCooperativeLevel, A_, BG_ | EX_));
        hrl(J(b, "ex-bg-acquire"), M(d, Acquire));
        hrl(J(b, "ex-bg-unacquire"), M(d, Unacquire));
        // Acquiring changes what SetCooperativeLevel answers?
        M(d, SetCooperativeLevel, A_, FG_ | NE_);
        M(d, Acquire);
        hrl(J(b, "set-while-acquired"), M(d, SetCooperativeLevel, A_, BG_ | NE_));
        M(d, Unacquire);
        obs(b, "release", urel(d));
    }
    SetEvent(tw_quit_);
    if (tt) {
        WaitForSingleObject(tt, 5000);
        CloseHandle(tt);
    }
    CloseHandle(tw_ready_);
    CloseHandle(tw_quit_);
    DestroyWindow(child);
    end_windows();
    urel(di);
}

// ------------------------------------------------------------ props

enum { PK_DW, PK_HEX, PK_RANGE, PK_CAL, PK_GP, PK_STR, PK_CP, PK_PTR };
static const struct {
    int id;
    const char *name;
    int kind;
} props_[] = {
    {1, "buffersize", PK_DW},      {2, "axismode", PK_DW},          {3, "granularity", PK_DW},
    {4, "range", PK_RANGE},        {5, "deadzone", PK_DW},          {6, "saturation", PK_DW},
    {7, "ffgain", PK_DW},          {8, "ffload", PK_DW},            {9, "autocenter", PK_DW},
    {10, "calibrationmode", PK_DW}, {11, "calibration", PK_CAL},    {12, "guidandpath", PK_GP},
    {13, "instancename", PK_STR},  {14, "productname", PK_STR},     {15, "joystickid", PK_DW},
    {16, "portdisplayname", PK_STR}, {17, "p17", PK_DW},            {18, "physicalrange", PK_RANGE},
    {19, "logicalrange", PK_RANGE}, {20, "keyname", PK_STR},        {21, "cpoints", PK_CP},
    {22, "appdata", PK_PTR},       {23, "scancode", PK_HEX},        {24, "vidpid", PK_HEX},
    {25, "username", PK_STR},      {26, "typename", PK_STR},        {27, "p27", PK_DW},
    {28, "p28", PK_DW},            {29, "p29", PK_DW},              {30, "p30", PK_DW},
    {31, "p31", PK_DW},
};

static DWORD psize(int kind) {
    switch (kind) {
    case PK_RANGE: return sizeof(DIPROPRANGE);
    case PK_CAL: return sizeof(DIPROPCAL);
    case PK_GP: return sizeof(DIPROPGUIDANDPATH);
    case PK_STR: return sizeof(DIPROPSTRING);
    case PK_CP: return sizeof(DIPROPCPOINTS);
    case PK_PTR: return sizeof(DIPROPPOINTER);
    }
    return sizeof(DIPROPDWORD);
}

static unsigned char pbuf_[sizeof(DIPROPGUIDANDPATH) + 64] __attribute__((aligned(16)));

static void put_l(LONG v) {
    if ((DWORD)v == 0xcccccccc)
        out("untouched");
    else
        dec(v);
}
static void put_dw(DWORD v, int hexa) {
    if (v == 0xcccccccc)
        out("untouched");
    else if (hexa)
        hex(v);
    else
        dec(v);
}
static void put_pval(int id, int kind) {
    switch (kind) {
    case PK_DW:
    case PK_HEX:
        put_dw(((DIPROPDWORD *)pbuf_)->dwData, kind == PK_HEX);
        break;
    case PK_RANGE: {
        DIPROPRANGE *r = (DIPROPRANGE *)pbuf_;
        put_l(r->lMin);
        out(",");
        put_l(r->lMax);
        break;
    }
    case PK_CAL: {
        DIPROPCAL *c = (DIPROPCAL *)pbuf_;
        put_l(c->lMin);
        out(",");
        put_l(c->lCenter);
        out(",");
        put_l(c->lMax);
        break;
    }
    case PK_GP: {
        DIPROPGUIDANDPATH *g = (DIPROPGUIDANDPATH *)pbuf_;
        out(gname(&g->guidClass));
        out(" ");
        put_path(g->wszPath, MAX_PATH);
        break;
    }
    case PK_STR: {
        DIPROPSTRING *s = (DIPROPSTRING *)pbuf_;
        if (id == 25) {
            out("len=");
            dec(s->wsz[0] == 0xcccc ? -1 : (long long)wlen_n(s->wsz, MAX_PATH));
        } else
            put_wn(s->wsz, MAX_PATH);
        break;
    }
    case PK_CP:
        put_dw(((DIPROPCPOINTS *)pbuf_)->dwCPointsNum, 0);
        break;
    case PK_PTR: {
        UINT_PTR u = ((DIPROPPOINTER *)pbuf_)->uData;
        if (u == (UINT_PTR)0xccccccccccccccccull)
            out("untouched");
        else
            hex(u);
        break;
    }
    }
}

static void phead(DWORD size, DWORD obj, DWORD how) {
    DIPROPHEADER *h = (DIPROPHEADER *)pbuf_;
    h->dwSize = size;
    h->dwHeaderSize = sizeof *h;
    h->dwObj = obj;
    h->dwHow = how;
}

static void prop_get(const char *name, DEV *d, unsigned p, DWORD obj, DWORD how) {
    fill(pbuf_, sizeof pbuf_, 0xcc);
    phead(psize(props_[p].kind), obj, how);
    HRESULT h = M(d, GetProperty, PROP(props_[p].id), (DIPROPHEADER *)pbuf_);
    head(name, "");
    hex((unsigned)h);
    if (SUCCEEDED(h)) {
        out(" ");
        put_pval(props_[p].id, props_[p].kind);
    }
    out("\n");
}

/// A plausible value for each property, set and read back.
static void prop_set(const char *name, DEV *d, unsigned p, DWORD obj, DWORD how) {
    int id = props_[p].id, kind = props_[p].kind;
    zero(pbuf_, sizeof pbuf_);
    phead(psize(kind), obj, how);
    switch (kind) {
    case PK_DW:
    case PK_HEX: {
        DWORD v = id == 1 ? 16 : id == 2 ? DIPROPAXISMODE_REL : id == 3 ? 1 : id == 5 ? 500 : id == 6 ? 9500
                  : id == 7 ? 10000 : id == 23 ? DIK_A : id == 24 ? 0x12345678 : 0;
        ((DIPROPDWORD *)pbuf_)->dwData = v;
        break;
    }
    case PK_RANGE:
        ((DIPROPRANGE *)pbuf_)->lMin = -1000;
        ((DIPROPRANGE *)pbuf_)->lMax = 1000;
        break;
    case PK_CAL:
        ((DIPROPCAL *)pbuf_)->lMin = -1000;
        ((DIPROPCAL *)pbuf_)->lMax = 1000;
        break;
    case PK_STR: {
        WCHAR *w = ((DIPROPSTRING *)pbuf_)->wsz;
        w[0] = 'm';
        w[1] = '9';
        break;
    }
    case PK_CP: {
        DIPROPCPOINTS *c = (DIPROPCPOINTS *)pbuf_;
        c->dwCPointsNum = 2;
        c->cp[1].lP = 10000;
        c->cp[1].dwLog = 10000;
        break;
    }
    case PK_PTR:
        ((DIPROPPOINTER *)pbuf_)->uData = 0x1234;
        break;
    }
    HRESULT h = M(d, SetProperty, PROP(id), (DIPROPHEADER *)pbuf_);
    hrl(J(name, "set"), h);
    prop_get(J(name, "after"), d, p, obj, how);
}

/// "pr-<dev>-<prop>-<how>-<phase>" for get, plus "-set" and "-after" for a
/// set and its read-back (run r3: r2's names were mangled).
static void props_state(const char *dev, const char *phase, DEV *d, int mouse, int set) {
    KEEP(dev);
    KEEP(phase);
    DWORD ofs = mouse ? DIMOFS_X : DIK_A, id = mouse ? mouse_x_id_ : kbd_a_id_;
    static const char *const hows[3] = {"dev", "ofs", "id"};
    DWORD objs[3] = {0, ofs, id}, how[3] = {DIPH_DEVICE, DIPH_BYOFFSET, DIPH_BYID};
    for (unsigned p = 0; p < N(props_); p++)
        for (int h = 0; h < 3; h++) {
            char name[160];
            const char *n = J4(J("pr", dev), props_[p].name, hows[h], phase);
            unsigned k = 0;
            for (; n[k] && k < 159; k++)
                name[k] = n[k];
            name[k] = 0;
            prop_get(name, d, p, objs[h], how[h]);
            if (set)
                prop_set(name, d, p, objs[h], how[h]);
        }
}

static void props_kind(DI8 *di, int mouse) {
    const char *b = mouse ? "pr-mouse" : "pr-kbd";
    DEV *d = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
    if (!d) {
        obs_s(b, "", "no-device");
        return;
    }
    // The object ids, from an enumeration (as the device family found them).
    struct eo_ctx c = {0, 0};
    M(d, EnumObjects, eo_w, &c, DIDFT_ALL);
    props_state(mouse ? "mouse" : "kbd", "pre", d, mouse, 0);
    hrl(J(b, "setformat"), M(d, SetDataFormat, mouse ? &df_mouse_ : &df_kbd_));
    props_state(mouse ? "mouse" : "kbd", "fmt", d, mouse, 1);
    hrl(J(b, "acquire"), M(d, Acquire));
    props_state(mouse ? "mouse" : "kbd", "acq", d, mouse, 1);
    hrl(J(b, "unacquire"), M(d, Unacquire));
    // Bad headers, on DIPROP_BUFFERSIZE.
    static const struct {
        const char *n;
        DWORD size, hsize, obj, how;
    } bad[] = {
        {"hdr0", sizeof(DIPROPDWORD), 0, 0, DIPH_DEVICE},
        {"hdr20", sizeof(DIPROPDWORD), 20, 0, DIPH_DEVICE},
        {"size-header-only", sizeof(DIPROPHEADER), sizeof(DIPROPHEADER), 0, DIPH_DEVICE},
        {"size-big", sizeof(DIPROPDWORD) + 4, sizeof(DIPROPHEADER), 0, DIPH_DEVICE},
        {"device-obj1", sizeof(DIPROPDWORD), sizeof(DIPROPHEADER), 1, DIPH_DEVICE},
        {"badhow", sizeof(DIPROPDWORD), sizeof(DIPROPHEADER), 0, 7},
    };
    for (unsigned i = 0; i < N(bad); i++) {
        fill(pbuf_, sizeof pbuf_, 0xcc);
        DIPROPHEADER *h = (DIPROPHEADER *)pbuf_;
        h->dwSize = bad[i].size;
        h->dwHeaderSize = bad[i].hsize;
        h->dwObj = bad[i].obj;
        h->dwHow = bad[i].how;
        hrl(J3(b, "bad-get", bad[i].n), M(d, GetProperty, PROP(1), h));
        ((DIPROPDWORD *)pbuf_)->dwData = 8;
        hrl(J3(b, "bad-set", bad[i].n), M(d, SetProperty, PROP(1), h));
    }
    GH(J(b, "bad-get-null"), M(d, GetProperty, PROP(1), 0));
    GH(J(b, "bad-set-null"), M(d, SetProperty, PROP(1), 0));
    {
        fill(pbuf_, sizeof pbuf_, 0xcc);
        phead(sizeof(DIPROPDWORD), 0, DIPH_DEVICE);
        GH(J(b, "get-real-guid"), M(d, GetProperty, &g_random, (DIPROPHEADER *)pbuf_));
        GH(J(b, "get-prop-0"), M(d, GetProperty, PROP(0), (DIPROPHEADER *)pbuf_));
        GH(J(b, "get-prop-0x20"), M(d, GetProperty, PROP(0x20), (DIPROPHEADER *)pbuf_));
    }
    // DIPROP_BUFFERSIZE values read back.
    static const DWORD bs[] = {0, 1, 4, 1000, 0xFFFFFFFF};
    for (unsigned i = 0; i < N(bs); i++) {
        DWORD v = 0;
        HRESULT s = setdw(d, 1, DIPH_DEVICE, 0, bs[i]);
        HRESULT g = getdw(d, 1, DIPH_DEVICE, 0, &v);
        head(J3(b, "buffersize", numx(bs[i])), "");
        hex((unsigned)s);
        out(" ");
        hex((unsigned)g);
        out(" ");
        put_dw(v, 0);
        out("\n");
    }
    if (mouse) {
        // Run r3: the wheel and button 0, then X and Z in absolute mode.
        unsigned gi = 2, ri = 3;
        prop_get("pr-mouse-z-granularity-ofs", d, gi, DIMOFS_Z, DIPH_BYOFFSET);
        prop_get("pr-mouse-z-range-ofs", d, ri, DIMOFS_Z, DIPH_BYOFFSET);
        prop_get("pr-mouse-b0-granularity-ofs", d, gi, DIMOFS_BUTTON0, DIPH_BYOFFSET);
        prop_get("pr-mouse-b0-range-ofs", d, ri, DIMOFS_BUTTON0, DIPH_BYOFFSET);
        hrl("pr-mouse-abs-set", setdw(d, 2, DIPH_DEVICE, 0, DIPROPAXISMODE_ABS));
        prop_get("pr-mouse-abs-axismode-dev", d, 1, 0, DIPH_DEVICE);
        prop_get("pr-mouse-abs-x-granularity-ofs", d, gi, DIMOFS_X, DIPH_BYOFFSET);
        prop_get("pr-mouse-abs-x-range-ofs", d, ri, DIMOFS_X, DIPH_BYOFFSET);
        prop_get("pr-mouse-abs-z-granularity-ofs", d, gi, DIMOFS_Z, DIPH_BYOFFSET);
        prop_get("pr-mouse-abs-z-range-ofs", d, ri, DIMOFS_Z, DIPH_BYOFFSET);
        struct eo_ctx c = {"pr-mouse-abs-eo-obj", 0};
        HRN("pr-mouse-abs-eo-all", M(d, EnumObjects, eo_w, &c, DIDFT_ALL), c.n);
        struct eo_ctx ca = {0, 0};
        HRN("pr-mouse-abs-eo-absaxis", M(d, EnumObjects, eo_w, &ca, DIDFT_ABSAXIS), ca.n);
        struct eo_ctx cr = {0, 0};
        HRN("pr-mouse-abs-eo-relaxis", M(d, EnumObjects, eo_w, &cr, DIDFT_RELAXIS), cr.n);
        hrl("pr-mouse-rel-set", setdw(d, 2, DIPH_DEVICE, 0, DIPROPAXISMODE_REL));
    }
    obs(b, "release", urel(d));
}

static void family_props(void) {
    DI8 *di = mk8w("props");
    if (!di)
        return;
    props_kind(di, 0);
    props_kind(di, 1);
    urel(di);
}

// ------------------------------------------------------------ moved (run r3)
// Custom formats that move objects away from their native offsets (as
// SDL's own format does): where EnumObjects, GetObjectInfo and properties
// by offset find them.

/// The keyboard format: DIK_A at 4, DIK_B at 9, 12 bytes. The mouse
/// format: button 0 at 0, X at 8, Y at 12, 16 bytes. Button 0 is the first
/// button of any instance, as in c_dfDIMouse: Windows numbers the mouse's
/// buttons from instance 3 (run r2, dwType 0x304).
static void set_moved(int mouse) {
    if (mouse) {
        set_obj(&tobjs_[0], 0, 0, DIDFT_BUTTON | ANYI, 0);
        set_obj(&tobjs_[1], &g_xaxis, 8, DIDFT_AXIS | ANYI, 0);
        set_obj(&tobjs_[2], &g_yaxis, 12, DIDFT_AXIS | ANYI, 0);
        tdf_custom(DIDF_RELAXIS, 16, 3);
    } else {
        set_obj(&tobjs_[0], &g_key, 4, DIDFT_BUTTON | DIDFT_MAKEINSTANCE(DIK_A), 0);
        set_obj(&tobjs_[1], &g_key, 9, DIDFT_BUTTON | DIDFT_MAKEINSTANCE(DIK_B), 0);
        tdf_custom(DIDF_RELAXIS, 12, 2);
    }
}

static const struct {
    const char *n;
    DWORD fofs, nofs;
} mv_kbd_[2] = {{"a", 4, DIK_A}, {"b", 9, DIK_B}}, mv_mouse_[3] = {{"b0", 0, 12}, {"x", 8, 0}, {"y", 12, 4}};

/// Is `o` one of the moved objects? Its tag, or 0. Button 0 is the first
/// button enumerated (`*button_seen` tracks it).
static const char *mv_tag(LPCDIDEVICEOBJECTINSTANCEW o, int mouse, int *button_seen) {
    if (mouse) {
        if (geq(&o->guidType, &g_xaxis))
            return "x";
        if (geq(&o->guidType, &g_yaxis))
            return "y";
        if ((o->dwType & DIDFT_BUTTON) && !*button_seen) {
            *button_seen = 1;
            return "b0";
        }
        return 0;
    }
    if (!geq(&o->guidType, &g_key))
        return 0;
    return DIDFT_GETINSTANCE(o->dwType) == DIK_A ? "a" : DIDFT_GETINSTANCE(o->dwType) == DIK_B ? "b" : 0;
}
struct mv_ctx {
    const char *line;
    int mouse, n, others, others_ffff;
    DWORD first_other_ofs;
    int button_seen;
};
static BOOL CALLBACK mv_eo(LPCDIDEVICEOBJECTINSTANCEW o, LPVOID r) {
    struct mv_ctx *c = (struct mv_ctx *)r;
    const char *t = mv_tag(o, c->mouse, &c->button_seen);
    if (t) {
        head(J(c->line, t), "");
        put_obj_w(o, o->dwSize);
        out("\n");
    } else {
        if (!c->others)
            c->first_other_ofs = o->dwOfs;
        c->others++;
        if (o->dwOfs == 0xFFFFFFFF)
            c->others_ffff++;
    }
    c->n++;
    return DIENUM_CONTINUE;
}
/// EnumObjects(DIDFT_ALL): the moved objects in full, then the others'
/// count, how many of them have dwOfs 0xFFFFFFFF, and the first one's dwOfs.
static void mv_enum(const char *b, DEV *d, int mouse) {
    KEEP(b);
    struct mv_ctx c = {J(b, "eo"), mouse, 0, 0, 0, 0, 0};
    HRESULT h = M(d, EnumObjects, mv_eo, &c, DIDFT_ALL);
    head(J(b, "eo-all"), "");
    hex((unsigned)h);
    out(" ");
    dec(c.n);
    out(" others=");
    dec(c.others);
    out(" others-ffffffff=");
    dec(c.others_ffff);
    out(" first-other-ofs=");
    dec(c.first_other_ofs);
    out("\n");
}

static unsigned pidx(int id) {
    for (unsigned i = 0; i < N(props_); i++)
        if (props_[i].id == id)
            return i;
    return 0;
}

static void moved_kind(DI8 *di, int mouse) {
    const char *b = mouse ? "mv-mouse" : "mv-kbd";
    DEV *d = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
    if (!d) {
        obs_s(b, "", "no-device");
        return;
    }
    set_moved(mouse);
    hrl(J(b, "setformat"), M(d, SetDataFormat, &tdf_));
    mv_enum(b, d, mouse);
    unsigned n = mouse ? 3 : 2;
    static const int kprops[] = {20, 23, 22}, mprops[] = {3, 4, 22};
    for (unsigned i = 0; i < n; i++) {
        const char *t = mouse ? mv_mouse_[i].n : mv_kbd_[i].n;
        DWORD fo = mouse ? mv_mouse_[i].fofs : mv_kbd_[i].fofs, no = mouse ? mv_mouse_[i].nofs : mv_kbd_[i].nofs;
        oi_line(J3(b, t, "oi-fmtofs"), d, sizeof(DIDEVICEOBJECTINSTANCEW), fo, DIPH_BYOFFSET);
        oi_line(J3(b, t, "oi-natofs"), d, sizeof(DIDEVICEOBJECTINSTANCEW), no, DIPH_BYOFFSET);
        for (unsigned k = 0; k < 3; k++) {
            unsigned pi = pidx(mouse ? mprops[k] : kprops[k]);
            prop_get(J4(b, t, props_[pi].name, "fmtofs"), d, pi, fo, DIPH_BYOFFSET);
            prop_get(J4(b, t, props_[pi].name, "natofs"), d, pi, no, DIPH_BYOFFSET);
        }
    }
    // APPDATA set through each offset of the first moved object, read back
    // through both and by id.
    {
        unsigned pi = pidx(22);
        const char *t = mouse ? mv_mouse_[0].n : mv_kbd_[0].n;
        DWORD fo = mouse ? mv_mouse_[0].fofs : mv_kbd_[0].fofs, no = mouse ? mv_mouse_[0].nofs : mv_kbd_[0].nofs;
        DIPROPPOINTER pp;
        zero(&pp, sizeof pp);
        pp.diph.dwSize = sizeof pp;
        pp.diph.dwHeaderSize = sizeof pp.diph;
        pp.diph.dwHow = DIPH_BYOFFSET;
        pp.diph.dwObj = fo;
        pp.uData = 0xA1;
        hrl(J3(b, t, "appdata-set-fmtofs"), M(d, SetProperty, PROP(22), &pp.diph));
        prop_get(J3(b, t, "appdata-after-fmtset-fmtofs"), d, pi, fo, DIPH_BYOFFSET);
        prop_get(J3(b, t, "appdata-after-fmtset-natofs"), d, pi, no, DIPH_BYOFFSET);
        pp.diph.dwObj = no;
        pp.uData = 0xB2;
        hrl(J3(b, t, "appdata-set-natofs"), M(d, SetProperty, PROP(22), &pp.diph));
        prop_get(J3(b, t, "appdata-after-natset-fmtofs"), d, pi, fo, DIPH_BYOFFSET);
        prop_get(J3(b, t, "appdata-after-natset-natofs"), d, pi, no, DIPH_BYOFFSET);
    }
    // An object absent from the format, by its native offset (the mouse's
    // button 1 at 13, which no moved object uses).
    oi_line(J(b, "absent-oi-natofs"), d, sizeof(DIDEVICEOBJECTINSTANCEW), mouse ? 13 : DIK_C, DIPH_BYOFFSET);
    // Acquired (the default cooperative level): the state's size checks.
    hrl(J(b, "acquire"), M(d, Acquire));
    state_bytes(J(b, "state"), d, mouse ? 16 : 12);
    state_bytes(J(b, "state-native-size"), d, mouse ? sizeof(DIMOUSESTATE) : 256);
    hrl(J(b, "unacquire"), M(d, Unacquire));
    obs(b, "release", urel(d));
}

static void family_moved(void) {
    DI8 *di = mk8w("moved");
    if (!di)
        return;
    moved_kind(di, 0);
    moved_kind(di, 1);
    urel(di);
}

// ------------------------------------------------------------ legacy-objects (run r3)
// The objects of DirectX 3 (0x0300) and DirectX 7 (0x0700) keyboards
// against the DirectInput 8 keyboard's: only the differences print, and
// the 128th object.

static DWORD lo_ref_[300];
static unsigned lo_nref_;
static BOOL CALLBACK lo_ref_cb(LPCDIDEVICEOBJECTINSTANCEW o, LPVOID r) {
    (void)r;
    if (lo_nref_ < N(lo_ref_))
        lo_ref_[lo_nref_++] = o->dwType;
    return DIENUM_CONTINUE;
}
struct lo_ctx {
    const char *b;
    int n;
    DWORD seen[300];
};
static BOOL CALLBACK lo_cb(LPCDIDEVICEOBJECTINSTANCEW o, LPVOID r) {
    struct lo_ctx *c = (struct lo_ctx *)r;
    int found = 0;
    for (unsigned i = 0; i < lo_nref_; i++)
        if (lo_ref_[i] == o->dwType)
            found = 1;
    if (c->n == 127) {
        head(J(c->b, "obj-127"), "");
        out(found ? "in-di8 " : "not-in-di8 ");
        put_obj_w(o, o->dwSize);
        out("\n");
    }
    if (!found) {
        head(J(c->b, "extra"), num(c->n));
        put_obj_w(o, o->dwSize);
        out("\n");
    }
    if (c->n < 300)
        c->seen[c->n] = o->dwType;
    c->n++;
    return DIENUM_CONTINUE;
}
static void lo_compare(const char *b, DEV *d) {
    KEEP(b);
    static struct lo_ctx c;
    zero(&c, sizeof c);
    c.b = b;
    HRESULT h = M(d, EnumObjects, lo_cb, &c, DIDFT_ALL);
    HRN(J(b, "count"), h, c.n);
    head(J(b, "missing"), "");
    for (unsigned i = 0; i < lo_nref_; i++) {
        int found = 0;
        for (int k = 0; k < c.n && k < 300; k++)
            if (c.seen[k] == lo_ref_[i])
                found = 1;
        if (!found) {
            hex(lo_ref_[i]);
            out(" ");
        }
    }
    out("end\n");
    // Same order for the objects both have?
    unsigned a = 0, k = 0;
    int same = 1;
    while (a < lo_nref_ && k < (unsigned)c.n && k < 300) {
        int in_ref = 0;
        for (unsigned i = 0; i < lo_nref_; i++)
            if (lo_ref_[i] == c.seen[k])
                in_ref = 1;
        if (!in_ref) {
            k++;
            continue;
        }
        if (c.seen[k] != lo_ref_[a]) {
            int in_c = 0;
            for (int j = 0; j < c.n && j < 300; j++)
                if (c.seen[j] == lo_ref_[a])
                    in_c = 1;
            if (!in_c) {
                a++;
                continue;
            }
            same = 0;
            break;
        }
        a++;
        k++;
    }
    obs_s(J(b, "order"), "", same ? "same" : "differs");
}

static void family_legacy_objects(void) {
    DI8 *di = mk8w("legacy-objects");
    if (!di)
        return;
    DEV *k8 = mkdev(di, &g_syskbd);
    lo_nref_ = 0;
    if (k8) {
        M(k8, EnumObjects, lo_ref_cb, 0, DIDFT_ALL);
        obs("lo8-count", "", lo_nref_);
        urel(k8);
    }
    urel(di);
    IDirectInputW *w = PAT;
    HRESULT h = dicw(inst_, 0x0300, &w, 0);
    if (SUCCEEDED(h) && live(w)) {
        DEV *d = PAT;
        if (SUCCEEDED(M(w, CreateDevice, &g_syskbd, (IDirectInputDeviceW **)&d, 0)) && live(d)) {
            lo_compare("lo3", d);
            urel(d);
        }
        urel(w);
    } else
        hrl("lo3-skipped", h);
    IDirectInput7W *d7 = PAT;
    h = dicex(inst_, 0x0700, &g_iid_di7w, &d7, 0);
    if (SUCCEEDED(h) && live(d7)) {
        DEV *d = PAT;
        if (SUCCEEDED(M(d7, CreateDeviceEx, &g_syskbd, &g_iid_dev7w, (void **)&d, 0)) && live(d)) {
            lo_compare("lo7", d);
            urel(d);
        }
        urel(d7);
    } else
        hrl("lo7-skipped", h);
}

// ------------------------------------------------------------ si-check

static void family_si_check(void) {
    make_windows();
    obs_s("sic-foreground", "", wtag(GetForegroundWindow()));
    cnt_reset();
    SetLastError(0);
    int r = key(KC, 0, 0);
    obs2("sic-send-key", "", r, GetLastError());
    pump_w(100);
    key(KC, 1, 0);
    pump_w(200);
    int keydowns = cnt_[0][C_KEYDOWN];
    obs("sic-keydown-a", "", keydowns);
    cursor_to(180, 140);
    pump_w(100);
    cnt_reset();
    SetLastError(0);
    UINT m = send_mouse(MOUSEEVENTF_MOVE, 0, 4, 3);
    obs2("sic-send-move", "", m, GetLastError());
    pump_w(200);
    obs("sic-move-a", "", cnt_[0][C_MOVE]);
    si_ok_ = r == 1 && m == 1 && keydowns > 0 && cnt_[0][C_MOVE] > 0 && GetForegroundWindow() == A_;
    obs("sic-ok", "", si_ok_);
    end_windows();
}

// ------------------------------------------------------------ data

static DWORD t0_, t1_;
static void tstart(void) {
    t0_ = GetTickCount();
}
static void tstop(void) {
    t1_ = GetTickCount();
}

static void family_data_keyboard(void) {
    DI8 *di = mk8w("data-keyboard");
    if (!di)
        return;
    make_windows();
    DEV *k = setup_dev("dk", di, 0, A_, FG_ | NE_, 8);
    if (!k)
        goto done;
    hrl("dk-acquire", M(k, Acquire));
    pump_w(100);
    flush_line("dk-flush", k, 0);
    seq_have_ = 0;
    // Immediate data: held and released.
    tstart();
    key(KA, 0, 0);
    pump_w(150);
    kstate("dk-state-a-held", k, DIK_A);
    key(KA, 1, 0);
    pump_w(150);
    kstate("dk-state-a-released", k, DIK_A);
    tstop();
    // Buffered: peek, then read.
    {
        DWORD n1 = read_ev("dk-peek", k, sizeof(DIDEVICEOBJECTDATA), DIGDD_PEEK, 32, 0, t0_, t1_);
        DWORD s1 = ((DWORD *)evbuf_)[3];
        seq_have_ = 0;
        DWORD n2 = READ_KB("dk-read", k, t0_, t1_);
        DWORD s2 = ((DWORD *)evbuf_)[3];
        obs_s("dk-peek-kept", "", n1 == n2 && s1 == s2 ? "yes" : "no");
        READ_KB("dk-read-empty", k, t0_, t1_);
    }
    // A null buffer with INFINITE: peek, then flush.
    tap(KB, 0);
    pump_w(150);
    flush_line("dk-null-peek", k, DIGDD_PEEK);
    flush_line("dk-null-flush", k, 0);
    READ_KB("dk-after-flush", k, 0, 0);
    {
        DWORD n = 1;
        GH("dk-null-count1", M(k, GetDeviceData, sizeof(DIDEVICEOBJECTDATA), 0, &n, 0));
        obs("dk-null-count1-n", "", n);
    }
    // Record sizes: DirectX 3 (16), 32-bit (20), current (24).
    tstart();
    tap(KC, 0);
    pump_w(150);
    tstop();
    read_ev("dk-cb16", k, 16, DIGDD_PEEK, 32, 0, t0_, t1_);
    read_ev("dk-cb20", k, 20, DIGDD_PEEK, 32, 0, t0_, t1_);
    read_ev("dk-cb32", k, 32, DIGDD_PEEK, 32, 0, t0_, t1_);
    read_ev("dk-cb0", k, 0, DIGDD_PEEK, 32, 0, t0_, t1_);
    read_ev("dk-cb24", k, 24, 0, 32, 0, t0_, t1_);
    // A count smaller than the buffer's content.
    tap(KA, 0);
    pump_w(150);
    read_ev("dk-count1", k, sizeof(DIDEVICEOBJECTDATA), 0, 1, 0, 0, 0);
    READ_KB("dk-count1-rest", k, 0, 0);
    // A key held 700 ms: auto-repeat?
    tstart();
    key(KA, 0, 0);
    pump_w(700);
    key(KA, 1, 0);
    pump_w(150);
    tstop();
    READ_KB("dk-hold", k, t0_, t1_);
    // Right Ctrl, Left Shift, the scan-code-only and vk-only injections.
    tstart();
    tap(KRC, 0);
    pump_w(150);
    tstop();
    READ_KB("dk-rctrl", k, t0_, t1_);
    tap(KRC, 1);
    pump_w(150);
    READ_KB("dk-rctrl-scan", k, 0, 0);
    tap(KRC, 2);
    pump_w(150);
    READ_KB("dk-rctrl-vk", k, 0, 0);
    tap(KLS, 0);
    pump_w(150);
    READ_KB("dk-lshift", k, 0, 0);
    tap(KB, 1);
    pump_w(150);
    READ_KB("dk-b-scan", k, 0, 0);
    tap(KC, 2);
    pump_w(150);
    READ_KB("dk-c-vk", k, 0, 0);
    obs("dk-wm-keydown", "", cnt_[0][C_KEYDOWN]);
    // DIGDD_PEEK with a count of 0 while records wait (run r3).
    tap(KA, 0);
    pump_w(150);
    read_ev("dk-peek-count0", k, sizeof(DIDEVICEOBJECTDATA), DIGDD_PEEK, 0, 0, 0, 0);
    read_ev("dk-count0", k, sizeof(DIDEVICEOBJECTDATA), 0, 0, 0, 0, 0);
    READ_KB("dk-count0-rest", k, 0, 0);
    hrl("dk-unacquire", M(k, Unacquire));
    obs("dk-release", "", urel(k));
done:
    end_windows();
    urel(di);
}

static void family_data_overflow(void) {
    DI8 *di = mk8w("data-overflow");
    if (!di)
        return;
    make_windows();
    DEV *k = setup_dev("do", di, 0, A_, FG_ | NE_, 4);
    if (!k)
        goto done;
    hrl("do-acquire", M(k, Acquire));
    pump_w(100);
    flush_quiet(k);
    seq_have_ = 0;
    for (int round = 0; round < 2; round++) {
        tap(KA, 0);
        pump_w(30);
        tap(KB, 0);
        pump_w(30);
        tap(KC, 0);
        pump_w(200);
        if (round == 0) {
            read_ev("do-read", k, sizeof(DIDEVICEOBJECTDATA), 0, 16, 0, 0, 0);
            read_ev("do-next", k, sizeof(DIDEVICEOBJECTDATA), 0, 16, 0, 0, 0);
        } else {
            read_ev("do-peek", k, sizeof(DIDEVICEOBJECTDATA), DIGDD_PEEK, 16, 0, 0, 0);
            read_ev("do-read2", k, sizeof(DIDEVICEOBJECTDATA), 0, 16, 0, 0, 0);
            read_ev("do-next2", k, sizeof(DIDEVICEOBJECTDATA), 0, 16, 0, 0, 0);
        }
    }
    // Overflow seen by the immediate state? And by a null-buffer flush.
    tap(KA, 0);
    pump_w(30);
    tap(KB, 0);
    pump_w(30);
    tap(KC, 0);
    pump_w(200);
    flush_line("do-null-flush", k, 0);
    flush_line("do-null-flush-again", k, 0);
    // Unbuffered (BUFFERSIZE 0).
    M(k, Unacquire);
    hrl("do-buffersize0", setdw(k, 1, DIPH_DEVICE, 0, 0));
    hrl("do-buffersize0-acquire", M(k, Acquire));
    tap(KA, 0);
    pump_w(150);
    read_ev("do-unbuffered", k, sizeof(DIDEVICEOBJECTDATA), 0, 16, 0, 0, 0);
    hrl("do-unacquire", M(k, Unacquire));
    // Capacity (run r3): BUFFERSIZE N with N + 2 key events (A down, A up,
    // B down, ...); a key left down by an odd count is released afterwards.
    static const DWORD caps[] = {1, 2, 3, 8};
    for (unsigned c = 0; c < N(caps); c++) {
        char b[32];
        const char *t = J("do-cap", num(caps[c]));
        unsigned q = 0;
        for (; t[q] && q < 31; q++)
            b[q] = t[q];
        b[q] = 0;
        M(k, Unacquire);
        hrl(J(b, "set"), setdw(k, 1, DIPH_DEVICE, 0, caps[c]));
        hrl(J(b, "acquire"), M(k, Acquire));
        pump_w(50);
        flush_quiet(k);
        DWORD events = caps[c] + 2;
        int last = -1;
        for (DWORD i = 0; i < events; i++) {
            last = (int)((i / 2) % 3);
            key(last, (int)(i % 2), 0);
            pump_w(30);
        }
        pump_w(200);
        obs(b, "sent", events);
        read_ev(J(b, "read"), k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        read_ev(J(b, "next"), k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        if (last >= 0 && kheld_[last]) {
            key(last, 1, 0);
            pump_w(100);
            flush_quiet(k);
        }
    }
    M(k, Unacquire);
    urel(k);
done:
    end_windows();
    urel(di);
}

struct sev {
    int mouse;
    DWORD seq;
};

static void family_data_mouse(void) {
    DI8 *di = mk8w("data-mouse");
    if (!di)
        return;
    make_windows();
    DEV *m = setup_dev("dm", di, 1, A_, FG_ | NE_, 16);
    if (!m)
        goto done;
    hrl("dm-acquire", M(m, Acquire));
    cursor_to(180, 140);
    pump_w(100);
    mstate("dm-start", m);
    flush_quiet(m);
    seq_have_ = 0;
    // A relative move.
    tstart();
    send_mouse(MOUSEEVENTF_MOVE, 0, 4, 3);
    pump_w(150);
    tstop();
    mstate("dm-rel-state", m);
    mstate("dm-rel-state-again", m);
    READ_MS("dm-rel-events", m, t0_, t1_);
    // Two moves without a read.
    cursor_to(180, 140);
    mstate("dm-two-before", m);
    flush_quiet(m);
    send_mouse(MOUSEEVENTF_MOVE, 0, 2, 0);
    pump_w(60);
    send_mouse(MOUSEEVENTF_MOVE, 0, 3, 0);
    pump_w(150);
    mstate("dm-two-state", m);
    READ_MS("dm-two-events", m, 0, 0);
    // Absolute axis mode.
    hrl("dm-abs-unacquire", M(m, Unacquire));
    hrl("dm-abs-set", setdw(m, 2, DIPH_DEVICE, 0, DIPROPAXISMODE_ABS));
    {
        DWORD v = 0;
        HRESULT h = getdw(m, 2, DIPH_DEVICE, 0, &v);
        head("dm-abs-get", "");
        hex((unsigned)h);
        out(" ");
        put_dw(v, 0);
        out("\n");
    }
    hrl("dm-abs-acquire", M(m, Acquire));
    cursor_to(180, 140);
    flush_quiet(m);
    mstate("dm-abs-before", m);
    LONG x0 = ms_.lX, y0 = ms_.lY;
    {
        POINT c = cursor();
        head("dm-abs-before-vs-cursor", "");
        out(x0 == c.x && y0 == c.y ? "same" : "other");
        out("\n");
    }
    send_mouse(MOUSEEVENTF_MOVE, 0, 4, 3);
    pump_w(150);
    mstate("dm-abs-after", m);
    head("dm-abs-delta", "");
    dec(ms_.lX - x0);
    out(" ");
    dec(ms_.lY - y0);
    out("\n");
    {
        DWORD n = read_ev("dm-abs-events", m, sizeof(DIDEVICEOBJECTDATA), 0, 32, 1, 0, 0);
        head("dm-abs-events-minus-before", "");
        for (DWORD i = 0; i < n && i < 32; i++) {
            const DWORD *e = (const DWORD *)(evbuf_ + i * sizeof(DIDEVICEOBJECTDATA));
            out(mofs(e[0]));
            out(":");
            dec(e[0] == 0 ? (LONG)e[1] - x0 : e[0] == 4 ? (LONG)e[1] - y0 : (LONG)e[1]);
            out(" ");
        }
        out("\n");
    }
    M(m, Unacquire);
    hrl("dm-rel-set", setdw(m, 2, DIPH_DEVICE, 0, DIPROPAXISMODE_REL));
    hrl("dm-rel-acquire", M(m, Acquire));
    // The wheel.
    cursor_to(180, 140);
    mstate("dm-wheel-before", m);
    flush_quiet(m);
    send_mouse(MOUSEEVENTF_WHEEL, WHEEL_DELTA, 0, 0);
    pump_w(150);
    mstate("dm-wheel-state", m);
    READ_MS("dm-wheel-events", m, 0, 0);
    obs("dm-wm-wheel", "", cnt_[0][C_WHEEL]);
    // Left and right buttons.
    for (int b = 0; b < 2; b++) {
        const char *n = b ? "dm-right" : "dm-left";
        cursor_to(180, 140);
        flush_quiet(m);
        send_mouse(b ? MOUSEEVENTF_RIGHTDOWN : MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
        pump_w(150);
        mstate(J(n, "down-state"), m);
        send_mouse(b ? MOUSEEVENTF_RIGHTUP : MOUSEEVENTF_LEFTUP, 0, 0, 0);
        pump_w(150);
        mstate(J(n, "up-state"), m);
        READ_MS(J(n, "events"), m, 0, 0);
    }
    // An absolute injected move.
    cursor_to(180, 140);
    mstate("dm-absinj-before", m);
    flush_quiet(m);
    {
        POINT o = origin(A_);
        POINT p = {o.x + 200, o.y + 150};
        send_abs(p);
    }
    pump_w(150);
    mstate("dm-absinj-state", m);
    READ_MS("dm-absinj-events", m, 0, 0);
    // Keyboard and mouse sequence numbers: one counter?
    {
        DEV *k = setup_dev("dm-kbd", di, 0, A_, FG_ | NE_, 16);
        if (k) {
            M(k, Acquire);
            cursor_to(180, 140);
            pump_w(50);
            flush_quiet(k);
            flush_quiet(m);
            key(KA, 0, 0);
            pump_w(60);
            send_mouse(MOUSEEVENTF_MOVE, 0, 3, 0);
            pump_w(60);
            key(KA, 1, 0);
            pump_w(60);
            send_mouse(MOUSEEVENTF_MOVE, 0, 0, 3);
            pump_w(150);
            static struct sev all[64];
            unsigned na = 0;
            for (int dev = 0; dev < 2; dev++) {
                fill(evbuf_, sizeof evbuf_, 0xcc);
                DWORD n = 32;
                HRESULT h = M(dev ? m : k, GetDeviceData, sizeof(DIDEVICEOBJECTDATA), (LPDIDEVICEOBJECTDATA)evbuf_, &n, 0);
                HRN(dev ? "dm-interleave-mouse" : "dm-interleave-kbd", h, n);
                for (DWORD i = 0; SUCCEEDED(h) && i < n && i < 32 && na < 64; i++) {
                    all[na].mouse = dev;
                    all[na].seq = ((DWORD *)(evbuf_ + i * sizeof(DIDEVICEOBJECTDATA)))[3];
                    na++;
                }
            }
            for (unsigned i = 1; i < na; i++)
                for (unsigned j = i; j > 0 && (int)(all[j].seq - all[j - 1].seq) < 0; j--) {
                    struct sev t = all[j];
                    all[j] = all[j - 1];
                    all[j - 1] = t;
                }
            head("dm-interleave", "");
            for (unsigned i = 0; i < na; i++) {
                out(all[i].mouse ? "m+" : "k+");
                dec(all[i].seq - all[0].seq);
                out(" ");
            }
            out("\n");
            M(k, Unacquire);
            urel(k);
        }
    }
    hrl("dm-unacquire", M(m, Unacquire));
    urel(m);
done:
    end_windows();
    urel(di);
}

static void family_data_notify(void) {
    DI8 *di = mk8w("data-notify");
    if (!di)
        return;
    make_windows();
    DEV *k = setup_dev("dn", di, 0, A_, FG_ | NE_, 8);
    if (!k)
        goto done;
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0), ev2 = CreateEventW(0, TRUE, FALSE, 0);
    hrl("dn-set", M(k, SetEventNotification, ev));
    hrl("dn-set-same-again", M(k, SetEventNotification, ev));
    obs("dn-signalled-by-set", "", WaitForSingleObject(ev, 0));
    hrl("dn-acquire", M(k, Acquire));
    obs("dn-signalled-by-acquire", "", wait_pump(ev, 100));
    flush_quiet(k);
    key(KA, 0, 0);
    obs("dn-wait-down", "", wait_pump(ev, 500));
    obs("dn-wait-again", "", wait_pump(ev, 100));
    key(KA, 1, 0);
    obs("dn-wait-up", "", wait_pump(ev, 500));
    flush_quiet(k);
    hrl("dn-set-other-acquired", M(k, SetEventNotification, ev2));
    hrl("dn-set-null-acquired", M(k, SetEventNotification, 0));
    hrl("dn-unacquire", M(k, Unacquire));
    obs("dn-wait-after-unacquire", "", WaitForSingleObject(ev, 0));
    hrl("dn-set-manual", M(k, SetEventNotification, ev2));
    hrl("dn-acquire-manual", M(k, Acquire));
    ResetEvent(ev2);
    tap(KB, 0);
    obs("dn-wait-manual", "", wait_pump(ev2, 500));
    M(k, Unacquire);
    hrl("dn-clear", M(k, SetEventNotification, 0));
    hrl("dn-clear-again", M(k, SetEventNotification, 0));
    hrl("dn-set-bogus-handle", M(k, SetEventNotification, (HANDLE)(ULONG_PTR)0x1234));
    M(k, SetEventNotification, 0);
    ResetEvent(ev);
    ResetEvent(ev2);
    hrl("dn-acquire-cleared", M(k, Acquire));
    tap(KB, 0);
    obs("dn-wait-cleared", "", wait_pump(ev, 300));
    obs("dn-wait-cleared-manual", "", wait_pump(ev2, 50));
    M(k, Unacquire);
    urel(k);
    CloseHandle(ev);
    CloseHandle(ev2);
done:
    end_windows();
    urel(di);
}

static void family_data_focus(void) {
    DI8 *di = mk8w("data-focus");
    if (!di)
        return;
    make_windows();
    DEV *kf = setup_dev("df-fg", di, 0, A_, FG_ | NE_, 8);
    DEV *kb = setup_dev("df-bg", di, 0, A_, BG_ | NE_, 8);
    if (!kf || !kb)
        goto done;
    hrl("df-fg-acquire", M(kf, Acquire));
    hrl("df-bg-acquire", M(kb, Acquire));
    pump_w(100);
    flush_quiet(kf);
    flush_quiet(kb);
    seq_have_ = 0;
    // A key while A is foreground: the foreground device keeps it unread.
    tap(KA, 0);
    pump_w(150);
    READ_KB("df-bg-read-a-fg", kb, 0, 0);
    // B foreground.
    fg(B_);
    obs_s("df-foreground", "", wtag(GetForegroundWindow()));
    read_ev("df-fg-read-after-switch", kf, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
    kstate("df-fg-state-after-switch", kf, DIK_A);
    read_ev("df-fg-read-again", kf, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
    hrl("df-fg-acquire-not-fg", M(kf, Acquire));
    tap(KC, 0);
    pump_w(150);
    READ_KB("df-bg-read-b-fg", kb, 0, 0);
    kstate("df-bg-state-b-fg", kb, DIK_C);
    // A again, after a key held in A, then the switch.
    fg(A_);
    obs_s("df-foreground-back", "", wtag(GetForegroundWindow()));
    read_ev("df-fg-read-back", kf, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
    hrl("df-fg-reacquire", M(kf, Acquire));
    READ_KB("df-fg-read-reacquired", kf, 0, 0);
    // Is a buffer filled before a loss flushed by the reacquire?
    tap(KB, 0);
    pump_w(150);
    fg(B_);
    fg(A_);
    hrl("df-fg-reacquire-2", M(kf, Acquire));
    READ_KB("df-fg-read-after-loss", kf, 0, 0);
    READ_KB("df-bg-read-final", kb, 0, 0);
    M(kf, Unacquire);
    M(kb, Unacquire);
done:
    if (kf)
        urel(kf);
    if (kb)
        urel(kb);
    end_windows();
    urel(di);
}

static const char *clip_rel(void) {
    RECT c, cl, wr;
    zero(&c, sizeof c);
    GetClipCursor(&c);
    int vx = GetSystemMetrics(SM_XVIRTUALSCREEN), vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
    int vw = GetSystemMetrics(SM_CXVIRTUALSCREEN), vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    int sw = GetSystemMetrics(SM_CXSCREEN), sh = GetSystemMetrics(SM_CYSCREEN);
    GetClientRect(A_, &cl);
    POINT o = origin(A_);
    cl.left += o.x;
    cl.right += o.x;
    cl.top += o.y;
    cl.bottom += o.y;
    GetWindowRect(A_, &wr);
#define REQ(a, l, t, r, b) ((a).left == (l) && (a).top == (t) && (a).right == (r) && (a).bottom == (b))
    if (REQ(c, vx, vy, vx + vw, vy + vh) || REQ(c, 0, 0, sw, sh))
        return "none";
    if (REQ(c, cl.left, cl.top, cl.right, cl.bottom))
        return "client";
    if (REQ(c, wr.left, wr.top, wr.right, wr.bottom))
        return "window";
    if (c.left >= wr.left && c.top >= wr.top && c.right <= wr.right && c.bottom <= wr.bottom)
        return "inside-window";
    return "other";
#undef REQ
}
static void cursor_line(const char *name) {
    CURSORINFO ci;
    zero(&ci, sizeof ci);
    ci.cbSize = sizeof ci;
    BOOL ok = GetCursorInfo(&ci);
    head(name, "");
    out("cursor-flags=");
    if (ok)
        hex(ci.flags);
    else
        out("error");
    out(" clip=");
    out(clip_rel());
    out("\n");
}
/// A move and a left click at the cursor; then the counts at A.
static void mouse_probe_msgs(const char *name) {
    cnt_reset();
    send_mouse(MOUSEEVENTF_MOVE, 0, 3, 2);
    pump_w(100);
    send_mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
    pump_w(60);
    send_mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    pump_w(150);
    head(name, "");
    out("move=");
    dec(cnt_[0][C_MOVE]);
    out(" ldown=");
    dec(cnt_[0][C_LDOWN]);
    out(" lup=");
    dec(cnt_[0][C_LUP]);
    out("\n");
}
static void key_probe_msgs(const char *name) {
    cnt_reset();
    tap(KA, 0);
    pump_w(150);
    head(name, "");
    out("keydown=");
    dec(cnt_[0][C_KEYDOWN]);
    out(" keyup=");
    dec(cnt_[0][C_KEYUP]);
    out(" char=");
    dec(cnt_[0][C_CHAR]);
    out("\n");
}

/// Screen point `c` against A's window-rect and client-rect centres and
/// `before` (the point before the acquire): "window-centre",
/// "client-centre", "before", or "other" with its offset from the
/// window-rect centre (run r3).
static void cursor_rel_line(const char *name, POINT c, POINT before) {
    RECT wr, cl;
    GetWindowRect(A_, &wr);
    GetClientRect(A_, &cl);
    POINT o = origin(A_);
    POINT wc = {(wr.left + wr.right) / 2, (wr.top + wr.bottom) / 2};
    POINT cc = {o.x + (cl.left + cl.right) / 2, o.y + (cl.top + cl.bottom) / 2};
    head(name, "");
    if (c.x == wc.x && c.y == wc.y)
        out("window-centre");
    else if (c.x == cc.x && c.y == cc.y)
        out("client-centre");
    else if (c.x == before.x && c.y == before.y)
        out("before");
    else {
        out("other ");
        dec(c.x - wc.x);
        out(",");
        dec(c.y - wc.y);
    }
    out(c.x == before.x && c.y == before.y ? " is-before" : " not-before");
    out("\n");
}

static void family_data_exclusive(void) {
    DI8 *di = mk8w("data-exclusive");
    if (!di)
        return;
    make_windows();
    // The mouse, exclusive and foreground.
    DEV *m = setup_dev("dx-mouse", di, 1, A_, FG_ | EX_, 16);
    if (m) {
        cursor_to(180, 140);
        cursor_line("dx-mouse-before");
        mouse_probe_msgs("dx-mouse-msgs-before");
        cursor_to(180, 140);
        POINT before = cursor();
        hrl("dx-mouse-acquire", M(m, Acquire));
        pump_w(200);
        cursor_line("dx-mouse-acquired");
        POINT at_acquire = cursor();
        cursor_rel_line("dx-mouse-acquired-cursor-rel", at_acquire, before);
        {
            POINT c = cursor();
            POINT o = origin(A_);
            head("dx-mouse-acquired-cursor", "");
            dec(c.x - o.x);
            out(",");
            dec(c.y - o.y);
            out("\n");
        }
        flush_quiet(m);
        mouse_probe_msgs("dx-mouse-msgs-acquired");
        READ_MS("dx-mouse-events", m, 0, 0);
        // Another device object of the same kind.
        DEV *m2 = setup_dev("dx-mouse2", di, 1, A_, FG_ | EX_, 16);
        if (m2) {
            hrl("dx-mouse2-acquire", M(m2, Acquire));
            M(m2, Unacquire);
            M(m2, SetCooperativeLevel, A_, FG_ | NE_);
            hrl("dx-mouse2-nonex-acquire", M(m2, Acquire));
            M(m2, Unacquire);
            urel(m2);
        }
        cursor_rel_line("dx-mouse-acquired-end-cursor-rel", cursor(), before);
        hrl("dx-mouse-unacquire", M(m, Unacquire));
        pump_w(200);
        cursor_line("dx-mouse-unacquired");
        {
            POINT c = cursor();
            cursor_rel_line("dx-mouse-unacquired-cursor-rel", c, before);
            obs_s("dx-mouse-unacquired-cursor-vs-acquire", "",
                  c.x == at_acquire.x && c.y == at_acquire.y ? "same" : "other");
        }
        cursor_to(180, 140);
        mouse_probe_msgs("dx-mouse-msgs-unacquired");
        urel(m);
    }
    // The keyboard, exclusive and foreground.
    DEV *k = setup_dev("dx-kbd", di, 0, A_, FG_ | EX_, 16);
    if (k) {
        key_probe_msgs("dx-kbd-msgs-before");
        hrl("dx-kbd-acquire", M(k, Acquire));
        pump_w(100);
        flush_quiet(k);
        key_probe_msgs("dx-kbd-msgs-acquired");
        READ_KB("dx-kbd-events", k, 0, 0);
        DEV *k2 = setup_dev("dx-kbd2", di, 0, A_, FG_ | EX_, 16);
        if (k2) {
            hrl("dx-kbd2-acquire", M(k2, Acquire));
            M(k2, Unacquire);
            urel(k2);
        }
        hrl("dx-kbd-unacquire", M(k, Unacquire));
        key_probe_msgs("dx-kbd-msgs-unacquired");
        // DISCL_NOWINKEY with a nonexclusive foreground keyboard.
        hrl("dx-kbd-nowin-set", M(k, SetCooperativeLevel, A_, FG_ | NE_ | NW_));
        hrl("dx-kbd-nowin-acquire", M(k, Acquire));
        key_probe_msgs("dx-kbd-msgs-nowin");
        M(k, Unacquire);
        urel(k);
    }
    end_windows();
    urel(di);
}

static void family_data_acquire(void) {
    DI8 *di = mk8w("data-acquire");
    if (!di)
        return;
    make_windows();
    for (int mouse = 0; mouse < 2; mouse++) {
        const char *b = mouse ? "da-mouse" : "da-kbd";
        DEV *d = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
        if (!d)
            continue;
        hrl(J(b, "acquire-noformat"), M(d, Acquire));
        hrl(J(b, "setformat"), M(d, SetDataFormat, mouse ? &df_mouse_ : &df_kbd_));
        hrl(J(b, "coop"), M(d, SetCooperativeLevel, A_, FG_ | NE_));
        hrl(J(b, "buffer"), setdw(d, 1, DIPH_DEVICE, 0, 8));
        hrl(J(b, "unacquire-1"), M(d, Unacquire));
        hrl(J(b, "unacquire-2"), M(d, Unacquire));
        hrl(J(b, "acquire-1"), M(d, Acquire));
        hrl(J(b, "acquire-2"), M(d, Acquire));
        hrl(J(b, "poll"), M(d, Poll));
        read_ev(J(b, "read-acquired"), d, sizeof(DIDEVICEOBJECTDATA), 0, 32, mouse, 0, 0);
        {
            DIDEVICEOBJECTDATA od;
            zero(&od, sizeof od);
            od.dwOfs = mouse ? DIMOFS_BUTTON0 : DIK_A;
            od.dwData = 0x80;
            DWORD n = 1;
            HRESULT h = M(d, SendDeviceData, sizeof od, &od, &n, 0);
            hrn(J(b, "senddevicedata-acquired"), h, n);
            DIEFFESCAPE esc;
            zero(&esc, sizeof esc);
            esc.dwSize = sizeof esc;
            GH(J(b, "escape-acquired"), M(d, Escape, &esc));
            read_ev(J(b, "peek-count0"), d, sizeof(DIDEVICEOBJECTDATA), DIGDD_PEEK, 0, mouse, 0, 0);
        }
        hrl(J(b, "setformat-acquired"), M(d, SetDataFormat, mouse ? &df_mouse_ : &df_kbd_));
        hrl(J(b, "coop-acquired"), M(d, SetCooperativeLevel, A_, FG_ | NE_));
        hrl(J(b, "buffer-acquired"), setdw(d, 1, DIPH_DEVICE, 0, 8));
        hrl(J(b, "unacquire-3"), M(d, Unacquire));
        read_ev(J(b, "read-unacquired"), d, sizeof(DIDEVICEOBJECTDATA), 0, 32, mouse, 0, 0);
        fill(ks_, sizeof ks_, 0xcc);
        hrl(J(b, "state-unacquired"), M(d, GetDeviceState, mouse ? sizeof(DIMOUSESTATE) : 256, ks_));
        hrl(J(b, "poll-unacquired"), M(d, Poll));
        obs(b, "release", urel(d));
    }
    end_windows();
    urel(di);
}

// ------------------------------------------------------------ data-moved (run r3)
// Injected input through the moved formats: where the records' dwOfs and
// the state's bytes land, and whether an object outside the format gives
// records.

static void family_data_moved(void) {
    DI8 *di = mk8w("data-moved");
    if (!di)
        return;
    make_windows();
    DEV *k = mkdev(di, &g_syskbd);
    if (k) {
        set_moved(0);
        HRESULT a = M(k, SetDataFormat, &tdf_);
        HRESULT b = M(k, SetCooperativeLevel, A_, FG_ | NE_);
        HRESULT c = setdw(k, 1, DIPH_DEVICE, 0, 16);
        head("dmv-kbd-setup", "");
        hex((unsigned)a);
        out(" ");
        hex((unsigned)b);
        out(" ");
        hex((unsigned)c);
        out("\n");
        hrl("dmv-kbd-acquire", M(k, Acquire));
        pump_w(100);
        flush_quiet(k);
        seq_have_ = 0;
        key(KA, 0, 0);
        pump_w(150);
        state_bytes("dmv-kbd-state-a-held", k, 12);
        key(KA, 1, 0);
        pump_w(150);
        state_bytes("dmv-kbd-state-a-released", k, 12);
        read_ev("dmv-kbd-a-events", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        key(KB, 0, 0);
        pump_w(150);
        state_bytes("dmv-kbd-state-b-held", k, 12);
        key(KB, 1, 0);
        pump_w(150);
        read_ev("dmv-kbd-b-events", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        // C is not in the format.
        key(KC, 0, 0);
        pump_w(150);
        state_bytes("dmv-kbd-state-c-held", k, 12);
        key(KC, 1, 0);
        pump_w(150);
        read_ev("dmv-kbd-c-events", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        tap(KA, 0);
        pump_w(150);
        read_ev("dmv-kbd-a-after-c-events", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        hrl("dmv-kbd-unacquire", M(k, Unacquire));
        urel(k);
    }
    DEV *m = mkdev(di, &g_sysmouse);
    if (m) {
        set_moved(1);
        HRESULT a = M(m, SetDataFormat, &tdf_);
        HRESULT b = M(m, SetCooperativeLevel, A_, FG_ | NE_);
        HRESULT c = setdw(m, 1, DIPH_DEVICE, 0, 16);
        head("dmv-mouse-setup", "");
        hex((unsigned)a);
        out(" ");
        hex((unsigned)b);
        out(" ");
        hex((unsigned)c);
        out("\n");
        hrl("dmv-mouse-acquire", M(m, Acquire));
        cursor_to(180, 140);
        state_bytes("dmv-mouse-state-start", m, 16);
        flush_quiet(m);
        seq_have_ = 0;
        send_mouse(MOUSEEVENTF_MOVE, 0, 4, 3);
        pump_w(150);
        state_bytes("dmv-mouse-state-move", m, 16);
        read_ev("dmv-mouse-move-events", m, sizeof(DIDEVICEOBJECTDATA), 0, 32, 2, 0, 0);
        cursor_to(180, 140);
        flush_quiet(m);
        send_mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
        pump_w(150);
        state_bytes("dmv-mouse-state-left-held", m, 16);
        send_mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
        pump_w(150);
        read_ev("dmv-mouse-left-events", m, sizeof(DIDEVICEOBJECTDATA), 0, 32, 2, 0, 0);
        // The right button and the wheel are not in the format.
        cursor_to(180, 140);
        flush_quiet(m);
        send_mouse(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0);
        pump_w(100);
        send_mouse(MOUSEEVENTF_RIGHTUP, 0, 0, 0);
        pump_w(100);
        send_mouse(MOUSEEVENTF_WHEEL, WHEEL_DELTA, 0, 0);
        pump_w(150);
        state_bytes("dmv-mouse-state-absent", m, 16);
        read_ev("dmv-mouse-absent-events", m, sizeof(DIDEVICEOBJECTDATA), 0, 32, 2, 0, 0);
        hrl("dmv-mouse-unacquire", M(m, Unacquire));
        urel(m);
    }
    end_windows();
    urel(di);
}

// ------------------------------------------------------------ legacy-data (run r3)
// A keyboard from DirectInputCreateW at 0x0300 and from
// DirectInputCreateEx(IID_IDirectInput7W) at 0x0700: record sizes 16 and
// 24, a tap's records, the state.

static void legacy_data_kbd(const char *b, DEV *d) {
    KEEP(b);
    head(J(b, "setup"), "");
    hex((unsigned)M(d, SetDataFormat, &df_kbd_));
    out(" ");
    hex((unsigned)M(d, SetCooperativeLevel, A_, FG_ | NE_));
    out(" ");
    hex((unsigned)setdw(d, 1, DIPH_DEVICE, 0, 8));
    out("\n");
    hrl(J(b, "acquire"), M(d, Acquire));
    pump_w(100);
    {
        DWORD n = INFINITE;
        HRESULT h = M(d, GetDeviceData, 16, 0, &n, 0);
        hrn(J(b, "flush16"), h, n);
        n = INFINITE;
        h = M(d, GetDeviceData, 24, 0, &n, 0);
        hrn(J(b, "flush24"), h, n);
    }
    seq_have_ = 0;
    tstart();
    tap(KA, 0);
    pump_w(150);
    tstop();
    read_ev(J(b, "cb16-peek"), d, 16, DIGDD_PEEK, 32, 0, t0_, t1_);
    read_ev(J(b, "cb20-peek"), d, 20, DIGDD_PEEK, 32, 0, t0_, t1_);
    read_ev(J(b, "cb24-peek"), d, 24, DIGDD_PEEK, 32, 0, t0_, t1_);
    read_ev(J(b, "cb16"), d, 16, 0, 32, 0, t0_, t1_);
    read_ev(J(b, "cb24-after"), d, 24, 0, 32, 0, t0_, t1_);
    key(KB, 0, 0);
    pump_w(150);
    kstate(J(b, "state-b-held"), d, DIK_B);
    key(KB, 1, 0);
    pump_w(150);
    kstate(J(b, "state-b-released"), d, DIK_B);
    read_ev(J(b, "cb24"), d, 24, 0, 32, 0, 0, 0);
    hrl(J(b, "unacquire"), M(d, Unacquire));
}

static void family_legacy_data(void) {
    make_windows();
    IDirectInputW *w = PAT;
    HRESULT h = dicw(inst_, 0x0300, &w, 0);
    if (SUCCEEDED(h) && live(w)) {
        DEV *d = PAT;
        h = M(w, CreateDevice, &g_syskbd, (IDirectInputDeviceW **)&d, 0);
        hro("ld3-create", h, d);
        if (live(d)) {
            legacy_data_kbd("ld3", d);
            urel(d);
        }
        urel(w);
    } else
        hrl("ld3-skipped", h);
    IDirectInput7W *d7 = PAT;
    h = dicex(inst_, 0x0700, &g_iid_di7w, &d7, 0);
    if (SUCCEEDED(h) && live(d7)) {
        DEV *d = PAT;
        h = M(d7, CreateDeviceEx, &g_syskbd, &g_iid_dev7w, (void **)&d, 0);
        hro("ld7-create", h, d);
        if (live(d)) {
            legacy_data_kbd("ld7", d);
            urel(d);
        }
        urel(d7);
    } else
        hrl("ld7-skipped", h);
    end_windows();
}

// ------------------------------------------------------------ data-lost (run r3)
// DIERR_INPUTLOST: does it last until the next Acquire, or end when the
// focus comes back? And a foreground device whose window is destroyed
// while acquired.

static void family_data_lost(void) {
    DI8 *di = mk8w("data-lost");
    if (!di)
        return;
    make_windows();
    DEV *k = setup_dev("dl", di, 0, A_, FG_ | NE_, 8);
    if (k) {
        hrl("dl-acquire", M(k, Acquire));
        pump_w(100);
        flush_quiet(k);
        seq_have_ = 0;
        tap(KA, 0);
        pump_w(150);
        fg(B_);
        obs_s("dl-foreground", "", wtag(GetForegroundWindow()));
        read_ev("dl-read-lost-1", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        read_ev("dl-read-lost-2", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        // No Acquire: A comes back.
        fg(A_);
        obs_s("dl-foreground-back", "", wtag(GetForegroundWindow()));
        read_ev("dl-read-back-1", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        read_ev("dl-read-back-2", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        kstate("dl-state-back", k, DIK_A);
        hrl("dl-acquire-back", M(k, Acquire));
        read_ev("dl-read-reacquired", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        // The state read first after a loss.
        fg(B_);
        kstate("dl-state-lost-first", k, DIK_A);
        read_ev("dl-read-after-state-lost", k, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        fg(A_);
        kstate("dl-state-back-2", k, DIK_A);
        hrl("dl-unacquire", M(k, Unacquire));
        urel(k);
    }
    // A window destroyed under an acquired foreground device.
    HWND w = make_top(L"m9 dinput probe W", 120, 120, 300, 200);
    ShowWindow(w, SW_SHOW);
    UpdateWindow(w);
    fg(w);
    obs_s("dl-w-foreground", "", w && GetForegroundWindow() == w ? "W" : wtag(GetForegroundWindow()));
    DEV *kw = setup_dev("dl-w", di, 0, w, FG_ | NE_, 8);
    if (kw) {
        hrl("dl-w-acquire", M(kw, Acquire));
        pump_w(100);
        flush_quiet(kw);
        tap(KA, 0);
        pump_w(150);
        DestroyWindow(w);
        w = 0;
        pump_w(250);
        obs_s("dl-w-foreground-after-destroy", "", wtag(GetForegroundWindow()));
        read_ev("dl-w-read-1", kw, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        read_ev("dl-w-read-2", kw, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        kstate("dl-w-state", kw, DIK_A);
        hrl("dl-w-acquire-after", M(kw, Acquire));
        read_ev("dl-w-read-3", kw, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        hrl("dl-w-coop-a", M(kw, SetCooperativeLevel, A_, FG_ | NE_));
        fg(A_);
        hrl("dl-w-acquire-a", M(kw, Acquire));
        read_ev("dl-w-read-a", kw, sizeof(DIDEVICEOBJECTDATA), 0, 32, 0, 0, 0);
        hrl("dl-w-unacquire", M(kw, Unacquire));
        urel(kw);
    }
    if (w)
        DestroyWindow(w);
    fg(A_);
    end_windows();
    urel(di);
}

// ------------------------------------------------------------ joystick

static void family_joystick(void) {
    DI8 *di = mk8w("joystick");
    if (!di)
        return;
    enum_count("joy-gamectrl-attached", di, DI8DEVCLASS_GAMECTRL, DIEDFL_ATTACHEDONLY);
    enum_count("joy-gamectrl-all", di, DI8DEVCLASS_GAMECTRL, 0);
    {
        DEV *j = PAT;
        HRESULT h = M(di, CreateDevice, &g_joystick, &j, 0);
        hro("joy-create", h, j);
        if (live(j))
            urel(j);
    }
    for (int mouse = 0; mouse < 2; mouse++) {
        const char *b = mouse ? "joy-on-mouse" : "joy-on-kbd";
        DEV *d = mkdev(di, mouse ? &g_sysmouse : &g_syskbd);
        if (!d)
            continue;
        hrl(J(b, "joystick"), M(d, SetDataFormat, &df_joy_));
        hrl(J(b, "acquire"), M(d, Acquire));
        state_bytes(J(b, "state"), d, sizeof(DIJOYSTATE));
        M(d, Unacquire);
        hrl(J(b, "joystick2"), M(d, SetDataFormat, &df_joy2_));
        hrl(J(b, "acquire2"), M(d, Acquire));
        state_bytes(J(b, "state2"), d, sizeof(DIJOYSTATE2));
        M(d, Unacquire);
        if (getdf_) {
            const DIDATAFORMAT *f = getdf_();
            if (f)
                hrl(J(b, "windows-joystick-format"), M(d, SetDataFormat, f));
        }
        urel(d);
    }
    urel(di);
}

// ------------------------------------------------------------ lifetime

static DEV *xdev_;
static DWORD WINAPI xthread(void *a) {
    (void)a;
    DEV *d = xdev_;
    hrl("lt-thread-coop", M(d, SetCooperativeLevel, 0, BG_ | NE_));
    hrl("lt-thread-acquire", M(d, Acquire));
    fill(ks_, sizeof ks_, 0xcc);
    hrl("lt-thread-state", M(d, GetDeviceState, 256, ks_));
    hrl("lt-thread-unacquire", M(d, Unacquire));
    obs("lt-thread-release", "", urel(d));
    return 0;
}

static void family_lifetime(void) {
    DI8 *di = mk8w("lifetime");
    if (!di)
        return;
    DEV *k = mkdev(di, &g_syskbd);
    obs("lt-di-addref-with-device", "", addref(di));
    obs("lt-di-release-1", "", urel(di));
    obs("lt-di-release-2", "", urel(di));
    if (k) {
        hrl("lt-orphan-setformat", M(k, SetDataFormat, &df_kbd_));
        hrl("lt-orphan-coop", M(k, SetCooperativeLevel, 0, BG_ | NE_));
        hrl("lt-orphan-acquire", M(k, Acquire));
        fill(ks_, sizeof ks_, 0xcc);
        hrl("lt-orphan-state", M(k, GetDeviceState, 256, ks_));
        hrl("lt-orphan-unacquire", M(k, Unacquire));
        obs("lt-orphan-addref", "", addref(k));
        obs("lt-orphan-release-1", "", urel(k));
        obs("lt-orphan-release-2", "", urel(k));
    }
    // Device reference counts.
    di = mk8w("lifetime");
    if (!di)
        return;
    k = mkdev(di, &g_syskbd);
    if (k) {
        ULONG a1 = addref(k), a2 = addref(k);
        void *u = PAT;
        qi(k, &g_iid_unknown, &u);
        ULONG a3 = addref(k);
        urel(k);
        ULONG r1 = live(u) ? urel(u) : 0, r2 = urel(k), r3 = urel(k);
        head("lt-dev-refs", "");
        dec(a1);
        out(" ");
        dec(a2);
        out(" ");
        dec(a3);
        out(" ");
        dec(r1);
        out(" ");
        dec(r2);
        out(" ");
        dec(r3);
        out("\n");
        obs_s("lt-dev-unknown", "", ident(u, k));
        obs("lt-dev-release-last", "", urel(k));
    }
    // A device created here, used and released on another thread.
    xdev_ = mkdev(di, &g_syskbd);
    if (xdev_) {
        hrl("lt-thread-setformat-here", M(xdev_, SetDataFormat, &df_kbd_));
        run_thread("lt-thread", xthread, 0, 10000);
    }
    // Release order: devices first, then IDirectInput8.
    DEV *a = mkdev(di, &g_syskbd), *b = mkdev(di, &g_sysmouse);
    if (a)
        obs("lt-order-release-kbd", "", urel(a));
    if (b)
        obs("lt-order-release-mouse", "", urel(b));
    obs("lt-order-release-di", "", urel(di));
    dlls_canunload_line("lt-canunload-end");
}

// ------------------------------------------------------------ configure

static DWORD WINAPI configure_thread(void *a) {
    DI8 *di = (DI8 *)a;
    GH("configure-null", M(di, ConfigureDevices, 0, 0, 0, 0));
    return 0;
}

/// ConfigureDevices with null arguments only, on its own thread, at most
/// 3 s (if it shows UI, the probe ends anyway: this is the last family).
static void family_configure(void) {
    DI8 *di = mk8w("configure");
    if (!di)
        return;
    HANDLE t = CreateThread(0, 0, configure_thread, di, 0, 0);
    if (!t)
        return;
    DWORD w = WaitForSingleObject(t, 3000);
    obs_s("configure-null-ended", "", w == WAIT_OBJECT_0 ? "yes" : "pending");
    CloseHandle(t);
    if (w == WAIT_OBJECT_0)
        urel(di);
}

// ------------------------------------------------------------ entry

void entry(void) {
    inst_ = GetModuleHandleW(0);
    user32_ = LoadLibraryW(L"user32.dll");
    ole32_ = LoadLibraryW(L"ole32.dll");
    SetLastError(0);
    di8_ = LoadLibraryW(L"dinput8.dll");
    di8_err_ = di8_ ? 0 : GetLastError();
    SetLastError(0);
    di_ = LoadLibraryW(L"dinput.dll");
    di_err_ = di_ ? 0 : GetLastError();
    di8create_ = (create_ex_fn)(void *)opt(di8_, "dinput8", "DirectInput8Create");
    di8gco_ = (getco_fn)(void *)opt(di8_, "dinput8", "DllGetClassObject");
    di8unload_ = (unload_fn)(void *)opt(di8_, "dinput8", "DllCanUnloadNow");
    getdf_ = (getdf_fn)(void *)opt(di8_, "dinput8", "GetdfDIJoystick");
    dicreatea_ = (create_fn)(void *)opt(di_, "dinput", "DirectInputCreateA");
    dicreatew_ = (create_fn)(void *)opt(di_, "dinput", "DirectInputCreateW");
    dicreateex_ = (create_ex_fn)(void *)opt(di_, "dinput", "DirectInputCreateEx");
    digco_ = (getco_fn)(void *)opt(di_, "dinput", "DllGetClassObject");
    diunload_ = (unload_fn)(void *)opt(di_, "dinput", "DllCanUnloadNow");
    build_formats();
    register_class();
    if (fam("dlls", family_dlls) && fam("registry", family_registry) && fam("create8", family_create8) &&
        fam("create-legacy", family_create_legacy) && fam("enum", family_enum) && fam("semantics", family_semantics) &&
        fam("device", family_device) && fam("format", family_format) && fam("coop", family_coop) &&
        fam("props", family_props) && fam("moved", family_moved) &&
        fam("legacy-objects", family_legacy_objects) && fam_si("si-check", family_si_check, 0) &&
        fam_si("data-keyboard", family_data_keyboard, 1) && fam_si("data-overflow", family_data_overflow, 1) &&
        fam_si("data-mouse", family_data_mouse, 1) && fam_si("data-notify", family_data_notify, 1) &&
        fam_si("data-focus", family_data_focus, 1) && fam_si("data-exclusive", family_data_exclusive, 1) &&
        fam_si("data-moved", family_data_moved, 1) && fam_si("legacy-data", family_legacy_data, 1) &&
        fam_si("data-lost", family_data_lost, 1) &&
        fam("data-acquire", family_data_acquire) && fam("joystick", family_joystick) &&
        fam("lifetime", family_lifetime) && fam("configure", family_configure))
        out("observe done\n");
    ExitProcess(0);
}
