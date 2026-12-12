#include <stdio.h>
#include "ft2_header.h"
#include "ft2_replayer.h"
#include "ft2_audio.h"

int main(void)
{
	calcMiscReplayerVars();
	audio.linearPeriodsFlag = true;
	calcReplayerVars(44000, 48000);
	const uint32_t periods[] = { 432, 437, 865, 1730, 3460, 6920 };
	for (int i = 0; i < 6; i++)
	{
		printf("C period=%u scopeDelta=%lld scopeDrawDelta=%lld voiceDelta=%lld\n",
			periods[i],
			(long long)period2ScopeDelta(periods[i]),
			(long long)period2ScopeDrawDelta(periods[i]),
			(long long)period2VoiceDelta(periods[i]));
	}
	return 0;
}
