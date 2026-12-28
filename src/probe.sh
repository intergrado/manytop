#!/bin/sh

set -- /proc/stat /proc/meminfo
if [ -r /proc/cpuinfo ]; then set -- "$@" /proc/cpuinfo; fi

while IFS= read -r mode; do
    case "$mode" in
        p) sample_processes; continue ;;
        g) ;;
        *) exit 2 ;;
    esac
    LC_ALL=C awk '
        BEGIN {
            # Stay within the exact integer range of double-precision awk.
            max_integer = 9007199254740991
        }

        FILENAME == ARGV[1] && $1 ~ /^cpu([0-9]+)?$/ {
            # The first eight counters include steal and already account for guest time.
            if (NF < 9) invalid = 1
            total = 0
            for (field = 2; field <= 9; field++) {
                if ($field !~ /^[0-9]+$/) invalid = 1
                total += $field
            }
            if (total > max_integer) invalid = 1
            idle = $5 + $6

            if ($1 == "cpu") {
                if (have_aggregate) invalid = 1
                have_aggregate = 1
                aggregate_total = total
                aggregate_idle = idle
            } else if (++cpus <= 128) {
                pairs = pairs sprintf(" %.0f %.0f", total, idle)
            }
        }

        FILENAME == ARGV[2] && $1 ~ /^(MemTotal|MemAvailable|MemFree|Buffers|Cached|SReclaimable|Shmem):$/ {
            if (NF != 3 || $2 !~ /^[0-9]+$/ || $3 != "kB" || $2 + 0 > max_integer || ($1 in memory)) {
                invalid = 1
            }
            memory[$1] = $2 + 0
        }

        FILENAME == ARGV[3] {
            if (!model && $0 ~ /^model name[ \t]*:/) {
                sub(/^[^:]*:[ \t]*/, "")
                gsub(/[^ -~]/, " ")
                model = substr($0, 1, 96)
            } else if ($1 == "cpu" && $2 == "MHz" && $3 == ":" &&
                       $4 ~ /^[0-9]+([.][0-9]+)?$/ && $4 > 0 && $4 <= 100000) {
                mhz += $4
                readings++
            }
        }

        END {
            mem_total = memory["MemTotal:"]
            if (invalid || !have_aggregate || !cpus || mem_total <= 0) exit 1

            if ("MemAvailable:" in memory) {
                available = memory["MemAvailable:"]
            } else {
                if (!("MemFree:" in memory)) exit 1
                available = memory["MemFree:"] + memory["Buffers:"] + memory["Cached:"]
                available += memory["SReclaimable:"] - memory["Shmem:"]
            }
            if (available < 0) available = 0
            if (available > mem_total) available = mem_total

            printf "TT1 %.0f %.0f %.0f %.0f %d%s", \
                aggregate_total, aggregate_idle, mem_total, available, cpus, pairs
            if (model || readings) printf " CPU %.0f %s", (readings ? mhz / readings : 0), model
            print ""
        }
    ' "$@" || exit 1
done
