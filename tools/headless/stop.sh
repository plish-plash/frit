#!/bin/sh
# Stops the session that `start.sh [NAME]` started: stop.sh [--force] [NAME]. One that was started from another checkout
# is left alone without --force, since someone else is using it.
here=$(cd "$(dirname "$0")" && pwd)
. "$here/session.sh"
force=
if [ "${1:-}" = --force ]; then
    force=1
    shift
fi
session "${1:-}"
if [ ! -e "$state" ]; then
    echo "no session named '${name:-(none)}' is running" >&2
    exit 1
fi
if [ -z "$force" ] && [ "$(owner)" != "$(checkout)" ]; then
    echo "the session named '${name:-(none)}' was started by $(owner), so it isn't stopped (--force stops it)" >&2
    exit 1
fi
for process in keyboard vpointer fifo sway; do
    [ -e "$state/$process.pid" ] && kill "$(cat "$state/$process.pid")" 2>/dev/null
done
rm -rf "$state"
