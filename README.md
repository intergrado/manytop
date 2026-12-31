# ManyTop — Monitor multiple servers over SSH

ManyTop is a **multi-host system monitor** for **Linux, macOS and Windows**. Compare live CPU and memory (RAM) usage across up to 64 machines in one terminal dashboard. Double-click a host or press **Enter** to see per-core activity, GPU and fan readings, and processes ranked by current CPU usage.

[Download the latest release](https://github.com/intergrado/manytop/releases/latest) · [Linux](#linux) · [macOS](#macos) · [Windows](#windows) · [Shell completions](#shell-completions) · [SSH setup](#connect-to-remote-machines) · [Controls](#controls)

![ManyTop terminal dashboard with CPU and memory history for four simulated hosts in a 2×2 grid](docs/preview.png)

[Watch the 23-second demo](https://github.com/intergrado/manytop/blob/main/docs/demo.gif) to see how to switch hosts, inspect busy processes and change the refresh interval.

## Quick start

After installing ManyTop, run `manytop --demo` to try the interactive terminal UI (TUI) with four simulated hosts. Demo mode works offline.

```sh
manytop                          # Watch this computer
manytop --local web db build     # This computer and three SSH hosts
manytop -i 3 ops@buildbox db     # Refresh every three seconds
manytop --once web db build      # Print one CPU and memory report per host
manytop --help                   # Options, examples, controls and exit codes
```

Use the same hostnames and aliases you use with `ssh`. For example, `manytop --local web db build` puts your workstation, web server, database server and build machine in a 2×2 grid. Press **Tab** to select a host, **Enter** for its process list and **Esc** to return to the grid.

Each host shows its **CPU model, logical CPU count and current clock** together, for example `AMD Ryzen 7 9700X  16 CPUs  4.12 GHz`. The clock refreshes with the CPU graph. It summarizes the speeds reported across cores, which can run at different frequencies. A narrow tile may shorten the model. Open the host to see more detail.

Install ManyTop 0.10.0 or newer on both ends for CPU details. Older collectors still show the CPU count. A clock of `-- GHz` means the collector needs another sample or the operating system has no usable reading. See [how each platform measures frequency](docs/collector.md#cpu-model-and-frequency).

### How remote monitoring works

- **One connection per host.** ManyTop reads local counters directly and keeps an SSH session open for each remote machine. Only the open detail view requests process lists, fan speeds and GPU counters.
- **Agentless Linux monitoring.** ManyTop can read Linux `/proc` counters over SSH with `sh` and `awk`. You can try it on an existing homelab or VPS without installing a remote agent.
- **Native collectors for all three operating systems.** The same executable runs the dashboard and the collector. Your grid can mix x86 and ARM machines. SSH starts the collector on demand, with no background service or extra listening port.

## Install ManyTop 0.14.0

ManyTop was previously called Rackfinch. Install the new package and launch it with `manytop`. If you installed the old executable manually, update your scripts to use `manytop` before removing it.

Choose the build for the machine where you will run it. [All downloads](https://github.com/intergrado/manytop/releases/tag/v0.14.0) include ManyTop, the MIT license and third-party notices. The packages are unsigned. The Mac executable has a local ad hoc signature and is not notarized. [SHA256SUMS](https://github.com/intergrado/manytop/releases/download/v0.14.0/SHA256SUMS) lists the checksums of the downloads.

### Windows

| Processor | Download |
| --- | --- |
| 64-bit Intel or AMD | [Windows x64 ZIP](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-windows-x86_64.zip) |
| Windows on ARM | [Windows ARM64 ZIP](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-windows-aarch64.zip) |
| 32-bit x86 | [Windows x86 ZIP](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-windows-i686.zip) |

Check a download in PowerShell with `Get-FileHash .\manytop-0.14.0-windows-x86_64.zip -Algorithm SHA256`, substituting your ZIP name. Compare the hash with the matching line in `SHA256SUMS`.

Extract the ZIP, open **Windows Terminal** in the folder containing `manytop.exe` and run the following PowerShell command.

```powershell
.\manytop.exe --demo
```

Add that folder to your user `Path` and open a fresh terminal to use `manytop` from any directory. The same executable supports `--console` and `--collector`.

### macOS

[**Download the universal Mac archive**](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-macos-universal.tar.gz) for Apple Silicon and Intel Macs. Both architectures are in the same executable. From your download directory, run the following commands.

```sh
shasum -a 256 manytop-0.14.0-macos-universal.tar.gz
tar -xzf manytop-0.14.0-macos-universal.tar.gz
mkdir -p "$HOME/.local/bin"
install -m 755 manytop-0.14.0-macos-universal/manytop "$HOME/.local/bin/manytop"
"$HOME/.local/bin/manytop" --demo
```

Check the first command's output against `SHA256SUMS` before installing. If macOS asks you to review the downloaded program, see [Apple's instructions for opening apps](https://support.apple.com/en-us/102445).

### Linux

Run `uname -m` to check your CPU. All Linux downloads are statically linked. Every format in a row installs the same executable. The x86-64 build works on older processors without AVX or AVX2. The 32-bit Intel build requires SSE2.

| CPU | Debian / Ubuntu | Fedora / DNF | Arch family | Portable |
| --- | --- | --- | --- | --- |
| x86-64 | [DEB](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop_0.14.0-1_amd64.deb) | [RPM](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-1.x86_64.rpm) | [Arch](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-1-x86_64.pkg.tar.zst) | [tar.gz](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-linux-x86_64.tar.gz) |
| ARM64 | [DEB](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop_0.14.0-1_arm64.deb) | [RPM](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-1.aarch64.rpm) | [Arch](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-1-aarch64.pkg.tar.zst) | [tar.gz](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-linux-aarch64.tar.gz) |
| 32-bit x86 (i686) | [DEB](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop_0.14.0-1_i386.deb) | [RPM](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-1.i686.rpm) | [Arch](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-1-i686.pkg.tar.zst) | [tar.gz](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-linux-i686.tar.gz) |
| ARMv7 hard-float | [DEB](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop_0.14.0-1_armhf.deb) | [RPM](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-1.armv7hl.rpm) | [Arch](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-1-armv7h.pkg.tar.zst) | [tar.gz](https://github.com/intergrado/manytop/releases/download/v0.14.0/manytop-0.14.0-linux-armv7hf.tar.gz) |

Download one file and [SHA256SUMS](https://github.com/intergrado/manytop/releases/download/v0.14.0/SHA256SUMS) into the same directory. Run `sha256sum --check --ignore-missing SHA256SUMS` and look for `OK` beside the chosen file. Use the command for your package manager, substituting the file you downloaded for the x86-64 example.

```sh
sudo apt install ./manytop_0.14.0-1_amd64.deb
sudo dnf install ./manytop-0.14.0-1.x86_64.rpm
sudo pacman -U ./manytop-0.14.0-1-x86_64.pkg.tar.zst
```

For a portable installation without root, use the tar archive for your CPU.

```sh
tar -xzf manytop-0.14.0-linux-x86_64.tar.gz
install -Dm755 manytop-0.14.0-linux-x86_64/manytop "$HOME/.local/bin/manytop"
```

On Linux or macOS, add `~/.local/bin` to `PATH` or run `~/.local/bin/manytop` directly.

## Shell completions

Type `manytop --bac` and press **Tab** to complete `--backend`. Press **Tab** again after a space to choose `auto`, `native` or `shell`. Completion also understands `--backend=n`, host files with spaces, polling intervals, demo sizes and collector options.

ManyTop suggests literal SSH aliases from `~/.ssh/config`, plain hostnames from `~/.ssh/known_hosts`, the local hostname and `localhost`. Try `manytop ops@we` if you have a `web` alias. Completion reads these files locally and skips wildcard patterns, hashed entries, include files and executable directives.

Linux packages install Bash, Zsh and Fish completions. Bash uses the `bash-completion` package and Zsh uses `compinit`. Start a new shell after installation. With a user-local `make install`, put `fpath=("$HOME/.local/share/zsh/site-functions" $fpath)` before `compinit` in `~/.zshrc`.

Every binary can print the scripts. With `manytop` on your `PATH`, run the line for your shell or add it to the indicated startup file.

| Shell | Load command | Startup file |
| --- | --- | --- |
| Bash | `source <(manytop --completions bash)` | `~/.bashrc` |
| Zsh | `source <(manytop --completions zsh)` | `~/.zshrc`, after `autoload -Uz compinit && compinit` or your shell framework |
| Fish | `manytop --completions fish \| source` | `~/.config/fish/config.fish` |
| PowerShell | `manytop --completions powershell \| Out-String \| Invoke-Expression` | `$PROFILE` |

On **macOS with Bash 3.2**, save the script with `manytop --completions bash > ~/.manytop.bash` and load it with `source ~/.manytop.bash`.

For **Nushell 0.118+**, save the script with `manytop --completions nushell | save -f manytop.nu`. Run `source manytop.nu` on the next line. For persistent setup, use the absolute path to the saved file in `config.nu`.

For **Elvish**, run `manytop --completions elvish > manytop.elv` in the directory containing `rc.elv` and add `use ./manytop` to `rc.elv`.

The portable archives also include the six scripts in `completions/`. Run `manytop --completions --help` for setup examples or `manytop --collector --help` for the sampling protocol.

## Connect to remote machines

1. Install the OpenSSH client on the dashboard machine and enable SSH access on each remote host. On Windows, use the [OpenSSH Client and Server optional features](https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh-install-firstuse) as needed. On macOS, turn on [Remote Login](https://support.apple.com/guide/mac-help/allow-a-remote-computer-to-access-your-mac-mchlp1066/mac) for the accounts you want to monitor.
2. Install the build that matches each remote machine. Make sure the SSH session can find `manytop` on its `PATH`. Linux hosts can also use an embedded shell probe with no installation.
3. Connect with `ssh atlas` and verify the host key. Configure a key or agent so `ssh -o BatchMode=yes atlas true` works without prompting on Unix. On Windows, test with `ssh -o BatchMode=yes atlas hostname`. Use SSH aliases for custom usernames, ports, identity files and jump hosts.
4. Check the native collector with `ssh atlas manytop --collector --protocol`. It should print `rackfinch/1`. Then run `manytop --once atlas` to see calculated percentages and the chosen collector.

For example, if `atlas` is Linux, `birch` is a Mac and `cinder` runs Windows, start a four-host grid with `manytop --local atlas birch cinder`. Use a UTF-8 terminal with at least 80 columns and 24 lines. Try `--ascii` for fonts without Braille characters, `--no-color` to disable color or `--color` to override `NO_COLOR`.

**Local names skip SSH.** ManyTop recognizes the hostname, its short form and loopback names (`localhost`, `127.0.0.1`, `::1` and `[::1]`), ignoring case and a trailing dot. A matching `user@host` keeps its label and samples as the current local user. Other aliases go through SSH. No DNS lookup is used to decide.

### Collector selection

The dashboard starts remote collectors on demand and never installs software for you. Press **r** to reconnect after upgrading a host.

| Option | Behavior |
| --- | --- |
| `--backend auto` | Default. Use native collection locally. Over SSH, run `manytop --collector --hardware`. If the command is missing, try Unix install locations and finally the Linux shell probe. |
| `--backend native` | Require native collection. A missing collector produces an error in the affected tile. |
| `--backend shell` | Force the Linux probe. It needs `sh` and `awk`, plus `getconf` for process details. |

The Unix fallback checks `~/.local/bin/manytop` and, on Macs, the usual Homebrew locations. For Windows, verify that `ssh atlas manytop --version` works from a fresh SSH session. Each collector reads counters with the login user's permissions. SSH uses strict host key checking and disables prompts, forwarding and connection sharing. Disconnected hosts retry independently, starting at two seconds and backing off to thirty.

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

![ManyTop details showing per-core activity, GPU utilization, video memory, two fan speeds and CPU-ranked processes](docs/details.png)

If you use `top`, `htop` or `btop` on individual servers, the grid helps you decide which machine to investigate first. Open the busiest host and press **Space** to freeze the process list while you read it. Sampling continues in the background.

- **CPU** shows the share of busy time across logical CPUs between two readings. Idle time counts as inactive, as does Linux I/O wait. Individual CPU bars cover up to 128 CPUs. In the color grid, a dim `▁` means idle, colored blocks show activity and a blank means no reading. When space is tight, each group shows its busiest CPU.
- **MEM** shows used physical memory out of total RAM. Linux uses `MemTotal − MemAvailable` when available. Windows reports total minus available physical RAM. macOS estimates use from nonpurgeable application, wired and compressed memory. These host counters can differ from container limits.
- **Charts** run from 0 to 100%, with the newest point on the right. Every row has one color. The highest occupied row gets the brightest shade, so a chart peaking at 50% uses the brighter half of the gradient. Each host keeps up to 480 samples in memory.
- **Top bar** shows the logical CPU count and used / total RAM for live machines on the current page. Open a host to see just its totals. Offline and late hosts are excluded. When space allows, the bar also shows CPU usage weighted by logical CPU count and the percentage of combined RAM in use.
- **Processes** are sorted by CPU use over the latest interval. A fully busy logical CPU is 100%, so a multithreaded process can exceed 100%. A new process shows `--` until two readings match its PID and start time. `RSS` is resident memory (working set on Windows). `S` is the process state. Windows uses `A` for active processes.

Only the machine open in details sends process data. Native collectors send a full first snapshot, then reuse unchanged rows. The list includes up to 16,384 readable processes and flags partial results. The command column shows the process name without its arguments. System permissions can hide processes.

### GPU and fan readings

Press **Enter** or double-click a host. Look below its CPU and memory charts. Use **Tab** to switch machines and **Esc** to return to the grid. Try `manytop --demo` for simulated readings.

- **GPU BUSY** shows device activity, or the busiest engine on Windows. Graphics and compute work both contribute. It does not isolate a particular application or compute API.
- **VRAM** shows the percentage and MiB of video memory in use. **SHARED** marks system memory used by a GPU. When there is no fixed pool, only the amount in use appears. **MEM BUSY** is the driver's separate measure of memory activity.
- **FANS** shows RPM by channel. Labels ending in `tgt` are NVIDIA driver targets. For example, `GPU1.2 tgt` is the requested speed of the second fan on GPU 1. The GPU’s **FAN** percentage also shows the driver’s target. A zero is a reported value. `--` indicates an unavailable reading. Widen or enlarge the terminal to see more device names and channels.

Use the current [source build](#build-from-source) on both ends for these readings. The published v0.14.0 packages and the Linux shell probe predate this feature. Hardware support and driver permissions determine which counters are visible. See the [collector details](docs/collector.md#fan-and-gpu-readings) for platform support.

On Linux, motherboard fan readings appear when the kernel exposes tachometers through `hwmon`. NVIDIA per-fan targets also need the NVIDIA driver, `nvidia-smi` and system Python 3 with `ctypes`. On Windows you can [opt in to LibreHardwareMonitor](docs/collector.md#optional-fan-sources) if it already shows fan readings on that machine. ManyTop never adjusts fan speeds.

### Fan labels

ManyTop recognizes [supported Linux motherboards](docs/collector.md#motherboard-fan-labels) and matches fan channels to their physical header names. On other boards it uses the sensor label or a stable chip and channel number. Narrow displays shorten labels such as `Rear Chassis Fan0` to `Rear 0`, keeping neighboring fans distinguishable.

To name fans yourself, create `~/.config/manytop/fans.conf` on the computer running the **dashboard**. On Windows use `%APPDATA%\manytop\fans.conf`. If set, `XDG_CONFIG_HOME` takes precedence over both defaults. You can also point `MANYTOP_FAN_LABELS` at a specific file, or set it to an empty string to disable aliases.

```ini
[workstation]
nct6796 #2 = Rear intake 2
Chassis Fan 1 = Front intake 1

[local]
CPU0 Fan = CPU cooler 0
```

Use the full original label on the left. For a remote machine, the section name is the SSH alias as typed. A bare host matches `user@host` as well. Use `[local]` for `--local` or the default target. Matching is case-sensitive and the last matching line wins. Lines starting with `#` are comments. Save as UTF-8 and restart the console. No remote config changes are needed.

Names and aliases accept 1–32 printable ASCII characters excluding commas and vertical bars. NVIDIA target labels retain the `tgt` suffix. The file can contain up to 256 rules in 64 KiB. To see the original names without shortening, read the `F` fields of the [collector's TS1 line](docs/collector.md#fan-and-gpu-readings) or widen the terminal with aliases disabled.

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
manytop -f servers.txt -i 2
manytop --once -f servers.txt           # One line per machine with percentages
manytop --snapshot -f servers.txt       # Print the grid once
manytop --collector --once              # Raw cumulative host counters
printf 'g\np\nq\n' | manytop --collector   # POSIX shell
```

Redirected dashboard output defaults to a snapshot. Use `COLUMNS` and `LINES` to set its size. Reports and snapshots exit with `0` for success, `1` if a host failed or `2` for usage errors. See `manytop --help` and the [collector protocol](docs/collector.md) for all commands and wire formats.

## Build from source

For a native build on Linux, macOS or Windows, install a recent [Rust toolchain](https://rustup.rs/) and the platform's C linker. Windows uses the Visual Studio C++ build tools. On macOS, install the Xcode command line tools.

```sh
git clone https://github.com/intergrado/manytop.git
cd manytop
cargo build --release --locked
cargo test --locked
```

Run `target/release/manytop --demo` or `.\target\release\manytop.exe --demo` on Windows.

### How ManyTop uses Rattle

ManyTop began as an experiment to see what the Rattle programming language could already do in a working system monitor. We generated the application with AI assistance.

The [Rattle source](https://github.com/intergrado/manytop/tree/main/src) implements the dashboard, SSH session management, worker queues, collector protocol and all three samplers. Linux reads `/proc`. Rattle calls Win32 directly on Windows and uses Mach, libproc, sysctl and optional IOReport counters on macOS. Rattle also handles the portable Unix and Windows terminals, including mouse input.

On x86-64-v3 Linux, the distributed executable runs code produced by the [Rattle compiler](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle). On older x86-64 CPUs the same executable selects a baseline build at startup. The baseline and other platforms use Rust's compiler on the shared source. The build adapter handles Rattle annotations, channel imports and Windows calling conventions. The remaining Rust code covers startup, launching child processes, target-specific types and system configuration. The x86-64 Linux package also uses a C bridge for POSIX calls.

### What is formally verified

Rattle proves termination, freedom from panics and explicit result or state guarantees for **316 of 496 named Rattle functions (63.7%)**. Another 105 have safety checks, including 19 with guarantees that apply if the function returns. That brings combined coverage to 421 functions (84.9%). The remaining 75 handle platform APIs and resources. The checks apply to source libraries under stated assumptions. The final executable has no end-to-end proof. See the [proof inventory and limits](https://github.com/intergrado/manytop/tree/main/proofs) or run `make proof` on a supported Linux build host.

See the [build and packaging guide](https://github.com/intergrado/manytop/blob/main/packaging/README.md) for the Rattle build, native tests, proof scope and distribution packages.

## License

ManyTop is available under the [MIT license](https://github.com/intergrado/manytop/blob/main/LICENSE). Binary distributions include `THIRD-PARTY-NOTICES.txt` and `RUST-STDLIB-NOTICES.html`.
