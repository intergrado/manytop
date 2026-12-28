"""Time the collectors over identical, disposable loopback SSH sessions."""
from contextlib import ExitStack, contextmanager
import os
from pathlib import Path
import select
import shlex
import statistics
import subprocess
import time

ROUNDS = 24
MODES = ("shell", "native-full", "native-delta")


@contextmanager
def collector(label):
    mode = "shell" if label == "shell" else "native"
    files = ("platform.sh", "select.sh", "processes.sh", "probe.sh")
    script = "".join(Path("src", name).read_text() for name in files)
    remote = shlex.join(["sh", "-c", script, "rackfinch", mode])
    with subprocess.Popen(["ssh", "-T", "-a", "-x", "-S", "none", "-o",
                           "BatchMode=yes", "--", "rf-one", remote],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0) as child:
        try:
            if not select.select([child.stdout], [], [], 8)[0]:
                raise TimeoutError("no response from loopback sshd")
            if child.stdout.readline(80) != f"RF1 {mode}\n".encode():
                raise RuntimeError(f"could not select {mode} collector")
            yield child
        finally:
            child.stdin.close()
            try:
                child.wait(3)
            except subprocess.TimeoutExpired:
                child.kill()


def request(child, command):
    start = time.monotonic()
    child.stdin.write(command + b"\n")
    data = bytearray()
    while len(data) < 4_000_000:
        if not select.select([child.stdout], [], [], 6)[0]:
            raise TimeoutError("sampler timed out")
        chunk = os.read(child.stdout.fileno(), 65536)
        if not chunk:
            raise RuntimeError("sampler exited")
        data.extend(chunk)
        if command == b"g" and data.endswith(b"\n"):
            break
        if data.endswith((b"TPE\n", b"TPE truncated\n", b"TPE error\n")):
            break
    elapsed = (time.monotonic() - start) * 1000
    if command == b"g":
        valid = data.startswith(b"TT1 ") and data.endswith(b"\n")
    else:
        valid = data.startswith(b"TP1 ") and data.endswith((b"TPE\n", b"TPE truncated\n"))
    if not valid:
        raise RuntimeError("invalid sampler response")
    return elapsed, data


def main():
    if not os.getenv("RACKFINCH_TEST_SSH_CONFIG"):
        raise SystemExit("use make benchmark to configure isolated loopback SSH")
    measurements = {name: [] for name in MODES}
    with ExitStack() as stack:
        clients = {key: stack.enter_context(collector(key)) for key in MODES}
        for child in clients.values():
            request(child, b"g")
            request(child, b"p")
        start = time.monotonic()
        for i in range(ROUNDS):
            time.sleep(max(0, start + i + 1 - time.monotonic()))
            shift = i % len(MODES)
            for key in MODES[shift:] + MODES[:shift]:
                grid_ms, grid = request(clients[key], b"g")
                process_ms, body = request(clients[key], b"d" if key == "native-delta" else b"p")
                count = sum(int(line.split()[2]) if line.startswith(b"TPK ") else 1
                            for line in body.splitlines()[1:-1])
                measurements[key].append((grid_ms, len(grid), process_ms, len(body), count))
    print(f"Loopback SSH, {ROUNDS} warm samples at 1 Hz. Column medians, payload bytes only.")
    print("Collector         Grid ms    Grid B   Process ms   Process B     Rows")
    for key, runs in measurements.items():
        g, size, p, payload, rows = map(statistics.median, zip(*runs))
        print(f"{key:15} {g:9.3f} {size:9.0f} {p:12.3f} {payload:11.0f} {rows:8.0f}")


if __name__ == "__main__":
    main()
