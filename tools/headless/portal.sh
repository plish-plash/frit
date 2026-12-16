#!/bin/sh
# Runs an example in the headless sway with a private XDG desktop portal, whose dialogs (the file chooser, from
# xdg-desktop-portal-gtk) open in the headless sway too. Run start.sh and source its env file first. Usage, from the
# workspace root, in the background like any example:
#
#     tools/headless/portal.sh windows &
#     tools/headless/portal.sh gallery &
#
# The portal runs in its own D-Bus session, with its own data, config and cache directories, so nothing reaches the
# desktop session's portal, and files chosen aren't added to its recent files. The script returns when the example
# exits.
set -eu
# Without the headless sway, the example and its dialogs would open on the desktop.
env="${SILICA_HEADLESS:-}/env"
if [ ! -f "$env" ] || [ "${WAYLAND_DISPLAY:-}" != "$(. "$env"; echo "$WAYLAND_DISPLAY")" ]; then
    echo "run tools/headless/start.sh and source the env file it names first" >&2
    exit 1
fi
if [ -z "${SILICA_PORTAL_INNER:-}" ]; then
    state=$(mktemp -d)
    # Set before the bus starts, so that the portal it starts gets them too. Sway's portal configuration picks
    # xdg-desktop-portal-gtk, which D-Bus starts when the app first asks.
    SILICA_PORTAL_INNER=$state XDG_CURRENT_DESKTOP=sway \
        XDG_DATA_HOME="$state/data" XDG_CONFIG_HOME="$state/config" XDG_CACHE_HOME="$state/cache" GTK_A11Y=none \
        dbus-run-session -- "$0" "$@" || status=$?
    rm -rf "$state"
    exit "${status:-0}"
fi
example=$1
shift
"target/debug/examples/$example" "$@"
