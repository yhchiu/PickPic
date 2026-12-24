# Sourced by the tests that look for windows.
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
