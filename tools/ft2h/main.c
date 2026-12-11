// Headless ft2-clone ground-truth renderer.
//
// Compiles against ft2-clone's own replayer + mixer + XM loader (see build.sh)
// and renders a module to a 16-bit stereo WAV using the exact same code path as
// ft2-clone's "render to WAV" feature (dump_Init setup + the renderWavThread
// tick loop + mixReplayerTickToBuffer). This gives a definitive reference to
// compare ft2-clone-rs against, instead of the close-but-not-quite libxmp.
//
// Usage: ft2h <in.xm> <out.wav> [freq] [seconds] [amp]

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <unistd.h>

#include "ft2_header.h"
#include "ft2_replayer.h"
#include "ft2_audio.h"
#include "ft2_structs.h"
#include "ft2_config.h"
#include "ft2_unicode.h"
#include "ft2_module_loader.h"
#include "ft2_pattern_ed.h"
#include "ft2_diskop.h"
#include "ft2_video.h"
#include "ft2_palette.h"
#include "ft2_tables.h"

// Render one tick the way dump_TickReplayer() does.
static void harness_tick_replayer(void)
{
	replayerBusy = true;
	if (!musicPaused)
	{
		if (audio.volumeRampingFlag)
			resetRampVolumes();
		tickReplayer();
		updateVoices();
	}
	replayerBusy = false;
}

static void write_wav(FILE *f, uint32_t freq, uint32_t samplesPerChannel,
                      const int16_t *pcm)
{
	uint32_t dataSize = samplesPerChannel * 2 * 2; // stereo, 16-bit
	uint32_t chunkSize = 36 + dataSize;
	uint32_t sampleRate = freq;
	uint16_t numChannels = 2, bitsPerSample = 16;
	uint32_t byteRate = sampleRate * numChannels * bitsPerSample / 8;
	uint16_t blockAlign = numChannels * bitsPerSample / 8;
	uint32_t fmtSize = 16, audioFormat = 1; // PCM

	fwrite("RIFF", 1, 4, f);
	fwrite(&chunkSize, 4, 1, f);
	fwrite("WAVE", 1, 4, f);
	fwrite("fmt ", 1, 4, f);
	fwrite(&fmtSize, 4, 1, f);
	fwrite(&audioFormat, 2, 1, f);
	fwrite(&numChannels, 2, 1, f);
	fwrite(&sampleRate, 4, 1, f);
	fwrite(&byteRate, 4, 1, f);
	fwrite(&blockAlign, 2, 1, f);
	fwrite(&bitsPerSample, 2, 1, f);
	fwrite("data", 1, 4, f);
	fwrite(&dataSize, 4, 1, f);
	fwrite(pcm, sizeof (int16_t), (size_t) samplesPerChannel * 2, f);
}

int main(int argc, char **argv)
{
	if (argc < 3)
	{
		fprintf(stderr, "usage: ft2h <in.xm> <out.wav> [freq] [seconds] [amp]\n");
		return 2;
	}
	const char *inPath  = argv[1];
	const char *outPath = argv[2];
	uint32_t freq    = (argc > 3) ? (uint32_t) atoi(argv[3]) : 48000;
	double     secs    = (argc > 4) ? atof(argv[4]) : 6.0;
	int16_t    amp     = (argc > 5) ? (int16_t) atoi(argv[5]) : 32;

	// Replicate the slice of ft2_main's startup the headless render path needs.
	// initializeVars() is static, so do the essential bits: allocate the editor
	// UNICHAR buffers (normally allocated by ft2_gui/ft2_diskop init), then load
	// config defaults and set up the replayer (base instruments + period LUTs).
	char cwd[4096];
	if (getcwd(cwd, sizeof (cwd)) == NULL)
		strcpy(cwd, "/");

	enum { PATHBUF = 8192 };
	editor.binaryPathU  = (UNICHAR *) malloc(PATHBUF * sizeof (UNICHAR));
	editor.tmpFilenameU = (UNICHAR *) malloc(PATHBUF * sizeof (UNICHAR));
	if (editor.binaryPathU == NULL || editor.tmpFilenameU == NULL)
	{
		fprintf(stderr, "oom\n");
		return 1;
	}
	strcpy((char *) editor.binaryPathU, cwd);
	((char *) editor.tmpFilenameU)[0] = '\0';

	calcMiscReplayerVars();
	loadConfigOrSetDefaults();
	if (!setupReplayer())
	{
		fprintf(stderr, "setupReplayer failed\n");
		return 1;
	}
	if (!setupDiskOp())
	{
		fprintf(stderr, "setupDiskOp failed\n");
		return 1;
	}

	// The module-load path triggers GUI drawing (hideTopScreen -> drawFramework
	// -> hLine/fillRect), which writes to a software framebuffer. Headless there
	// is no SDL video, so just allocate the framebuffer + set the palette; the
	// screen-present step is skipped.
	video.frameBuffer = (uint32_t *) calloc(SCREEN_W * SCREEN_H, sizeof (uint32_t));
	if (video.frameBuffer == NULL)
	{
		fprintf(stderr, "oom\n");
		return 1;
	}
	setPalette(palTable[0], false);

	// Synchronous load + setupLoadedModule + startPlaying (ft2-clone's own path).
	char *loadArgs[2] = { argv[0], (char *) inPath };
	if (!handleModuleLoadFromArg(2, loadArgs))
	{
		fprintf(stderr, "load failed: %s\n", inPath);
		return 1;
	}

	// Setup mirroring dump_Init().
	setSongPos(0, 0, RESET_SONG_TICK);
	playMode = PLAYMODE_SONG;
	songPlaying = true;
	resetChannels();
	setNewAudioFreq(freq);
	setAudioAmp(amp, 256, false); // masterVol 256 (config is zero headless)
	stopVoices();
	song.globalVolume = 64;
	setMixerBPM(song.BPM);
	resetPlaybackTime();

	// Render `secs` seconds tick-by-tick into a buffer (mirrors renderWavThread).
	uint32_t totalSamples = (uint32_t) (freq * secs + 0.5);
	uint32_t maxTick = (uint32_t) ceil((double) freq / (MIN_BPM / 2.5)) + 2;
	int16_t *pcm = (int16_t *) malloc(((size_t) totalSamples + maxTick) * 2 * sizeof (int16_t));
	if (pcm == NULL)
	{
		fprintf(stderr, "oom\n");
		return 1;
	}
	uint32_t tickSamplesFrac = 0;
	uint32_t pairsWritten = 0; // stereo samples written

	while (pairsWritten < totalSamples)
	{
		harness_tick_replayer();

		uint32_t tickSamples = audio.samplesPerTickInt;
		tickSamplesFrac += audio.samplesPerTickFrac;
		if (tickSamplesFrac >= BPM_FRAC_SCALE)
		{
			tickSamplesFrac &= BPM_FRAC_MASK;
			tickSamples++;
		}
		if (tickSamples > maxTick)
			tickSamples = maxTick;

		uint32_t toMix = tickSamples;
		if (pairsWritten + toMix > totalSamples)
			toMix = totalSamples - pairsWritten;
		if (toMix == 0)
			break;

		mixReplayerTickToBuffer(toMix, pcm + (size_t) pairsWritten * 2, 16);
		pairsWritten += toMix;
	}

	FILE *out = fopen(outPath, "wb");
	if (out == NULL)
	{
		fprintf(stderr, "cannot open %s\n", outPath);
		free(pcm);
		return 1;
	}
	write_wav(out, freq, pairsWritten, pcm);
	fclose(out);

	fprintf(stderr, "rendered %u samples (%.2fs) of %s -> %s @%uHz\n",
	        pairsWritten, (double) pairsWritten / freq, inPath, outPath, freq);
	free(pcm);
	free(editor.binaryPathU);
	return 0;
}