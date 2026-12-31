"""Black-box checks. SSH is replaced only in the test process's private PATH."""
import contextlib
import fcntl
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unittest

APP = Path(__file__).resolve().parents[1] / "manytop"

SSH = r'''#!/bin/sh
set -eu
printf '%s\n' "$@" >> "$RF_TEST_DIR/args"
while [ "$#" -gt 0 ] && [ "$1" != -- ]; do shift; done
[ "$#" -eq 3 ] || exit 99
host=$2
printf '%s\n' "$host" >> "$RF_TEST_DIR/hosts"
printf '%s\n' "$$" >> "$RF_TEST_DIR/children"
first="TT1 1000 500 8388608 6291456 2 500 250 500 250"
second="TT1 1200 650 8388608 5242880 2 600 300 600 350"
case "$host" in
    ranked|malformed)
        echo 'RF1 shell'
        polls=0
        seq=0
        while read -r mode; do
            echo "$mode" >> "$RF_TEST_DIR/requests"
            case "$mode" in
                g) seq=$((seq+1)); echo "TT1 $((100*seq)) $((50*seq)) 8192 4096 1 $((100*seq)) $((50*seq))" ;;
                p)
                    if [ "$host" = malformed ]; then
                        printf 'TP1 2111 100 4096\nTPR 123 0 0 0 1 S evil\033[2J\nTPE\n'
                        continue
                    fi
                    polls=$((polls+1))
                    echo "TP1 $((2000+200*polls)) 100 4096"
                    echo "TPR 123 34 $((10000+10*polls)) 500 1 S ancient"
                    echo "TPR 555 30 $((350*polls)) 77 5 R hot-worker"
                    echo "TPR 432 30 $((100*polls)) 88 1 S current"
                    echo "TPR 312 $((polls+100)) $((600*polls)) 77 5 S reused"
                    echo TPE ;;
            esac
        done
        exit ;;
    win-missing) echo "'manytop' is not recognized as an internal or external command" >&2; exit 1 ;;
    denied) printf '\033[2JPermission denied (publickey).\033[H\n' >&2; exit 255 ;;
    bogus) echo 'TT1 150 420 43 12 0'; exit ;;
    huge) printf 'TT1 %010000d\n' 1; exit ;;
    overflow) echo 'TT1 18446744073709551616 10 5 5 1 4 2'; exit ;;
    reset) echo "$first"; echo 'TT1 12 4 1000 10 1 12 4'; exit ;;
    banner) printf '\033[Hwelcome\n' ;;
    slow) sleep 0.3 ;;
    retry)
        if [ ! -e "$RF_TEST_DIR/retried" ]; then
            touch "$RF_TEST_DIR/retried"
            echo 'Connection refused' >&2
            exit 255
        fi ;;
    hundred) echo "$first"; echo "TT1 1200 500 8388608 0 2 600 250 600 250"; exec sleep 60 ;;
    zero) echo "$first"; echo "TT1 1200 700 8388608 8388608 2 600 350 600 350"; exec sleep 60 ;;
    flood) exec yes 'arbitrary text from an unexpected login command' ;;
    odd) echo 'TT1 1000 300 1024 500 3 2 2'; exit ;;
    stuck) exec sleep 60 ;;
    local-script) exec sh -c "$3" ;;
esac
echo "$first"
printf '%s' 'TT1 12'
sleep 0.03
printf '%s\n' "${second#TT1 12}"
exec sleep 60
'''


class MockSSH(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.directory = Path(scratch.name)
        ssh = self.directory / "ssh"
        ssh.write_text(SSH)
        ssh.chmod(0o700)
        self.env = dict(os.environ, PATH=f"{self.directory}:{os.environ['PATH']}",
                        RF_TEST_DIR=scratch.name, LC_ALL="C.UTF-8")
        self.env.pop("NO_COLOR", None)
        self.env["MANYTOP_FAN_LABELS"] = ""


class Cli(MockSSH):
    def cli(self, *args, status=0, **env):
        run = subprocess.run([APP, *args], env={**self.env, **env},
                             text=True, capture_output=True, timeout=15)
        self.assertEqual(run.returncode, status, run.stderr + run.stdout)
        return run.stdout + run.stderr

    def test_usage(self):
        self.assertIn("manytop", self.cli("--help"))
        self.assertIn("--demo", self.cli("-h"))
        self.assertIn("manytop", self.cli("--version"))
        for bad in [["--interval", "0"], ["-i", "61"], ["-i"], ["-i", "x"],
                    ["--demo", "65"], ["--file"], ["--demo", "server"],
                    ["--file", "does-not-exist"], ["--demo", "0"], ["--nope"]]:
            with self.subTest(bad=bad):
                self.cli(*bad, status=2)

    def test_no_option_or_shell_injection(self):
        for bad in ["-oProxyCommand=anything", "", "alpha\nwhoami", "node$(id)",
                    "node;hostname", "node other", "x\x1by", "a@b@c", "a@-v", "x" * 300]:
            with self.subTest(bad=bad):
                self.cli("--once", "--", bad, status=2)
        self.assertFalse((self.directory / "hosts").exists())

    def test_counter_deltas_and_memory(self):
        text = self.cli("--once", "me@node-1")
        self.assertIn("me@node-1", text)
        self.assertIn("25.0%", text)
        self.assertIn("37.5%", text)
        self.assertIn("3.0", text)
        self.assertIn("8.0", text)
        self.assertNotIn("\033", text)
        args = (self.directory / "args").read_text().splitlines()
        for option in ("BatchMode=yes", "StrictHostKeyChecking=yes", "ClearAllForwardings=yes"):
            self.assertIn(option, args)
        self.assertEqual(args[args.index("--") + 1], "me@node-1")

    def test_mixed_and_banner(self):
        text = self.cli("--once", "denied", "banner", "slow", status=1)
        self.assertIn("denied", text.lower())
        self.assertNotIn("\033", text)
        self.assertNotIn("welcome", text)
        self.assertEqual(text.count("25.0%"), 2)
        self.assertEqual(sorted((self.directory / "hosts").read_text().splitlines()),
                         ["banner", "denied", "slow"])

    def test_bad_values_and_discontinuity(self):
        text = self.cli("--once", "bogus", "reset", "huge", "overflow", status=1)
        self.assertNotIn("%", text)
        self.assertLess(len(text), 1024)

    def test_host_file(self):
        path = self.directory / "hosts.txt"
        path.write_text("# comment\n\n  alpha  \nexample@beta # alias\ngamma\n")
        text = self.cli("--once", "-f", path, "zeta")
        self.assertEqual(text.count("25.0%"), 4)
        self.assertTrue(text.index("alpha") < text.index("example@beta") < text.index("gamma") < text.index("zeta"))
        path.write_text("a" * 65537)
        self.cli("--once", "-f", path, status=2)

    def test_local_hostname_argument(self):
        hostname = os.uname().nodename
        text = self.cli("--once", hostname, HOSTNAME=f"other-{hostname}")
        self.assertTrue(text.startswith(f"{hostname}  CPU "))
        self.assertFalse((self.directory / "hosts").exists())

    def test_local_short_name_and_loopback(self):
        short = os.uname().nodename.split(".", 1)[0]
        entries = [short, "localhost", "127.0.0.1", "::1", "[::1]"]
        text = self.cli("--once", "--", *entries)
        self.assertEqual([line.split("  CPU ", 1)[0] for line in text.splitlines()], entries)
        self.assertFalse((self.directory / "hosts").exists())

    def test_local_hostname_in_host_file(self):
        hostname = os.uname().nodename.rstrip(".")
        alias = f"other-{hostname}"
        lookalike = f"{hostname}-worker"
        qualified = f"{hostname}.example.invalid"
        entries = [hostname.swapcase(), alias, f"{hostname}.", lookalike,
                   f"ops@{hostname}", qualified]
        path = self.directory / "hosts.txt"
        path.write_text("\n".join(entries) + "\n")

        text = self.cli("--once", "-f", path, HOSTNAME=alias)
        self.assertEqual([line.split("  CPU ", 1)[0] for line in text.splitlines()], entries)
        self.assertCountEqual((self.directory / "hosts").read_text().splitlines(),
                              [alias, lookalike, qualified])

    def test_embedded_script(self):
        text = self.cli("--backend", "shell", "--once", "local-script", "--local")
        self.assertEqual(text.count(", shell)"), 2)
        self.assertEqual(text.count("%"), 4)
        self.assertEqual((self.directory / "hosts").read_text().strip(), "local-script")

    def test_exact_extremes(self):
        text = self.cli("--once", "hundred", "zero")
        full, idle = text.splitlines()
        self.assertEqual(full.count("100.0%"), 2)
        self.assertEqual(idle.count(" 0.0%"), 2)

    def test_excessive_or_partial_output(self):
        text = self.cli("--once", "flood", "odd", "healthy", status=1)
        self.assertEqual(text.count("OFFLINE"), 2)
        self.assertIn("25.0%", text)
        self.assertLess(len(text), 500)

    def test_grid_at_common_sizes(self):
        for w, h in [(120, 36), (80, 24), (60, 16), (44, 12), (168, 45)]:
            with self.subTest(w=w, h=h):
                text = self.cli("--demo", "--snapshot", COLUMNS=str(w), LINES=str(h))
                lines = text.splitlines()
                self.assertEqual(len(lines), h)
                self.assertTrue(all(len(line) == w for line in lines))
                self.assertNotIn("\033", text)
                self.assertIn("DEMO", lines[0])
                self.assertIn("atlas-01", lines[1])
                self.assertIn("birch-02", lines[1])
                self.assertGreater(lines[1].index("birch-02"), w // 2)
                lower = next(i for i, line in enumerate(lines) if "cinder-03" in line)
                self.assertIn("delta-04", lines[lower])
                self.assertLessEqual(abs(lower - h // 2), 1)
                self.assertEqual(sum("MEM " in row for row in lines[1:]), 2)

    def test_header_totals(self):
        header = self.cli("--demo", "--snapshot", COLUMNS="120", LINES="36").splitlines()[0]
        self.assertIn("40 CPUs", header)
        # Sum the raw counters first. Adding the four rounded tile values gives 89.3.
        self.assertIn("89.2 / 144.0 GiB", header)
        self.assertIn("59.7%", header)
        self.assertIn("62.0%", header)

    def test_header_large_fleet(self):
        header = self.cli("--demo", "64", "--snapshot", COLUMNS="320", LINES="90").splitlines()[0]
        self.assertIn("640 CPUs", header)
        self.assertIn("1.4 / 2.3 TiB", header)

    def test_header_totals_exclude_offline_hosts(self):
        header = self.cli("--snapshot", "healthy", "denied", status=1,
                          COLUMNS="120", LINES="24").splitlines()[0]
        self.assertIn("1/2 live", header)
        self.assertIn("2 CPUs", header)
        self.assertIn("3.0 / 8.0 GiB", header)

        offline = self.cli("--snapshot", "denied", status=1, COLUMNS="120").splitlines()[0]
        self.assertIn("0/1 live", offline)
        self.assertNotIn("CPU", offline)
        self.assertNotIn("GiB", offline)

    def test_header_totals_follow_visible_page(self):
        # Six tiles fit across one row, leaving one host on the second page.
        rows = self.cli("--demo", "7", "--snapshot", COLUMNS="120", LINES="10").splitlines()
        self.assertIn("52 CPUs", rows[0])
        self.assertIn("111.9 / 192.0 GiB", rows[0])
        self.assertIn("16 CPUs", rows[10])
        self.assertIn("52.2 / 64.0 GiB", rows[10])

    def test_plain_and_color_modes(self):
        plain = self.cli("--demo", "--snapshot", "--ascii")
        self.assertTrue(plain.isascii())
        self.assertNotIn("\033", plain)
        color = self.cli("--demo", "--snapshot", "--color")
        self.assertIn("\033[48;2;", color)
        self.assertIn("\033[1;38;2;", color)
        self.assertNotIn("?1049", color)
        self.assertNotIn("?1000", color)
        self.assertNotIn("?1006", color)
        self.assertNotIn("[+]", color)
        self.assertEqual(self.cli("--demo", "64", "--once").count("CPU "), 64)
        self.assertFalse((self.directory / "hosts").exists())

    def test_cpu_strip_uses_blocks_and_preserves_missing_slot(self):
        # Two measured intervals in one write give the grid a core strip.
        # The third core's counters stall while the others show 0%, 1% and 100%.
        (self.directory / "ssh").write_text(r"""#!/usr/bin/env python3
import os
assert os.read(0, 2) == b"g\n"
os.write(1, b"TT1 400 0 1000 500 4 100 0 100 0 100 0 100 0\n"
            b"TT1 700 199 1000 500 4 200 100 200 99 100 0 200 0\n"
            b"TT1 1000 398 1000 500 4 300 200 300 198 100 0 300 0\n")
""")

        def strip(mode):
            grid = self.cli("first", "second", "--snapshot", mode, COLUMNS="120", LINES="30")
            return next(row for row in grid.splitlines() if "CPUs" in row and "avg" in row)

        self.assertIn("\033[22;38;2;125;147;173mCPUs   ▁ "
                      "\033[22;38;2;79;230;220m▁   \033[22;38;2;255;136;126m█", strip("--color"))
        self.assertIn("CPUs   ▁ ▁   █", strip("--no-color"))
        self.assertIn("CPUs   . . . @", strip("--ascii"))

    def chart_colors(self, *hosts):
        snapshot = self.cli(*hosts, "--snapshot", "--color",
                            COLUMNS="90", LINES="38")
        plots = {"CPU": [], "MEM": []}
        metric = None
        foreground_or_braille = re.compile(r"\033\[(?:\d+;)*38;2;(\d+;\d+;\d+)m|[\u2801-\u28ff]")
        for line in snapshot.splitlines():
            plain = re.sub(r"\033\[[\d;]*m", "", line)
            heading = re.match(r"^\W+(CPU|MEM|LOGICAL CPUs)\s", plain)
            if heading:
                metric = heading[1]
            if metric not in plots:
                continue
            colors = set()
            foreground = None
            for match in foreground_or_braille.finditer(line):
                if match[1]:
                    foreground = match[1]
                else:
                    colors.add(foreground)
            if colors:
                plots[metric].append(colors)
        return plots

    def test_chart_gradient_peaks_at_the_highest_occupied_row(self):
        # Both demo plots have rows containing their upper edge and interior at this size.
        brightest = {"CPU": "41;158;158", "MEM": "133;106;186"}
        for metric, rows in self.chart_colors("--demo", "1").items():
            with self.subTest(metric=metric):
                self.assertGreater(len(rows), 1)
                for colors in rows:
                    self.assertEqual(len(colors), 1, colors)
                    self.assertNotIn(None, colors)
                self.assertEqual(rows[0], {brightest[metric]})
                brightness = [sum(map(int, next(iter(colors)).split(";"))) for colors in rows]
                self.assertEqual(brightness, sorted(brightness, reverse=True))
                self.assertGreater(brightness[0], brightness[-1])

    def test_chart_gradient_range_tracks_each_metric(self):
        # Deliver all three readings atomically so a one-shot renderer sees
        # two measured intervals before it closes the connection.
        (self.directory / "ssh").write_text(r"""#!/usr/bin/env python3
import os, sys
assert os.read(0, 2) == b"g\n"
idle, free = (50, 0) if sys.argv[-2] == "half-cpu" else (0, 500)
batch = "".join(f"TT1 {100*i} {idle*(i-1)} 1000 {free} 1 {100*i} {idle*(i-1)}\n" for i in (1, 2, 3))
os.write(1, batch.encode())
""")
        half_cpu = self.chart_colors("half-cpu")
        half_mem = self.chart_colors("half-mem")
        for metric, half, full, middle, darkest in [
            ("CPU", half_cpu, half_mem, "29;101;109", "25;64;74"),
            ("MEM", half_mem, half_cpu, "85;68;121", "48;41;75"),
        ]:
            with self.subTest(metric=metric):
                self.assertEqual(half[metric][0], full[metric][0])
                self.assertEqual(half[metric][-1], {middle})
                self.assertEqual(full[metric][-1], {darkest})

    def test_multi_page_snapshot(self):
        text = self.cli("--demo", "13", "--snapshot", COLUMNS="56", LINES="15")
        for i in range(1, 14):
            self.assertEqual(text.count(f"-{i:02} "), 1)
        self.assertIn("page 4/4", text)

    def test_slow_peer_does_not_invalidate_a_finished_snapshot(self):
        text = self.cli("--snapshot", "healthy", "stuck", status=1,
                        COLUMNS="90", LINES="24")
        self.assertIn("1/2 live", text)
        self.assertIn("25.0%", text)
        self.assertIn("Sampler timed out", text)
        self.assertNotIn("late", text)
        self.assertNotIn("Retry in", text)

    def test_compact_names_keep_unique_suffixes(self):
        text = self.cli("--once", "host01", "host02")
        self.assertIn("host01", text)
        text = self.cli("--snapshot", "very-long-hostname-worker-01",
                        "very-long-hostname-worker-02", COLUMNS="60", LINES="16")
        self.assertIn("-01", text)
        self.assertIn("-02", text)
        self.assertIn("…", text)


class Terminal:
    command = (APP,)

    @staticmethod
    def modes(fd):
        state = termios.tcgetattr(fd)
        if sys.platform == "darwin":
            # Darwin marks pending input for retyping on a transition back
            # to canonical mode. PENDIN is kernel state, not a saved setting.
            state[3] &= ~getattr(termios, "PENDIN", 0x20000000)
        return state

    @contextlib.contextmanager
    def tty(self, *args, w=100, h=30):
        master, slave = pty.openpty()
        saved = self.modes(slave)
        self.addCleanup(os.close, master)
        self.addCleanup(os.close, slave)
        self.resize(slave, w, h)
        with subprocess.Popen([*self.command, "--no-color", *args], env=self.env, stdin=slave,
                              stdout=slave, stderr=slave) as proc:
            try:
                # Wait until the terminal is in noncanonical mode and its
                # initial paint is consumed before sending the first key.
                self.frame(master, repaint=False)
                yield master, slave, proc
            finally:
                self.exit_output = bytearray()
                if proc.poll() is None:
                    os.write(master, b"q")
                    # Keep consuming the last frame and terminal restoration
                    # sequences while the program exits. A full PTY can
                    # otherwise block the writer before it reads the quit key.
                    deadline = time.monotonic() + 3
                    while proc.poll() is None and time.monotonic() < deadline:
                        if select.select([master], [], [], 0.02)[0]:
                            self.exit_output.extend(os.read(master, 65536))
                    if proc.poll() is None:
                        proc.kill()
                        self.fail(f"ManyTop did not quit on q, tail {self.exit_output[-100:]!r}")
            self.assertEqual(proc.returncode, 0)
            self.assertEqual(self.modes(slave), saved)
            while select.select([master], [], [], 0)[0]:
                self.exit_output.extend(os.read(master, 65536))
            self.assertIn(b"\033[?1049l", self.exit_output)
            self.assertIn(b"\033[?25h", self.exit_output)
        if hasattr(self, "directory") and (self.directory / "children").exists():
            children = self.directory / "children"
            for pid in children.read_text().splitlines():
                self.assertFalse(Path("/proc", pid).exists(), f"sampler {pid} is still running")

    def resize(self, fd, w, h):
        self.w, self.h = w, h
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", h, w, 0, 0))

    def frame(self, master, keys=b"", timeout=2, repaint=True):
        # A forced repaint gives a complete, unambiguous frame even when
        # normal output consists of sparse changed cells.
        if repaint:
            os.write(master, keys + b"\x0c")
        until = time.monotonic() + timeout
        final = f"\033[{self.h};1H".encode()
        data = bytearray()
        while time.monotonic() < until:
            ready = select.select([master], [], [], max(0, until - time.monotonic()))[0]
            if not ready:
                break
            data.extend(os.read(master, 65536))
            frame = data.split(b"\033[2J")[-1]
            if final in frame:
                text = frame.decode("utf-8", errors="ignore")
                rows = re.split(r"\x1b\[\d+;1H", text)[1:]
                if len(rows) >= self.h and len(rows[self.h - 1]) >= self.w:
                    self.frame_output = bytes(data)
                    return "\n".join(row[:self.w] for row in rows[:self.h])
        self.fail(f"missing repaint, tail {data[-160:]!r}")


def mouse_report(x, y, button=0, end="M"):
    return f"\033[<{button};{x};{y}{end}".encode()


def click(x, y, button=0):
    return mouse_report(x, y, button=button) + mouse_report(x, y, button=button, end="m")


class Interactive(Terminal, MockSSH):
    def locate(self, frame, text):
        for y, row in enumerate(frame.splitlines(), 1):
            if text in row:
                return row.index(text) + 1, y
        self.fail(f"missing {text!r} in frame\n{frame}")

    def test_compact_header_totals_and_details(self):
        with self.tty("--demo", "--ascii", w=80, h=24) as (m, _, _proc):
            grid = self.frame(m).splitlines()[0]
            self.assertIn("40 CPUs", grid)
            self.assertRegex(grid, r"\d+\.\d\s*/\s*144\.0 GiB")
            details = self.frame(m, b"3\r").splitlines()[0]
            self.assertIn("16 CPUs", details)
            self.assertRegex(details, r"\d+\.\d\s*/\s*64\.0 GiB")
            for label in ("DEMO", "[+]", "[-]"):
                self.assertIn(label, grid)
                self.assertEqual(grid.index(label), details.index(label))

    def test_mouse_select_and_open_details(self):
        with self.tty("--demo", "--ascii", w=80, h=24) as (m, _, _proc):
            grid = self.frame(m)
            birch = self.locate(grid, "birch-02")
            selected = self.frame(m, click(*birch))
            self.assertIn("+> 02 birch-02", selected)
            self.assertNotIn("PROCESSES", selected)

            delta = self.locate(selected, "delta-04")
            details = self.frame(m, click(*delta) * 2)
            self.assertIn("delta-04", details)
            self.assertNotIn("birch-02", details)
            self.assertIn("1-8 of 48", details)

            panel = self.locate(details, "PROCESSES")
            self.assertIn("9-16 of 48", self.frame(m, mouse_report(*panel, button=65)))
            self.assertIn("1-8 of 48", self.frame(m, mouse_report(*panel, button=64)))
            title = self.locate(details, "delta-04")
            grid = self.frame(m, click(*title) * 2)
            self.assertIn("+> 04 delta-04", grid)
            self.assertNotIn("PROCESSES", grid)

    def test_mouse_pages_and_hits_widened_tile_after_resize(self):
        with self.tty("--demo", "15", "--ascii") as (m, slave, _proc):
            self.resize(slave, 56, 15)
            self.assertIn("page 1/4", self.frame(m))
            wheel = mouse_report(20, 4, button=65)
            self.assertIn("page 2/4", self.frame(m, wheel))
            self.assertIn("page 4/4", self.frame(m, wheel * 2))
            self.assertIn("page 3/4", self.frame(m, mouse_report(20, 4, button=64)))
            last = self.frame(m, wheel)
            gx, gy = self.locate(last, "+ +")
            self.assertIn("page 4/4", self.frame(m, click(gx + 1, gy) * 2))

            _, ty = self.locate(last, "grove-15")
            details = self.frame(m, click(self.w - 2, ty + 1) * 2)
            self.assertIn("host 15/15", details)
            self.assertIn("grove-15", details)

    def test_mouse_refresh_buttons_and_interval_limits(self):
        with self.tty("--demo", "--ascii") as (m, _, _proc):
            frame = self.frame(m)
            for label, interval in (("[-]", 1), ("[+]", 2), ("[-]", 1)):
                with self.subTest(label=label, interval=interval):
                    x, y = self.locate(frame, label)
                    frame = self.frame(m, click(x + 1, y))
                    self.assertIn(f" {interval}s ", frame.splitlines()[0])
            frame = self.frame(m, b"+" * 59)
            x, y = self.locate(frame, "[+]")
            self.assertIn(" 60s ", self.frame(m, click(x + 1, y)).splitlines()[0])

    def test_mouse_wide_header_and_modal(self):
        with self.tty("--demo", "-i", "9", w=252, h=32) as (m, _, _proc):
            grid = self.frame(m)
            plus = self.locate(grid, "[+]")
            self.assertGreater(plus[0], 223)
            # A queued repaint must not discard the displayed click targets.
            grid = self.frame(m, b"\x0c" + click(*plus))
            self.assertIn(" 10s ", grid.splitlines()[0])
            self.assertEqual(self.locate(grid, "[+]"), plus)
            help_view = self.frame(m, click(*self.locate(grid, "? help")))
            blocked = self.frame(m, click(*plus) + click(210, 26) * 2)
            self.assertIn(" 10s ", blocked.splitlines()[0])
            self.assertIn("Close help", blocked)
            grid = self.frame(m, click(*self.locate(help_view, "[x]")))
            self.assertNotIn("PROCESSES", grid)
            frozen = self.frame(m, click(*self.locate(grid, "freeze")))
            self.assertIn("FROZEN", frozen)
            live = self.frame(m, click(*self.locate(frozen, "resume")))
            self.assertNotIn("FROZEN", live)

    def test_mouse_right_click_goes_back(self):
        with self.tty("--demo", "--ascii") as (m, _, _proc):
            help_view = self.frame(m, b"\x1b[C\r?")
            self.assertIn("Close help", help_view)
            right_click = click(*self.locate(help_view, "[+]"), button=2)

            details = self.frame(m, right_click)
            self.assertNotIn("Close help", details)
            self.assertIn("birch-02", details)
            self.assertIn("PROCESSES", details)
            self.assertIn(" 1s ", details.splitlines()[0])

            grid = self.frame(m, right_click)
            self.assertNotIn("PROCESSES", grid)
            self.assertIn("+> 02 birch-02", grid)
            self.assertIn(" 1s ", grid.splitlines()[0])

            grid = self.frame(m, click(*self.locate(grid, "atlas-01"), button=2))
            self.assertIn("+> 02 birch-02", grid)
            self.assertNotIn("PROCESSES", grid)

    def test_mouse_legacy_right_click_goes_back(self):
        with self.tty("--demo", "--ascii") as (m, _, _proc):
            self.assertIn("PROCESSES", self.frame(m, b"\r"))
            # Legacy X10 button bytes are 32 + 2 for right press and 32 + 3 for release.
            grid = self.frame(m, b"\x1b[M\x22&&\x1b[M\x23&&")
            self.assertNotIn("PROCESSES", grid)
            self.assertIn("+> 01 atlas-01", grid)

    def test_mouse_timing_and_legacy_coordinates(self):
        with self.tty("--demo", "--ascii", w=120, h=32) as (m, _, _proc):
            # A legacy X10 event with the character 'q' as its column byte.
            selected = self.frame(m, b"\x1b[M q&\x1b[M#q&")
            self.assertIn("+> 02 birch-02", selected)
            time.sleep(0.45)
            self.assertNotIn("PROCESSES", self.frame(m, click(81, 6)))
            self.assertNotIn("PROCESSES", self.frame(m, click(97, 8)))
            self.assertIn("PROCESSES", self.frame(m, click(97, 8)))

    def test_mouse_fragmented_and_ignored_reports(self):
        with self.tty("--demo", "--ascii") as (m, _, _proc):
            x, y = self.locate(self.frame(m), "birch-02")
            malformed = f"\033[<0;{x};{y};1M".encode()
            malformed += b"\033[<0;bad;43M\033[<0;0;1M\033[<0;999999999999999999999999999999999999999;1M"
            ignored = self.frame(m, mouse_report(x, y, button=1) + malformed)
            self.assertIn("+> 01 atlas-01", ignored)

            report = click(x, y)
            # Consume a repaint with part of the mouse report still pending.
            os.write(m, b"\x0c" + report[:5])
            self.assertIn("+> 01 atlas-01", self.frame(m, repaint=False))
            selected = self.frame(m, report[5:])
            self.assertIn("+> 02 birch-02", selected)
            footer = self.locate(selected, "Enter")
            details = self.frame(m, click(*footer))
            self.assertIn("birch-02", details)
            self.assertIn("PROCESSES", details)

    def test_mouse_modes_restore_on_quit(self):
        with self.tty("--demo"):
            started = re.findall(rb"\033\[\?\d+h", self.frame_output)
        for mode in (1000, 1006):
            with self.subTest(mode=mode):
                self.assertIn(f"\033[?{mode}h".encode(), started)
                self.assertIn(f"\033[?{mode}l".encode(), self.exit_output)

    def test_mouse_suspend_resume_and_click_quit(self):
        with self.tty("--demo") as (m, _, proc):
            proc.send_signal(signal.SIGTSTP)
            data = bytearray()
            deadline = time.monotonic() + 2
            try:
                while b"\033[?1049l" not in data:
                    self.assertLess(time.monotonic(), deadline)
                    if select.select([m], [], [], 0.1)[0]:
                        data.extend(os.read(m, 65536))
                self.assertIn(b"\033[?1000l", data)
                self.assertIn(b"\033[?1006l", data)
                # Wait until SIGSTOP actually takes effect before resuming.
                while os.waitpid(proc.pid, os.WUNTRACED | os.WNOHANG)[0] == 0:
                    self.assertLess(time.monotonic(), deadline)
                    time.sleep(0.01)
            finally:
                proc.send_signal(signal.SIGCONT)
            grid = self.frame(m, repaint=False)
            self.assertIn(b"\033[?1000h", self.frame_output)
            self.assertIn(b"\033[?1006h", self.frame_output)
            os.write(m, click(*self.locate(grid, "quit")))
            proc.wait(timeout=2)

    def test_change_refresh(self):
        with self.tty("--demo", "-i", "2") as (m, _, _proc):
            self.assertIn(" 3s ", self.frame(m, b"+").splitlines()[0])
            self.assertIn(" 1s ", self.frame(m, b"---").splitlines()[0])
            self.assertIn(" 60s ", self.frame(m, b"+" * 64).splitlines()[0])

    def test_recent_cpu_sort_and_demand(self):
        with self.tty("ranked", "-i", "20") as (m, _, _proc):
            path = self.directory / "requests"
            deadline = time.monotonic() + 4
            while not path.exists() or not path.stat().st_size:
                if time.monotonic() >= deadline:
                    self.fail(f"SSH fixture did not receive its first request\n{self.frame(m)}")
                time.sleep(0.02)
            self.assertEqual(path.read_text().split(), ["g"])
            self.assertIn("PROCESSES", self.frame(m, b"\r"))
            # The first snapshot has no CPU deltas and is still in PID order.
            # Wait for the second sample to reach the screen on busy hosts.
            deadline = time.monotonic() + 4
            zoom = self.frame(m)
            while "175.0%" not in zoom and time.monotonic() < deadline:
                time.sleep(0.05)
                zoom = self.frame(m)
            self.assertIn("175.0%", zoom)
            self.assertLess(zoom.index("hot-worker"), zoom.index("current"))
            self.assertLess(zoom.index("current"), zoom.index("ancient"))
            self.assertIn("5.0%", zoom)
            self.assertNotIn("300.0%", zoom)
            grid = self.frame(m, b"\r" + b"-" * 19)
            self.assertNotIn("PROCESSES", grid)
            before = path.read_text().count("p")
            time.sleep(1.3)
            self.assertEqual(path.read_text().count("p"), before)
            self.assertGreaterEqual(path.read_text().count("g"), 2)
            self.assertEqual((self.directory / "hosts").read_text().split(), ["ranked"])

    def test_fan_labels_preserve_channel_numbers(self):
        (self.directory / "ssh").write_text(r"""#!/bin/sh
n=0
while read -r op; do
    case "$op" in
      g) n=$((n+1)); echo "TT1 ${n}00 ${n}0 8192 4096 1 ${n}00 ${n}0" ;;
      p|d) fans='F,1300,Rear Chassis Fan0|F,1340,Rear Chassis Fan1|F,805,Front Chassis Fan0'
           fans="$fans|F,1200,Long radiator intake #12|F,0,CPU0 Fan|F,10000,GPU1.12 tgt"
           echo "TS1 $fans|F,1000,Intake 45 radiator port|F,1200,Intake ID 10345678 sensor"
           printf 'TP1 100 100 1024\nTPE\n' ;;
    esac
done
""")
        with self.tty("fan-host", w=154, h=36) as (master, slave, _proc):
            frame = self.frame(master, b"\r")
            until = time.monotonic() + 4
            while "FANS" not in frame and time.monotonic() < until:
                time.sleep(0.05)
                frame = self.frame(master)
            for label in ("Rear 0", "Rear 1", "Front 0", "CPU0 Fan", "1.12 tgt"):
                self.assertIn(label, frame)
            self.assertRegex(frame, r"Long.*….*#12\s+1200 RPM")
            self.assertIn("Intake 45", frame)
            self.assertIn("10345678", frame)
            self.resize(slave, 145, 36)
            wide = self.frame(master)
            self.assertIn("Rear Chassis Fan0", wide)
            self.assertIn("Rear Chassis Fan1", wide)
            self.assertIn("Front Chassis Fan0", wide)

    def test_fan_aliases_by_host_and_source(self):
        (self.directory / "ssh").write_text(r"""#!/bin/sh
n=0
while read -r op; do
    case "$op" in
      g) n=$((n+1)); echo "TT1 ${n}00 ${n}0 8192 4096 1 ${n}00 ${n}0" ;;
      p|d) printf 'TS1 F,0,GPU1.1 tgt|F,1600,nct6796 #2|F,1200,CPU0 Fan\nTP1 100 100 1024\nTPE\n' ;;
    esac
done
""")
        cfg = self.directory / "manytop" / "fans.conf"
        cfg.parent.mkdir()
        cfg.write_bytes(b"\xef\xbb\xbf# Channel labels\r\n[first]\r\nnct6796 #2 = Old\r\n"
                        b"nct6796 #2 = Intake 2\nIntake 2 = Wrong\nGPU1.1 tgt = Graphics card fan 9\n"
                        b"[second]\nCPU0 Fan = Cooler A\n")
        self.env.pop("MANYTOP_FAN_LABELS")
        self.env["XDG_CONFIG_HOME"] = str(self.directory)
        with self.tty("me@first", "second", w=154, h=36) as (master, _, _proc):
            def wait_for(needle):
                deadline = time.monotonic() + 5
                while time.monotonic() < deadline:
                    frame = self.frame(master)
                    if needle in frame:
                        return frame
                    time.sleep(0.05)
                self.fail(f"missing {needle!r} in {frame!r}")

            self.frame(master, b"\r")
            first = wait_for("Intake 2")
            self.assertRegex(first, r"Intake 2\s+1600 RPM")
            self.assertRegex(first, r"9 tgt\s+0 RPM")
            self.assertIn("CPU0 Fan", first)
            self.assertNotIn("Wrong", first)
            self.frame(master, b"\t")
            second = wait_for("Cooler A")
            self.assertIn("nct6796 #2", second)
            self.assertIn("GPU1.1 tgt", second)
            self.assertNotIn("Intake 2", second)

    def test_explicit_fan_label_file_in_demo(self):
        cfg = self.directory / "my fans.conf"
        cfg.write_text("[atlas-01]\nCPU = Radiator 3\n")
        self.env["MANYTOP_FAN_LABELS"] = str(cfg)
        with self.tty("--demo", "--ascii", w=144, h=36) as (master, _, _proc):
            self.assertIn("Radiator 3", self.frame(master, b"\r"))
            self.assertNotIn("Radiator 3", self.frame(master, b"\t"))

    def test_device_panel_in_details_only(self):
        for width, height in [(80, 24), (132, 30), (200, 46)]:
            with self.subTest(width=width), self.tty("--demo", w=width, h=height) as (m, _, _proc):
                grid = self.frame(m)
                self.assertNotIn("GPU 1", grid)
                self.assertNotIn("FANS", grid)
                detail = self.frame(m, b"3\r")
                for text in ("GPU 1", "Demo GPU", "BUSY", "VRAM", "/8192 MiB", "MEM BUSY",
                             "FANS", "RPM", "LOGICAL CPUs", "PROCESSES"):
                    self.assertIn(text, detail)
                grid = self.frame(m, b"\r")
                self.assertNotIn("GPU 1", grid)
                self.assertNotIn("FANS", grid)

    def test_details_page_and_reset(self):
        with self.tty("--demo", w=80, h=24) as (m, _, _proc):
            self.assertIn("1-8 of 48", self.frame(m, b"\r"))
            self.assertIn("9-16 of 48", self.frame(m, b"\x1b[6~"))
            switched = self.frame(m, b"\t")
            self.assertIn("birch-02", switched)
            self.assertIn("1-8 of 48", switched)
            self.assertNotIn("PROCESSES", self.frame(m, b"\r"))

    def test_malformed_processes_do_not_break_host_metrics(self):
        with self.tty("malformed") as (m, _, _proc):
            self.frame(m, b"\r")
            time.sleep(1.25)
            frame = self.frame(m)
            self.assertIn("Process counters unavailable", frame)
            self.assertIn("1/1 live", frame)
            self.assertNotIn("evil", frame)

    def test_interactive_controls_and_resize(self):
        with self.tty("--demo") as (master, slave, proc):
            self.assertIn("atlas-01", self.frame(master))
            zoom = self.frame(master, b"\x1b[C\r")
            self.assertIn("birch-02", zoom)
            self.assertNotIn("atlas-01", zoom)
            self.assertIn("LOGICAL CPUs", zoom)
            self.assertIn("FROZEN", self.frame(master, b" "))
            self.assertIn("Close help", self.frame(master, b"?"))
            self.assertIn("cinder-03", self.frame(master, b"? \r3"))
            self.resize(slave, 80, 24)
            small = self.frame(master)
            self.assertIn("MEM ", small)
            self.assertNotIn("FROZEN", small)
            self.resize(slave, 16, 5)
            self.assertIn("Resize", self.frame(master))
            self.resize(slave, 120, 32)
            self.assertIn("delta-04", self.frame(master))
            self.assertIsNone(proc.poll())

    def test_recovery_and_quit_with_stalled_collector(self):
        with self.tty("fast", "retry", "stuck", "denied") as (master, _, proc):
            self.frame(master)
            time.sleep(0.25)
            text = self.frame(master)
            self.assertIn("25.0%", text)
            self.assertIn("Permission denied", text)
            self.assertIn("SSH connection refused", text)
            self.assertIn("Connecting via SSH", text)
            self.assertEqual(text.split("\n", 1)[1].count("25.0%"), 1)
            time.sleep(2.2)
            self.assertEqual(self.frame(master).split("\n", 1)[1].count("25.0%"), 2)
            self.frame(master, b"1r")
            time.sleep(0.2)
            self.assertEqual(self.frame(master).split("\n", 1)[1].count("25.0%"), 2)
            hosts = (self.directory / "hosts").read_text().splitlines()
            self.assertEqual(hosts.count("fast"), 2)
            self.assertEqual(hosts.count("stuck"), 1)
            proc.send_signal(signal.SIGTERM)
            proc.wait(timeout=2)

    def test_freeze_holds_data_but_not_sampling(self):
        with self.tty("--demo", "-i", "1") as (master, _, _proc):
            frozen = self.frame(master, b" ")
            time.sleep(1.15)
            compare = self.frame(master)
            self.assertEqual(frozen.splitlines()[1:-1], compare.splitlines()[1:-1])
            live = self.frame(master, b" ")
            self.assertNotEqual(frozen.splitlines()[1:-1], live.splitlines()[1:-1])

    def test_page_and_number_navigation(self):
        with self.tty("--demo", "13", w=56, h=15) as (master, _, _proc):
            self.assertIn("page 1/4", self.frame(master))
            self.assertIn("page 2/4", self.frame(master, b"]"))
            self.assertIn("page 4/4", self.frame(master, b"\x1b[F"))
            self.assertIn("page 3/4", self.frame(master, b"\x1b[5~"))
            self.assertIn("host 3/13", self.frame(master, b"3\r"))
            self.assertIn("page 1/4", self.frame(master, b"\r"))


if __name__ == "__main__":
    unittest.main(verbosity=2)
