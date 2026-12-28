"""Exercise both roles in the release binary on emulated pre-AVX hardware."""

import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

from test_rackfinch import Interactive


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def numbers(fields):
    require(all(field.isdigit() for field in fields), f"Invalid counters: {fields!r}")
    return tuple(map(int, fields))


def host(line):
    fields = line.split()
    require(len(fields) >= 6 and fields[0] == b"TT1", f"Invalid host record: {line!r}")
    total, idle, memory, available, count, *cores = numbers(fields[1:])
    require(total > 0 and idle <= total and available <= memory and memory > 0,
            f"Invalid host counters: {line!r}")
    require(count > 0 and len(cores) == 2 * min(count, 128),
            f"Invalid core count: {line!r}")
    require(all(idle <= total for total, idle in zip(cores[::2], cores[1::2])),
            f"Invalid core counters: {line!r}")


def snapshot(lines, previous=()):
    header = next(lines, b"").split()
    require(len(header) == 4 and header[0] == b"TP1", f"Invalid process header: {header!r}")
    uptime, ticks, page = numbers(header[1:])
    require(uptime > 0 and ticks == os.sysconf("SC_CLK_TCK") and page == os.sysconf("SC_PAGESIZE"),
            f"Invalid uptime, clock ticks or page size: {header!r}")

    rows = []
    reused = 0
    last_end = 0
    for line in lines:
        if line in (b"TPE", b"TPE truncated"):
            require(0 < len(rows) <= 16_384, f"Invalid process count: {len(rows)}")
            require(len({row.split()[1] for row in rows}) == len(rows), "Duplicate PID")
            require(line == b"TPE" or len(rows) == 16_384, "Premature truncation")
            return rows, reused

        fields = line.split()
        if len(fields) == 3 and fields[0] == b"TPK":
            offset, length = numbers(fields[1:])
            end = offset + length
            require(offset >= last_end and length > 0 and end <= len(previous),
                    f"Invalid delta reference: {line!r}")
            rows.extend(previous[offset:end])
            reused += length
            last_end = end
        else:
            require(re.fullmatch(rb"TPR (?:[0-9]+ ){5}[A-Za-z] [!-~]{1,64}", line),
                    f"Invalid process row: {line!r}")
            pid, _, _, _, threads = numbers(fields[1:6])
            require(pid > 0 and threads > 0, f"Invalid PID or thread count: {line!r}")
            rows.append(line)
    raise AssertionError("Missing process terminator")


def check_binary(qemu, binary, directory):
    command = [qemu, "-cpu", "Westmere", binary]
    env = {**os.environ, "PATH": directory}

    def run(*args, data=b"", status=0):
        result = subprocess.run(command + list(args), input=data, capture_output=True,
                                env=env, cwd=directory, timeout=20)
        require(result.returncode == status,
                f"{' '.join(args)} exited {result.returncode}: {result.stderr!r}")
        if status == 0:
            require(not result.stderr, f"Unexpected diagnostic: {result.stderr!r}")
        require(not result.stdout or result.stdout.endswith(b"\n"), "Incomplete output line")
        return result.stdout.splitlines(), result.stderr

    version, _ = run("--version")
    require(len(version) == 1 and re.fullmatch(rb"rackfinch [0-9][^\s]*", version[0]),
            f"Invalid version: {version!r}")
    demo, _ = run("--console", "--demo", "4", "--once")
    require(len(demo) == 5 and demo[0] == b"DEMO" and
            all(b"CPU " in line and b"MEM " in line for line in demo[1:]),
            "The baseline CPU must support the console as well as the collector")
    grid, _ = run("--demo", "4", "--snapshot", "--ascii", "--no-color")
    require(any(b"atlas-01" in line and b"birch-02" in line for line in grid),
            "Missing first dashboard row")
    require(any(b"cinder-03" in line and b"delta-04" in line for line in grid),
            "Missing second dashboard row")
    report, _ = run("--console", "--local", "--once")
    require(len(report) == 1 and b"native)" in report[0], "Local native sampling failed")
    run("--collector", "--console", status=2)
    protocol, _ = run("--collector", "--protocol")
    require(protocol == [b"rackfinch/1"], f"Invalid protocol reply: {protocol!r}")
    once, _ = run("--collector", "--once")
    require(len(once) == 1, f"Expected one host record: {once!r}")
    host(once[0])

    records, _ = run("--collector", data=b"\ng\r\np\ng\nd\ng\nd\nx\nd\nq\ng\n")
    lines = iter(records)
    host(next(lines, b""))
    previous, _ = snapshot(lines)
    host(next(lines, b""))
    previous, first = snapshot(lines, previous)
    host(next(lines, b""))
    _, second = snapshot(lines, previous)
    require(first + second > 0, "Neither delta reused a process row")
    snapshot(lines)
    require(next(lines, None) is None, "Unexpected output after quit")

    require(run("--collector")[0] == [], "Unexpected output on stdin EOF")
    replies, error = run("--collector", data=b"g\n?\np\n", status=1)
    require(len(replies) == 1 and b"unknown request" in error,
            f"Invalid response to malformed command: {replies!r}, {error!r}")
    host(replies[0])

    # Drive a real pseudoterminal through the pre-AVX entry point. Reuse the
    # same geometry, input and terminal-restoration assertions as the v3 run.
    cases = unittest.TestSuite()
    for method in ("test_mouse_select_and_open_details",
                   "test_mouse_refresh_buttons_and_interval_limits",
                   "test_mouse_right_click_goes_back",
                   "test_recent_cpu_sort_and_demand"):
        case = Interactive(method)
        case.command = command
        cases.addTest(case)
    require(unittest.TextTestRunner().run(cases).wasSuccessful(),
            "The interactive console failed on the emulated CPU")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path,
                        default=Path(__file__).resolve().parents[1] / "rackfinch")
    args = parser.parse_args()
    qemu = shutil.which("qemu-x86_64")
    if not qemu:
        parser.error("qemu-x86_64 is required")
    with tempfile.TemporaryDirectory() as directory:
        check_binary(Path(qemu).resolve(), args.binary.resolve(), directory)
    print("Westmere console and collector passed")


if __name__ == "__main__":
    main()
