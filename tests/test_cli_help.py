"""CLI help and the data exchanged with shell adapters."""
import os
import subprocess

from test_manytop import APP, MockSSH


SCRIPTS = {
    "bash": "manytop.bash", "zsh": "_manytop", "fish": "manytop.fish",
    "powershell": "manytop.ps1", "nushell": "manytop.nu", "elvish": "manytop.elv",
}


class HelpAndCompletion(MockSSH):
    def setUp(self):
        super().setUp()
        self.env.update(HOME=str(self.directory), USERPROFILE=str(self.directory))

    def invoke(self, *args, status=0):
        proc = subprocess.run([APP, *args], env=self.env, input=b"", capture_output=True, timeout=5)
        self.assertEqual(proc.returncode, status, proc.stderr[:250])
        self.assertFalse((self.directory / "hosts").exists())
        if status:
            self.assertFalse(proc.stdout)
            self.assertNotIn(b"\x1b", proc.stderr)
            return proc.stderr.decode()
        self.assertFalse(proc.stderr)
        return proc.stdout.decode()

    def candidates(self, *args, current=""):
        rows = self.invoke("--complete", *args, "--current=" + current).splitlines()
        values = [row.split("\t")[0] for row in rows]
        self.assertEqual(len(values), len(set(values)))
        return values

    def test_help(self):
        help_text = self.invoke("-h")
        self.assertEqual(self.invoke("--help"), help_text)
        self.assertEqual(self.invoke("--console", "--help"), help_text)
        for word in self.candidates(current="-"):
            self.assertIn(word, help_text)
        for title in ("Usage:", "Examples:", "--completions", "Exit status:", "--backend", "1", "60"):
            self.assertIn(title, help_text)
        self.assertLessEqual(max(map(len, help_text.splitlines())), 80)
        collector = self.invoke("--collector", "--help")
        self.assertEqual(self.invoke("--collector", "-h"), collector)
        for name in ("--protocol", "--once", "stdin", "stdout", "TPK"):
            self.assertIn(name, collector)

    def test_closed_output_pipe(self):
        for args in [("--help",), ("--collector", "--help"), ("--completions", "bash"),
                     ("--complete", "--current=--co")]:
            with self.subTest(args=args):
                read_fd, write_fd = os.pipe()
                os.close(read_fd)
                with os.fdopen(write_fd, "wb") as output:
                    proc = subprocess.run([APP, *args], env=self.env, stdout=output,
                                          stderr=subprocess.PIPE, timeout=5)
                self.assertEqual(proc.returncode, 1)
                self.assertNotIn(b"panic", proc.stderr)

    def test_scripts_are_embedded_and_current(self):
        for name, file in SCRIPTS.items():
            output = self.invoke("--completions", name)
            self.assertEqual(output, (APP.parent / "completions" / file).read_text())
            self.assertEqual(output, self.invoke("--completions=" + name))
            self.assertIn(name, self.invoke("--completions", "--help"))
        for args in [("--completions",), ("--completions", "other"),
                     ("--completions", "fish", "host"), ("--completions=",)]:
            self.assertIn("--completions", self.invoke(*args, status=2))
        self.assertIn("--bogus", self.invoke("--bogus\x1b[2J", status=2))

    def test_modes_and_values(self):
        self.assertEqual(set(self.candidates("--backend")), {"auto", "native", "shell"})
        self.assertEqual(self.candidates(current="--backend=n"), ["--backend=native"])
        self.assertIn("--collector", self.candidates(current="--co"))
        self.assertNotIn("--collector", self.candidates("--console"))
        self.assertNotIn("--snapshot", self.candidates("--once"))
        self.assertNotIn("--once", self.candidates("--snapshot"))
        self.assertNotIn("--demo", self.candidates("web"))
        self.assertNotIn("--local", self.candidates("--demo", "4"))
        self.assertNotIn("--backend", self.candidates("--demo", current="--"))
        self.assertIn("--protocol", self.candidates("--collector"))
        self.assertIn("--hardware", self.candidates("--collector"))
        self.assertNotIn("--local", self.candidates("--collector"))
        self.assertEqual(self.candidates("--collector", "--once"), [])
        self.assertEqual(self.candidates("-f"), ["@files"])
        self.assertEqual(self.invoke("--complete", "--current=--file=a"), "@files\t--file=\n")
        self.assertIn("60", self.candidates("-i", current="6"))
        self.assertNotIn("61", self.candidates("-i", current="6"))
        self.assertIn("64", self.candidates("--demo", current="6"))
        self.assertIn("--snapshot", self.candidates("--demo", current="--s"))
        self.assertTrue(set(SCRIPTS) <= set(self.candidates("--completions")))
        self.assertEqual(self.candidates("--completions", current="p"), ["powershell"])
        self.assertEqual(self.candidates("--", current="--"), [])

    def test_local_aliases_and_safe_filtering(self):
        ssh = self.directory / ".ssh"
        ssh.mkdir()
        (ssh / "config").write_text(
            "Host web db !skip *.corp  # skipme\n  HostName private.example\n"
            "hOsT=web \"build\" api-01\nMatch exec \"touch unexpected\"\n"
            "Host foo;bad --local $(evil) win? user@x\n")
        (ssh / "known_hosts").write_text(
            "db,public.example ssh-ed25519 key\n|1|hash|secret ssh-rsa key\n"
            "[custom]:2222 ssh-ed25519 key\n")
        self.assertEqual(self.candidates(current="ops@w"), ["ops@web"])
        self.assertIn("build", self.candidates("--", current="b"))
        self.assertIn("public.example", self.candidates(current="pub"))
        self.assertEqual(self.candidates("--file", "missing", current="api"), ["api-01"])
        results = self.candidates()
        for value in ("web", "db", "localhost"):
            self.assertIn(value, results)
        for value in ("private.example", "*.corp", "skipme", "foo;bad", "$(evil)", "custom", "user@x"):
            self.assertNotIn(value, results)
        self.assertFalse(self.candidates(current="$(touch bad)@"))
        self.assertFalse(self.candidates("--demo", "4", current="web"))

    def test_equal_sign_options_are_parsed(self):
        report = self.invoke("--demo=3", "--interval=2", "--backend=native", "--once")
        self.assertEqual(report.count("CPU "), 3)
        hosts = self.directory / "one = two"
        hosts.write_text("localhost\n")
        self.assertIn("native)", self.invoke("--file=" + str(hosts), "--once"))
        for arg in ("--interval=", "--demo=65", "--backend=invalid", "--file=", "--once=yes"):
            self.invoke(arg, status=2)
