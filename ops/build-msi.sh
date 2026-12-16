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

# the MSI icon path handed to candle through the preprocessor env (the wxs
# must not carry a bare relative path: candle resolves it against its CWD).
# The workflow passes a Windows path directly; local runs convert.
if [ -z "${FT2_ICO:-}" ]; then
    _ico="$ROOT/ft2-gui/assets/icon/ft2-clone.ico"
    if command -v cygpath >/dev/null 2>&1; then
        FT2_ICO=$(cygpath -w "$_ico")
    else
        FT2_ICO=${_ico//\//\\}
    fi
    export FT2_ICO
fi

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
# The full ICE suite runs here: the guest runner now works jobs as LocalSystem
# (measured 2026-12-13: NETWORK SERVICE carries no profile and its msiapi COM
# activation dies on the ICE01-13 scripting-engine family while msiserver runs;
# a SYSTEM-context run of the same light invocation passes every ICE)
"$LIGHT" -ext WixUIExtension -ext WixUtilExtension \
    -cultures:en-us \
    "$ROOT/build/ft2.wixobj" \
    -o "$OUT/ft2-${VERSION}.msi"
echo "wrote $OUT/ft2-${VERSION}.msi"