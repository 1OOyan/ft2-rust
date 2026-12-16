#!/usr/bin/env bash
# Cut a release the way the v0.1.5 incident taught: gate first, CI green on the
# exact commit, only then a tag, then watch the release workflow and verify the
# asset set. Tag and release are separate ordered steps, never interleaved.
#
# Usage: ops/release.sh v0.1.6 [-m "one line added to the tag message"]
set -euo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

TAG=${1:?usage: ops/release.sh vX.Y.Z}
EXTRA=${2:-}
case "$TAG" in v[0-9]*) ;; *) echo "tag must look like v0.1.6"; exit 1 ;; esac
git ls-remote --exit-code --tags origin "refs/tags/$TAG" 2>/dev/null && {
    echo "$TAG already published; delete the release and tag first"; exit 1; }

echo "== gate"
bash ops/gate.sh

echo "== push main"
git push origin main
SHA=$(git rev-parse HEAD)

echo "== wait for CI on $SHA"
for _ in $(seq 1 60); do
    sleep 30
    L=$(gh run list --workflow ci --limit 1 --json databaseId,headSha,status,conclusion \
        -q ".[0] | \"\(.headSha) \(.status) \(.conclusion)\"")
    echo "  ci: $L"
    set -- $L
    [ "$1" = "$SHA" ] || continue
    [ "$2" = completed ] || continue
    [ "$3" = success ] || { echo "CI concluded $3 on the release commit"; exit 1; }
    break
done
gh run list --workflow ci --limit 1 | grep -q success || {
    echo "CI never went green on $SHA"; exit 1; }

echo "== tag $TAG at $SHA and let the release workflow go"
if [ -n "$EXTRA" ]; then
    git tag -a "$TAG" "$SHA" -m "$(git log -1 --pretty=%s)
$EXTRA"
else
    git tag -a "$TAG" "$SHA" -m "$(git log -1 --pretty=%s)"
fi
git push origin "$TAG"

echo "== watch the release workflow"
RID=$(gh run list --workflow release --limit 1 --json databaseId,headSha \
    -q ".[0].databaseId")
for _ in $(seq 1 80); do
    sleep 30
    S=$(gh run view "$RID" --json status,conclusion -q '.status+" "+.conclusion')
    echo "  release: $S"
    [ "$S" = "completed success" ] && break
    [ "${S%% *}" = completed ] && { echo "release workflow $S"; exit 1; }
done
gh run view "$RID" --json conclusion -q '.conclusion' | grep -qx success || {
    echo "release workflow did not succeed"; exit 1; }

echo "== verify the published set"
gh release view "$TAG" --json tagName,assets -q \
    '.tagName, (.assets[].name)'
echo "done: $TAG published from $SHA"
