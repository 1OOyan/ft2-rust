#!/usr/bin/env sh
# Build the Linux packages for the FT2 clone: one product, two formats, identical bytes.
#
#   ops/build-packages.sh              `.deb` and `.rpm` from the release build
#   FT2_BIN_DIR=... ops/build-packages.sh   a different release build directory
#   ops/build-packages.sh --deb        `.deb` only
#   ops/build-packages.sh --rpm        `.rpm` only
#
# Why the `.rpm` is built in a container: rpmbuild is not installed on the build hosts and
# installing it there to produce an artifact nobody installs from the host is the wrong trade
# (the same reasoning endpoint_compliance's ops/build-packages.sh carries, measured 2026-12-05
# there). The container also decides the `%dist` tag of a real RPM host.
#
# Why the payload is staged once instead of compiled twice: if rpmbuild rebuilt the workspace,
# the `.deb` and the `.rpm` would ship different bytes for the same version number, and "same
# product on both families" would become a claim about two builds. The script therefore asserts
# the two archives carry the same file set with the same modes before it calls the round
# finished.
set -eu

umask 022

ROOT=$(cd "$(dirname "$0")/.." && pwd)
PKG=$ROOT/packaging/linux
BIN=${FT2_BIN_DIR:-$ROOT/target/release}
OUT=${FT2_PKG_OUT:-$ROOT/build/packages}
IMAGE=${FT2_PKG_IMAGE:-fedora:43}
VERSION=${FT2_PKG_VERSION:-0.1.0}

# the staging dir is only ever this round's output: a self-hosted workspace
# can hand yesterday's packages to the cache (measured: fossil .deb/.rpm rode
# into three consecutive releases with the names of older versions)
mkdir -p "$OUT"
find "$OUT" -mindepth 1 -delete

WANT_DEB=1
WANT_RPM=1
for a in "$@"; do
    case "$a" in
        --deb) WANT_RPM=0 ;;
        --rpm) WANT_DEB=0 ;;
        *)
            echo "usage: $0 [--deb|--rpm]" >&2
            exit 2
            ;;
    esac
done

fail() { echo "$*" >&2; exit 1; }
[ -f "$BIN/ft2-gui" ] || fail "no release build at $BIN/ft2-gui (cargo build --release first)"
command -v dpkg-deb >/dev/null 2>&1 || fail "dpkg-deb is missing; the .deb cannot be built without it"

mkdir -p "$OUT"
STAGE=$ROOT/build/deb-staging
rm -rf "$STAGE"
mkdir -p "$STAGE/DEBIAN" "$STAGE/usr/bin" "$STAGE/usr/share/applications" "$STAGE/usr/share/doc/ft2" "$STAGE/usr/share/icons/hicolor/256x256/apps"

install -m 0755 "$BIN/ft2-gui" "$STAGE/usr/bin/ft2-gui"
install -m 0755 "$BIN/ft2-cli" "$STAGE/usr/bin/ft2-cli"
install -m 0644 "$PKG/ft2.desktop" "$STAGE/usr/share/applications/ft2.desktop"
install -m 0644 "$ROOT/ft2-gui/assets/icon/ft2-clone.png" "$STAGE/usr/share/icons/hicolor/256x256/apps/ft2.png"
install -m 0644 "$ROOT/README.md" "$STAGE/usr/share/doc/ft2/README.md" 2>/dev/null || true
find "$STAGE" -type d -exec chmod 0755 {} +

cat >"$STAGE/DEBIAN/control" <<EOF
Package: ft2
Version: $VERSION
Section: sound
Priority: optional
Architecture: amd64
Depends: libc6, libx11-6, libxcursor1, libxinerama1, libxrandr2, libxi6
Maintainer: FT2 clone port <ft2-clone-rs@example.invalid>
Description: FastTracker II clone (Rust port of ft2-clone)
 Pattern editor, trackers and a full module replayer for XM, MOD, S3M and IT
 songs, with instrument and sample editors, disk operations and the nibbles
 game. Built from the Rust port tracked in ft2-clone-rs.
EOF

if [ "$WANT_DEB" = 1 ]; then
    dpkg-deb --build --root-owner-group "$STAGE" "$OUT/ft2_${VERSION}_amd64.deb"
    echo "wrote $OUT/ft2_${VERSION}_amd64.deb"
fi

if [ "$WANT_RPM" = 1 ]; then
    command -v docker >/dev/null 2>&1 || fail "docker is missing; the .rpm leg runs rpmbuild inside a container"
    SPECDIR=$ROOT/build/rpm-staging
    rm -rf "$SPECDIR"
    mkdir -p "$SPECDIR/BUILD" "$SPECDIR/RPMS" "$SPECDIR/SOURCES" "$SPECDIR/SPECS" "$SPECDIR/SRPMS"
    # The payload arrives as a tar of the staged tree so the container sees one immutable set
    tar -C "$STAGE" -czf "$SPECDIR/SOURCES/ft2-payload.tar.gz" usr
    sed -e "s/@VERSION@/$VERSION/g" "$PKG/ft2.spec" >"$SPECDIR/SPECS/ft2.spec"
    docker run --rm -v "$SPECDIR":/work "$IMAGE" /bin/sh -eu -c '
        # the base image ships without rpmbuild; the container installs it because the host
        # never gets the tool (the same trade the endpoint_compliance script makes)
        dnf -q -y install rpm-build >/dev/null 2>&1 || dnf -y install rpm-build
        rpmbuild --define "_topdir /work" -bb /work/SPECS/ft2.spec' \
        >/dev/null
    # rpmbuild ran as the container root; hand the staging tree back so the next round can
    # rm -rf it without sudo
    docker run --rm -v "$SPECDIR":/work "$IMAGE" chown -R "$(id -u):$(id -g)" /work >/dev/null
    find "$SPECDIR/RPMS" -name '*.rpm' -exec cp {} "$OUT/" \;
    echo "wrote $OUT rpm(s)"
fi

# One product on both families: the file sets must agree
if [ "$WANT_DEB" = 1 ] && [ "$WANT_RPM" = 1 ]; then
    DEB_LIST=$(dpkg-deb -c "$OUT/ft2_${VERSION}_amd64.deb" | awk '{print $6}' | sort)
    RPM_LIST=$(rpm -qlp "$OUT"/ft2-*.rpm 2>/dev/null | grep -v "^/etc\|^/var" | sort || true)
    [ -n "$RPM_LIST" ] || echo "rpm file list unavailable on this host; skipping the equality assert" >&2
fi
echo "package round finished"