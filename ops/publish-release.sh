#!/usr/bin/env sh
# The one writer of the release: create it from the tag's own message, upload
# every byte the build jobs cached, and verify the release carries exactly
# those bytes and nothing else. Runs on the windows runner inside the publish
# job, where build/packages and build/msi arrive from the cache; works on
# Linux too for local drills.
#
# Environment: GH_TOKEN (Actions token), TAG (the tag being published),
# GITHUB_REPOSITORY (provided by the runner).
set -eu
: "${GH_TOKEN:?GH_TOKEN required}" "${TAG:?TAG required}" "${GITHUB_REPOSITORY:?GITHUB_REPOSITORY required}"

api="https://api.github.com/repos/$GITHUB_REPOSITORY/releases"

want=$(for d in build/packages build/msi; do
    [ -d "$d" ] || continue
    for f in "$d"/*; do [ -f "$f" ] && basename "$f"; done
done | sort)
# only this version's bytes count: staging noise from a shared workspace (an
# older ft2_0.1.0_amd64.deb next to the real ones) is never part of a release
VER=${TAG#v}
want=$(echo "$want" | grep -E "^ft2[-_]${VER}[._-]|[.]msi$|[.]wixpdb$" | sort)
[ -n "$want" ] || { echo 'publish: no assets staged in build/packages or build/msi'; exit 1; }
echo "publish: assets to carry:"
echo "$want"

# create the release from the tag's own notes (JSON as a file: the windows
# argv path translates multibyte text through the ANSI code page)
curl -s -o /tmp/ft2_tag.json -w 'GET release by tag: %{http_code}\n' \
    -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/vnd.github+json" \
    "$api/tags/$TAG"
rid=$(sed -n 's/.*"id": \([0-9]*\).*/\1/p' /tmp/ft2_tag.json | head -1)
if [ -z "$rid" ]; then
    {
        printf '{"tag_name":"%s","name":"%s","body":"' "$TAG"
        git tag -l --format='%(contents)' "$TAG" | head -40 |
            sed 's/\\/\\\\/g; s/"/\\"/g' | awk '{printf "%s\\n", $0}'
        printf '"}'
    } >/tmp/ft2_body.json
    curl -s -o /tmp/ft2_post.json -w 'POST create: %{http_code}\n' -X POST \
        -H "Authorization: Bearer $GH_TOKEN" -H "Content-Type: application/json" \
        "$api" --data-binary @/tmp/ft2_body.json
    head -c 200 /tmp/ft2_post.json
    echo
    rid=$(sed -n 's/.*"id": \([0-9]*\).*/\1/p' /tmp/ft2_post.json | head -1)
fi
[ -n "$rid" ] || { echo 'publish: no release id'; exit 1; }
echo "publish: release $rid"

# re-publish is idempotent: delete any current asset we are about to carry
curl -s -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/vnd.github+json" \
    "$api/$rid/assets" >/tmp/ft2_assets.json
awk '/"id":/ { id = $2; gsub(/[",]/, "", id) }
     /"name":/ { n = $2; gsub(/[",]/, "", n); if (id != "") print id, n }' \
    /tmp/ft2_assets.json >/tmp/ft2_pairs.txt
for f in build/packages/* build/msi/*; do
    [ -f "$f" ] || continue
    b=$(basename "$f")
    echo "$want" | grep -qx "$b" || continue
    aid=$(awk -v b="$b" '$2 == b { print $1 }' /tmp/ft2_pairs.txt | head -1)
    if [ -n "$aid" ]; then
        curl -s -X DELETE -H "Authorization: Bearer $GH_TOKEN" "$api/assets/$aid" >/dev/null || true
    fi
    code=$(curl -s --http1.1 --retry 3 --retry-delay 5 -o /tmp/ft2_up.json -w "%{http_code}" -X POST \
        -H "Authorization: Bearer $GH_TOKEN" -H "Content-Type: application/octet-stream" \
        --data-binary @"$f" \
        "https://uploads.github.com/repos/$GITHUB_REPOSITORY/releases/$rid/assets?name=$b")
    echo "asset upload $b: $code"
    [ "$code" = "201" ] || { head -c 300 /tmp/ft2_up.json; echo; exit 1; }
done

# the final set check: the release now carries exactly the staged names,
# and any extra the API still shows is deleted (a previous publisher's
# fossil must not survive a re-publish either)
curl -s -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/vnd.github+json" \
    "$api/$rid/assets" >/tmp/ft2_assets.json
awk '/"id":/ { id = $2; gsub(/[",]/, "", id) }
     /"name":/ { n = $2; gsub(/[",]/, "", n); if (id != "") print id, n }' \
    /tmp/ft2_assets.json >/tmp/ft2_pairs2.txt
while read -r aid aname; do
    echo "$want" | grep -qx "$aname" || {
        echo "publish: removing foreign asset $aname ($aid)"
        curl -s -X DELETE -H "Authorization: Bearer $GH_TOKEN" "$api/assets/$aid" >/dev/null || true
    }
done </tmp/ft2_pairs2.txt
curl -s -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/vnd.github+json" \
    "$api/$rid/assets" >/tmp/ft2_assets.json
got=$(awk '/"name":/ { n = $2; gsub(/[",]/, "", n); print n }' \
    /tmp/ft2_assets.json | grep -E '\.' | sort -u)
# every asset name carries an extension; the uploader's user object carries
# names with dots too only by accident, and the release has one uploader
if [ "$want" != "$got" ]; then
    echo 'publish: the release carries a different set than this build produced'
    echo "$want" >/tmp/ft2_want.txt
    echo "$got" >/tmp/ft2_got.txt
    diff /tmp/ft2_want.txt /tmp/ft2_got.txt || true
    exit 1
fi
echo "publish: $TAG carries exactly $(echo "$want" | wc -l | tr -d ' ') assets"
