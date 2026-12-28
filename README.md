# Tiletop

Watch CPU and memory on several Linux machines in one terminal. Four machines get a 2×2 grid. Each tile has live readings, two history plots and a connection indicator. Double-click a tile or press `Enter` to see individual CPUs and the processes using the most CPU right now.

![Tiletop showing four simulated machines in a two-by-two terminal grid](docs/preview.png)

## Run

The bundled executable runs on **x86-64 Linux with AVX2 and glibc 2.34 or newer**. For remote hosts it uses the OpenSSH client on your PATH. No Rattle installation is needed to run it.

```sh
./tiletop --demo --color
./tiletop atlas birch cinder delta
./tiletop --local ops@buildbox workstation
```

Replace the example names with your own machines. Running `tiletop` without arguments monitors just this machine. Try `tiletop --demo 6` to explore a different grid without opening any connections.

**Local detection.** You can use the same host list on every machine. Tiletop reads the local hostname from Linux and samples matching entries directly, including process details. This works for arguments and host files. The label stays exactly as entered. A username on a matching entry affects the label only. Local sampling runs as the user who launched Tiletop.

Names match the full kernel hostname or its short form, ignoring case and a trailing dot. `localhost`, `127.0.0.1`, `::1` and `[::1]` also use local counters. Other names go to SSH, including aliases and names in other domains. Tiletop does no DNS lookups to decide whether to skip SSH. Use `--local` to include this machine explicitly.

Use an 80×24 or larger terminal. A UTF-8 font with Braille and box drawing characters gives the best result. Use `--ascii` for a limited font. `--no-color` and a nonempty `NO_COLOR` disable colors. `--color` switches them back on.

### Connect over SSH

Verify each host's identity with a normal SSH login first. Tiletop needs noninteractive authentication, typically a key or a running SSH agent. A quick check is `ssh -o BatchMode=yes atlas true`. Put custom ports, usernames, identity files and jump hosts in `~/.ssh/config` and pass the aliases to Tiletop.

Each remote destination gets its own persistent `ssh` process. The client requests strict host key checking and disables prompts, agent forwarding, X11 forwarding, configured port forwards and connection sharing. Your SSH config still controls routing and credentials. A failure affects only that tile. Retries start after two seconds and back off to thirty seconds. Hit `r` to retry now.

Each remote machine needs a Linux `/proc` filesystem, a shell that can run a quoted command, `sh` and `awk`. The process view also uses `getconf` for the clock frequency and memory page size. The client sends an embedded shell loop in the remote command. It reads the counters with normal user permissions. It installs no remote software, creates no remote files and needs no root access. The remote CPU architecture can differ from the client's.

### Mouse

| Gesture | Action |
| --- | --- |
| Click a tile | Select that machine, including when you click its title or border |
| Double-click a tile | Open the machine's details. Double-click again to return to the grid. |
| Right-click anywhere | Go back one level, like `Esc`. Close help first, then return from details to the grid. On the grid, the selection stays put. |
| Click `[+]` / `[-]` | Add or subtract one second from the sampling interval for all hosts |
| Scroll up or down | Page through processes in details or machines in the grid |
| Click a footer shortcut | Use the displayed action, including freeze, retry, help and quit |

Mouse input works in terminals that forward [xterm mouse reports](https://invisible-island.net/xterm/ctlseqs/ctlseqs.html#h2-Mouse-Tracking). In many terminals you can hold Shift while dragging to select text. Tiletop releases mouse tracking when suspended or closed. Snapshots and one-line reports leave the mouse alone.

### Keys

| Key | Action |
| --- | --- |
| Arrow keys, `Tab`, `Shift+Tab` | Select another machine |
| `Enter` | Open CPU, memory and process details or return to the grid |
| `+` / `-` | Increase the interval by one second (slower) or decrease it (faster) |
| `Space` | Freeze the view or return to live data. Collection continues. |
| `r` | Reconnect the selected host |
| `[` / `]`, Page Up / Down | Previous or next page of processes in details, or hosts in the grid |
| `1` through `9`, Home / End | Jump to a host, the first host or the last host |
| `?` / `Esc` | Toggle help or go back |
| `Ctrl-L` | Repaint the display |
| `q` / `Ctrl-C` | Quit and restore the terminal |

### Refresh and process details

![Tiletop showing CPU and memory history alongside simulated processes ranked by current CPU use](docs/details.png)

Start with `tiletop -i 3 atlas birch` to poll every three seconds. Click `[+]` at the upper right to change the interval to four seconds, or `[-]` to change it to two. The `+` and `-` keys do the same thing. The setting affects all hosts for the current session, keeps the SSH connections open and preserves chart history. The clock and controls remain responsive between samples.

Select a machine and press **Enter**. In wide terminals the process list appears beside the charts. It moves below them in narrower windows. Use at least 12 lines of terminal height. Press `Tab` to inspect another machine or `Enter` again to return. To read a busy list without rows moving, press `Space` to freeze and page through it with `[` and `]`.

- **CPU %** ranks processes highest first over the latest sampling interval. One fully busy logical CPU is 100%, so a multithreaded process can exceed 100%. The bars compare processes with the busiest one, with a minimum full scale of 100%. The first pair of process readings is taken one second apart. A new process shows `--` until two readings match both PID and start time.
- **COMMAND** is the kernel process name. Tiletop reads no command-line arguments. **S** is the process state, **THREADS** the thread count, and **RSS** the resident memory in binary units.
- Only the open machine returns process data. Returning to the grid stops these requests. The display is limited to 16,384 readable processes and marks truncated results as partial. If process counters are unavailable, host totals still work.

The sampler reads [Linux process counters](https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html) and [host uptime](https://man7.org/linux/man-pages/man5/proc_uptime.5.html). The client calculates changes in user and system CPU time across the elapsed uptime on the same host.

### Host lists and snapshots

Pass up to 64 destinations in display order. A file can contain one destination per line, with blank lines and `#` comments. The file adds hosts at its position on the command line.

```text
# servers.txt
atlas
ops@birch
cinder
delta
```

```sh
tiletop -f servers.txt -i 2
tiletop --once -f servers.txt
tiletop --snapshot atlas birch cinder delta
```

`-i` or `--interval` accepts 1–60 whole seconds and defaults to 1. `--once` prints one line per host after measuring CPU. `--snapshot` prints a single grid, or all pages if necessary. Redirected output defaults to a plain snapshot. Set `COLUMNS` and `LINES` to choose its size. Both one-shot modes exit with 0 for success or 1 if any host failed. Usage errors return 2. Run `tiletop --help` for all options.

## Reading the display

- **CPU** is the change in busy ticks divided by the change in total ticks across logical CPUs. Tiletop sums user, nice, system, idle, I/O wait, IRQ, soft IRQ and steal. Idle and I/O wait count as inactive. Guest counters are already included in the other fields. A fresh connection needs two readings. Counter resets and CPU count changes restart the measurement.
- **MEM** shows used and total physical memory. Used means `MemTotal − MemAvailable`, so reclaimable cache generally counts as available. On older kernels without `MemAvailable`, Tiletop estimates it from free memory, buffers, cache and reclaimable slab minus shared memory. These are host counters, which can differ from a container's own limits.
- **Plots** use a fixed 0–100% scale with the latest point on the right. Their time span grows as samples arrive. The same number of samples fits in each tile, and zoom shows more history. Each host keeps up to 480 points in memory. Peak and average refer to the displayed CPU history. The first reading shows current values until there is enough history to draw a line.
- **Chart colors** follow the highest reading in each plot's visible history. Each horizontal row uses one shade across the entire plot. The highest occupied row is always the brightest. A 50% peak puts the middle shade at the bottom, and a 100% peak uses the full gradient.
- **Individual CPUs** appear in online order. If the strip says `groups`, each bar is the highest utilization in a group. The probe includes individual counters for the first 128 logical CPUs, while the overall reading covers every CPU. Amber starts at 75% and coral at 90%.
- **Fleet** combines current, live hosts, weighting CPU by logical CPU count and memory by total RAM. A late host drops out of that total until it produces a fresh reading. An offline tile shows its error and retry time.

The formulas follow the Linux kernel documentation for [CPU counters](https://docs.kernel.org/filesystems/proc.html#miscellaneous-kernel-statistics-in-proc-stat) and [memory counters](https://docs.kernel.org/filesystems/proc.html#meminfo). OpenSSH's [client manual](https://man.openbsd.org/ssh.1) and [configuration manual](https://man.openbsd.org/ssh_config.5) describe the connection options. References consulted on 2026-12-28.

## Build and test

The application is written in [Rattle](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle). It uses the native `.rt` language, compiler and standard library. The CLI, sampling protocol, metric calculations, connection state, history, layout, charts and input handling are all Rattle. A small [C adapter](src/posix.c) handles POSIX process and terminal facilities through [Rattle's foreign interface](https://github.com/anthropics/rattle/blob/main/rattle/compiler/backend/abi/ffi/README.md). [The remote probe](src/probe.sh) is POSIX shell and awk. Python is only used for tests.

From source, use Bash, GNU Make, a C compiler with glibc headers, GNU core utilities, curl and tar.

```sh
make toolchain
make
./tiletop --demo
make test
make test-ssh
make install
```

- `make toolchain` downloads the [Abreto community compiler](https://github.com/Abreto/rattle-prebuilt/releases/tag/build-3237c1496) and upstream library at `3237c1496` into `$XDG_CACHE_HOME/tiletop` (default `~/.cache/tiletop`). The script checks the pinned archives and the [independently reproduced compiler hash](https://github.com/anthropics/rattle/issues/13) before use. To use your own build, skip that step and set `RATTLE` to the executable and `RATTLE_LIB` to the upstream `rattle/library` directory. Run `make clean` before changing toolchains.
- `make test` uses local fixtures, a mock SSH command and real pseudoterminals. It needs Python 3 and the usual Linux shell utilities. `make test-ssh` also needs OpenSSH client and server binaries. Run it as an ordinary user. It starts an isolated server on loopback with temporary keys, checks four simultaneous sessions and interrupts one to verify automatic recovery. It uses no personal SSH configuration.
- `make install` installs the executable in `~/.local/bin` and documentation under `~/.local/share/doc/tiletop` by default. Change `PREFIX` to choose another location. `make package` creates an archive and checksum under `dist/`.
- `make proof` is optional. It downloads the pinned Bazel version and upstream proof sources into the local cache. Allow several minutes and several GiB for the first run. Rattle checks the exact [percentage arithmetic](src/rates.rt) independently, including its rounding, bounds and invalid-counter cases.

**Verification scope.** The application links with `--unproved`. The arithmetic proof applies to the two host percentage functions in `src/rates.rt`. Process ranking and timing are covered by tests. It does not cover the whole program, the foreign adapter, SSH or the shell sampler. Rattle is a research release. See the [upstream limitations](https://github.com/anthropics/rattle/blob/main/rattle/README.md#limitations). The archive includes the runtime and standard library notices in `THIRD-PARTY-NOTICES.txt`.
