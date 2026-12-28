# Run inside the single SSH session. Older v3-only collectors reject the
# protocol check on pre-v3 hardware and fall back to the embedded probe.
rf_try() {
    case "$1" in /*) ;; *) return ;; esac
    [ -f "$1" ] && [ -x "$1" ] || return
    # The check must never take the first request from the SSH channel.
    if protocol=$(ulimit -c 0; "$1" --collector --protocol </dev/null 2>/dev/null) &&
       [ "$protocol" = "rackfinch/1" ]; then
        printf 'RF1 native\n'
        exec "$1" --collector
    fi
}

if [ "$1" != shell ] && rf_collector_compatible; then
    rf_path=$(command -v rackfinch 2>/dev/null) || rf_path=
    rf_try "$rf_path"
    if [ -n "${HOME-}" ] && [ "$rf_path" != "$HOME/.local/bin/rackfinch" ]; then
        rf_try "$HOME/.local/bin/rackfinch"
    fi
    if [ "$(uname -s 2>/dev/null)" = Darwin ]; then
        rf_try /opt/homebrew/bin/rackfinch
        rf_try /usr/local/bin/rackfinch
    fi
fi
if [ "$1" = native ]; then
    echo 'Compatible native Rackfinch collector unavailable' >&2
    exit 1
fi
if [ ! -r /proc/stat ] || [ ! -r /proc/meminfo ]; then
    echo 'Install Rackfinch on this host. The shell probe requires Linux /proc.' >&2
    exit 1
fi
printf 'RF1 shell\n'
