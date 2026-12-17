# Driving the examples headlessly

These tools run frit's examples in a headless sway compositor, so that pointer, keyboard and HiDPI behavior can be
checked with real input and screenshots, without touching the desktop session. They are for Linux and need `sway`,
`grim` (screenshots) and `wtype` (keyboard input).

The headless output has no input devices, so `swaymsg seat … cursor` does nothing. `vpointer` provides a pointer
instead, through the wlroots virtual pointer protocol. It is its own small Cargo workspace (it only builds on Linux),
and its dependencies are the versions already in frit's `Cargo.lock`, so it builds offline.

## Use

From the workspace root:

```sh
cargo build -p frit-winit -p frit-wayland --examples
tools/headless/start.sh my-task && . "$XDG_RUNTIME_DIR/frit-headless-my-task/env"    # sets WAYLAND_DISPLAY, SWAYSOCK and POINTER

target/debug/examples/gallery & example=$!
sleep 2
echo "move 165 30" > "$POINTER"             # logical pixels from the top left of the 800 × 600 output: the Text tab
echo "press" > "$POINTER"
echo "release" > "$POINTER"
echo "press middle" > "$POINTER"           # or right, back or forward; release the same button
echo "release middle" > "$POINTER"
echo "scroll 3" > "$POINTER"                # three wheel notches down
wtype -M ctrl s -m ctrl                     # Ctrl+S
grim gallery.png                            # the whole output, in physical pixels

swaymsg output HEADLESS-1 scale 1.5         # change the scale while the example runs
echo "extent 533 400" > "$POINTER"          # the output's new logical size, for `move`

kill $example
tools/headless/stop.sh my-task
```

## The README's screenshots

`screenshots.sh` takes the pictures in the main README again, into `docs/screenshots`, in a session of its own:

```sh
tools/headless/screenshots.sh
```

Run it after a change to what they show (the built-in themes, or the `gallery` and `windows` examples), and look at them
before committing them: it clicks at fixed positions, which a change to the layout can move. Leave them alone otherwise,
since every version stays in the repository's history.

## Sharing the machine

Several agents may be working at once, in this repository or one that uses these scripts. Each gets a session of its own,
with its own pointer, keyboard and output scale:

- **Name your session** after what you are doing, as `my-task` above. Without a name there is a single session, which
  anyone else who leaves the name out would get too.
- **Read what `start.sh` prints,** and source the env file only if it succeeds (`&&`). When a session with the name is
  running, it says which checkout started it, and fails: pick another name.
- **Stop only your own.** `stop.sh` leaves a session started from another checkout alone, unless it gets `--force`.
  `ls -d "$XDG_RUNTIME_DIR"/frit-headless*` lists the sessions, and each one's `owner` file says whose it is.
- **Stop examples by their process id,** not with `pkill`, which would stop another session's too.

## Client-side decorations

Sway draws server-side decorations, so to see `frit-wayland`'s own frame and title bar, ask for client-side ones and
float the window, so that sway doesn't tile it:

```sh
FRIT_DECORATIONS=client target/debug/examples/windows &
sleep 2
swaymsg floating enable
```

Sway offers no maximize or minimize, so only the close button shows. Headless sway renders with wgpu's GL backend,
whose surfaces can't be transparent, so the resize border is a grab zone inside the frame's edge rather than outside it.

## File dialogs

File dialogs come from the XDG desktop portal, which shows them on the display it runs on. The desktop session's portal
would open them on the desktop, so run examples that show file dialogs with `portal.sh`, which starts a private portal
(with `xdg-desktop-portal-gtk`) in its own D-Bus session, on the headless sway:

```sh
tools/headless/portal.sh windows &    # Ctrl+O, Add Files
tools/headless/portal.sh gallery &    # Ctrl+Shift+S, Save As
```

It refuses to run unless the headless sway's env file is sourced, and gives the portal its own data, config and cache
directories, so files chosen aren't added to the desktop's recent files. It needs `xdg-desktop-portal`,
`xdg-desktop-portal-gtk` and `dbus`. `wtype`'s modifiers don't reach GTK's dialog, so type a path into its location
field (type `/`) and click its buttons rather than using Ctrl+A or Escape.

## Accessibility

`atspi.sh` runs an example with a private AT-SPI accessibility bus, and prints the tree that screen readers see: each
node's role, name, value and main states. Run `start.sh` and source its env file first.

```sh
tools/headless/atspi.sh settings                        # the tree after the example starts
KEYS="Tab Tab space" tools/headless/atspi.sh settings   # after pressing these keys (wtype key names)
DO_ACTION="Save" tools/headless/atspi.sh settings       # click "Save" as a screen reader would, then print again
```

It runs in its own D-Bus session, so the desktop session's accessibility setting isn't touched. The system's AT-SPI
launcher needs systemd, so the script starts the accessibility bus itself, with `a11ybus`, a small stand-in for the
`org.a11y.Bus` service that tells clients where the bus is and that accessibility is on. Like `vpointer`, it is its own
Cargo workspace and builds offline. It needs `at-spi2-core` (for `at-spi2-registryd`), `dbus` and `python3`.

## Notes

Give each command a moment (0.2 s is enough) before the next one or a screenshot, so the example has drawn the frame.

- `start.sh` keeps an idle `wtype` running. A `wtype` keyboard only exists while `wtype` runs, and without a second one
  the window would get keyboard focus with the key already held, which winit doesn't report as a press.
- `start.sh` returns as soon as the compositor is up, and its output can be piped. The processes it leaves running
  write only to the files in the state directory.
- Apps get a logger that prints warnings and errors on stderr, and `RUST_LOG` asks for more: with `RUST_LOG=info`,
  `frit-winit` and `frit-wayland` say which surface format they picked. `embed` is its own host and installs none, so it prints its
  format line itself.
- `frit-wayland`'s examples (`windows`, `panel`) show what winit can't: the dropdown list in `windows` is a popup
  surface of its own, which sway slides and resizes to fit the output, and `panel` reserves space at the top of each
  output with layer-shell. `wl-copy` and `wl-paste` (with `--primary`) check the clipboard and primary selection.
- Sway's own log is `sway.log` in the session's state directory. Errors about Xwayland and swaybg are harmless.
- The scripts keep a session's state in `$XDG_RUNTIME_DIR/frit-headless-NAME`, because the paths of Wayland sockets
  must be short. The env file sets `FRIT_HEADLESS` to it.
