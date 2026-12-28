#!/bin/sh
set -eu

project=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
fixtures=$(mktemp -d)
trap 'rm -rf "$fixtures"' EXIT
RACKFINCH_TEST_PROCESS_ROOT=$fixtures/proc
RACKFINCH_TEST_GETCONF_LOG=$fixtures/getconf.log
export RACKFINCH_TEST_PROCESS_ROOT RACKFINCH_TEST_GETCONF_LOG
mkdir "$RACKFINCH_TEST_PROCESS_ROOT" "$fixtures/bin"

# Redirect the source's fixed /proc path to the test fixture without a production override.
sampler=$(sed 's@^    rackfinch_process_root=/proc$@    rackfinch_process_root=$RACKFINCH_TEST_PROCESS_ROOT@' \
    "$project/src/processes.sh")

cat > "$fixtures/bin/getconf" <<'EOF'
#!/bin/sh
printf '%s\n' "$1" >> "$RACKFINCH_TEST_GETCONF_LOG"
case "$1" in
    CLK_TCK) printf '%s\n' "${RACKFINCH_TEST_CLK_TCK-250}" ;;
    PAGESIZE) printf '8192\n' ;;
    *) exit 1 ;;
esac
EOF
chmod +x "$fixtures/bin/getconf"

assert_snapshot() {
    scenario=$1
    expected=$2
    commands=${3-sample_processes}
    output=$(printf 'probe input\n' | PATH="$fixtures/bin:$PATH" \
        sh -eu -c "$sampler
$commands" 2> "$fixtures/stderr")
    if [ "$output" != "$expected" ] || [ -s "$fixtures/stderr" ]; then
        printf '%s failed\nexpected\n%s\nactual\n%s\n' "$scenario" "$expected" "$output" >&2
        cat "$fixtures/stderr" >&2
        exit 1
    fi
}

stat_record() {
    # PID, comm, state, utime, stime, threads, start time, RSS, path PID.
    printf '%s (%s) %s 1 1 1 0 -1 0 0 0 0 0 %s %s 90000 80000 0 -5 %s 0 %s 4096 %s 0 0 0\n' \
        "$1" "$2" "$3" "$4" "$5" "$6" "$7" "$8" > "$RACKFINCH_TEST_PROCESS_ROOT/$9/stat"
}

printf '123456.78 84.29\n' > "$RACKFINCH_TEST_PROCESS_ROOT/uptime"
for pid in 1 2 3 4 5 6 7 8 9; do mkdir "$RACKFINCH_TEST_PROCESS_ROOT/$pid"; done
hostile_name=$(printf 'two ) R 4 (line\nnext\t\033\177\303\251')
long_name=$(printf '%064d' 0)
stat_record 1 "$hostile_name" R 4294967296 99 4 101 223 1
stat_record 2 "${long_name}trailing" t 0 3 1 2 0 2
stat_record 3 '' I 7 10 5 9 10 3
stat_record 45 mismatched S 1 2 1 4 4 4
stat_record 5 broken S garbage 2 1 8 10 5
stat_record 6 broken S 5 2 1 8 -1 6
stat_record 7 inexact S 9007199254740991 1 1 8 10 7
ln -s vanished "$RACKFINCH_TEST_PROCESS_ROOT/8/stat"
printf '9 (missing suffix) S 1 1 1\n' > "$RACKFINCH_TEST_PROCESS_ROOT/9/stat"

snapshot="TP1 12345678 250 8192
TPR 1 101 4294967395 223 4 R two_)_R_4_(line_next_____
TPR 2 2 3 0 1 t $long_name
TPR 3 9 17 10 5 I _
TPE"
assert_snapshot 'names, cumulative counters, malformed and disappeared processes, stdin' \
    "$snapshot
probe input" 'sample_processes; IFS= read -r input; printf "%s\n" "$input"'

: > "$RACKFINCH_TEST_GETCONF_LOG"
assert_snapshot 'repeat poll in one shell' "$snapshot
$snapshot" 'sample_processes; sample_processes'
test "$(cat "$RACKFINCH_TEST_GETCONF_LOG")" = "CLK_TCK
PAGESIZE"

printf 'bad uptime\n' > "$RACKFINCH_TEST_PROCESS_ROOT/uptime"
assert_snapshot 'malformed uptime with caller still running' 'TPE error
alive' 'sample_processes; printf "alive\n"'
rm "$RACKFINCH_TEST_PROCESS_ROOT/uptime"
assert_snapshot 'missing uptime' 'TPE error'
printf '0.00 0.00\n' > "$RACKFINCH_TEST_PROCESS_ROOT/uptime"
(RACKFINCH_TEST_CLK_TCK=undefined assert_snapshot 'unavailable clock frequency' 'TPE error')

rm -rf "$RACKFINCH_TEST_PROCESS_ROOT"
mkdir "$RACKFINCH_TEST_PROCESS_ROOT"
printf '0.00 0.00\n' > "$RACKFINCH_TEST_PROCESS_ROOT/uptime"
assert_snapshot 'empty process list' 'TP1 0 250 8192
TPE'

(
    cd "$RACKFINCH_TEST_PROCESS_ROOT"
    awk 'BEGIN { for (pid = 1; pid <= 16384; pid++) print pid }' | xargs mkdir
)
awk -v root="$RACKFINCH_TEST_PROCESS_ROOT" 'BEGIN {
    for (pid = 1; pid <= 16384; pid++) {
        path = root "/" pid "/stat"
        printf "%d (worker) S 1 1 1 0 -1 0 0 0 0 0 1 2 0 0 0 0 1 0 1 4096 1\n", pid > path
        close(path)
    }
}'

assert_limit() {
    expected_end=$1
    PATH="$fixtures/bin:$PATH" sh -eu -c "$sampler
sample_processes" | awk -v end="$expected_end" '
        NR == 1 && $0 == "TP1 0 250 8192" { header = 1; next }
        NR == 16386 && $0 == end { done = 1; next }
        $1 == "TPR" && NF == 8 { rows++; next }
        { invalid = 1 }
        END { if (!header || !done || invalid || rows != 16384) exit 1 }
    '
}
assert_limit 'TPE'
mkdir "$RACKFINCH_TEST_PROCESS_ROOT/16385"
stat_record 16385 overflow S 1 2 1 4 2 16385
assert_limit 'TPE truncated'

if [ -r /proc/uptime ] && [ -r /proc/self/stat ]; then
    sh -eu -c '. "$1"; sample_processes' test "$project/src/processes.sh" | LC_ALL=C awk '
        NR == 1 && $1 == "TP1" && NF == 4 {
            if ($2 !~ /^[0-9]+$/ || $3 !~ /^[1-9][0-9]*$/ || $4 !~ /^[1-9][0-9]*$/) invalid = 1
            next
        }
        !done && $1 == "TPR" && NF == 8 {
            for (field = 2; field <= 6; field++) if ($field !~ /^[0-9]+$/) invalid = 1
            if ($2 + 0 == 0 || $6 + 0 == 0 || $7 !~ /^[A-Za-z]$/ || $8 !~ /^[!-~]+$/ ||
                length($8) > 64) invalid = 1
            rows++
            next
        }
        !done && ($0 == "TPE" || ($0 == "TPE truncated" && rows == 16384)) { done = 1; next }
        { invalid = 1 }
        END { if (invalid || !done || rows < 1 || rows > 16384) exit 1 }
    '
fi

printf 'Process sampler tests passed\n'
