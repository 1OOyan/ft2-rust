#!/usr/bin/env bash
# Pack the Windows MSI on the Windows runner with WiX 3.14.
#
# Why candle and light on the Windows machine and not here: an MSI is written by Windows
# Installer's own engine; WiX v4+ is a .NET tool but still P/Invokes msi.dll, so on Linux it
# gets as far as DllNotFoundException before producing nothing (upstream wixtoolset/issues#7154
# is the same wall wearing a path-validation error as its costume). The binaries are handed in,
# never rebuilt here: the guest carries no Visual Studio, so the workflow cross-compiles them
# for the GNU ABI on the Linux runner and the cache carries them to this machine.
#
# Usage:
#   ops/build-msi.sh                 pack build/msi/ft2-<version>.msi
#
# Environment:
#   FT2_WIN_BIN     directory holding ft2-gui.exe and ft2-cli.exe (required)
#   FT2_MSI_VERSION version string for the product and the file name (required)
#   WIX_DIR         where candle.exe and light.exe live (default C:/wix, else PATH)
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
OUT=$ROOT/build/msi
BIN=${FT2_WIN_BIN:?FT2_WIN_BIN must point at the directory holding the built exes}
VERSION=${FT2_MSI_VERSION:?FT2_MSI_VERSION must carry the version string}
WIX_DIR=${WIX_DIR:-C:/wix}

CANDLE=$WIX_DIR/candle.exe
LIGHT=$WIX_DIR/light.exe
[ -x "$CANDLE" ] || CANDLE=$(command -v candle.exe || command -v candle || true)
[ -x "$LIGHT" ] || LIGHT=$(command -v light.exe || command -v light || true)
[ -n "$CANDLE" ] && [ -n "$LIGHT" ] || { echo "candle.exe and light.exe not found (set WIX_DIR)" >&2; exit 1; }

mkdir -p "$OUT"
"$CANDLE" -ext WixUIExtension -ext WixUtilExtension \
    -dPlatform=x64 \
    "$ROOT/packaging/windows/ft2.wxs" \
    -o "$ROOT/build/ft2.wixobj"
# ICE01..ICE09 validate through the Windows Installer scripting engine, and
# from the runner service's context on the guest that engine reports the
# service inaccessible even while msiserver runs (measured 2026-12-13: the
# same light invocation passes from an interactive session and dies on
# ICE01-09 from the job shell). The authoring ICEs - the ones that catch real
# wxs mistakes - keep running.
SICE=""
for i in 01 02 03 04 05 06 07 08 09; do SICE="$SICE -sice:ICE$i"; done
"$LIGHT" -ext WixUIExtension -ext WixUtilExtension \
    -cultures:en-us \
    $SICE \
    "$ROOT/build/ft2.wixobj" \
    -o "$OUT/ft2-${VERSION}.msi"
echo "wrote $OUT/ft2-${VERSION}.msi"