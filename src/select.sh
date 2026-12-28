# Run inside the single SSH session. Older v3-only collectors reject the
# protocol check on pre-v3 hardware and fall back to the embedded probe.
rf_try() {
    case "$1" in /*) ;; *) return ;; esac
    [ -f "$1" ] && [ -x "$1" ] || return
    # The check must never take the first request from the SSH channel.
    if protocol=$(ulimit -c 0; "$1" --collector --protocol </dev/null 2>/dev/null) &&
       [ "$protocol" = "rackfinch/1" ]; then
        printf 'RF1 native\n'
        case $("$1" --collector --help </dev/null 2>/dev/null) in
            *--hardware*) exec "$1" --collector --hardware ;;
        esac
        exec "$1" --collector
    fi
}

if [ "$1" != shell ] && rf_collector_compatible; then
    # Try the old Unix command after ManyTop so mixed-version fleets still work.
    for rf_name in manytop rackfinch; do
        rf_path=$(command -v "$rf_name" 2>/dev/null) || rf_path=
        rf_try "$rf_path"
        if [ -n "${HOME-}" ] && [ "$rf_path" != "$HOME/.local/bin/$rf_name" ]; then
            rf_try "$HOME/.local/bin/$rf_name"
        fi
        if [ "$(uname -s 2>/dev/null)" = Darwin ]; then
            rf_try "/opt/homebrew/bin/$rf_name"
            rf_try "/usr/local/bin/$rf_name"
        fi
    done
fi
if [ "$1" = native ]; then
    echo 'Compatible native ManyTop collector unavailable' >&2
    exit 1
fi
if [ ! -r /proc/stat ] || [ ! -r /proc/meminfo ]; then
    echo 'Install ManyTop on this host. The shell probe requires Linux /proc.' >&2
    exit 1
fi
printf 'RF1 shell\n'
