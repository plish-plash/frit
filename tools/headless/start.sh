#!/bin/sh
# Starts a headless sway and a virtual pointer, for driving silica's examples without touching the desktop session.
# Usage: start.sh [NAME], then source the env file it names to point Wayland clients, swaymsg and the pointer at it. Each
# name is a session of its own, so agents working at the same time don't share one. See README.md.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/session.sh"
session "${1:-}"
if [ -e "$state" ]; then
    # Without a pid yet, another start.sh is still starting it.
    if [ ! -e "$state/sway.pid" ] || kill -0 "$(cat "$state/sway.pid")" 2>/dev/null; then
        echo "a session named '${name:-(none)}' is already running, started by $(owner)" >&2
        echo "don't use it unless it is yours: start one with another name, such as $here/start.sh my-task" >&2
        exit 1
    fi
    rm -rf "$state"
fi
# Fails if another start.sh got here first.
mkdir "$state"
started=
trap '[ -n "$started" ] || { [ -z "${sway_pid:-}" ] || kill "$sway_pid" 2>/dev/null; rm -rf "$state"; }' EXIT
checkout >"$state/owner"

cargo build --quiet --offline --manifest-path "$here/vpointer/Cargo.toml"

env -u WAYLAND_DISPLAY -u DISPLAY -u SWAYSOCK \
    WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
    sway -c "$here/sway.conf" >"$state/sway.log" 2>&1 &
sway_pid=$!
echo "$sway_pid" >"$state/sway.pid"

# Sway takes the first free socket name, such as wayland-2, which only it knows for sure: another session may be starting.
SWAYSOCK=$runtime/sway-ipc.$(id -u).$sway_pid.sock
export SWAYSOCK
for _ in $(seq 50); do
    [ -S "$SWAYSOCK" ] && swaymsg exec "echo \$WAYLAND_DISPLAY >$state/display" >/dev/null 2>&1 && break
    sleep 0.1
done
for _ in $(seq 20); do
    [ -s "$state/display" ] && break
    sleep 0.1
done
display=$(cat "$state/display" 2>/dev/null || true)
if [ -z "$display" ]; then
    echo "sway didn't start:" >&2
    cat "$state/sway.log" >&2
    exit 1
fi

# Every process left running redirects stdout and stderr, so that this script's output ends when it exits, and
# `start.sh | tail` or `$(start.sh)` doesn't wait for the compositor to stop.

# The pointer reads commands from a FIFO, which a sleeping writer keeps open.
mkfifo "$state/pointer"
WAYLAND_DISPLAY=$display "$here/vpointer/target/debug/vpointer" <"$state/pointer" >"$state/vpointer.log" 2>&1 &
echo $! >"$state/vpointer.pid"
sleep infinity >"$state/pointer" 2>/dev/null &
echo $! >"$state/fifo.pid"

# A wtype keyboard exists only while wtype runs, so a single `wtype` gives the window keyboard focus with the key
# already held, which winit doesn't report as a press. An idle wtype keeps a keyboard, and so the focus, in place.
WAYLAND_DISPLAY=$display wtype -s 2000000000 >/dev/null 2>&1 &
echo $! >"$state/keyboard.pid"

cat >"$state/env" <<ENV
export WAYLAND_DISPLAY=$display
export SWAYSOCK=$SWAYSOCK
export SILICA_HEADLESS=$state
export POINTER=$state/pointer
unset DISPLAY
ENV
started=1
echo "headless sway on $display; run: . \"$state/env\""
