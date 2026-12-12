// Probe: dump C getPianoKey over a period sweep in both period modes for
// byte-comparison against the Rust port.
#include <stdio.h>
#include "ft2_header.h"
#include "ft2_replayer.h"
#include "ft2_audio.h"

int main(void)
{
    const int32_t periods[] = { 0, 100, 1000, 1712, 4672, 6848, 12800, 32000 };
    const int8_t fts[] = { 0, 28, -28 };
    const int8_t rels[] = { 0, 5, -12 };
    FILE *f = fopen("/tmp/piano_c.bin", "wb");
    for (int lin = 0; lin < 2; lin++)
    {
        audio.linearPeriodsFlag = lin ? 1 : 0;
        for (size_t p = 0; p < sizeof periods / sizeof periods[0]; p++)
            for (size_t t = 0; t < sizeof fts / sizeof fts[0]; t++)
                for (size_t r = 0; r < sizeof rels / sizeof rels[0]; r++)
                {
                    int32_t note = getPianoKey(periods[p], fts[t], rels[r]);
                    fwrite(&note, sizeof note, 1, f);
                }
    }
    fclose(f);
    fprintf(stderr, "dumped\n");
    return 0;
}
