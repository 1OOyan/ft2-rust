# RPM spec for the FT2 clone (Rust port of ft2-clone).
#
# Built inside the fedora container by ops/build-packages.sh: rpmbuild is not installed on the
# build hosts, and the container decides the %dist tag of a real RPM host. @VERSION@ is replaced
# by the script from the tag or the workspace version. The payload arrives as
# SOURCES/ft2-payload.tar.gz - the same staged tree the .deb packs - so both families ship the
# same bytes with the same modes.
Name:           ft2
Version:        @VERSION@
Release:        1%{?dist}
Summary:        FastTracker II clone (Rust port of ft2-clone)
License:        BSD-3-Clause
URL:            https://github.com/1OOyan/ft2-rust

%description
FastTracker II clone: pattern editor, trackers and a full module replayer for
XM, MOD, S3M and IT songs, with instrument and sample editors, disk operations
and the nibbles game. Built from the Rust port tracked in ft2-clone-rs.

%install
# The tar preserves the modes the staging tree was normalized to (0755 bins, 0644 data)
mkdir -p %{buildroot}
tar -xzf %{_sourcedir}/ft2-payload.tar.gz -C %{buildroot}

%files
/usr/bin/ft2-gui
/usr/bin/ft2-cli
/usr/share/applications/ft2.desktop
/usr/share/icons/hicolor/256x256/apps/ft2.png
/usr/share/doc/ft2/README.md

%changelog
* Fri Dec 12 2026 FT2 clone port <ft2-clone-rs@example.invalid> - 0.1.0
- First packaged version: pattern editor, trackers, replayer, editors and the nibbles game.
