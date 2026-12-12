// Probe: dump C's default std* instrument-envelope presets (the Predef.
// buttons' source data) after loadConfigOrSetDefaults, as raw little-endian
// arrays for transcription into the Rust GUI.
#include <stdio.h>
#include "ft2_header.h"
#include "ft2_config.h"

int main(void)
{
    loadConfigOrSetDefaults();

    FILE *f = fopen("/tmp/stdpresets.bin", "wb");
    if (f == NULL)
        return 1;

    for (int n = 0; n < 6; n++)
    {
        fwrite(&config.stdVolEnvLength[n], sizeof config.stdVolEnvLength[n], 1, f);
        fwrite(&config.stdVolEnvSustain[n], sizeof config.stdVolEnvSustain[n], 1, f);
        fwrite(&config.stdVolEnvLoopStart[n], sizeof config.stdVolEnvLoopStart[n], 1, f);
        fwrite(&config.stdVolEnvLoopEnd[n], sizeof config.stdVolEnvLoopEnd[n], 1, f);
        fwrite(&config.stdVolEnvFlags[n], sizeof config.stdVolEnvFlags[n], 1, f);
        fwrite(&config.stdPanEnvLength[n], sizeof config.stdPanEnvLength[n], 1, f);
        fwrite(&config.stdPanEnvSustain[n], sizeof config.stdPanEnvSustain[n], 1, f);
        fwrite(&config.stdPanEnvLoopStart[n], sizeof config.stdPanEnvLoopStart[n], 1, f);
        fwrite(&config.stdPanEnvLoopEnd[n], sizeof config.stdPanEnvLoopEnd[n], 1, f);
        fwrite(&config.stdPanEnvFlags[n], sizeof config.stdPanEnvFlags[n], 1, f);
        fwrite(&config.stdFadeout[n], sizeof config.stdFadeout[n], 1, f);
        fwrite(&config.stdVibRate[n], sizeof config.stdVibRate[n], 1, f);
        fwrite(&config.stdVibDepth[n], sizeof config.stdVibDepth[n], 1, f);
        fwrite(&config.stdVibSweep[n], sizeof config.stdVibSweep[n], 1, f);
        fwrite(&config.stdVibType[n], sizeof config.stdVibType[n], 1, f);
        for (int e = 0; e < 2; e++)
            for (int p = 0; p < 12; p++)
                for (int c = 0; c < 2; c++)
                    fwrite(&config.stdEnvPoints[n][e][p][c], sizeof config.stdEnvPoints[n][e][p][c], 1, f);
    }
    fclose(f);
    fprintf(stderr, "dumped\n");
    return 0;
}