// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 31 (D466 to D476; the fixture's rules are D471): the SDL audio
// service through window-bridge operation 114 (AUDIO), driven directly
// through minwine's gate as the guest audio DLLs of Tasks 32 to 34 will.
// Self-checking, oracle=no: operation 114 is the private
// `audio-service-bridge` and has no Windows counterpart. On Windows
// (ntdll is not at minwine's fixed base) it prints a skip line and exits 0.
//
// Case m9_audio_service runs it under the audio-loopback profile (D470,
// D476), inside the profile's own PipeWire instance. xtask records
// `minwine test sink`'s monitor and checks the tone this program plays
// (left 880 Hz at 0.5, right 1320 Hz at 0.25, 600 ms), and plays a tone
// (left 660 Hz at 0.5, right 990 Hz at 0.25, 500 ms) into `minwine mic
// feed`, which this program captures from `minwine test mic` and checks
// itself.
//
// Families (D471): discovery, format, open, bounds, playback, clock,
// underrun, lifecycle, capture. Each prints "<family>: ok" or
// "FAIL <family> <detail>" (the first failure's detail), then
// "m9 audio service: pass|fail"; the exit code is the failures (at most
// 255). Times, counts, GUIDs and names are compared, never printed, so the
// output is the same on every run.
//
// Threads (D469): every thread is the program's own (CreateThread). The
// feeder waits on the playback stream's event and refills the free space;
// the reader waits on the capture stream's event and reads what is ready.

#include "k32.h"
#include <stdint.h>

void *memset(void *dst, int v, size_t n) {
    volatile unsigned char *d = dst;
    for (size_t i = 0; i < n; i++)
        d[i] = (unsigned char)v;
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) {
    volatile unsigned char *d = dst;
    const volatile unsigned char *s = src;
    for (size_t i = 0; i < n; i++)
        d[i] = s[i];
    return dst;
}

// ------------------------------------------------------------ the bridge

// docs/abi.md, "M9 audio service"; nt_types::window::audio.
enum {
    SYS_MINWINE_WINDOW = 83,
    OP_AUDIO = 114,
    SEL_START = 0,
    SEL_ENDPOINTS = 1,
    SEL_FORMAT = 4,
    SEL_OPEN = 5,
    SEL_CLOSE = 6,
    SEL_START_STREAM = 7,
    SEL_STOP_STREAM = 8,
    SEL_RESET = 9,
    SEL_WRITE = 10,
    SEL_READ = 11,
    SEL_STATUS = 12,
    SEL_GAIN = 13,
};
#define TAG_PCM 1ull
#define TAG_ADPCM 2ull
#define TAG_FLOAT 3ull
#define NO_MASK (1ull << 32)
#define WRITE_SILENT 1ull
#define DISCONTINUITY (1ull << 63)
#define COUNT(v) ((uint32_t)(((v) >> 32) & 0x7fffffff))
#define HIGH(v) ((uint32_t)((v) >> 32))
#define LOW(v) ((uint32_t)(v))

#define S_SUCCESS 0x00000000u
#define S_NOT_IMPLEMENTED 0xC0000002u
#define S_INVALID_HANDLE 0xC0000008u
#define S_INVALID_PARAMETER 0xC000000Du
#define S_NO_SUCH_DEVICE 0xC000000Eu
#define S_INVALID_DEVICE_REQUEST 0xC0000010u
#define S_BUFFER_TOO_SMALL 0xC0000023u
#define S_NOT_SUPPORTED 0xC00000BBu
#define S_INVALID_DEVICE_STATE 0xC0000184u
#define S_INVALID_BUFFER_SIZE 0xC0000206u

typedef struct {
    uint32_t nr, argc;
    uint64_t args[16];
} Raw;

#pragma pack(push, 1)
typedef struct {
    uint64_t generation;
    uint32_t total, written;
} EndpointsHeader;
typedef struct {
    unsigned char guid[16];
    uint32_t direction, state, is_default, name_len;
    uint32_t sdl_format, channels, rate, buffer_frames;
    WCHAR name[256];
} Endpoint;
typedef struct {
    uint64_t id;
    uint32_t capacity, min, max, zero;
} OpenRecord;
typedef struct {
    uint32_t direction, state;
    uint64_t epoch;
    uint32_t capacity, padding;
    uint64_t written, consumed, delivered, captured;
    uint32_t device_buffer_frames, flags;
    uint32_t dev_format, dev_channels, dev_rate, dev_frames;
    uint64_t callback_time, query_time;
    uint64_t underflows, silent_frames, overflows, discontinuities, reroutes;
} Status;
#pragma pack(pop)
_Static_assert(sizeof(Endpoint) == 560, "endpoint record");
_Static_assert(sizeof(OpenRecord) == 24, "open record");
_Static_assert(sizeof(Status) == 136, "status record");

// ------------------------------------------------------------ families

typedef struct {
    const char *name;
    volatile LONG failures;
    volatile LONG noted;
    char detail[200];
} Family;

static Family discovery_ = {"discovery"}, format_ = {"format"}, open_ = {"open"}, bounds_ = {"bounds"},
              playback_ = {"playback"}, clock_ = {"clock"}, underrun_ = {"underrun"}, lifecycle_ = {"lifecycle"},
              capture_ = {"capture"};
static Family *const families[] = {&discovery_, &format_,    &open_,      &bounds_, &playback_,
                                   &clock_,     &underrun_, &lifecycle_, &capture_};
/// Failures outside a family's checks (a bridge answer with a Win32 error).
static Family bridge_ = {"bridge"};

static unsigned append(char *b, unsigned n, unsigned cap, const char *s) {
    while (*s && n + 1 < cap)
        b[n++] = *s++;
    b[n] = 0;
    return n;
}

static unsigned append_dec(char *b, unsigned n, unsigned cap, long long v) {
    char t[24];
    int k = 24;
    unsigned long long u = v < 0 ? (unsigned long long)-v : (unsigned long long)v;
    do {
        t[--k] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    if (v < 0)
        t[--k] = '-';
    while (k < 24 && n + 1 < cap)
        b[n++] = t[k++];
    b[n] = 0;
    return n;
}

/// Record a failure; the first one's detail is printed. Values appear
/// only in FAIL lines (decimal), never in a passing run.
static void fail(Family *f, const char *what, long long got, long long want) {
    InterlockedIncrement(&f->failures);
    if (InterlockedExchange(&f->noted, 1))
        return;
    unsigned n = append(f->detail, 0, sizeof f->detail, what);
    n = append(f->detail, n, sizeof f->detail, " got ");
    n = append_dec(f->detail, n, sizeof f->detail, got);
    n = append(f->detail, n, sizeof f->detail, " want ");
    append_dec(f->detail, n, sizeof f->detail, want);
}

static void is(Family *f, const char *what, long long got, long long want) {
    if (got != want)
        fail(f, what, got, want);
}

static void yes(Family *f, const char *what, int ok) {
    if (!ok)
        fail(f, what, 0, 1);
}

static void report(Family *f) {
    if (f->failures) {
        out("FAIL ");
        out(f->name);
        out(" ");
        out(f->detail);
        out("\n");
    } else {
        out(f->name);
        out(": ok\n");
    }
}

// ------------------------------------------------------------ calls

static uint32_t gate(Raw *raw) {
    return ((uint32_t (*)(Raw *))(uintptr_t) * (volatile uint64_t *)(uintptr_t)0x7ffd0000)(raw);
}

/// Operation 114 with `n` arguments after the selector: the answer's
/// value. The gate's own status and the Win32 error must be 0 (D475
/// item 1); otherwise `bridge` fails and the value is ~0.
static uint64_t audio(uint64_t selector, unsigned n, const uint64_t *args) {
    uint64_t slots[12] = {0}, result[2] = {0, 0};
    slots[0] = selector;
    for (unsigned i = 0; i < n && i < 11; i++)
        slots[1 + i] = args[i];
    Raw raw = {SYS_MINWINE_WINDOW, 3, {OP_AUDIO, (uint64_t)(uintptr_t)slots, (uint64_t)(uintptr_t)result}};
    uint32_t s = gate(&raw);
    if (s != 0) {
        fail(&bridge_, "gate status", s, 0);
        return ~0ull;
    }
    if (result[1] != 0)
        fail(&bridge_, "win32 error", (long long)result[1], 0);
    return result[0];
}
#define A(sel, ...)                                                                                                    \
    ({                                                                                                                 \
        const uint64_t a_[] = {__VA_ARGS__};                                                                           \
        audio(sel, sizeof a_ / sizeof a_[0], a_);                                                                      \
    })

static uint32_t status_of(uint64_t id, Status *s) {
    return LOW(A(SEL_STATUS, id, (uint64_t)(uintptr_t)s));
}

static int on_minwine(void) {
    // ntdll is at minwine's fixed base (docs/abi.md); on Windows it never
    // is. A comparison, never printed.
    return GetModuleHandleW(L"ntdll.dll") == (HMODULE)(ULONG_PTR)0x3FF800000000ull;
}

static long long qpc(void) {
    LARGE_INTEGER v;
    QueryPerformanceCounter(&v);
    return v.QuadPart;
}

// ------------------------------------------------------------ signals

#define RATE 48000
#define PI 3.14159265358979323846

static double cosine(double x) {
    double term = 1, sum = 1;
    for (int k = 1; k < 20; k++) {
        term *= -x * x / ((2 * k - 1) * (2 * k));
        sum += term;
    }
    return sum;
}
static double sine(double x) {
    double term = x, sum = x;
    for (int k = 1; k < 20; k++) {
        term *= -x * x / ((2 * k) * (2 * k + 1));
        sum += term;
    }
    return sum;
}

/// The played tone (D471): F32 stereo, left 880 Hz at 0.5, right 1320 Hz
/// at 0.25, 600 ms. A rotation by a fixed angle per sample, in double.
#define TONE_FRAMES (RATE * 600 / 1000)
#define PLAY_CAPACITY 9600
static float tone_[2 * (TONE_FRAMES + 1)];

static void make_tone(void) {
    const double hz[2] = {880, 1320}, peak[2] = {0.5, 0.25};
    for (int c = 0; c < 2; c++) {
        double w = 2 * PI * hz[c] / RATE, cw = cosine(w), sw = sine(w), x = 1, y = 0;
        for (int i = 0; i < TONE_FRAMES; i++) {
            tone_[2 * i + c] = (float)(peak[c] * y);
            double nx = x * cw - y * sw, ny = y * cw + x * sw;
            x = nx, y = ny;
        }
    }
}

// ------------------------------------------------------------ discovery

static Endpoint *const NO_ENDPOINT = 0;
static unsigned char endpoints_buf_[sizeof(EndpointsHeader) + 64 * sizeof(Endpoint)];
static unsigned char sink_guid_[16], mic_guid_[16];

static int name_is(const Endpoint *e, const char *want) {
    unsigned i = 0;
    for (; want[i]; i++)
        if (e->name[i] != (WCHAR)want[i])
            return 0;
    return e->name[i] == 0 && e->name_len == i;
}

static int same_guid(const unsigned char *a, const unsigned char *b) {
    for (int i = 0; i < 16; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

static Endpoint *find(const char *name, uint32_t total) {
    Endpoint *list = (Endpoint *)(endpoints_buf_ + sizeof(EndpointsHeader));
    for (uint32_t i = 0; i < total && i < 64; i++)
        if (name_is(&list[i], name))
            return &list[i];
    return NO_ENDPOINT;
}

/// One ENDPOINTS call: the sink's and the mic's records checked, their
/// GUIDs into `sink` and `mic`, the generation and total out.
static void list_endpoints(unsigned char *sink, unsigned char *mic, uint64_t *generation, uint32_t *total) {
    Family *f = &discovery_;
    uint64_t v = A(SEL_ENDPOINTS, (uint64_t)(uintptr_t)endpoints_buf_, 0, 64);
    is(f, "endpoints status", LOW(v), S_SUCCESS);
    EndpointsHeader *h = (EndpointsHeader *)endpoints_buf_;
    is(f, "endpoints written", COUNT(v), h->written);
    is(f, "endpoints all on one page", h->written, h->total);
    *generation = h->generation;
    *total = h->total;
    yes(f, "generation nonzero", h->generation != 0);
    Endpoint *s = find("minwine test sink", h->written), *m = find("minwine test mic", h->written);
    yes(f, "test sink listed", s != NO_ENDPOINT);
    yes(f, "test mic listed", m != NO_ENDPOINT);
    if (s) {
        is(f, "sink direction", s->direction, 0);
        is(f, "sink state", s->state, 0);
        is(f, "sink is the playback default", s->is_default, 1);
        memcpy(sink, s->guid, 16);
    }
    if (m) {
        is(f, "mic direction", m->direction, 1);
        is(f, "mic state", m->state, 0);
        is(f, "mic is the capture default", m->is_default, 1);
        memcpy(mic, m->guid, 16);
    }
    // One default per direction.
    Endpoint *list = (Endpoint *)(endpoints_buf_ + sizeof(EndpointsHeader));
    int defaults[2] = {0, 0};
    for (uint32_t i = 0; i < h->written && i < 64; i++)
        if (list[i].is_default && list[i].direction < 2)
            defaults[list[i].direction]++;
    is(f, "playback defaults", defaults[0], 1);
    is(f, "capture defaults", defaults[1], 1);
}

static void discovery(void) {
    Family *f = &discovery_;
    is(f, "start", LOW(A(SEL_START)), S_SUCCESS);
    is(f, "start again", LOW(A(SEL_START)), S_SUCCESS);
    unsigned char sink2[16], mic2[16];
    uint64_t g1 = 0, g2 = 0;
    uint32_t t1 = 0, t2 = 0;
    list_endpoints(sink_guid_, mic_guid_, &g1, &t1);
    list_endpoints(sink2, mic2, &g2, &t2);
    yes(f, "sink GUID stable", same_guid(sink_guid_, sink2));
    yes(f, "mic GUID stable", same_guid(mic_guid_, mic2));
    yes(f, "sink and mic differ", !same_guid(sink_guid_, mic_guid_));
    is(f, "generation stable", (long long)g2, (long long)g1);
    is(f, "total stable", t2, t1);
    // A page of one record: the same total, one record.
    uint64_t v = A(SEL_ENDPOINTS, (uint64_t)(uintptr_t)endpoints_buf_, 0, 1);
    EndpointsHeader *h = (EndpointsHeader *)endpoints_buf_;
    is(f, "page status", LOW(v), S_SUCCESS);
    is(f, "page records", COUNT(v), 1);
    is(f, "page total", h->total, t1);
}

// ------------------------------------------------------------ format

static uint64_t format_call(uint64_t direction, const unsigned char *guid, uint64_t tag, uint64_t bits,
                            uint64_t channels, uint64_t rate, uint64_t mask) {
    return A(SEL_FORMAT, direction, (uint64_t)(uintptr_t)guid, tag, bits, bits, channels, rate, mask);
}

static void format(void) {
    Family *f = &format_;
    is(f, "sink F32 stereo", LOW(format_call(0, sink_guid_, TAG_FLOAT, 32, 2, RATE, 3)), S_SUCCESS);
    is(f, "mic S16 stereo", LOW(format_call(1, mic_guid_, TAG_PCM, 16, 2, RATE, NO_MASK)), S_SUCCESS);
    is(f, "default S16 stereo", LOW(format_call(0, 0, TAG_PCM, 16, 2, 44100, NO_MASK)), S_SUCCESS);
    struct {
        const char *what;
        uint64_t tag, bits, channels, rate, mask;
        uint32_t reason;
    } refused[] = {
        {"adpcm", TAG_ADPCM, 4, 2, RATE, NO_MASK, 1},
        {"9 channels", TAG_FLOAT, 32, 9, RATE, NO_MASK, 2},
        {"500 Hz", TAG_PCM, 16, 2, 500, NO_MASK, 3},
        {"mask FL for 2 channels", TAG_PCM, 16, 2, RATE, 1, 4},
    };
    for (unsigned i = 0; i < sizeof refused / sizeof refused[0]; i++) {
        uint64_t v = format_call(0, sink_guid_, refused[i].tag, refused[i].bits, refused[i].channels,
                                 refused[i].rate, refused[i].mask);
        is(f, refused[i].what, LOW(v), S_NOT_SUPPORTED);
        is(f, refused[i].what, HIGH(v), refused[i].reason);
    }
    is(f, "mic as playback", LOW(format_call(0, mic_guid_, TAG_PCM, 16, 2, RATE, NO_MASK)), S_NO_SUCH_DEVICE);
    is(f, "sink as capture", LOW(format_call(1, sink_guid_, TAG_PCM, 16, 2, RATE, NO_MASK)), S_NO_SUCH_DEVICE);
}

// ------------------------------------------------------------ streams

static uint64_t open_stream(uint64_t direction, const unsigned char *guid, uint64_t tag, uint64_t bits,
                            uint64_t mask, uint64_t capacity, HANDLE event, OpenRecord *r) {
    memset(r, 0xcc, sizeof *r);
    return A(SEL_OPEN, direction, (uint64_t)(uintptr_t)guid, tag, bits, bits, 2, RATE, mask, capacity,
             (uint64_t)(uintptr_t)event, (uint64_t)(uintptr_t)r);
}

static void open_checks(void) {
    Family *f = &open_;
    OpenRecord r;
    uint64_t v = open_stream(0, sink_guid_, TAG_FLOAT, 32, 3, 3 * RATE, 0, &r);
    is(f, "3 s refused", LOW(v), S_INVALID_BUFFER_SIZE);
    is(f, "3 s id", (long long)r.id, 0);
    is(f, "3 s asked", r.capacity, 3 * RATE);
    is(f, "3 s maximum", r.max, 2 * RATE);
    yes(f, "3 s minimum at most the maximum", r.min <= r.max);
}

// ---- the playback side

static uint64_t play_id_;
static uint32_t play_capacity_;
static HANDLE play_event_;
static uint32_t tone_pos_;
static long long qpc_tolerance_;

/// The clock relations (D471) on one STATUS, against the previous one.
typedef struct {
    Status last;
    int have;
} Clock;

static void clock_check(Clock *c, const Status *s, long long before, long long after, int ran) {
    Family *f = &clock_;
    is(f, "epoch while playing", (long long)s->epoch, 0);
    is(f, "state while playing", s->state, 1);
    yes(f, "consumed at most written", s->consumed <= s->written);
    is(f, "padding is written minus consumed", s->padding, (long long)(s->written - s->consumed));
    yes(f, "query time after the call began", (long long)s->query_time + qpc_tolerance_ >= before);
    yes(f, "query time before the call ended", (long long)s->query_time <= after + qpc_tolerance_);
    if (ran)
        yes(f, "callback time once a callback ran", s->callback_time != 0);
    if (s->callback_time)
        yes(f, "callback time not after the query", s->callback_time <= s->query_time + qpc_tolerance_);
    if (c->have) {
        yes(f, "consumed never decreases", s->consumed >= c->last.consumed);
        yes(f, "written never decreases", s->written >= c->last.written);
        yes(f, "query time increases", s->query_time > c->last.query_time);
        // One callback's time is converted again by each STATUS (D475
        // item 9), so it may come back a few counts lower (D471).
        long long back = (long long)c->last.callback_time - (long long)s->callback_time;
        yes(f, "callback time never decreases", back <= qpc_tolerance_);
    }
    c->last = *s;
    c->have = 1;
}

static int timed_status(uint64_t id, Status *s, Clock *c, int ran) {
    long long before = qpc();
    uint32_t r = status_of(id, s);
    long long after = qpc();
    if (r != S_SUCCESS)
        return 0;
    if (c)
        clock_check(c, s, before, after, ran);
    return 1;
}

static DWORD WINAPI feeder(LPVOID unused) {
    (void)unused;
    Clock clk = {0};
    Status s;
    while (tone_pos_ < TONE_FRAMES) {
        if (WaitForSingleObject(play_event_, 2000) != WAIT_OBJECT_0) {
            fail(&playback_, "no event within 2 s at frame", tone_pos_, TONE_FRAMES);
            return 1;
        }
        if (!timed_status(play_id_, &s, &clk, 1)) {
            fail(&playback_, "status while feeding", 0, 1);
            return 1;
        }
        uint32_t free = play_capacity_ - s.padding, left = TONE_FRAMES - tone_pos_;
        uint32_t n = free < left ? free : left;
        if (n) {
            uint64_t v = A(SEL_WRITE, play_id_, (uint64_t)(uintptr_t)&tone_[2 * tone_pos_], n, 0);
            if (LOW(v) != S_SUCCESS) {
                fail(&playback_, "write of the free space", LOW(v), 0);
                return 1;
            }
            tone_pos_ += n;
        }
    }
    // Fed to the end: no underflow while fed.
    if (timed_status(play_id_, &s, &clk, 1))
        is(&playback_, "underflows while fed", (long long)s.underflows, 0);
    is(&playback_, "frames written", (long long)s.written, TONE_FRAMES);
    // Let it run dry (D473: the relay flushes it, padding reaches 0).
    ULONGLONG deadline = GetTickCount64() + 2000;
    int dry = 0;
    while (!dry && GetTickCount64() < deadline) {
        if (WaitForSingleObject(play_event_, 500) != WAIT_OBJECT_0)
            continue;
        if (!timed_status(play_id_, &s, &clk, 1))
            break;
        dry = s.padding == 0 && s.underflows >= 1 && s.consumed == s.written;
    }
    Family *f = &underrun_;
    yes(f, "ran dry within 2 s", dry);
    yes(f, "underflow counted", s.underflows >= 1);
    yes(f, "silent frames counted", s.silent_frames > 0);
    is(f, "padding", s.padding, 0);
    is(f, "consumed equals written", (long long)s.consumed, (long long)s.written);
    return 0;
}

// ---- the capture side

#define INJECT_FRAMES (RATE * 500 / 1000)
#define CAPTURE_MAX (RATE * 12)
#define CAPTURE_TAIL (RATE * 300 / 1000)
#define CAPTURE_CAPACITY 9600
static int16_t captured_[2 * CAPTURE_MAX];
static uint32_t frames_read_;
static uint64_t cap_id_;
static HANDLE cap_event_;
static volatile LONG cap_discontinuities_;
/// The capture stream's STATUS when the reader stopped it.
static Status cap_status_;
static uint32_t cap_status_answer_ = ~0u, cap_stop_answer_ = ~0u;

static DWORD WINAPI reader(LPVOID unused) {
    (void)unused;
    long onset = -1, last_loud = -1;
    const int loud = (int)(0.05 * 32768); // a tenth of the quieter tone's peak
    while (frames_read_ < CAPTURE_MAX) {
        if (WaitForSingleObject(cap_event_, 2000) != WAIT_OBJECT_0) {
            fail(&capture_, "no event within 2 s at frame", frames_read_, CAPTURE_MAX);
            return 1;
        }
        for (;;) {
            uint32_t room = CAPTURE_MAX - frames_read_;
            uint32_t max = room < CAPTURE_CAPACITY ? room : CAPTURE_CAPACITY;
            uint64_t v = A(SEL_READ, cap_id_, (uint64_t)(uintptr_t)&captured_[2 * frames_read_], max);
            if (LOW(v) != S_SUCCESS) {
                fail(&capture_, "read", LOW(v), 0);
                return 1;
            }
            if (v & DISCONTINUITY)
                InterlockedIncrement(&cap_discontinuities_);
            uint32_t n = COUNT(v);
            for (uint32_t i = frames_read_; i < frames_read_ + n; i++) {
                int x = captured_[2 * i], y = captured_[2 * i + 1];
                if (x >= loud || x <= -loud || y >= loud || y <= -loud) {
                    if (onset < 0)
                        onset = (long)i;
                    last_loud = (long)i;
                }
            }
            frames_read_ += n;
            if (n == 0 || frames_read_ >= CAPTURE_MAX)
                break;
        }
        if (onset >= 0 && (long)frames_read_ - last_loud >= CAPTURE_TAIL) {
            // Stopped here, so frames left unread later cannot be trimmed.
            cap_status_answer_ = status_of(cap_id_, &cap_status_);
            cap_stop_answer_ = LOW(A(SEL_STOP_STREAM, cap_id_));
            return 0;
        }
    }
    fail(&capture_, "no tone and its end within 12 s", 0, 1);
    return 1;
}

/// D476's relations on one captured channel (S16), for the tone of `hz`
/// at `peak` lasting INJECT_FRAMES.
static void check_channel(const char *name, int c, double hz, double peak) {
    Family *f = &capture_;
    char what[64];
    unsigned wn;
    uint32_t n = frames_read_;
    const double scale = 1.0 / 32768;
    double edge = 0.1 * peak;
    long first = -1, last = -1;
    for (uint32_t i = 0; i < n; i++) {
        double x = captured_[2 * i + c] * scale;
        if (x >= edge || x <= -edge) {
            if (first < 0)
                first = (long)i;
            last = (long)i;
        }
    }
#define WHAT(s) (wn = append(what, 0, sizeof what, name), append(what, wn, sizeof what, s), what)
    if (first < 0) {
        fail(f, WHAT(" onset"), 0, 1);
        return;
    }
    long duration = last - first + 1, off = duration - INJECT_FRAMES;
    if (off < -1115 || off > 1115)
        fail(f, WHAT(" duration frames"), duration, INJECT_FRAMES);
    // The peak, 10 ms inside each end; within 0.25 dB.
    long in0 = first + RATE / 100, in1 = last - RATE / 100;
    double top = 0;
    for (long i = in0; i <= in1; i++) {
        double x = captured_[2 * i + c] * scale;
        if (x < 0)
            x = -x;
        if (x > top)
            top = x;
    }
    if (!(top >= peak * 0.971628 && top <= peak * 1.029201))
        fail(f, WHAT(" peak per mille"), (long long)(top * 1000), (long long)(peak * 1000));
    // The frequency from rising zero crossings, interpolated; within 0.5 %.
    double t0 = -1, t1 = -1;
    long crossings = 0;
    for (long i = in0 + 1; i <= in1; i++) {
        double a = captured_[2 * (i - 1) + c], b = captured_[2 * i + c];
        if (a < 0 && b >= 0) {
            double t = (double)(i - 1) + a / (a - b);
            if (t0 < 0)
                t0 = t;
            t1 = t;
            crossings++;
        }
    }
    double est = crossings > 1 ? (double)(crossings - 1) * RATE / (t1 - t0) : 0;
    if (!(est >= hz * 0.995 && est <= hz * 1.005))
        fail(f, WHAT(" frequency mHz"), (long long)(est * 1000), (long long)(hz * 1000));
    // No gap: a run below a tenth of the peak longer than an eighth of a
    // period (at least 3 samples) inside the tone.
    long run = 0, longest = 0, limit = (long)(RATE / hz / 8);
    if (limit < 3)
        limit = 3;
    for (long i = first; i <= last; i++) {
        double x = captured_[2 * i + c] * scale;
        if (x < edge && x > -edge) {
            if (++run > longest)
                longest = run;
        } else
            run = 0;
    }
    if (longest > limit)
        fail(f, WHAT(" gap samples"), longest, limit);
    // Silence (below 0.001) outside, 5 ms clear of each edge.
    long loud = 0;
    for (uint32_t i = 0; i < n; i++) {
        if ((long)i >= first - RATE / 200 && (long)i <= last + RATE / 200)
            continue;
        double x = captured_[2 * i + c] * scale;
        if (x >= 0.001 || x <= -0.001)
            loud++;
    }
    is(f, WHAT(" samples above -60 dBFS outside the tone"), loud, 0);
#undef WHAT
}

// ------------------------------------------------------------ the run

static HANDLE thread(LPTHREAD_START_ROUTINE fn) {
    return CreateThread(0, 0, fn, 0, 0, 0);
}

void entry(void) {
    if (!on_minwine()) {
        out("m9 audio service: skip (not minwine: operation 114 is minwine's private bridge)\n");
        ExitProcess(0);
    }
    LARGE_INTEGER freq;
    QueryPerformanceFrequency(&freq);
    qpc_tolerance_ = freq.QuadPart / 1000; // 1 ms (D471)
    make_tone();

    discovery();
    format();
    open_checks();

    // Capture first, so it runs before the injection (D471).
    Family *f = &capture_;
    OpenRecord r;
    cap_event_ = CreateEventW(0, FALSE, FALSE, 0);
    uint64_t v = open_stream(1, mic_guid_, TAG_PCM, 16, NO_MASK, CAPTURE_CAPACITY, cap_event_, &r);
    is(f, "open", LOW(v), S_SUCCESS);
    cap_id_ = r.id;
    yes(f, "capacity granted", r.capacity >= CAPTURE_CAPACITY);
    is(f, "start", LOW(A(SEL_START_STREAM, cap_id_)), S_SUCCESS);
    HANDLE read_thread = thread(reader);

    // The playback stream (D471: 48000 Hz stereo F32, FL FR, 200 ms).
    Family *p = &playback_, *b = &bounds_, *l = &lifecycle_;
    play_event_ = CreateEventW(0, FALSE, FALSE, 0);
    v = open_stream(0, sink_guid_, TAG_FLOAT, 32, 3, PLAY_CAPACITY, play_event_, &r);
    is(&open_, "playback open", LOW(v), S_SUCCESS);
    is(&open_, "zero in the record's last field", r.zero, 0);
    yes(&open_, "playback capacity granted", r.capacity >= PLAY_CAPACITY);
    yes(&open_, "playback capacity at most 2 s", r.capacity <= 2 * RATE);
    play_id_ = r.id;
    play_capacity_ = r.capacity;
    yes(&open_, "stream id nonzero", play_id_ != 0 && cap_id_ != 0 && play_id_ != cap_id_);

    // Bounds.
    static float big_[2 * (2 * RATE + 1)];
    v = A(SEL_WRITE, play_id_, (uint64_t)(uintptr_t)big_, play_capacity_ + 1, 0);
    is(b, "oversized write", LOW(v), S_BUFFER_TOO_SMALL);
    is(b, "oversized write padding", HIGH(v), 0);
    Status s;
    is(b, "status", status_of(play_id_, &s), S_SUCCESS);
    is(b, "nothing written", (long long)s.written, 0);
    is(b, "padding after the refusal", s.padding, 0);
    is(b, "one overflow", (long long)s.overflows, 1);
    is(b, "stopped after open", s.state, 0);
    is(b, "status of id 0", status_of(0, &s), S_INVALID_HANDLE);
    is(b, "write to id 0", LOW(A(SEL_WRITE, 0, (uint64_t)(uintptr_t)tone_, 1, 0)), S_INVALID_HANDLE);
    is(b, "unknown selector", LOW(A(99)), S_NOT_IMPLEMENTED);
    int16_t small[4];
    is(b, "read from playback", LOW(A(SEL_READ, play_id_, (uint64_t)(uintptr_t)small, 2)), S_INVALID_DEVICE_REQUEST);
    is(b, "write to capture", LOW(A(SEL_WRITE, cap_id_, (uint64_t)(uintptr_t)small, 1, 0)), S_INVALID_DEVICE_REQUEST);
    float factors[9] = {1, 1, 1, 1, 1, 1, 1, 1, 1};
    union {
        float f;
        uint32_t u;
    } one = {1.0f};
    is(b, "nine factors", LOW(A(SEL_GAIN, play_id_, one.u, (uint64_t)(uintptr_t)factors, 9)), S_INVALID_PARAMETER);

    // Playback: fill to the capacity, then start (D471).
    uint32_t pre = play_capacity_ < TONE_FRAMES ? play_capacity_ : TONE_FRAMES;
    is(p, "prefill", LOW(A(SEL_WRITE, play_id_, (uint64_t)(uintptr_t)tone_, pre, 0)), S_SUCCESS);
    tone_pos_ = pre;
    is(p, "status before start", status_of(play_id_, &s), S_SUCCESS);
    is(p, "padding before start", s.padding, pre);
    is(p, "consumed before start", (long long)s.consumed, 0);
    HANDLE feed_thread = thread(feeder);
    v = A(SEL_START_STREAM, play_id_);
    is(p, "start", LOW(v), S_SUCCESS);
    is(p, "start changed the state", HIGH(v), 1);
    v = A(SEL_START_STREAM, play_id_);
    is(p, "start again", LOW(v), S_SUCCESS);
    is(p, "start again changed nothing", HIGH(v), 0);
    is(p, "reset while running", LOW(A(SEL_RESET, play_id_)), S_INVALID_DEVICE_STATE);
    yes(p, "feeder ended", WaitForSingleObject(feed_thread, 15000) == WAIT_OBJECT_0);
    CloseHandle(feed_thread);

    // Lifecycle.
    v = A(SEL_STOP_STREAM, play_id_);
    is(l, "stop", LOW(v), S_SUCCESS);
    is(l, "stop changed the state", HIGH(v), 1);
    v = A(SEL_STOP_STREAM, play_id_);
    is(l, "stop again", LOW(v), S_SUCCESS);
    is(l, "stop again changed nothing", HIGH(v), 0);
    // Silence written while stopped stays queued; the position stays.
    is(l, "silent write while stopped", LOW(A(SEL_WRITE, play_id_, 0, 4800, WRITE_SILENT)), S_SUCCESS);
    Status a, c;
    is(l, "status", status_of(play_id_, &a), S_SUCCESS);
    Sleep(100);
    is(l, "status after 100 ms", status_of(play_id_, &c), S_SUCCESS);
    is(l, "stopped", c.state, 0);
    is(l, "consumed frozen while stopped", (long long)c.consumed, (long long)a.consumed);
    is(l, "padding kept while stopped", c.padding, 4800);
    is(l, "reset", LOW(A(SEL_RESET, play_id_)), S_SUCCESS);
    is(l, "status after reset", status_of(play_id_, &c), S_SUCCESS);
    is(l, "epoch after reset", (long long)c.epoch, 1);
    is(l, "written after reset", (long long)c.written, 0);
    is(l, "consumed after reset", (long long)c.consumed, 0);
    is(l, "padding after reset", c.padding, 0);
    yes(l, "underflows kept by reset", c.underflows >= 1 && c.underflows == a.underflows);
    is(l, "overflows kept by reset", (long long)c.overflows, 1);
    is(l, "close", LOW(A(SEL_CLOSE, play_id_)), S_SUCCESS);
    is(l, "status of the closed id", status_of(play_id_, &c), S_INVALID_HANDLE);
    is(l, "close again", LOW(A(SEL_CLOSE, play_id_)), S_INVALID_HANDLE);

    // Capture: the reader's frames, then D476's relations.
    yes(f, "reader ended", WaitForSingleObject(read_thread, 20000) == WAIT_OBJECT_0);
    CloseHandle(read_thread);
    is(f, "discontinuities reported", cap_discontinuities_, 0);
    is(f, "status", cap_status_answer_, S_SUCCESS);
    is(f, "stop", cap_stop_answer_, S_SUCCESS);
    is(f, "direction", cap_status_.direction, 1);
    is(f, "running", cap_status_.state, 1);
    is(f, "epoch", (long long)cap_status_.epoch, 0);
    is(f, "delivered is what was read", (long long)cap_status_.delivered, frames_read_);
    yes(f, "delivered at most captured", cap_status_.delivered <= cap_status_.captured);
    is(f, "discontinuities counted", (long long)cap_status_.discontinuities, 0);
    if (!capture_.failures) {
        check_channel("left", 0, 660, 0.5);
        check_channel("right", 1, 990, 0.25);
    }
    is(f, "status after stop", status_of(cap_id_, &s), S_SUCCESS);
    is(f, "stopped", s.state, 0);
    is(f, "close", LOW(A(SEL_CLOSE, cap_id_)), S_SUCCESS);

    int failures = 0;
    for (unsigned i = 0; i < sizeof families / sizeof families[0]; i++) {
        report(families[i]);
        failures += families[i]->failures;
    }
    if (bridge_.failures) {
        report(&bridge_);
        failures += bridge_.failures;
    }
    out(failures ? "m9 audio service: fail\n" : "m9 audio service: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
