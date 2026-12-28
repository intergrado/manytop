"""Exercise the shell scripts emitted by ManyTop in private, real shell sessions."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


POWERSHELL = r"""
$ErrorActionPreference = 'Stop'
. ./manytop.ps1
function Test-Completion([string]$line, [string]$expected, $cursor = $line.Length) {
    $result = [System.Management.Automation.CommandCompletion]::CompleteInput($line, $cursor, $null)
    $values = @($result.CompletionMatches | ForEach-Object { $_.CompletionText })
    if ($values.Count -ne 1 -or !$values[0].Contains($expected)) {
        throw "$line expected $expected and got $values"
    }
}
Test-Completion 'manytop --backend sh' 'shell'
Test-Completion 'manytop --backend=sOther --file hosts' '--backend=shell' 19
Test-Completion 'manytop -i 54' '54'
Test-Completion 'manytop --collector --p' '--protocol'
Test-Completion 'manytop --completions nu' 'nushell'
Test-Completion 'manytop.exe ops@at' 'ops@atlas'
Test-Completion "manytop --file 'My F" 'My File.txt'
Test-Completion 'manytop --file="My F' 'My File.txt'
Test-Completion 'manytop --file "My File.txt" --int' '--interval'
Test-Completion 'manytop My' 'My'
Test-Completion 'manytop -f $(New-Item forbidden) --int' '--interval'
"""

NUSHELL = r"""
source manytop.nu
def check [line, expected] {
    let values = ($line | commandline complete)
    if $values != $expected { error make {msg: $"($line) got ($values | to nuon)"} }
}
check 'manytop --backend sh' [shell]
check 'manytop --backend=n' ['--backend=native']
check 'manytop --collector --p' ['--protocol']
check 'manytop --completions nu' [nushell]
check 'manytop --interval 54' ['54']
check 'manytop.exe ops@at' ['ops@atlas']
check 'manytop --file "My F' ['`My File.txt`']
check 'manytop --file="My F' ['--file=`My File.txt`']
check 'manytop --file "My File.txt" --int' ['--interval']
check 'manytop My' []
check 'manytop -- --d' []
check 'manytop -f (touch forbidden) --int' ['--interval']
"""

ELVISH = r"""
use ./manytop
fn check {|expected cmd @args|
    var values = [($edit:completion:arg-completer[$cmd] $cmd $@args | each {|item| put $item[stem] })]
    if (not (has-value $values $expected)) { fail $expected }
}
check shell manytop --backend sh
check '--backend=native' manytop '--backend=n'
check --protocol manytop --collector --p
check nushell manytop --completions nu
check 54 manytop -i 54
check ops@atlas manytop.exe ops@at
check 'My File.txt' manytop -f My
check '--file=My File.txt' manytop '--file=My'
check --interval manytop -f 'My File.txt' --int
echo passed > checked
exit
"""


def check_elvish(root, env):
    # The edit namespace is available only in the interactive editor.
    import pty
    master, slave = pty.openpty()
    try:
        with subprocess.Popen(["elvish", "-rc", "check.elv"], cwd=root, env=env,
                              stdin=slave, stdout=slave, stderr=slave) as child:
            # Leave the interactive prompt if the rc file fails an assertion.
            os.write(master, b"exit\n")
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()
                raise
            if not (root / "checked").exists():
                os.set_blocking(master, False)
                raise AssertionError(os.read(master, 8192).decode(errors="replace"))
    finally:
        os.close(slave)
        os.close(master)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--shell", action="append", choices=["powershell", "nushell", "elvish"])
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="manytop-shells-") as directory:
        root = Path(directory)
        binary = root / ("manytop.exe" if os.name == "nt" else "manytop")
        shutil.copy2(args.binary, binary)
        (root / ".ssh").mkdir()
        (root / ".ssh/config").write_text("Host atlas\n")
        (root / "My File.txt").touch()
        env = dict(os.environ, HOME=directory, USERPROFILE=directory,
                   PATH=directory + os.pathsep + os.environ["PATH"], TERM="xterm-256color")
        cases = {"powershell": ("ps1", POWERSHELL, ["pwsh", "-NoProfile", "-NonInteractive", "-File"]),
                 "nushell": ("nu", NUSHELL, ["nu", "-n"]), "elvish": ("elv", ELVISH, None)}
        for shell in args.shell or cases:
            ext, test, command = cases[shell]
            script = subprocess.check_output([binary, "--completions", shell], env=env, timeout=5)
            (root / f"manytop.{ext}").write_bytes(script)
            harness = root / f"check.{ext}"
            harness.write_text(test, encoding="utf-8")
            if shell == "elvish":
                check_elvish(root, env)
            else:
                subprocess.run([*command, harness], check=True, env=env, cwd=root, timeout=30)
            if (root / "forbidden").exists():
                raise AssertionError(f"{shell} evaluated shell input")
            print(f"{shell} completion checks passed", flush=True)


if __name__ == "__main__":
    main()
