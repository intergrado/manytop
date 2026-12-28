"""Black-box checks shared by native runners and emulated Linux targets."""
import argparse
import os
from pathlib import Path
import platform
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest


def check(ok, message):
    if not ok:
        raise AssertionError(message)


def invoke(command, *args, data=b"", status=0):
    p = subprocess.run([*command, *args], input=data, capture_output=True, timeout=30)
    check(p.returncode == status, (args, p.returncode, p.stderr[:300], p.stdout[:120]))
    return p.stdout.decode("utf-8").splitlines()


def host(line):
    fields = line.split()
    check(fields[0] == "TT1", "missing host header")
    total, idle, memory, available, count, *cores = map(int, fields[1:])
    check(total > 0 and 0 <= idle <= total and 0 <= available <= memory and memory > 0, "host counters")
    check(count > 0 and len(cores) == 2 * min(count, 128), "core count")
    check(all(0 <= i <= t for t, i in zip(cores[::2], cores[1::2])), "core counters")
    return total, idle, count


def request(server, code):
    server.stdin.write(code + b"\n")
    server.stdin.flush()
    line = server.stdout.readline()
    check(line.endswith(b"\n"), "collector exited before replying")
    return line.decode("ascii").strip()


def snapshot(server, code, prior=()):
    header = request(server, code).split()
    check(len(header) == 4 and header[0] == "TP1", "missing process header")
    uptime, hz, page = map(int, header[1:])
    check(uptime > 0 and 0 < hz <= 1_000_000 and 1024 <= page <= 1_048_576, "bad process units")
    rows = []
    end = 0
    for line in server.stdout:
        words = line.decode("ascii").split()
        if words[0] == "TPE":
            check(len(words) == 1, "process list truncated or unavailable")
            break
        if words[0] == "TPK":
            start, count = map(int, words[1:])
            check(end <= start and count > 0 and start + count <= len(prior), "bad delta range")
            end = start + count
            rows.extend(prior[start:end])
        else:
            check(words[0] == "TPR" and len(words) == 8, "invalid process record")
            check(re.fullmatch(r"[!-~]{1,64}", words[7]), "process name not sanitized")
            rows.append(words)
        check(len(rows) <= 16_384, "unbounded process snapshot")
    else:
        raise AssertionError("collector exited before process terminator")
    check(rows and len(rows) == len({row[1] for row in rows}), "empty or duplicate PID list")
    return rows, uptime, hz


def exercise_counters(command):
    # Compare against a separately measured process CPU clock. CPU time on
    # ARM Macs, Intel Macs and Windows is reported in different native units.
    job = """
import sys, time
print('ready', flush=True)
sys.stdin.readline()
start = time.process_time_ns()
until = time.monotonic() + 1.1
while time.monotonic() < until:
    pass
print(time.process_time_ns() - start, flush=True)
sys.stdin.readline()
"""
    with subprocess.Popen([sys.executable, "-c", job], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as load:
        with subprocess.Popen([*command, "--collector"], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as server:
            try:
                check(load.stdout.readline().strip() == b"ready", "workload startup")
                before = host(request(server, b"g"))
                old, t0, hz = snapshot(server, b"p")
                load.stdin.write(b"start\n")
                load.stdin.flush()
                measured = int(load.stdout.readline()) / 1e9
                new, t1, hz1 = snapshot(server, b"d", old)
                after = host(request(server, b"g"))
                check(before[2] == after[2] and before[0] < after[0], "CPU ticks stalled")
                check(0 <= after[1] - before[1] <= after[0] - before[0], "idle ticks inconsistent")
                check(t1 > t0 and hz == hz1, "unstable process clock")
                pair = [next((r for r in rows if int(r[1]) == load.pid), None) for rows in (old, new)]
                check(all(pair), "cannot find controlled workload in process snapshots")
                a, b = pair
                check(a[2] == b[2] and int(b[4]) > 0 and int(b[5]) > 0, "unstable identity, RSS or threads")
                sampled = (int(b[3]) - int(a[3])) / hz
                check(sampled > 0 and abs(measured - sampled) < max(0.08, measured * 0.10),
                      f"process CPU seconds differ: OS {measured:.4f}, collector {sampled:.4f}")
                print(f"{after[2]} logical CPUs, {len(new)} processes, "
                      f"workload CPU {measured:.3f}s measured, {sampled:.3f}s sampled", flush=True)
                server.stdin.write(b"x\n")
                server.stdin.flush()
                snapshot(server, b"d")
                server.stdin.write(b"q\n")
                server.stdin.flush()
                check(server.wait(timeout=10) == 0, "unclean collector exit")
            finally:
                for proc in (server, load):
                    if proc.poll() is None:
                        proc.stdin.close()
                        try:
                            proc.wait(timeout=5)
                        except subprocess.TimeoutExpired:
                            proc.kill()


def check_unix_terminal(command):
    from test_manytop import Interactive
    suite = unittest.TestSuite()
    for test in ("test_mouse_select_and_open_details", "test_mouse_refresh_buttons_and_interval_limits",
                 "test_mouse_right_click_goes_back", "test_mouse_wide_header_and_modal",
                 "test_mouse_modes_restore_on_quit", "test_recent_cpu_sort_and_demand"):
        case = Interactive(test)
        case.command = command
        suite.addTest(case)
    check(unittest.TextTestRunner().run(suite).wasSuccessful(), "terminal integration checks failed")


def check_ssh(command):
    with tempfile.TemporaryDirectory(prefix="manytop test ") as work:
        root = Path(work)
        fixture = root / ("ssh.exe" if os.name == "nt" else "ssh")
        marker = root / "marker"
        binary = root / ("manytop.exe" if os.name == "nt" else "manytop")
        shutil.copy2(command[-1], binary)
        subprocess.run(["rustc", "--edition=2024", Path(__file__).parent / "fixtures" / "ssh.rs",
                        "-o", fixture], check=True, timeout=90)
        env = dict(os.environ, PATH=work + os.pathsep + os.environ["PATH"],
                   RF_TEST_EXE=str(binary), RF_SSH_MARKER=str(marker))
        env.pop("RF_SSH_RUNNER", None)
        env.pop("RF_SSH_CLIENT", None)
        if len(command) > 1:
            env["RF_SSH_RUNNER"] = command[0]
        if client := shutil.which("ssh"):
            env["RF_SSH_CLIENT"] = client
        result = subprocess.run([*command[:-1], binary, "--once", "--backend", "native",
                                 "manytop-fixture.invalid"], cwd=work, env=env,
                                capture_output=True, timeout=25)
        check(result.returncode == 0 and b", native)" in result.stdout and marker.exists(),
              f"SSH fixture failed: {result.stdout[:300]!r} {result.stderr[:300]!r}")
        print("SSH invocation, native session and client options passed", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--runner", help="Linux user-mode CPU emulator")
    parser.add_argument("--version", default="0.12.0")
    args = parser.parse_args()
    command = [str(args.executable.resolve())]
    if args.runner:
        command.insert(0, args.runner)
    print(platform.system(), platform.machine(), args.runner or "native execution", flush=True)
    check(invoke(command, "--version") == [f"manytop {args.version}"], "unexpected version")
    help_text = "\n".join(invoke(command, "--help"))
    check("Usage:" in help_text and "--completions" in help_text, "missing CLI help")
    for shell in ("bash", "zsh", "fish", "powershell", "nushell", "elvish"):
        script = "\n".join(invoke(command, "--completions", shell))
        check("--complete" in script, f"missing {shell} completion provider")
    options = invoke(command, "--complete", "--backend", "--current=n")
    check(len(options) == 1 and options[0].startswith("native\t"), "backend completion")
    check(invoke(command, "--collector", "--protocol") == ["rackfinch/1"], "collector protocol")
    host(invoke(command, "--collector", "--once")[0])
    samples = invoke(command, "--collector", "--hardware", data=b"g\ng\nq\n")
    check(len(samples) == 2, "one extended host reply per request")
    for line in samples:
        record, marker, hardware = line.partition(" CPU ")
        host(record)
        mhz, _, model = hardware.partition(" ")
        check(marker and mhz.isdigit() and int(mhz) <= 100_000, "clock field")
        check(len(model) <= 96 and model.isascii() and model.isprintable(), "CPU model")
    invoke(command, "--collector", data=b"bad\n", status=1)
    invoke(command, "--interval", "0", status=2)
    demo = invoke(command, "--console", "--demo", "4", "--once")
    check(len(demo) == 5 and demo[0] == "DEMO", "demo console")
    screen = "\n".join(invoke(command, "--demo", "--snapshot", "--ascii", "--no-color"))
    check(all(name in screen for name in ("atlas-01", "birch-02", "cinder-03", "delta-04")), "grid")
    check(screen.count(" GHz") == 4, "hardware details missing from grid")
    report = invoke(command, "--backend", "native", "--once", "--local", socket.gethostname(), "localhost")
    check(len(report) == 3 and all(re.search(r"CPU [0-9.]+%  MEM [0-9.]+% .+ native\)$", line)
                                   for line in report), "local name detection or local sampling failed")
    exercise_counters(command)
    check_ssh(command)
    if os.name == "nt":
        from windows_console import exercise_console
        exercise_console(command[0])
    else:
        check_unix_terminal(command)
    print("Native console, local sampler, cumulative counters, process deltas and controls passed.")


if __name__ == "__main__":
    main()
