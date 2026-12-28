"""Run Rackfinch against disposable OpenSSH sessions on a local socket."""

import contextlib
from collections import defaultdict
import os
from pathlib import Path
import shutil
import signal
import socket
import subprocess
import sys
import tempfile


HOSTS = ("rf-one", "rf-two", "rf-three", "rf-four")


def configure(directory, port):
    ssh = shutil.which("ssh")
    sshd = shutil.which("sshd") or shutil.which("sshd", path="/usr/sbin:/usr/bin")
    keygen = shutil.which("ssh-keygen")
    if not all((ssh, sshd, keygen)):
        raise RuntimeError("install OpenSSH client and server to run this test")
    username = subprocess.check_output(["id", "-un"], text=True).strip()
    # Put this build in a private remote home, even when the user has
    # another version installed. The real sshd still runs the client's command.
    home = directory / "remote"
    binary = home / ".local/bin/rackfinch"
    binary.parent.mkdir(parents=True)
    binary.symlink_to(Path(__file__).resolve().parents[1] / "rackfinch")

    for key in ("host", "client"):
        subprocess.run(
            [keygen, "-q", "-t", "ed25519", "-N", "", "-f", directory / key],
            check=True,
        )
    (directory / "known_hosts").write_text(
        "rackfinch-loopback " + (directory / "host.pub").read_text()
    )
    server_config = directory / "sshd_config"
    # The private fixture directory contains the sole authorized key. It lives
    # under /tmp, whose permissions would fail sshd's ancestor check.
    server_config.write_text(f"""\
HostKey {directory}/host
AuthorizedKeysFile {directory}/client.pub
AllowUsers {username}
AuthenticationMethods publickey
UsePAM no
StrictModes no
PermitRootLogin no
PermitUserRC no
PermitTTY no
DisableForwarding yes
ForceCommand exec env HOME={home} PATH=/usr/bin:/bin /bin/sh -c "$SSH_ORIGINAL_COMMAND"
LoginGraceTime 10
LogLevel ERROR
""")
    subprocess.run([sshd, "-t", "-f", server_config], check=True)

    (directory / "ssh_config").write_text(f"""\
Host {' '.join(HOSTS)}
    HostName 127.0.0.1
    Port {port}
    User {username}
    HostKeyAlias rackfinch-loopback
Host * {' '.join('!' + host for host in HOSTS)}
    ProxyCommand false
Host *
    IdentityFile {directory}/client
    IdentityAgent none
    IdentitiesOnly yes
    UserKnownHostsFile {directory}/known_hosts
    GlobalKnownHostsFile none
    StrictHostKeyChecking yes
    BatchMode yes
    ConnectTimeout 3
""")

    wrapper = directory / "ssh"
    wrapper.write_text(
        '#!/bin/sh\nexec "$RACKFINCH_TEST_SSH_BIN" -F "$RACKFINCH_TEST_SSH_CONFIG" "$@"\n'
    )
    wrapper.chmod(0o700)
    env = os.environ.copy()
    env.pop("SSH_AUTH_SOCK", None)
    env.pop("SSH_AGENT_PID", None)
    env["PATH"] = str(directory) + os.pathsep + env.get("PATH", os.defpath)
    env["RACKFINCH_TEST_SSH_BIN"] = os.path.abspath(ssh)
    env["RACKFINCH_TEST_SSH_CONFIG"] = str(directory / "ssh_config")
    return [os.path.abspath(sshd), "-i", "-e", "-f", server_config], env


def end_process(process, group=False):
    if process.poll() is not None:
        return
    if group:
        with contextlib.suppress(ProcessLookupError):
            os.killpg(process.pid, signal.SIGTERM)
    else:
        process.terminate()
    try:
        process.wait(timeout=1)
    except subprocess.TimeoutExpired:
        if group:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(process.pid, signal.SIGKILL)
        else:
            process.kill()
        process.wait()


def end_remote_commands(sessions):
    roots = [session.pid for session in sessions if session.poll() is None]
    if not roots:
        return
    # sshd gives a command its own process group. Find those groups under the
    # fixture's sshd workers before disconnecting clients can orphan them.
    children = defaultdict(list)
    table = subprocess.check_output(["ps", "-A", "-o", "pid=,ppid=,pgid="], text=True)
    for row in table.splitlines():
        pid, parent, group = map(int, row.split())
        children[parent].append((pid, group))
    pending = roots.copy()
    while pending:
        parent = pending.pop()
        for pid, group in children[parent]:
            if pid == group:
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(group, signal.SIGTERM)
            pending.append(pid)


def run_test(listener, server, env, command, stdout):
    # Keep the socket bound for the full test. sshd's inetd mode serves each
    # accepted connection without a separate listener process or a port race.
    with subprocess.Popen(command, stdout=stdout, env=env) as test:
        sessions = []
        try:
            while test.poll() is None:
                sessions = [session for session in sessions if session.poll() is None]
                try:
                    connection, _ = listener.accept()
                except socket.timeout:
                    continue
                with connection:
                    sessions.append(subprocess.Popen(
                        server, stdin=connection, stdout=connection, start_new_session=True
                    ))
        finally:
            try:
                end_remote_commands(sessions)
            finally:
                end_process(test)
                for session in sessions:
                    end_process(session, group=True)
        return test.returncode if test.returncode >= 0 else 128 - test.returncode


def main(command):
    if os.getuid() == 0:
        raise RuntimeError("run this fixture as an unprivileged user")
    with tempfile.TemporaryDirectory(prefix="rackfinch-ssh-", dir="/tmp") as work:
        with socket.create_server(("127.0.0.1", 0)) as listener:
            listener.settimeout(0.1)
            server, env = configure(Path(work), listener.getsockname()[1])
            if command:
                return run_test(listener, server, env, command, None)
            with tempfile.TemporaryFile(mode="w+", dir=work) as output:
                status = run_test(listener, server, env, ["./rackfinch", "--once", *HOSTS], output)
                output.seek(0)
                text = output.read()
            print(text, end="")
            if status:
                return status
            words = text.split()
            missing = [host for host in HOSTS if host not in words]
            if missing:
                raise RuntimeError("missing hosts in Rackfinch output: " + ", ".join(missing))
            if text.count(", native)") != len(HOSTS):
                raise RuntimeError("the loopback hosts did not select the native collector")
            return 0


def interrupted(signum, _frame):
    raise SystemExit(128 + signum)


if __name__ == "__main__":
    for sig in (signal.SIGHUP, signal.SIGINT, signal.SIGTERM):
        signal.signal(sig, interrupted)
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f"ssh-loopback: {error}")
