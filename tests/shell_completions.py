"""Exercise the installed adapters using real Bash, Zsh and fish line editors."""
import argparse
import os
from pathlib import Path
import pty
import select
import shlex
import shutil
import signal
import subprocess
import tempfile
import time


# Each entry has one possible match, so a single Tab should insert it.
CASES = (
    ("--bac", "--backend"),
    ("--backend n", "--backend native"),
    ("--backend=sh", "--backend=shell"),
    ("--backend=native --asc", "--backend=native --ascii"),
    ("--collector --pro", "--collector --protocol"),
    ("--completions z", "--completions zsh"),
    ("--completions=fi", "--completions=fish"),
    ("--dem", "--demo"),
    ("-- lab-no", "-- lab-node"),
    ("ops@lab-no", "ops@lab-node"),
    ("-f lab\\ n", '-f "lab nodes.txt"'),
    ('--file "lab n', '--file "lab nodes.txt"'),
    ("--file=lab\\ n", '--file="lab nodes.txt"'),
    ("--file=role=bu", "--file=role=build"),
    ('-f "lab nodes.txt" --backend a', '-f "lab nodes.txt" --backend auto'),
)


def read_until(fd, marker):
    result = bytearray()
    deadline = time.monotonic() + 6
    while marker not in result:
        if not select.select([fd], [], [], max(0, deadline - time.monotonic()))[0]:
            raise AssertionError(f"Shell timed out waiting for {marker!r}: {result[-300:]!r}")
        result += os.read(fd, 65536)
    return bytes(result)


def interactive(shell, root, env, autoload=False):
    # Ctrl-G reports the line and clears it. We never execute the line under test.
    if shell == "bash":
        flags = ["--noprofile", "--norc", "-i"]
        setup = r"""source <(manytop --completions bash)
_report() { printf 'LINE<%s>END\n' "$READLINE_LINE"; READLINE_LINE=; READLINE_POINT=0; }
bind -x '"\C-g":_report'"""
    else:
        flags = ["-f", "-i"]
        setup = r"""autoload -Uz compinit
compinit -D -i
_report() { printf 'LINE<%s>END\n' "$BUFFER"; BUFFER=; CURSOR=0; zle reset-prompt; }
zle -N _report
bindkey '^G' _report
bindkey '^I' complete-word"""
        if autoload:
            setup = 'fpath=("$HOME/functions" $fpath)\n' + setup
        else:
            setup += "\nsource <(manytop --completions zsh)"

    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(root)
        os.execvpe(shell, [shell, *flags], env)
    try:
        os.write(fd, (setup + '\necho READY$$\n').encode())
        read_until(fd, f"READY{pid}".encode())
        for part, expected in (*CASES, ("--collector --int", "--collector --int"),
                               ("--backend n --once" + "\x02"*7, "--backend native --once"),
                               ("--file $(touch unexpected)/", "--file $(touch unexpected)/")):
            os.write(fd, b"manytop " + part.encode() + b"\t\x07")
            result = read_until(fd, b">END\r\n")
            line = result.split(b"LINE<")[-1].split(b">END")[0].decode()
            if shlex.split(line) != ["manytop", *shlex.split(expected)]:
                raise AssertionError(f"{shell} Tab after {part!r} produced {line!r}")
            if (root / "unexpected").exists():
                raise AssertionError(f"{shell} executed input while completing {part!r}")
    finally:
        os.kill(pid, signal.SIGHUP)
        os.close(fd)
        os.waitpid(pid, 0)
    print(f"{shell} {'autoload' if autoload else 'source'} passed")


def fish(root, env):
    for part, expected in CASES:
        command = 'manytop --completions fish | source; complete -C "$argv[1]"'
        rows = subprocess.check_output(["fish", "--no-config", "-c", command, "manytop " + part],
                                       cwd=root, env=env, text=True, timeout=6)
        values = [row.split("\t")[0] for row in rows.splitlines()]
        if shlex.split(expected)[-1] not in values:
            raise AssertionError(f"fish Tab after {part!r} produced {values!r}")
    print("fish source passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        (root / "manytop").symlink_to(args.binary.resolve(strict=True))
        (root / "lab nodes.txt").write_text("localhost\n")
        (root / "role=build").write_text("localhost\n")
        (root / ".ssh").mkdir()
        (root / ".ssh/config").write_text("Host lab-node\nMatch exec \"touch unexpected\"\n")
        env = dict(HOME=work, PATH=work+os.pathsep+os.environ["PATH"], TERM="dumb",
                   INPUTRC=os.devnull, HISTFILE=os.devnull, LC_ALL="C")
        for shell in ("bash", "zsh", "fish"):
            if not shutil.which(shell):
                print(f"{shell} unavailable, skipped")
            elif shell == "fish":
                fish(root, env)
            else:
                interactive(shell, root, env)
                if shell == "zsh":
                    (root / "functions").mkdir()
                    script = subprocess.check_output([root / "manytop", "--completions", "zsh"], env=env)
                    (root / "functions/_manytop").write_bytes(script)
                    interactive(shell, root, env, autoload=True)
        if (root / "unexpected").exists():
            raise AssertionError("A completion ran a shell command")


if __name__ == "__main__":
    main()
