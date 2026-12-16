#!/usr/bin/env sh
# Cheap Linux-side checks over the packaging inputs. Today's lesson: the MSI
# broke on a file the WiX source referenced with a bare relative path, and
# nothing caught it until the tag fired a 15-minute Windows job (LGHT0103).
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

fail=0

# every ops script must at least parse
for f in ops/*.sh; do
    bash -n "$f" || { echo "lint: $f does not parse"; fail=1; }
done

# the WiX source: literal relative paths must exist in the tree (candle
# resolves them against its CWD, so a bare ..\ is always a bug); $(env.X)
# references must be supplied by the workflow or build-msi.sh
sed -n 's/.*\(Source\|SourceFile\)="\([^"]*\)".*/\2/p' packaging/windows/ft2.wxs |
while IFS= read -r p; do
    case "$p" in
    '$(env.'*)
        v=$(printf '%s' "$p" | sed -n 's/^\$(env\.\([A-Za-z0-9_]*\)).*/\1/p')
        grep -rq "\b$v\b" .github/workflows ops/build-msi.sh || {
            echo "lint: $v is referenced by the wxs but never set"; exit 1; }
        ;;
    *)
        wp="$ROOT/${p//\\//}"
        [ -f "$wp" ] || { echo "lint: wxs source file $p not in the tree"; exit 1; }
        ;;
    esac
done || fail=1

# the icon the exe resource and the MSI both claim to carry
[ -f ft2-gui/assets/icon/ft2-clone.ico ] || { echo 'lint: ft2-gui/assets/icon/ft2-clone.ico missing'; fail=1; }

[ "$fail" = 0 ] && echo 'lint-packaging: ok'
exit "$fail"
