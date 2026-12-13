#!/usr/bin/env bash
# Run on a dedicated virtual display. No user configuration or API keys needed.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
scratch="$(mktemp -d)"
cleanup() {
    if [[ -n "${app:-}" ]]; then
        kill "$app" 2>/dev/null || true
        wait "$app" 2>/dev/null || true
    fi
    if [[ -n "${weston_pid:-}" ]]; then
        kill "$weston_pid" 2>/dev/null || true
        wait "$weston_pid" 2>/dev/null || true
    fi
    rm -rf -- "$scratch"
}
trap cleanup EXIT
unset WAYLAND_DISPLAY WAYLAND_SOCKET XDG_SESSION_TYPE
export HOME="$scratch" XDG_CONFIG_HOME="$scratch/.config" XDG_RUNTIME_DIR="$scratch"
cd "$scratch"
cp "$root/sample.srt" .
printf 'version = 3\n[defaults.backend]\nid = "mock"\nmodel = "mock-zh"\n' > subbake.toml
if [[ "${1:-x11}" == wayland ]]; then
    # Nest Weston in Xvfb to provide a keyboard seat. Only the compositor and
    # xdotool see the X display. GPUI must connect to the Wayland socket.
    weston --use-pixman --shell=kiosk-shell.so --no-config --socket=wayland-test \
        --width=1152 --height=800 &
    weston_pid=$!
    for _ in {1..100}; do
        kill -0 "$weston_pid"
        [[ -S "$scratch/wayland-test" ]] && break
        sleep 0.1
    done
    test -S "$scratch/wayland-test"
    # Weston is the only X11 client on this dedicated display.
    window="$(xdotool mousemove 320 300 getmouselocation --shell | sed -n 's/^WINDOW=//p')"
    echo "Weston window $window"
    env -u DISPLAY WAYLAND_DISPLAY=wayland-test "$root/desktop/target/debug/sbake-gui" sample.srt &
    app=$!
else
    "$root/desktop/target/debug/sbake-gui" sample.srt &
    app=$!
    window="$(timeout 30 xdotool search --sync --onlyvisible --name '^SubBake$' | head -n1)"
fi
xdotool windowfocus "$window"
for _ in {1..60}; do
    kill -0 "$app"
    if [[ -s sample.translated.srt ]]; then
        grep -Fq '[MOCK-ZH-HANS]' sample.translated.srt
        cmp "$root/sample.srt" sample.srt
        exit 0
    fi
    # Initial loading is asynchronous. The shortcut is ignored while busy.
    xdotool key ctrl+Return
    sleep 0.25
done
echo 'Timed out waiting for the desktop translation' >&2
exit 1
