# Rackfinch

Watch CPU and memory use across Linux machines in one terminal. Four hosts get a 2×2 grid. Double-click a machine or press **Enter** to see individual CPUs and processes ranked by their **current** CPU usage.

![Rackfinch dashboard with CPU and memory history for four simulated machines](docs/preview.png)

**One executable runs both the dashboard and the collector.** It reads local counters directly and uses one persistent SSH connection per remote host. You can start with ordinary SSH access and install the same executable on remote hosts later for more efficient sampling. There is no daemon to configure or extra port to open.

## Install on Linux

[**Download Rackfinch 0.5.0**](https://github.com/intergrado/rackfinch/releases/tag/v0.5.0) for **x86-64** (also called **amd64**). All four downloads contain the same statically linked executable. Both modes run on older CPUs without AVX or AVX2. Neither a system glibc nor a Rattle installation is required. Other architectures, including ARM, can be monitored remotely with the shell collector.

Choose one download below. Run the corresponding command in the directory where you saved it.

| Distribution | Download | Install |
| --- | --- | --- |
| Fedora and RPM-based systems with DNF | [RPM](https://github.com/intergrado/rackfinch/releases/download/v0.5.0/rackfinch-0.5.0-1.x86_64.rpm) | `sudo dnf install ./rackfinch-0.5.0-1.x86_64.rpm` |
| Debian, Ubuntu and derivatives | [DEB](https://github.com/intergrado/rackfinch/releases/download/v0.5.0/rackfinch_0.5.0-1_amd64.deb) | `sudo apt install ./rackfinch_0.5.0-1_amd64.deb` |
| Arch Linux and derivatives | [Arch package](https://github.com/intergrado/rackfinch/releases/download/v0.5.0/rackfinch-0.5.0-1-x86_64.pkg.tar.zst) | `sudo pacman -U ./rackfinch-0.5.0-1-x86_64.pkg.tar.zst` |
| Any x86-64 Linux, without root | [Portable archive](https://github.com/intergrado/rackfinch/releases/download/v0.5.0/rackfinch-0.5.0-linux-x86_64.tar.gz) | Follow the two commands below. |

To check a download before installing, save [SHA256SUMS](https://github.com/intergrado/rackfinch/releases/download/v0.5.0/SHA256SUMS) beside it and run `sha256sum --check --ignore-missing SHA256SUMS`. Look for `OK` next to the file you chose. The packages are unsigned.

For the portable archive, extract it and copy the executable to a directory on your `PATH`.

```sh
tar -xzf rackfinch-0.5.0-linux-x86_64.tar.gz
install -Dm755 rackfinch-0.5.0-linux-x86_64/rackfinch "$HOME/.local/bin/rackfinch"
```

If `~/.local/bin` is outside your `PATH`, run `~/.local/bin/rackfinch` directly. The archive also includes the source, license and third-party notices.

## First run

```sh
rackfinch --demo             # Try the controls with four simulated hosts
rackfinch                    # Watch this machine
rackfinch atlas birch cinder delta
rackfinch --local -i 3 ops@buildbox
```

Replace the example names with your own hostnames or SSH aliases. Use a UTF-8 terminal with at least 80 columns and 24 lines. Try `--ascii` for fonts without Braille characters, `--no-color` to turn off color, or `--color` to override `NO_COLOR`.

### Connect to remote machines

1. Install the OpenSSH client on the dashboard machine if needed. The package is `openssh-clients` on Fedora, `openssh-client` on Debian and Ubuntu, or `openssh` on Arch.
2. Connect once with `ssh atlas` and verify the host key. Set up a key or SSH agent so `ssh -o BatchMode=yes atlas true` works without prompting. Use `~/.ssh/config` for usernames, ports, identity files and jump hosts.
3. Run `rackfinch --once atlas`. The line ends with `native` or `shell` to show which collector answered. Run `rackfinch atlas` for the live dashboard.

**Local names skip SSH.** Rackfinch matches the kernel hostname, its short form and loopback names (`localhost`, `127.0.0.1`, `::1` and `[::1]`), ignoring case and a trailing dot. A matching `user@host` keeps its label and samples as the current local user. Other aliases go through SSH. No DNS lookup is used to decide.

### Enable native collection on a remote machine

Install the same package there, or copy your local executable to a remote x86-64 Linux account. These commands assume `rackfinch` is on your local `PATH`.

```sh
ssh atlas 'mkdir -p "$HOME/.local/bin"'
scp "$(command -v rackfinch)" atlas:.local/bin/rackfinch
ssh atlas 'chmod 755 "$HOME/.local/bin/rackfinch"'
rackfinch --backend native --once atlas
```

The dashboard starts the collector over SSH and closes it when the session ends. It never installs files remotely. Press **r** to reconnect after installing or upgrading a collector.

| Option | How collection works |
| --- | --- |
| `--backend auto` (default) | Sample locally with the running executable. On remote x86-64 hosts, check `rackfinch` on `PATH` and then `~/.local/bin/rackfinch`. Fall back to the embedded shell probe if neither answers the protocol check. |
| `--backend native` | Require the compiled collector. An unavailable collector shows an error on that machine's tile. |
| `--backend shell` | Use the embedded probe. It needs `sh` and `awk`, plus `getconf` for process details. |

Both collectors read Linux `/proc` with the login user's permissions. SSH uses strict host key checking and disables prompts, forwarding and connection sharing. A disconnected host retries independently, starting at two seconds and backing off to thirty.

## Controls

| Keyboard | Mouse | Action |
| --- | --- | --- |
| Arrows, `Tab`, `Shift+Tab` | Click a tile | Select a machine |
| `Enter` | Double-click a tile | Open details or return to the grid |
| `Esc` | Right-click anywhere | Go back one level, closing help first |
| `+` / `-` | Click `[+]` / `[-]` | Add a second (slower) or subtract a second (faster) |
| `Space` | Click freeze | Pause the display while sampling continues |
| `[` / `]` or Page Up / Down | Scroll | Page through processes or machines |
| `r` | Click retry | Reconnect the selected host |
| `?` | Click help | Show or hide shortcuts |
| `q` or `Ctrl-C` | Click quit | Exit and restore the terminal |

The refresh interval defaults to **1 second**. Start at a different interval with `-i 3` or adjust it live from 1 to 60 seconds. All machines change together and keep their history and connections. Use `1`–`9`, Home or End to jump to a host. `Ctrl-L` repaints the screen.

## Reading the dashboard

![Rackfinch detail view with simulated processes sorted by interval CPU usage](docs/details.png)

- **CPU** shows the share of busy time across logical CPUs between two readings. Idle and I/O wait count as inactive. Individual CPU bars cover up to 128 CPUs. When space is tight, each group shows its busiest CPU.
- **MEM** shows used physical memory out of total RAM. Used memory is `MemTotal − MemAvailable`, with an estimate for older kernels. These are host counters and can differ from container limits.
- **Charts** run from 0 to 100%, with the newest point on the right. Every row has one color. The highest occupied row gets the brightest shade, so a chart peaking at 50% uses the brighter half of the gradient. Each host keeps up to 480 samples in memory.
- **Fleet** combines current, live hosts. CPU is weighted by logical CPU count and memory by total RAM.
- **Processes** are sorted by CPU use over the latest interval. A fully busy logical CPU is 100%, so a multithreaded process can exceed 100%. A new process shows `--` until two readings match its PID and start time. `RSS` is resident memory and `S` is the process state.

Only the machine open in details sends process data. Native collectors send a full first snapshot, then reuse unchanged rows. The list includes up to 16,384 readable processes and flags partial results. The command column uses the kernel process name and excludes command-line arguments.

## Host files, reports and collector mode

For a repeatable layout, put up to 64 destinations in a file, one per line. Blank lines and `#` comments are welcome.

```text
# servers.txt
atlas
ops@birch
cinder
delta
```

```sh
rackfinch -f servers.txt -i 2
rackfinch --once -f servers.txt           # One line per machine with percentages
rackfinch --snapshot -f servers.txt       # Print the grid once
rackfinch --collector --once              # Raw cumulative host counters
printf 'g\np\nq\n' | rackfinch --collector
```

Redirected dashboard output defaults to a snapshot. Use `COLUMNS` and `LINES` to set its size. Reports and snapshots exit with `0` for success, `1` if a host failed or `2` for usage errors. See `rackfinch --help` and the [collector protocol](docs/collector.md) for all commands and wire formats.

## Build from source

Build on **x86-64-v3 Linux** with Bash, GNU Make, GCC, GNU binutils, coreutils, curl, tar and a recent stable Rust toolchain with the 2024 edition. The finished executable runs on baseline x86-64 Linux.

```sh
git clone https://github.com/intergrado/rackfinch.git
cd rackfinch
rustup target add x86_64-unknown-linux-musl
rustup component add rust-docs
make toolchain
make
./rackfinch --demo
make install                    # Defaults to ~/.local
```

`make toolchain` fetches a [pinned Rattle compiler](https://github.com/Abreto/rattle-prebuilt/releases/tag/build-3237c1496), its [upstream standard library](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle) and musl 1.2.6. It verifies checksums and builds the static C runtime in `$XDG_CACHE_HOME/rackfinch` (normally `~/.cache/rackfinch`).

The dashboard and collector share application code. At startup, a small C dispatcher selects the Rattle build on x86-64-v3 CPUs and a baseline build compiled with Rust on older machines. The latter uses the same modules with Rattle-specific annotations removed at build time. Both paths are linked into one executable.

See the [build and packaging guide](https://github.com/intergrado/rackfinch/blob/main/packaging/README.md) for test requirements, the scope of the Rattle proofs and instructions for building all three packages.

## License

Rackfinch is available under the [MIT license](https://github.com/intergrado/rackfinch/blob/main/LICENSE). Binary distributions include `THIRD-PARTY-NOTICES.txt` and `RUST-STDLIB-NOTICES.html` for bundled components.
