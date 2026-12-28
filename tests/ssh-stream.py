"""Verify independent SSH sessions. Run only under ssh-loopback.sh."""
import os
import re
from pathlib import Path
import signal
import time
import unittest

from test_rackfinch import Terminal


class Stream(Terminal, unittest.TestCase):
    def wait_for(self, master, needle, timeout):
        until = time.monotonic() + timeout
        while True:
            frame = self.frame(master)
            if needle in frame:
                return frame
            if time.monotonic() >= until:
                self.fail(f"waiting for {needle!r}\n{frame}")
            time.sleep(0.15)

    def test_stream_and_reconnect(self):
        self.env = os.environ.copy()
        hosts = ["rf-one", "rf-two", "rf-three", "rf-four"]
        with self.tty(*hosts, w=120, h=36) as (master, _, child):
            table = Path(f"/proc/{child.pid}/task/{child.pid}/children")
            frame = self.wait_for(master, "4/4 live", 8)
            self.assertEqual(frame.count(" native "), 4)
            for host in hosts:
                self.assertIn(host, frame)
            original = set(table.read_text().split())
            self.assertEqual(len(original), 4)
            self.wait_for(master, "peak ", 4)
            self.assertEqual(set(table.read_text().split()), original)
            self.frame(master, b"\r+")
            zoom = self.wait_for(master, " of ", 5)
            until = time.monotonic() + 6
            while True:
                body = zoom.partition("PROCESSES")[2]
                rates = [float(v) for v in re.findall(r"(\d+\.\d+)%", body)]
                if rates or time.monotonic() >= until:
                    break
                time.sleep(0.1)
                zoom = self.frame(master)
            self.assertTrue(rates, "missing measured CPU percentages over SSH")
            self.assertEqual(rates, sorted(rates, reverse=True))
            self.assertIn(" 2s ", zoom.splitlines()[0])
            self.assertNotIn("PROCESSES", self.frame(master, b"\r-"))
            self.assertEqual(set(table.read_text().split()), original)

            # Interrupt only one of our direct children. The other three
            # connections should survive its backoff and new handshake.
            os.kill(int(next(iter(original))), signal.SIGTERM)
            down = self.wait_for(master, "3/4 live", 2)
            self.assertIn("down", down)
            self.wait_for(master, "4/4 live", 9)
            final = set(table.read_text().split())
            self.assertEqual(len(final), 4)
            self.assertEqual(len(original & final), 3)


if __name__ == "__main__":
    if not os.getenv("RACKFINCH_TEST_SSH_CONFIG"):
        raise SystemExit("use tests/ssh-loopback.sh python3 tests/ssh-stream.py")
    unittest.main(verbosity=2)
