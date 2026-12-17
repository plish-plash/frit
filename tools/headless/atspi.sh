#!/bin/sh
# Runs an example in the headless sway with a private accessibility bus, and prints the tree that screen readers see.
# Run start.sh and source its env file first. Usage, from the workspace root:
#
#     tools/headless/atspi.sh settings                         # the tree after the example starts
#     KEYS="Tab Tab space" tools/headless/atspi.sh settings    # after pressing these keys (wtype key names)
#     DO_ACTION="Save" tools/headless/atspi.sh settings        # click "Save" as a screen reader would
#
# Everything runs in its own D-Bus session, so the desktop session's accessibility setting isn't touched.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
if [ -z "${FRIT_ATSPI_INNER:-}" ]; then
    cargo build --quiet --offline --manifest-path "$here/a11ybus/Cargo.toml"
    FRIT_ATSPI_INNER=1 exec dbus-run-session -- "$0" "$@" 2>/dev/null
fi
example=$1
state=$(mktemp -d)
# The system's AT-SPI launcher wants systemd, so the accessibility bus is started by hand, with the stand-in for the
# org.a11y.Bus service that tells clients where it is and that accessibility is on.
dbus-daemon --config-file=/usr/share/defaults/at-spi2/accessibility.conf --nofork --print-address=3 3>"$state/address" &
bus=$!
sleep 0.5
address=$(head -1 "$state/address")
"$here/a11ybus/target/debug/a11ybus" "$address" &
stand_in=$!
AT_SPI_BUS_ADDRESS=$address /usr/lib/at-spi2-registryd >/dev/null 2>&1 &
registry=$!
sleep 1
"target/debug/examples/$example" >"$state/example.log" 2>&1 &
app=$!
sleep 3
for key in ${KEYS:-}; do
    wtype -k "$key"
    sleep 0.4
done
python3 "$here/atspi-dump.py"
kill $app $registry $stand_in $bus 2>/dev/null
rm -rf "$state"
