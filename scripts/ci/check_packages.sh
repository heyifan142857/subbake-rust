#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
packages="${CARGO_TARGET_DIR:-$PWD/target}/packages"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/rpm"
dpkg-deb -x "$packages"/*.deb "$work/deb"
rpm2cpio "$packages"/*.rpm | (cd "$work/rpm" && cpio -id --quiet)
for dir in "$work/deb" "$work/rpm"; do
    desktop-file-validate "$dir/usr/share/applications/subbake.desktop"
    cmp crates/subbake-desktop/assets/subbake.svg "$dir/usr/share/icons/hicolor/scalable/apps/subbake.svg"
    mkdir "$dir/debug"
    ln -s "$dir/usr/bin/sbake-gui" "$dir/debug/sbake-gui"
    export CARGO_TARGET_DIR="$dir"
    xvfb-run -a -s '-screen 0 1280x900x24' bash scripts/ci/desktop_smoke.sh x11 series
    xvfb-run -a -s '-screen 0 1280x900x24' bash scripts/ci/desktop_smoke.sh wayland
done
