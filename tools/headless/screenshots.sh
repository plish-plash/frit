#!/bin/sh
# Takes the README's screenshots again, into docs/screenshots, in a headless sway of its own. Usage, from the workspace
# root, after a change to what they show:
#
#     tools/headless/screenshots.sh
#
# Look at them before committing them: the positions clicked below are those of the examples' widgets. The icons of
# files in windows.png are from your icon theme.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
out=docs/screenshots
mkdir -p "$out"
cargo build --quiet -p frit-winit -p frit-wayland --examples

"$here/start.sh" screenshots
example=
backdrop=
trap 'kill $example $backdrop 2>/dev/null || true; "$here/stop.sh" screenshots' EXIT
. "${XDG_RUNTIME_DIR:-/tmp}/frit-headless-screenshots/env"

# 800 × 600 logical pixels, at twice the pixels, so that the pictures are sharp on HiDPI displays.
swaymsg -q output HEADLESS-1 resolution 1600x1200 scale 2
# Windows float from the start, at the size they are fitted to. A thin border sets a window apart from the page that
# shows its picture.
swaymsg -q 'for_window [title=".*"] floating enable'
swaymsg -q 'for_window [title=".*"] border pixel 1'
color='#8a93a3'
swaymsg -q "client.focused $color $color $color $color $color"
swaymsg -q "client.unfocused $color $color $color $color $color"

# The position and size of the focused window, with its border: "X Y WIDTH HEIGHT".
window() {
    swaymsg -t get_tree | python3 -c '
import json, sys
def find(node):
    if node["focused"]:
        rect = node["rect"]
        print(rect["x"], rect["y"], rect["width"], rect["height"])
    for child in node["nodes"] + node["floating_nodes"]:
        find(child)
find(json.load(sys.stdin))'
}
# Clicks X Y, from the top left of the focused window, with the button given, or the primary one.
click() {
    set -- "$1" "$2" "${3:-}" $(window)
    echo "move $(($4 + $1)) $(($5 + $2))" >"$POINTER"
    sleep 0.2
    echo "press $3" >"$POINTER"
    echo "release $3" >"$POINTER"
    sleep 0.5
}
# Takes the picture NAME of the focused window, and MARGIN logical pixels around it.
picture() {
    margin=${2:-0}
    set -- "$1" $(window)
    grim -l 9 -g "$(($2 - margin)),$(($3 - margin)) $(($4 + 2 * margin))x$(($5 + 2 * margin))" "$out/$1.png"
}

# The gallery's Controls page, in the light theme.
FRIT_THEME=light target/debug/examples/gallery &
example=$!
sleep 3
picture gallery-light
kill $example

# Its Lists page, in the dark theme, showing Jupiter's moons.
FRIT_THEME=dark target/debug/examples/gallery &
example=$!
sleep 3
click 265 31  # the tab
click 41 244  # Jupiter's arrow
click 100 244 # Jupiter
click 360 265 # Ganymede, in the table
picture gallery-dark
kill $example

# Sway has no plain background of its own, so a small window with a border wider than the output stands in for one,
# behind the window in the picture.
target/debug/examples/messages &
backdrop=$!
sleep 3
swaymsg -q border pixel 400

# The Wayland example, in a frame it draws itself, with a context menu that extends past it.
FRIT_DECORATIONS=client FRIT_THEME=light target/debug/examples/windows &
example=$!
sleep 3
click 350 349 right
picture windows 48
kill $example

ls -l "$out"
