#!/bin/bash
# Build the headless ft2-clone ground-truth renderer (ft2h).
#
# Compiles every ft2-clone source file EXCEPT ft2_main.c (the only main()) and
# the C++ rtmidi tree (MIDI is entirely behind HAS_MIDI, which we leave
# undefined), plus this directory's main.c, then links against SDL2. The result
# drives ft2-clone's own replayer+mixer+loader to render a module to WAV.
#
#   ./build.sh            # uses $HOME/repo/ft2-clone/src
#   FT2_SRC=/path ./build.sh
set -uo pipefail

FT2_SRC="${FT2_SRC:-$HOME/repo/ft2-clone/src}"
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/build"

[ -d "$FT2_SRC" ] || { echo "ft2-clone src not found: $FT2_SRC"; exit 1; }

rm -rf "$OUT"
mkdir -p "$OUT/obj"
: > "$OUT/build.log"
: > "$OUT/fails.log"

export FT2_SRC OUT
SDL_CFLAGS=$(pkg-config --cflags sdl2)
SDL_LIBS=$(pkg-config --libs sdl2)
export SDL_CFLAGS SDL_LIBS
OPT="${OPT:--O2}"

echo "compiling ft2-clone sources from $FT2_SRC ($OPT) ..."
# Mirror CMake's non-recursive globs: top-level src/ plus gfxdata/ mixer/
# scopes/ modloaders/ smploaders/. This skips ft2_main.c (the app main) and
# standalone tool programs nested in subdirs (gfxdata/bmp_win32 tools/bin2h.c,
# helpdata/code/ft2hlp_to_h.c) which have their own main().
{
  find "$FT2_SRC" -maxdepth 1 -name '*.c' ! -name 'ft2_main.c' -print0
  for d in gfxdata mixer scopes modloaders smploaders; do
    [ -d "$FT2_SRC/$d" ] && find "$FT2_SRC/$d" -maxdepth 1 -name '*.c' -print0
  done
} | xargs -0 -P "$(nproc)" -I{} bash -c '
    src="$1"
    rel="${src#"$FT2_SRC"/}"
    obj="$OUT/obj/$(printf "%s" "$rel" | tr "/" "_").o"
    gcc -c '"$OPT"' -I"$FT2_SRC" $SDL_CFLAGS "$src" -o "$obj" 2>>"$OUT/build.log" \
      || printf "FAIL: %s\n" "$rel" >>"$OUT/fails.log"
  ' _ {}

if [ -s "$OUT/fails.log" ]; then
  echo "=== compile failures ==="
  cat "$OUT/fails.log"
  echo "=== build.log tail ==="
  tail -25 "$OUT/build.log"
  exit 1
fi

echo "compiling harness main.c ..."
gcc -c "$OPT" -I"$FT2_SRC" $SDL_CFLAGS "$HERE/main.c" -o "$OUT/obj/_harness_main.o" 2>>"$OUT/build.log" || {
  echo "main.c compile failed:"; tail -30 "$OUT/build.log"; exit 1; }

echo "linking ..."
gcc "$OUT"/obj/*.o $SDL_LIBS -lm -lpthread -o "$HERE/ft2h" 2>>"$OUT/build.log" || {
  echo "=== link errors ==="; tail -50 "$OUT/build.log"; exit 1; }

echo "built $HERE/ft2h"