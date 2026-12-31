"""Black-box coverage for the same binary as a console and as a sampler."""
import os
from pathlib import Path
import shutil
import subprocess
import time
import unittest

from test_manytop import APP, MockSSH, Terminal

# The fake ssh in MockSSH runs the exact embedded remote command for
# 'local-script'. Only this fake remote's home and PATH are used here.
class Collector(Terminal, MockSSH):
    def setUp(self):
        super().setUp()
        self.env.update(HOME=str(self.directory), PATH=f"{self.directory}:/usr/bin:/bin")
        self.installed = self.directory / ".local/bin/manytop"
        self.installed.parent.mkdir(parents=True)
        self.program = self.directory / "manytop"

    def run_app(self, *args, data=b"", status=0, **env):
        result = subprocess.run([APP, *args], input=data, capture_output=True,
                                env={**self.env, **env}, timeout=12)
        self.assertEqual(result.returncode, status, result.stderr[:300])
        self.assertNotIn(b"\x1b", result.stdout)
        return result.stdout

    def test_hardware_header_and_clock_refresh(self):
        self.program.write_text("""#!/bin/sh
[ "$2" = "--hardware" ] || exit 1
read -r request
echo 'TT1 100 50 8192 4096 1 100 50 CPU 0 Intel(R) Core(TM) i9-9980HK CPU @ 2.40GHz'
read -r request
echo 'TT1 200 60 8192 4096 1 200 60 CPU 3199 Intel(R) Core(TM) i9-9980HK CPU @ 2.40GHz'
read -r request
""")
        self.program.chmod(0o700)
        expected = b"Intel Core i9-9980HK  1 CPU  3.20 GHz"
        for flag in ("--once", "--snapshot"):
            result = self.run_app(flag, "local-script")
            self.assertIn(expected, result)
            self.assertNotIn(b"2.40", result)

    def test_legacy_direct_collector_retries_without_hardware(self):
        self.program.write_text("""#!/bin/sh
if [ "$2" = "--hardware" ]; then
    echo 'Usage: manytop --collector [--once | --protocol | --help]' >&2
    exit 2
fi
read -r request
echo 'TT1 100 50 8192 4096 1 100 50'
read -r request
echo 'TT1 200 60 8192 4096 1 200 60'
read -r request
""")
        self.program.chmod(0o700)
        report = self.run_app("--once", "--backend", "native", "local-script")
        self.assertIn(b"(1 CPU, native)", report)
        self.assertEqual((self.directory / "hosts").read_text().splitlines(), ["local-script"] * 2)

    def test_compact_hardware_and_expanded_title(self):
        with self.tty("--demo", "--ascii", w=80, h=24) as (master, _, _proc):
            grid = self.frame(master)
            self.assertRegex(grid, r"9700X  16 CPUs  \d\.\d\d GHz")
            self.assertEqual(grid.count(" GHz"), 4)
            detail = self.frame(master, b"3\r")
            self.assertRegex(detail, r"AMD Ryzen 7 9700X  16 CPUs  \d\.\d\d GHz")

    def test_collector_protocol_and_eof(self):
        self.assertEqual(self.run_app("--collector", "--protocol"), b"rackfinch/1\n")
        self.assertEqual(self.run_app("--collector"), b"")
        self.assertIn(b"stdin", self.run_app("--collector", "--help"))
        for flags in [("--once",), ()]:
            record = self.run_app("--collector", *flags, data=b"g", PATH="").splitlines()
            self.assertEqual(len(record), 1)
            fields = record[0].split()
            self.assertEqual(fields[0], b"TT1")
            total, idle, memory, available, count = map(int, fields[1:6])
            self.assertGreater(total, 0)
            self.assertLessEqual(idle, total)
            self.assertLessEqual(available, memory)
            self.assertEqual(len(fields), 6 + 2 * min(count, 128))
        replies = self.run_app("--collector", data=b"\ng\r\ng\nq\ng\n", PATH="")
        self.assertEqual(replies.count(b"TT1 "), 2)

    def test_device_records_only_for_hardware_details(self):
        ordinary = self.run_app("--collector", data=b"p\nd\nx\nq\n")
        self.assertNotIn(b"TS1 ", ordinary)
        grid = self.run_app("--collector", "--hardware", data=b"g\ng\nx\ng\nq\n")
        self.assertEqual([row[:3] for row in grid.splitlines()], [b"TT1"] * 3)
        detail = self.run_app("--collector", "--hardware", data=b"g\np\nd\nx\np\nq\n")
        records = [row for row in detail.splitlines() if not row.startswith((b"TPR ", b"TPK "))]
        self.assertEqual([row[:3] for row in records], [b"TT1"] + [b"TS1", b"TP1", b"TPE"] * 3)
        for row in records[1::3]:
            self.assertLessEqual(len(row), 2048)
            self.assertRegex(row, rb"^TS1 [ -~]+$")

    def test_sensors_are_scoped_to_the_current_process_batch(self):
        self.program.write_text(r"""#!/bin/sh
n=0
while read -r op; do
    case "$op" in
      g) n=$((n+1)); echo "TT1 ${n}00 ${n}0 8192 4096 1 ${n}00 ${n}0" ;;
      p|d)
        if [ -f "$HOME/bad" ]; then
          printf 'TS1 F,800,evil\033[2J\n'
        else
          printf 'TS1 G,37,8,1024,4096,0,V,Test GPU|F,1200,CPU|F,0,Case\r\n'
        fi
        printf 'TP1 100 100 1024\nTPR 2 3 4 5 1 A native-task\nTPE\n' ;;
      x) ;;
      *) exit 2 ;;
    esac
done
""")
        self.program.chmod(0o700)
        with self.tty("local-script", w=160, h=36) as (master, _, _proc):
            def wait_for(text):
                limit = time.monotonic() + 5
                while time.monotonic() < limit:
                    frame = self.frame(master)
                    if text in frame:
                        return frame
                    time.sleep(0.05)
                self.fail(f"missing {text!r} in {frame!r}")

            self.assertNotIn("Test GPU", self.frame(master))
            self.frame(master, b"\r")
            detail = wait_for("Test GPU")
            for value in ("37%", "VRAM 25%", "1024/4096 MiB", "MEM BUSY 8%", "FAN 0%",
                          "1200 RPM", " 0 RPM", "native-task"):
                self.assertIn(value, detail)
            (self.directory / "bad").touch()
            updated = wait_for("GPU / FANS   unavailable")
            self.assertNotIn("evil", updated)
            self.assertNotIn("Test GPU", updated)
            self.assertIn("native-task", updated)
            self.assertNotIn("GPU / FANS", self.frame(master, b"\r"))

    def test_bad_requests_and_mixed_modes(self):
        for bad in (b"oops\n", b"g g\n", b"p\0\n", b"\xff\n", b"g"*65536):
            self.assertEqual(self.run_app("--collector", data=bad, status=1), b"")
        for flags in [("--collector", "somehost"), ("--collector", "--console"),
                      ("--collector", "--once", "host"), ("--console", "--collector"),
                      ("--backend", "other"), ("--backend",)]:
            self.run_app(*flags, status=2)
        self.assertFalse((self.directory / "hosts").exists())

    def test_full_delta_and_reset(self):
        data = self.run_app("--collector", data=b"p\ng\nd\nd\nx\nd\np\nq\n", PATH="")
        previous, rows, deltas = [], [], []
        repeat = 0
        for line in data.splitlines():
            fields = line.split()
            if fields[0] == b"TP1":
                self.assertEqual(len(fields), 4)
                self.assertEqual(int(fields[2]), os.sysconf("SC_CLK_TCK"))
                self.assertEqual(int(fields[3]), os.sysconf("SC_PAGESIZE"))
            elif fields[0] == b"TPR":
                self.assertEqual(len(fields), 8)
                rows.append(line)
            elif fields[0] == b"TPK":
                first, size = map(int, fields[1:])
                self.assertGreater(size, 0)
                self.assertLessEqual(first + size, len(previous))
                rows.extend(previous[first:first+size])
                repeat += size
            elif fields[0] == b"TPE":
                pids = [int(row.split()[1]) for row in rows]
                self.assertEqual(len(set(pids)), len(pids))
                self.assertTrue(pids)
                if line == b"TPE":
                    self.assertIn(os.getpid(), pids)
                deltas.append(repeat)
                previous, rows, repeat = rows, [], 0
            else:
                self.assertEqual(fields[0], b"TT1")
        self.assertEqual(len(deltas), 5)
        self.assertEqual([deltas[0], *deltas[3:]], [0, 0, 0])
        self.assertGreater(deltas[1]+deltas[2], 0)

    def test_local_reexec_works_without_shell_or_original_name(self):
        renamed = self.directory / "another name"
        shutil.copy2(APP, renamed)
        result = subprocess.run([renamed, "--console", "--once", "--local"],
                                capture_output=True, timeout=6, env={**self.env, "PATH": ""})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(b", native)", result.stdout)
        self.assertFalse((self.directory / "hosts").exists())

    def test_discovery_home_path_and_explicit_modes(self):
        self.installed.symlink_to(APP)
        got = self.run_app("--console", "--once", "local-script")
        self.assertIn(b", native)", got)
        self.assertIn(b", shell)", self.run_app("--backend", "shell", "--once", "local-script"))
        self.installed.unlink()
        self.program.symlink_to(APP)
        self.assertIn(b", native)", self.run_app("--backend", "native", "--once", "local-script"))

    def test_discovery_can_use_legacy_collector_during_upgrade(self):
        old = self.installed.with_name("rackfinch")
        old.symlink_to(APP)
        self.assertIn(b", native)", self.run_app("--backend", "native", "--once", "local-script"))

    def test_native_first_command_needs_no_posix_shell(self):
        # A Windows OpenSSH server can execute this command from cmd.exe or
        # PowerShell. No POSIX script or shell metacharacter reaches it.
        self.program.symlink_to(APP)
        self.assertIn(b", native)", self.run_app("--once", "local-script"))
        args = (self.directory / "args").read_text().splitlines()
        self.assertEqual(args[args.index("--") + 1:], ["local-script", "manytop --collector --hardware"])

    def test_windows_missing_collector_has_an_actionable_message(self):
        output = self.run_app("--once", "win-missing", status=1)
        self.assertIn(b"manytop.exe", output)
        self.assertEqual((self.directory / "hosts").read_text().splitlines(), ["win-missing"])

    def test_crlf_host_and_process_responses(self):
        self.program.write_text(r"""#!/bin/sh
while read -r op; do
    case "$op" in
      g) printf 'TT1 200 30 8192 4096 1 200 30\r\n' ;;
      p|d) printf 'TP1 100 100 1024\r\nTPR 2 3 4 5 1 A native-task\r\nTPE\r\n' ;;
    esac
done
""")
        self.program.chmod(0o700)
        with self.tty("local-script") as (master, _, _proc):
            self.frame(master, b"\r")
            time.sleep(0.35)
            self.assertIn("native-task", self.frame(master))

    def test_wrong_version_falls_back_without_consuming_first_poll(self):
        self.program.write_text("#!/bin/sh\nread -r ignored\necho 'manytop/999'\n")
        self.program.chmod(0o700)
        self.assertIn(b", shell)", self.run_app("--once", "local-script"))
        text = self.run_app("--once", "--backend", "native", "local-script", status=1)
        self.assertIn(b"native ManyTop collector unavailable", text)

    def test_failed_compatibility_probe_falls_back(self):
        self.program.write_text("#!/bin/sh\necho rackfinch/1\nexit 1\n")
        self.program.chmod(0o700)
        self.assertIn(b", shell)", self.run_app("--once", "local-script"))

    def select_with_flags(self, features):
        flags = self.directory / "cpuinfo"
        flags.write_text(f"flags\t: {features}\n")
        selector = (APP.parent / "src/platform.sh").read_text().replace("/proc/cpuinfo", str(flags))
        selector += (APP.parent / "src/select.sh").read_text()
        return subprocess.check_output(["sh", "-c", selector, "test", "auto"],
                                       env=self.env, input=b"g\n", timeout=3)

    def test_pre_avx_host_selects_portable_native_collector(self):
        self.installed.symlink_to(APP)
        result = self.select_with_flags("lm sse2 sse4_1 sse4_2 cx16 pni ssse3 popcnt")
        self.assertTrue(result.startswith(b"RF1 native\nTT1 "))

    def test_unsupported_cpu_skips_binary(self):
        self.program.write_text('#!/bin/sh\ntouch "$HOME/attempted"\necho rackfinch/1\n')
        self.program.chmod(0o700)
        self.assertEqual(self.select_with_flags("sse2 sse4_1"), b"RF1 shell\n")
        self.assertFalse((self.directory / "attempted").exists())

    def test_portable_collector_discovery_on_other_unix_targets(self):
        self.installed.symlink_to(APP)
        uname = self.directory / "uname"
        for system in ("Linux aarch64", "Linux armv7l", "Linux i686", "Darwin arm64", "Darwin x86_64"):
            with self.subTest(system=system):
                uname.write_text(f"#!/bin/sh\necho '{system}'\n")
                uname.chmod(0o700)
                self.assertTrue(self.select_with_flags("sse2").startswith(b"RF1 native\nTT1 "))

    def test_native_delta_reader_handles_churn_and_invalid_references(self):
        self.program.write_text(r"""#!/bin/sh
if [ "$2" = --protocol ]; then echo rackfinch/1; exit; fi
n=0
while read -r op; do
    echo "$op" >> "$HOME/commands"
    case "$op" in
      g) n=$((n+1)); echo "TT1 ${n}00 ${n}0 8192 4096 1 ${n}00 ${n}0" ;;
      p) echo 'TP1 1000 100 4096
TPR 11 1 50 2 1 S removed
TPR 12 1 40 2 1 S sleeping
TPR 13 1 20 2 2 R busy
TPE' ;;
      d) echo 'TP1 1100 100 4096'
         if [ -f "$HOME/bad" ]; then echo 'TPK 1 9007199254740991'
         else echo 'TPK 1 1
TPR 13 1 170 2 2 R busy
TPR 11 75 250 2 1 S recycled'; fi
         echo TPE ;;
      x) ;;
      *) exit 2 ;;
    esac
done
""")
        self.program.chmod(0o700)
        with self.tty("local-script", w=120, h=32) as (master, _, _proc):
            self.frame(master, b"\r")
            time.sleep(1.35)
            frame = self.frame(master)
            self.assertIn("150.0%", frame)
            self.assertIn("sleeping", frame)
            self.assertIn("recycled", frame)
            self.assertNotIn("removed", frame)
            self.assertNotIn("200.0%", frame)
            (self.directory / "bad").touch()
            time.sleep(1.0)
            self.assertIn("Process counters unavailable", self.frame(master))
            self.frame(master, b"\r")
            time.sleep(0.1)
            self.assertIn("x", (self.directory / "commands").read_text().split())


if __name__ == "__main__":
    unittest.main(verbosity=2)
