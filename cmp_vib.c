
#include <stdio.h>
#include "ft2_header.h"
#include "ft2_bmp.h"
#include "ft2_radiobuttons.h"
int main(void) {
    if (!loadBMPs()) { fprintf(stderr, "bmp fail\n"); return 1; }
    FILE *f = fopen("/tmp/vibwave.rgb", "wb");
    for (int i = 0; i < 4; i++) fwrite(&bmp.vibratoWaveforms[i*(12*10)], 1, 12*10, f);
    fclose(f);
    f = fopen("/tmp/radiobtn.rgb", "wb");
    fwrite(bmp.radiobuttonGfx, 1, RADIOBUTTON_W*RADIOBUTTON_H*2, f);
    fclose(f);
    f = fopen("/tmp/checkbox.rgb", "wb");
    fwrite(bmp.checkboxGfx, 1, 4*13*12, f);
    fclose(f);
    fprintf(stderr, "RBW %d RBH %d\n", RADIOBUTTON_W, RADIOBUTTON_H);
    return 0;
}
