#include <stdio.h>
#include "ft2_header.h"
#include "ft2_bmp.h"
#include "ft2_gfxdata.h"

int main(void)
{
	if (!loadBMPs())
	{
		fprintf(stderr, "bmp load failed\n");
		return 1;
	}
	if (bmp.ft2AboutLogo == NULL)
	{
		fprintf(stderr, "logo null\n");
		return 1;
	}
	for (int y = 0; y < 78; y++)
	{
		for (int x = 0; x < 541; x++)
		{
			uint32_t p = bmp.ft2AboutLogo[y * 541 + x];
			putchar((char)((p >> 16) & 0xFF));
			putchar((char)((p >> 8) & 0xFF));
			putchar((char)(p & 0xFF));
		}
	}
	return 0;
}
