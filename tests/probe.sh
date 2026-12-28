#!/bin/sh
set -eu

project=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
probe=$(cat "$project/src/probe.sh")
fixtures=$(mktemp -d)
trap 'rm -rf "$fixtures"' EXIT
mkdir "$fixtures/bin"

MANYTOP_TEST_AWK=$(command -v awk)
MANYTOP_TEST_FIXTURES=$fixtures
export MANYTOP_TEST_AWK MANYTOP_TEST_FIXTURES

# Redirect the reads in the test's awk process. The probe still names /proc directly.
cat > "$fixtures/bin/awk" <<'EOF'
#!/bin/sh
if [ "$#" -ne 4 ] || [ "$2" != /proc/stat ] || [ "$3" != /proc/meminfo ] || [ "$4" != /proc/cpuinfo ]; then
    exit 97
fi
"$MANYTOP_TEST_AWK" "$1" "$MANYTOP_TEST_FIXTURES/stat" "$MANYTOP_TEST_FIXTURES/meminfo" "$MANYTOP_TEST_FIXTURES/cpuinfo" || exit 1
if [ -f "$MANYTOP_TEST_FIXTURES/stat.next" ]; then
    /bin/mv -f "$MANYTOP_TEST_FIXTURES/stat.next" "$MANYTOP_TEST_FIXTURES/stat" &&
        /bin/mv -f "$MANYTOP_TEST_FIXTURES/meminfo.next" "$MANYTOP_TEST_FIXTURES/meminfo"
fi
EOF
chmod +x "$fixtures/bin/awk"
touch "$fixtures/cpuinfo"

assert_probe() {
    name=$1
    expected_status=$2
    expected_output=$3

    request=g
    if [ -f "$fixtures/stat.next" ]; then request='g
g'; fi
    status=0
    output=$(printf '%s\n' "$request" | PATH="$fixtures/bin:$PATH" sh -c "$probe" manytop 2> "$fixtures/stderr") || status=$?
    if [ "$status" -ne "$expected_status" ] || [ "$output" != "$expected_output" ]; then
        printf '%s failed\nexpected (status %s)\n%s\nactual (status %s)\n%s\n' \
            "$name" "$expected_status" "$expected_output" "$status" "$output" >&2
        cat "$fixtures/stderr" >&2
        exit 1
    fi
}

cat > "$fixtures/stat" <<'EOF'
cpu  4294967296 2 3 10 20 6 7 8 100000 900000
cpu0 1 2 3 4 5 6 7 8 100 200
cpu8 10 0 0 3 4 0 0 2 800 200
intr 71 3 1
EOF
cat > "$fixtures/meminfo" <<'EOF'
MemTotal:       10000 kB
MemAvailable:    5678 kB
MemFree:          100 kB
Buffers:          200 kB
Cached:           300 kB
EOF
assert_probe 'large total, steal, guest, sparse CPUs, MemAvailable' 0 'TT1 4294967352 30 10000 5678 2 36 9 19 7'
printf 'model name\t: Example 1200 @ 2.00GHz\ncpu MHz\t: 3200.9\ncpu MHz\t: 1800.9\ncpu MHz\t: 0\n' > "$fixtures/cpuinfo"
assert_probe 'mean reported clock' 0 'TT1 4294967352 30 10000 5678 2 36 9 19 7 CPU 2501 Example 1200 @ 2.00GHz'
: > "$fixtures/cpuinfo"

printf 'cpu 0 0 0 10 0 0 0 0\ncpu9 0 0 0 10 0 0 0 0\n' > "$fixtures/stat.next"
printf 'MemTotal: 20 kB\nMemAvailable: 0 kB\nMemFree: 12 kB\n' > "$fixtures/meminfo.next"
assert_probe 'two snapshots with changed counters and zero MemAvailable' 0 'TT1 4294967352 30 10000 5678 2 36 9 19 7
TT1 10 10 20 0 1 10 10'

cat > "$fixtures/meminfo" <<'EOF'
MemTotal:       10000 kB
MemFree:          100 kB
Buffers:          200 kB
Cached:           300 kB
SReclaimable:     400 kB
Shmem:             50 kB
EOF
assert_probe 'memory fallback uses all five counters' 0 'TT1 10 10 10000 950 1 10 10'

printf 'MemTotal: 10 kB\nMemFree: 9 kB\nCached: 5 kB\n' > "$fixtures/meminfo"
assert_probe 'memory fallback clamps to total' 0 'TT1 10 10 10 10 1 10 10'

printf 'MemTotal: 10 kB\nMemFree: 1 kB\nShmem: 5 kB\n' > "$fixtures/meminfo"
assert_probe 'memory fallback clamps to zero' 0 'TT1 10 10 10 0 1 10 10'

awk 'BEGIN {
    print "cpu 1 0 0 1 1 0 0 0"
    for (core = 0; core < 130; core++)
        printf "cpu%d %d 0 0 1 1 0 0 0\n", core * 2, core
}' > "$fixtures/stat"
many_cores=$(awk 'BEGIN {
    printf "TT1 3 2 10 0 130"
    for (total = 2; total <= 129; total++) printf " %d 2", total
}')
assert_probe 'count all CPUs and cap emitted pairs' 0 "$many_cores"

printf 'cpu 0 0 0 10 0 0 0 0\ncpu0 0 0 0 10 x 0 0 0\n' > "$fixtures/stat"
assert_probe 'malformed logical CPU counter' 1 ''

printf 'cpu 0 0 0 10 0 0 0\ncpu0 0 0 0 10 0 0 0 0\n' > "$fixtures/stat"
assert_probe 'truncated aggregate counters' 1 ''

printf 'cpu 9007199254740991 1 0 0 0 0 0 0\ncpu0 0 0 0 10 0 0 0 0\n' > "$fixtures/stat"
assert_probe 'CPU total outside its exact integer range' 1 ''

printf 'cpu 0 0 0 10 0 0 0 0\n' > "$fixtures/stat"
assert_probe 'missing logical CPUs' 1 ''

printf 'cpu0 0 0 0 10 0 0 0 0\n' > "$fixtures/stat"
assert_probe 'missing aggregate CPU' 1 ''

printf 'cpu 0 0 0 10 0 0 0 0\ncpu0 0 0 0 10 0 0 0 0\n' > "$fixtures/stat"
printf 'MemTotal: 15 MB\nMemAvailable: 2 kB\n' > "$fixtures/meminfo"
assert_probe 'unexpected memory unit' 1 ''

printf 'MemAvailable: 2 kB\n' > "$fixtures/meminfo"
assert_probe 'missing MemTotal' 1 ''

printf 'MemTotal: 15 kB\nMemAvailable: nonsense kB\nMemFree: 2 kB\n' > "$fixtures/meminfo"
assert_probe 'malformed MemAvailable' 1 ''

printf 'MemTotal: 15 kB\nCached: 9 kB\n' > "$fixtures/meminfo"
assert_probe 'missing MemAvailable and MemFree' 1 ''

rm "$fixtures/meminfo"
assert_probe 'missing /proc/meminfo' 1 ''

printf 'MemTotal: 15 kB\nMemAvailable: 2 kB\n' > "$fixtures/meminfo"
rm "$fixtures/stat"
assert_probe 'missing /proc/stat' 1 ''

# EOF on the request pipe must end the sampler. Unknown requests are rejected.
if printf 'bad\n' | sh -c "$probe"; then exit 1; fi
if [ -r /proc/stat ] && [ -r /proc/meminfo ]; then
    output=$(printf 'g\n' | timeout 5 sh -c "$probe")
    printf '%s\n' "$output" | awk '
        $1 != "TT1" || NF < 8 { exit 1 }
        {
            pairs = ($6 > 128 ? 128 : $6)
            n = 6 + 2 * pairs
            for (field = 2; field <= n; field++) if ($field !~ /^[0-9]+$/) exit 1
            if ($3 > $2 || $5 > $4) exit 1
            if (NF != n && ($(n+1) != "CPU" || $(n+2) !~ /^[0-9]+$/)) exit 1
        }
        END { if (NR != 1) exit 1 }
    '
fi

printf 'Probe tests passed\n'
