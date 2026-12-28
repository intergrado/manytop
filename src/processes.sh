# This function is embedded in the remote shell probe.
sample_processes() {
    # These are host constants. Cache them for the lifetime of the remote shell.
    if [ -z "${rackfinch_process_ticks-}" ] || [ -z "${rackfinch_process_page_bytes-}" ]; then
        if ! rackfinch_process_ticks=$(LC_ALL=C getconf CLK_TCK 2>/dev/null) ||
            ! rackfinch_process_page_bytes=$(LC_ALL=C getconf PAGESIZE 2>/dev/null); then
            printf 'TPE error\n'
            return
        fi
    fi

    rackfinch_process_root=/proc
    if ! printf '%s\n' "$rackfinch_process_root"/[0-9]*/stat 2>/dev/null | LC_ALL=C awk \
        -v root="$rackfinch_process_root" \
        -v ticks="$rackfinch_process_ticks" \
        -v page_bytes="$rackfinch_process_page_bytes" '
        function uint(value) {
            # Keep counters inside the exact integer range of portable awk.
            return value ~ /^[0-9]+$/ && value + 0 <= 9007199254740991
        }

        function process_row(path,    pid, stat, line, status, name_start, name, fields, cpu) {
            pid = substr(path, length(root) + 2)
            if (pid !~ /^[1-9][0-9]*\/stat$/) return ""
            sub(/\/stat$/, "", pid)
            if (!uint(pid)) return ""

            # A comm may contain a newline. Reassemble before locating the closing delimiter.
            while ((status = (getline line < path)) > 0) {
                if (length(stat) + length(line) >= 4096) {
                    close(path)
                    return ""
                }
                stat = stat line "\n"
            }
            close(path)
            if (status < 0 || substr(stat, 1, length(pid) + 2) != pid " (") return ""

            # The suffix has a one-letter state and numbers, so parens in comm are unambiguous.
            name_start = length(pid) + 3
            if (!match(stat, /\) [A-Za-z]( -?[0-9]+)+\n$/) || RSTART < name_start) return ""
            name = substr(stat, name_start, RSTART - name_start)
            if (split(substr(stat, RSTART + 2, RLENGTH - 3), fields, " ") < 22) return ""

            # Indices start at the state (proc_pid_stat fields 3, 14, 15, 20, 22 and 24).
            if (!uint(fields[12]) || !uint(fields[13]) || !uint(fields[18]) || fields[18] + 0 == 0 ||
                !uint(fields[20]) || !uint(fields[22])) return ""
            cpu = fields[12] + fields[13]
            if (cpu > 9007199254740991) return ""

            name = substr(name, 1, 64)
            gsub(/[^!-~]/, "_", name)
            if (name == "") name = "_"
            return sprintf("TPR %.0f %.0f %.0f %.0f %.0f %s %s", pid, fields[20], cpu,
                fields[22], fields[18], fields[1], name)
        }

        BEGIN {
            if (!uint(ticks) || ticks + 0 == 0 || !uint(page_bytes) || page_bytes + 0 == 0) exit 1

            uptime_path = root "/uptime"
            if ((getline line < uptime_path) != 1) exit 1
            close(uptime_path)
            if (split(line, uptime, " ") != 2 || uptime[1] !~ /^[0-9]+\.[0-9][0-9]$/) exit 1
            sub(/\./, "", uptime[1])
            if (!uint(uptime[1])) exit 1
            printf "TP1 %.0f %.0f %.0f\n", uptime[1], ticks, page_bytes

            # Read paths from the pipe to avoid the exec argument limit on large hosts.
            while ((status = getline path) > 0) {
                if (rows > 16384) continue
                row = process_row(path)
                if (row != "" && ++rows <= 16384) print row
            }
            if (status < 0) exit 1
            print (rows > 16384 ? "TPE truncated" : "TPE")
        }
    ' 2>/dev/null; then
        printf 'TPE error\n'
    fi
}
