# Rackfinch

Watch CPU and memory on several Linux machines in one terminal. Four machines get a 2×2 grid. Each tile has live readings, two history plots and a connection indicator. Double-click a tile or press `Enter` to see individual CPUs and the processes using the most CPU right now.

The name pairs a server rack with a finch. Look for its wing, body and beak in the top left of the console.

![Rackfinch showing four simulated machines in a two-by-two terminal grid](docs/preview.png)

## Run

One executable serves both roles. The **console** is the default. The **collector** answers requests on standard input and writes samples to standard output. It needs no listening port, service manager, Python or Rattle installation.

The **console** requires x86-64-v3 Linux. The **native collector** also runs on older x86-64 Linux CPUs, including Intel Westmere without AVX or AVX2. Both paths use the same executable. The packaged build uses glibc 2.34 or newer and the system GCC runtime. The console uses the OpenSSH client on your PATH for remote machines. Hosts that cannot run the binary can still be monitored with the shell fallback.

```sh
./rackfinch --demo --color
./rackfinch atlas birch cinder delta
./rackfinch --console --local ops@buildbox workstation
./rackfinch --collector --once
```

Replace the example names with your own machines. Running `rackfinch` without arguments monitors just this machine. Try `rackfinch --demo 6` to explore a different grid without opening any connections.

**Local detection.** You can use the same host list on every machine. Rackfinch reads the local hostname from Linux and samples matching entries directly, including process details. This works for arguments and host files. The label stays exactly as entered. A username on a matching entry affects the label only. Local sampling runs as the user who launched Rackfinch.

Names match the full kernel hostname or its short form, ignoring case and a trailing dot. `localhost`, `127.0.0.1`, `::1` and `[::1]` also use local counters. Other names go to SSH, including aliases and names in other domains. Rackfinch does no DNS lookups to decide whether to skip SSH. Use `--local` to include this machine explicitly.

Use an 80×24 or larger terminal. A UTF-8 font with Braille and box drawing characters gives the best result. Use `--ascii` for a limited font. `--no-color` and a nonempty `NO_COLOR` disable colors. `--color` switches them back on.

### Connect over SSH

Verify each host's identity with a normal SSH login first. Rackfinch needs noninteractive authentication, typically a key or a running SSH agent. A quick check is `ssh -o BatchMode=yes atlas true`. Put custom ports, usernames, identity files and jump hosts in `~/.ssh/config` and pass the aliases to Rackfinch.

Each remote destination gets its own persistent `ssh` process. The client requests strict host key checking and disables prompts, agent forwarding, X11 forwarding, configured port forwards and connection sharing. Your SSH config still controls routing and credentials. A failure affects only that tile. Retries start after two seconds and back off to thirty seconds. Hit `r` to retry now.

### Choose the collector

The local console starts a second instance of its own executable as the native collector. Remote sessions run a small selection script through `sh`. Each machine chooses its collector independently. The console installs nothing over SSH. Both collectors read Linux `/proc` under the login user's normal permissions.

| Console option | Behavior |
| --- | --- |
| `--backend auto` | Default. Use native collection locally. On an x86-64 remote host try `rackfinch` on PATH and `$HOME/.local/bin/rackfinch`. Use the embedded shell probe if neither passes the protocol check. |
| `--backend native` | Require the native collector. An unsupported or unprepared host gets an error in its own tile. |
| `--backend shell` | Force the embedded `sh` and `awk` probe. Process details also need `getconf`. This works on older CPUs and other Linux architectures. |

For native collection on a compatible remote host, put the same executable in `~/.local/bin/rackfinch` with execute permission. No separate daemon needs to be started. The next connection will discover it. Press `r` to reconnect a running tile. Check the tile title or use `rackfinch --once atlas birch` to see which collector each machine chose.

For pre-v3 hosts, upgrade the console and the remote executable to 0.4.1 or later. Run `rackfinch --backend native --once atlas` to require native collection for a test. Both compiled paths display `native` and support incremental process updates. Earlier consoles skip older CPUs before contacting the installed binary.

### Run the collector directly

```sh
rackfinch --collector --once
printf 'g\np\nq\n' | rackfinch --collector
ssh atlas 'rackfinch --collector --protocol'
```

`--collector --once` returns **raw cumulative counters**. Use `rackfinch --once` for a human-readable report with calculated percentages. In interactive collector mode type `g` to request host counters, `p` for a full process list and `q` to exit. Pipe users can close stdin instead. The [collector protocol](docs/collector.md) describes the records, limits and incremental updates.

### Mouse

| Gesture | Action |
| --- | --- |
| Click a tile | Select that machine, including when you click its title or border |
| Double-click a tile | Open the machine's details. Double-click again to return to the grid. |
| Right-click anywhere | Go back one level, like `Esc`. Close help first, then return from details to the grid. On the grid, the selection stays put. |
| Click `[+]` / `[-]` | Add or subtract one second from the sampling interval for all hosts |
| Scroll up or down | Page through processes in details or machines in the grid |
| Click a footer shortcut | Use the displayed action, including freeze, retry, help and quit |

Mouse input works in terminals that forward [xterm mouse reports](https://invisible-island.net/xterm/ctlseqs/ctlseqs.html#h2-Mouse-Tracking). In many terminals you can hold Shift while dragging to select text. Rackfinch releases mouse tracking when suspended or closed. Snapshots and one-line reports leave the mouse alone.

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

![Rackfinch showing CPU and memory history alongside simulated processes ranked by current CPU use](docs/details.png)

Start with `rackfinch -i 3 atlas birch` to poll every three seconds. Click `[+]` at the upper right to change the interval to four seconds, or `[-]` to change it to two. The `+` and `-` keys do the same thing. The setting affects all hosts for the current session, keeps the SSH connections open and preserves chart history. The clock and controls remain responsive between samples.

Select a machine and press **Enter**. In wide terminals the process list appears beside the charts. It moves below them in narrower windows. Use at least 12 lines of terminal height. Press `Tab` to inspect another machine or `Enter` again to return. To read a busy list without rows moving, press `Space` to freeze and page through it with `[` and `]`.

- **CPU %** ranks processes highest first over the latest sampling interval. One fully busy logical CPU is 100%, so a multithreaded process can exceed 100%. The bars compare processes with the busiest one, with a minimum full scale of 100%. The first pair of process readings is taken one second apart. A new process shows `--` until two readings match both PID and start time.
- **COMMAND** is the kernel process name. Rackfinch reads no command-line arguments. **S** is the process state, **THREADS** the thread count, and **RSS** the resident memory in binary units.
- Only the open machine returns process data. A native collector sends a complete list first, then transmits changes and references to unchanged rows. The console reconstructs the full list before ranking processes. Returning to the grid stops these requests and clears the native collector's cache. The display is limited to 16,384 readable processes and marks truncated results as partial. If process counters are unavailable, host totals still work.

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
rackfinch -f servers.txt -i 2
rackfinch --once -f servers.txt
rackfinch --snapshot atlas birch cinder delta
```

`-i` or `--interval` accepts 1–60 whole seconds and defaults to 1. `--once` prints one line per host after measuring CPU. `--snapshot` prints a single grid, or all pages if necessary. Redirected output defaults to a plain snapshot. Set `COLUMNS` and `LINES` to choose its size. Both one-shot modes exit with 0 for success or 1 if any host failed. Usage errors return 2. Run `rackfinch --help` for all options.

## Reading the display

- **CPU** is the change in busy ticks divided by the change in total ticks across logical CPUs. Rackfinch sums user, nice, system, idle, I/O wait, IRQ, soft IRQ and steal. Idle and I/O wait count as inactive. Guest counters are already included in the other fields. A fresh connection needs two readings. Counter resets and CPU count changes restart the measurement.
- **MEM** shows used and total physical memory. Used means `MemTotal − MemAvailable`, so reclaimable cache generally counts as available. On older kernels without `MemAvailable`, Rackfinch estimates it from free memory, buffers, cache and reclaimable slab minus shared memory. These are host counters, which can differ from a container's own limits.
- **Plots** use a fixed 0–100% scale with the latest point on the right. Their time span grows as samples arrive. The same number of samples fits in each tile, and zoom shows more history. Each host keeps up to 480 points in memory. Peak and average refer to the displayed CPU history. The first reading shows current values until there is enough history to draw a line.
- **Chart colors** follow the highest reading in each plot's visible history. Each horizontal row uses one shade across the entire plot. The highest occupied row is always the brightest. A 50% peak puts the middle shade at the bottom, and a 100% peak uses the full gradient.
- **Individual CPUs** appear in online order. If the strip says `groups`, each bar is the highest utilization in a group. The probe includes individual counters for the first 128 logical CPUs, while the overall reading covers every CPU. Amber starts at 75% and coral at 90%.
- **Fleet** combines current, live hosts, weighting CPU by logical CPU count and memory by total RAM. A late host drops out of that total until it produces a fresh reading. An offline tile shows its error and retry time.

The formulas follow the Linux kernel documentation for [CPU counters](https://docs.kernel.org/filesystems/proc.html#miscellaneous-kernel-statistics-in-proc-stat) and [memory counters](https://docs.kernel.org/filesystems/proc.html#meminfo). OpenSSH's [client manual](https://man.openbsd.org/ssh.1) and [configuration manual](https://man.openbsd.org/ssh_config.5) describe the connection options. References consulted on 2026-12-28.

## Build and test

The console and primary collector are built with [Rattle](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle). The [collector](src/collector.rs), [host sampling](src/host_stats.rs) and [process sampling](src/process_stats.rs) use [Rattle's Rust dialect](https://github.com/anthropics/rattle/blob/main/rattle/tests/dialect/README.md). The same sources and [delta encoder](src/delta.rt) also compile with `rustc` for baseline x86-64. The [startup dispatcher](src/posix.c) selects the [portable entry](src/portable.rs) before entering the Rattle runtime on older CPUs. A [shell probe](src/probe.sh) remains embedded for compatibility. Python is used only for tests and benchmarks.

Build on x86-64-v3 Linux with Bash, GNU Make, recent GCC or Clang with glibc headers, a linker supporting `--wrap`, Rust 1.85+ with the 2024 edition and standard library, GNU core utilities, curl and tar. The build invokes `rustc` directly. Neither compiler is needed on monitored machines.

```sh
make toolchain
make
./rackfinch --demo
make test
make test-ssh
make install
```

- `make toolchain` downloads the [Abreto community compiler](https://github.com/Abreto/rattle-prebuilt/releases/tag/build-3237c1496) and upstream library at `3237c1496` into `$XDG_CACHE_HOME/rackfinch` (default `~/.cache/rackfinch`). The script checks the pinned archives and the [independently reproduced compiler hash](https://github.com/anthropics/rattle/issues/13) before use. To use your own build, skip that step and set `RATTLE` to the executable and `RATTLE_LIB` to the upstream `rattle/library` directory. Run `make clean` before changing toolchains.
- `make test` uses local fixtures, a mock SSH command and real pseudoterminals. It needs Python 3 and the usual Linux shell utilities. `make test-ssh` also needs OpenSSH client and server binaries. Run it as an ordinary user. It starts an isolated server on loopback with temporary keys, checks four simultaneous sessions and interrupts one to verify automatic recovery. It uses no personal SSH configuration.
- `make test-portable` tests the packaged program under `qemu-x86_64 -cpu Westmere` with an empty PATH. It checks full and incremental samples, protocol negotiation, invalid input and shutdown.
- `make install` installs the executable in `~/.local/bin` and documentation under `~/.local/share/doc/rackfinch` by default. Change `PREFIX` to choose another location. `make package` creates an archive and checksum under `dist/`. Both targets copy the standard library notices from the matching `rust-docs` component. Set `RUST_STD_NOTICES` to its `COPYRIGHT-library.html` if it is outside the Rust sysroot.
- `make benchmark` compares the shell collector, native full snapshots and native incremental snapshots over isolated loopback SSH. It rotates the request order over 24 rounds at one-second intervals. Times are medians after login and warm-up. Sizes are response bytes before SSH framing. This measures the collector and transfer time on the running machine and excludes rendering.
- `make proof` is optional. It downloads the pinned Bazel version and upstream proof sources into the local cache. Allow several minutes and several GiB for the first run. Rattle checks the [percentage arithmetic and process range checks](src/rates.rt) independently.

**Verification scope.** The application links with `--unproved`. The proof target covers two host percentage functions and the function validating offsets and lengths for copying unchanged rows. The rest of the application, including sampling, ranking, timing, foreign code and SSH, is tested separately. Rattle is a research release. See the [upstream limitations](https://github.com/anthropics/rattle/blob/main/rattle/README.md#limitations). The archive includes the runtime and standard library notices in `THIRD-PARTY-NOTICES.txt`.
