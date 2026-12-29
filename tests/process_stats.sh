#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "$0")/.."
project=$PWD
source tools/rattle-source
compiler=$(realpath "${RATTLE:-$dest/rattle}")
mkdir -p "$base"
scratch=$(mktemp -d "$base/process-tests.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
cd "$scratch"

# Only this copy uses a relative fixture path. The shipped sampler always uses /proc.
sed 's@^const PROC: &str = "/proc";$@const PROC: \&str = "proc";@' \
    "$project/src/process_stats.rt" > process_stats.rt
for module in rates wire proc_rules sampling platform_rules; do
    ln -s "$project/src/$module.rt" "$module.rt"
done
ln -s "$project/src/records.rt" records.rt
cat > main.rt <<'EOF'
mod rates;
mod platform_rules;
mod wire;
mod proc_rules;
mod sampling;
mod records;
mod process_stats;

#[unconfined]
fn main() -> u8 {
    let mut out = "prefix\n".to_string();
    for (hz, page) in [(0, 8192), (250, 5000)] {
        if process_stats::sample(&mut out, hz, page).is_ok() || out.as_str() != "prefix\n" {
            return 1;
        }
    }
    if process_stats::sample(&mut out, 250, 8192).is_err() {
        if out.as_str() != "prefix\n" { return 1; }
        out.push_str("TPE error\n");
    }
    if std::io::write_all(1, out.as_bytes()).is_ok() { 0 } else { 1 }
}
EOF

crates=()
for crate in core os access global alloc heap std; do
    crates+=("$crate=$project/build/std/$crate.rti")
done
"$compiler" build --threads "${JOBS:-6}" --unproved --crate-name sampler --output sampler \
    --library-crates core,os,access,global,alloc,heap,std "${crates[@]}" sampler=main.rt,core,std

python3 - <<'PY'
from pathlib import Path
import os
import shutil
from subprocess import check_output

proc = Path("proc")
proc.mkdir()
uptime = proc / "uptime"

def snapshot():
    prefix, *lines = check_output(["./sampler"]).split(b"\n")
    assert prefix == b"prefix" and lines[-1] == b""
    return lines[:-1]

def record(pid, name=b"worker", state=b"S", user=1, system=2, threads=1, start=4, rss=2):
    return (b"%d (%s) %s 1 1 1 0 -1 0 0 0 0 0 %d %d 0 0 0 -5 %d 0 %d 4096 %d 0\n"
            % (pid, name, state, user, system, threads, start, rss))

def install(pid, data):
    entry = proc / str(pid)
    entry.mkdir(exist_ok=True)
    (entry / "stat").write_bytes(data)

assert snapshot() == [b"TPE error"]
for invalid in [b"bad uptime\n", b"1.2 0.00\n", b"1.23 0.00", b"90071992547409.92 0.00\n"]:
    uptime.write_bytes(invalid)
    assert snapshot() == [b"TPE error"]

uptime.write_bytes(b"123456.78 84.29\n")
header = b"TP1 12345678 250 8192"
assert snapshot() == [header, b"TPE"]
install(1, record(1, b"two ) R 4 (line\nnext\t\x1b\x7f\xff", b"R", 4294967296, 99, 4, 101, 223))
install(2, record(2, b"z" * 72, b"t", 0, 3, 1, 2, 0))
install(3, record(3, b"", b"I", 7, 10, 5, 9, 10))
install(4, record(44))
install(5, record(5, state=b"AB"))
install(6, record(6, rss=-1))
install(7, record(7, user=9007199254740991, system=1))
install(8, record(8).rstrip())
install(9, record(9, b"x" * 4096))
install(10, record(10, threads=0))
install(11, record(11, threads=10_000_000))
(proc / "12").mkdir()
(proc / "12/stat").symlink_to("vanished")
install(13, record(13, b"a" * (4096 - len(record(13, b"")))))
lines = snapshot()
assert lines[0] == header and lines[-1] == b"TPE"
assert sorted(lines[1:-1]) == [
    b"TPR 1 101 4294967395 223 4 R two_)_R_4_(line_next____",
    b"TPR 13 4 3 2 1 S " + b"a" * 64,
    b"TPR 2 2 3 0 1 t " + b"z" * 64,
    b"TPR 3 9 17 10 5 I _",
]

for pid in range(1, 16_385):
    if pid != 12:
        install(pid, record(pid))
(proc / "12/stat").unlink()
install(12, record(12))
install(16_385, record(16_385, rss=-1))
lines = snapshot()
assert len(lines) == 16_386 and lines[0] == header and lines[-1] == b"TPE"
install(16_386, record(16_386))
lines = snapshot()
assert len(lines) == 16_386 and lines[0] == header and lines[-1] == b"TPE truncated"

shutil.rmtree(proc)
proc.symlink_to("/proc", target_is_directory=True)
live = snapshot()
assert live[0].startswith(b"TP1 ") and len(live[0].split()) == 4
assert live[-1] in (b"TPE", b"TPE truncated")
if live[-1] == b"TPE":
    own = next(line for line in live[1:-1] if line.startswith(f"TPR {os.getpid()} ".encode()))
    stat = Path("/proc/self/stat").read_bytes().rpartition(b")")[2].split()
    assert own.split()[2] == stat[19]
print("Native process sampler tests passed")
PY
