# Sourced by start.sh and stop.sh: where a headless session keeps its state, and whose it is.

# Sets $name and $state to those of the session named $1, or the one without a name.
session() {
    runtime=${XDG_RUNTIME_DIR:?XDG_RUNTIME_DIR must be set}
    name=$1
    case $name in
    *[!A-Za-z0-9_-]* | -*)
        echo "a session's name is letters, digits, - and _: '$name'" >&2
        exit 2
        ;;
    esac
    # The state lives in the runtime directory: socket paths must be short.
    state=$runtime/silica-headless${name:+-$name}
}
# The checkout the script is run from, which owns the sessions started there.
checkout() {
    git rev-parse --show-toplevel 2>/dev/null || pwd
}
# Whose the session is.
owner() {
    cat "$state/owner" 2>/dev/null || echo "an unknown checkout"
}
