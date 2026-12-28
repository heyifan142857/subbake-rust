#!/usr/bin/env bash
# Package the native x86_64 Studio binary. Build on the oldest supported GNU host.
set -euo pipefail
cd "$(dirname "$0")/../.."
export LC_ALL=C
format="${1:-both}"
case "$format" in deb|rpm|both) ;; *) echo 'Usage: studio.sh [deb|rpm|both]' >&2; exit 2;; esac
[[ "$(uname -m)" == x86_64 && "$(uname -s)" == Linux ]]
version=$(python3 -c 'import tomllib;print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"].replace("-","~",1))')
target="${CARGO_TARGET_DIR:-$PWD/target}"
out="$target/packages"
mkdir -p "$out"
out="$(realpath "$out")"
work="$(mktemp -d "$out/build.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
if [[ -n "${STUDIO_LIBM_DIR:-}" ]]; then
    cargo rustc --locked --release -p subbake-desktop -- -L "native=$STUDIO_LIBM_DIR"
else
    cargo build --release --locked -p subbake-desktop
fi
root="$work/root"
bin="$root/usr/bin/sbake-gui"
install -Dm755 "$target/release/sbake-gui" "$bin"
strip --strip-unneeded "$bin"
desktop-file-validate crates/subbake-desktop/assets/subbake.desktop
install -Dm644 crates/subbake-desktop/assets/subbake.desktop "$root/usr/share/applications/subbake.desktop"
install -Dm644 crates/subbake-desktop/assets/subbake.svg "$root/usr/share/icons/hicolor/scalable/apps/subbake.svg"
doc="$root/usr/share/doc/subbake-studio"
install -Dm644 LICENSE "$doc/copyright"
install -m644 docs/desktop.md docs/local-models.md "$doc/"
printf '%s\n' 'Source and build instructions: https://github.com/heyifan142857/subbake-rust' \
  'option-ext 0.2.0 (MPL-2.0) source: https://crates.io/crates/option-ext/0.2.0' > "$doc/SOURCES"
glibc=$(objdump -T "$bin" | grep -oE 'GLIBC_[0-9.]+' | cut -d_ -f2 | sort -Vu | tail -1)
if [[ "$format" != rpm ]]; then
    mkdir -p "$root/DEBIAN"
    cat > "$root/DEBIAN/control" <<CONTROL
Package: subbake-studio
Version: $version-1
Architecture: amd64
Section: video
Priority: optional
Maintainer: azote <azote.h2@gmail.com>
Homepage: https://github.com/heyifan142857/subbake-rust
Depends: libc6 (>= $glibc), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libfontconfig1, libwayland-client0, libvulkan1
Recommends: xdg-desktop-portal, ffmpeg, python3
Suggests: bubblewrap, tesseract-ocr
Description: SubBake Studio subtitle translation workbench
 Preview, check and translate subtitles and manage episode queues.
 Local speech recognition models are installed separately.
CONTROL
    package="$out/subbake-studio_${version}-1_amd64.deb"
    dpkg-deb --root-owner-group -Zxz -z4 --threads-max=2 --build "$root" "$package"
    dpkg-deb --extract "$package" "$work/deb"
    cmp "$bin" "$work/deb/usr/bin/sbake-gui"
fi
if [[ "$format" != deb ]]; then
    cat > "$work/studio.spec" <<SPEC
%global debug_package %{nil}
Name: subbake-studio
Version: $version
Release: 1
Summary: SubBake Studio subtitle translation workbench
License: GPL-3.0-only
URL: https://github.com/heyifan142857/subbake-rust
ExclusiveArch: x86_64
Requires: vulkan-loader, fontconfig, wayland-libs
Recommends: xdg-desktop-portal, python3, /usr/bin/ffmpeg
Suggests: bubblewrap, tesseract
%description
Preview, check and translate subtitles and manage episode queues.
Local speech recognition models are installed separately.
%install
mkdir -p "%{buildroot}"
cp -a "$root/usr" "%{buildroot}/"
%files
/usr/bin/sbake-gui
/usr/share/applications/subbake.desktop
/usr/share/icons/hicolor/scalable/apps/subbake.svg
/usr/share/doc/subbake-studio
SPEC
    rpmbuild -bb --define "_tmppath $work" --define "_topdir $work/rpm" --define "_smp_mflags -j2" "$work/studio.spec"
    rpmfile="$work/rpm/RPMS/x86_64/subbake-studio-$version-1.x86_64.rpm"
    rpm -K --nosignature "$rpmfile"
    cp "$rpmfile" "$out/"
fi
printf 'Packages in %s (glibc >= %s)\n' "$out" "$glibc"
