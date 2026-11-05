// level: crt
// Common benchmark `printf` (D180): fprintf-to-file throughput, including
// the final fflush. UCRT startup, setup, readback and closes are not timed.

#include <locale.h>
#include <stdio.h>

// Keep failure diagnostics off the protocol's stdout, including clock errors.
#define BENCH_DIAGNOSTIC(s) ((void)fputs((s), stderr))
#include "bench.h"

#define OPERATIONS 100000
#define RECORD_SIZE 26
#define READ_RECORDS 256

static char stream_buffer[65536];
static unsigned char readback[READ_RECORDS * RECORD_SIZE];

int main(void) {
    if (!setlocale(LC_ALL, "C"))
        bench_fail("setlocale");
    FILE *writer = fopen("printf-output.bin", "wb");
    if (!writer)
        bench_fail("fopen wb");
    if (setvbuf(writer, stream_buffer, _IOFBF, sizeof stream_buffer) != 0)
        bench_fail("setvbuf");

    LONGLONG frequency = bench_frequency();
    LONGLONG start = bench_now();
    for (unsigned i = 0; i < OPERATIONS; i++) {
        if (fprintf(writer, "%08u %s %.6f\n", (unsigned)i, "minwine", 1.25) != RECORD_SIZE)
            bench_fail("fprintf return");
    }
    if (fflush(writer) != 0)
        bench_fail("fflush");
    LONGLONG end = bench_now();

    // Read through an independent stream before fclose can flush the writer.
    FILE *reader = fopen("printf-output.bin", "rb");
    if (!reader)
        bench_fail("fopen rb");
    long long checked = 0;
    while (checked < OPERATIONS) {
        unsigned records = OPERATIONS - (unsigned)checked;
        if (records > READ_RECORDS)
            records = READ_RECORDS;
        size_t bytes = records * RECORD_SIZE;
        if (fread(readback, 1, bytes, reader) != bytes)
            bench_fail("short readback");
        for (unsigned r = 0; r < records; r++) {
            const unsigned char *record = readback + r * RECORD_SIZE;
            unsigned value = (unsigned)checked;
            // No printf-family function generates the expected decimal bytes.
            for (int digit = 7; digit >= 0; digit--) {
                if (record[digit] != '0' + value % 10)
                    bench_fail("integer bytes");
                value /= 10;
            }
            static const char suffix[] = " minwine 1.250000\n";
            for (unsigned j = 0; j < sizeof suffix - 1; j++) {
                if (record[8 + j] != (unsigned char)suffix[j])
                    bench_fail("literal bytes");
            }
            checked++;
        }
    }
    // Exactly 100000 * 26 bytes followed by EOF, with no read error.
    if (fread(readback, 1, 1, reader) != 0 || !feof(reader) || ferror(reader))
        bench_fail("file size or read error");
    if (fclose(reader) != 0)
        bench_fail("fclose reader");
    if (fclose(writer) != 0)
        bench_fail("fclose writer");
    bench_report("printf", OPERATIONS, frequency, start, end, checked);
}
