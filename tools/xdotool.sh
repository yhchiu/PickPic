# Sourced by the tests that look for windows.

# Without a window to look at, these would wait for a click.
xwininfo() { is_given "$@" && command xwininfo "$@"; }
xprop() { is_given "$@" && command xprop "$@"; }
is_given() {
    [ "$1" != -id ] || [ -n "$2" ] || { echo "there is no such window" >&2; return 1; }
}

# A window that opens while the window manager starts may never be shown. Its properties
# come too early to tell, so this waits until it does something: one more desktop.
start_openbox() { # start_openbox [ARG...]
    local count first=
    openbox "$@" 2>/dev/null & pids+=($!)
    for _ in $(seq 200); do
        sleep 0.05
        count=$(command xdotool get_num_desktops 2>/dev/null)
        # Nobody has answered yet if there are none.
        [ "${count:-0}" -gt 0 ] || continue
        first=${first:-$count}
        if [ "$count" != "$first" ]; then
            command xdotool set_num_desktops "$first" 2>/dev/null
            return
        fi
        command xdotool set_num_desktops $((first + 1)) 2>/dev/null
    done
    echo "openbox did not start" >&2
    exit 1
}

# A search looks at one window after the other, and ends with an X error, as if
# there were nothing, when any of them closes meanwhile, such as a notification.
xdotool() {
    local found status
    if [ "$1" != search ]; then
        command xdotool "$@"
        return
    fi
    for _ in $(seq 20); do
        found=$(command xdotool "$@" 2>&1)
        status=$?
        [[ $found == *'X Error'* ]] || break
    done
    if [[ $found == *'X Error'* ]]; then
        echo "$found" >&2
        return 1
    fi
    [ -z "$found" ] || echo "$found"
    return $status
}
