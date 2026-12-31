# ManyTop collector protocol 1

Run `manytop --collector` on the monitored host. Keep its stdin open for the duration of a session. The collector reads only on request, writes complete records to stdout and sends diagnostics to stderr. There is no background polling, configuration file, listening socket or need for elevated privileges.

## Requests

Commands are single ASCII characters terminated by LF or CRLF. They are processed in order. A last command before EOF can omit the line ending. Empty lines have no effect. Unknown commands or extra characters produce an error and end the session.

| Command | Response |
| --- | --- |
| `g` | One `TT1` line of host counters. Does not enumerate processes. |
| `p` | A full process snapshot. Replaces the process baseline. |
| `d` | A snapshot with references to unchanged runs of rows. A request without a baseline returns a full snapshot. |
| `x` | Release the process baseline and reset device sampling. No output. |
| `q` | Exit. Closing stdin also ends the session. |

A plain session starts silently when piped. `manytop --collector --protocol` prints `rackfinch/1` and exits. ManyTop keeps that identifier for compatibility with Rackfinch collectors and consoles. `manytop --collector --once` is equivalent to sending one `g` and ending the session.

## Host records

```text
TT1 total idle memory_kib available_kib cpu_count [core_total core_idle]...
```

Fields are space-separated unsigned decimal counters. Total ticks include busy and inactive time. The unit is consistent within a host's series and may differ between operating systems. The aggregate covers all CPUs. Individual pairs follow the first 128 logical CPUs in the order reported by the OS.

| System | CPU source | Memory source |
| --- | --- | --- |
| Linux | `/proc/stat`, with idle and I/O wait counted as inactive | `/proc/meminfo` with `MemAvailable` or a compatibility estimate |
| macOS | Mach per-processor CPU load counters | Physical RAM minus nonpurgeable internal, wired and compressed pages |
| Windows | Processor performance counters, with idle already included in kernel time | Available and total physical memory from `GlobalMemoryStatusEx` |

Compute host utilization across two compatible readings by dividing the change in active ticks by the change in total ticks. Discard the baseline if CPU count changes, counters decrease, total time stalls or the inactive delta exceeds the total delta. Memory usage is total minus available. The [Linux procfs guide](https://docs.kernel.org/filesystems/proc.html) describes the underlying counters.

### CPU model and frequency

Run `manytop --collector --hardware` to opt into extended host replies. Each `g` appends the following fields to the same line after all the per-CPU pairs.

```text
CPU frequency_mhz model name
```

Frequency is a whole number from 1 to 100000 MHz, or 0 if unavailable. The rest of the line is the processor name, up to 96 printable ASCII bytes. It can contain spaces or be empty. The console hides any rated clock embedded in the model name. The original `--collector` and `--collector --once` formats stay unchanged.

| Platform | How the collector obtains a single clock for the host |
| --- | --- |
| Linux | Mean of valid `cpu MHz` readings in `/proc/cpuinfo`. The native collector can also average per-CPU [CPUFreq](https://docs.kernel.org/admin-guide/pm/cpufreq.html) readings. Some drivers report the requested speed through `scaling_cur_freq`. |
| macOS | Mean over active core time between samples. Apple silicon uses time in each frequency state. Intel uses actual and reference cycle counters. The first reading sets a baseline. The optional IOReport interface is private and can vary by hardware or system version. |
| Windows | The system's Processor Performance counter relative to nominal MHz, including boost. During warm-up or if the counter is unavailable, the collector uses the mean current MHz reported by the power API. |

An unavailable clock leaves utilization, memory and process sampling intact. The console displays `-- GHz` for missing or stale clocks. Older collectors omit the entire extension.

## Fan and GPU readings

With `--hardware`, each `p` or `d` reply starts with a single optional `TS1` line before the process snapshot. The console displays the readings when the snapshot ends. Closing the pane discards in-flight readings. The grid only sends `g`, which never reads these devices. Plain `--collector` sessions have no additional lines. Older consoles ignore the new record, and older collectors simply omit it.

```text
TS1 G,37,8,1024,4096,0,V,Example GPU|F,1200,CPU|F,0,Case
TS1 G,11,-,156,-,-,S,Integrated GPU
TS1 -
```

A vertical bar separates devices. The first example shows a GPU busy 37% of the time with 8% memory activity and 1,024 of 4,096 MiB allocated (25%). Its fan target is 0%. The CPU fan is turning at 1,200 RPM and the case fan reads zero. A dash indicates missing data. `TS1 -` means no readings were available.

| Record | Fields, in order |
| --- | --- |
| `F` | RPM, channel name. The suffix `tgt` identifies an NVIDIA target. |
| `G` | GPU busy %, memory busy %, used MiB, total MiB, fan target %, memory kind (`V` for video or `S` for shared), GPU name |

Each line accepts up to 2,048 bytes, eight GPUs and 16 fans. Labels are 1–32 printable ASCII bytes without commas or vertical bars. Percentages are whole numbers from 0 to 100. Bad sensor data makes this sample unavailable without invalidating the host or process records.

| Platform | Read-only sources and limitations |
| --- | --- |
| Linux | [hwmon](https://docs.kernel.org/hwmon/sysfs-interface.html) supplies fan RPM. DRM exposes device-dependent counters, including [AMDGPU activity](https://docs.kernel.org/gpu/amdgpu/thermal.html). With the proprietary NVIDIA driver, the collector runs the optional [nvidia-smi](https://docs.nvidia.com/deploy/nvidia-smi/index.html) at `/usr/bin/nvidia-smi` directly, with a 500 ms timeout and a 4 KiB output limit. NVIDIA memory activity measures time spent accessing memory. Fan percentage is a target and can be unavailable independently of RPM. |
| macOS | The collector reads AppleSMC fan tachometers and IOAccelerator performance statistics through IOKit. Apple silicon can report GPU memory in use without a dedicated VRAM capacity. Sleeping devices and fanless machines may lack counters. |
| Windows | PDH supplies GPU engine activity and adapter memory use. ManyTop sums contributions on each engine and displays the busiest one after two samples. WDDM provides adapter names, memory capacity and fan speeds where supported. |

### Motherboard fan labels

On Linux the collector reads `board_vendor` and `board_name` from `/sys/class/dmi/id` when polling details. Only the resolved label and RPM travel over SSH. A [built-in profile](../src/fan_boards.rt) matches the full vendor and board name (ignoring ASCII case), the exact hwmon chip name and the one-based `fanN_input` number. It maps the connector on the board, which may be wired to a fan, pump or hub. It cannot determine what is plugged in.

| DMI board (ASRock) | Chip | Linux channels in order, starting at 1 |
| --- | --- | --- |
| X870E Taichi and X870E Taichi Lite | nct6799 | Chassis Fan 1, CPU Fan 1, CPU Fan 2, AIO Pump, Chassis Fan 2 |
| X870E Taichi and X870E Taichi Lite | nct6686 | Water Pump, Chassis Fan 3, Chassis Fan 4 |

The [Taichi channel measurements](https://github.com/Fred78290/nct6687d/issues/155#issuecomment-4472474628) and the [board mapping discussion for both variants](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/issues/2639) document the header assignments. Add a profile only with evidence for the specific model, chip and channel. Preserve gaps, keep unused inputs in place and test both matching and similar unsupported models. The same chip can be wired differently on another board.

On a miss, the collector prefers the kernel's `fanN_label` and otherwise emits the chip name and channel, such as `nct6796 #2`. It never infers header names from fan speed. The console applies [host-specific aliases](../README.md#fan-labels) to these full labels before fitting them to the screen. The collector does not read the dashboard's config file.

For example, to inspect a remote Linux host's original labels and RPM values from a POSIX shell, run the following command.

```sh
printf 'p\nq\n' | ssh -T workstation 'manytop --collector --hardware' | grep '^TS1 '
```

### Optional fan sources

**Linux.** Check `/sys/class/hwmon/hwmon*/fan*_input` on the monitored host. These files contain tachometer readings that ManyTop can read as a normal user. If none are available, check the exact motherboard or workstation model before selecting a kernel driver. Examples include [nct6775](https://docs.kernel.org/hwmon/nct6775.html) for compatible Nuvoton controllers and [hp-wmi-sensors](https://docs.kernel.org/hwmon/hp-wmi-sensors.html) for HP firmware that publishes numeric sensors. ManyTop never loads modules or writes to the controller.

**NVIDIA on Linux.** The static executable uses an embedded [Python helper](../src/nvidia_fans.py) to call the driver's [NVML](https://docs.nvidia.com/deploy/nvml-api/) library through `ctypes`. It runs `/usr/bin/python3 -I -S -B` with the embedded code only when `nvidia-smi` reports GPUs in details. This separate query has a 500 ms timeout and a 4 KiB output limit. It needs no Python packages. The Rattle collector matches driver indices to the on-screen GPU numbers, then adds a channel for each successful `nvmlDeviceGetFanSpeedRPM` reading. For example, `F,0,GPU1.2 tgt` reports a target of zero RPM for the second fan on the first displayed GPU. These targets cannot confirm physical rotation. If the optional helper or the RPM API is unavailable, the other readings still work.

**Windows.** If [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) already reports the desired speeds and serves its local `/metrics` endpoint, set `MANYTOP_LHM_PORT` to that port in the collector's environment. For example, to test port 8085 in a local PowerShell window, run the following commands.

```powershell
$env:MANYTOP_LHM_PORT = "8085"
manytop --local
```

Open details with **Enter**. For a remote machine, the variable must be visible to its SSH login. Keep the provider restricted to the local machine. ManyTop never starts a server or installs drivers. Without the variable it makes no HTTP requests. It accepts only ports 1–65535 on `127.0.0.1`, no redirects or authentication, and a response with a declared length up to 1 MiB. A failed or slow query leaves native GPU readings intact. Only fan RPM metrics are imported. A provider with no fan sensors cannot supply a reading.

## Process records

```text
TP1 uptime_centiseconds ticks_per_second bytes_per_page
TPR pid start_ticks cpu_ticks resident_pages threads state name
TPK offset length
TPE
```

A snapshot starts with one `TP1` header and ends with `TPE`. Between them, the collector can emit any number of rows up to 16,384 after expansion. A full snapshot contains only `TPR` rows. Use the units from the header for every snapshot. On Linux they come from [sysconf](https://man7.org/linux/man-pages/man3/sysconf.3.html) and the reference clock is [host uptime](https://man7.org/linux/man-pages/man5/proc_uptime.5.html). Windows and macOS normalize CPU time to microseconds (1,000,000 ticks per second) and resident memory to KiB (1,024 bytes per unit). Their uptime clock is monotonic. The start field identifies one process lifetime and has no shared epoch across machines.

Each `TPR` uses cumulative user plus kernel CPU time for that process. Linux reads [process stat records](https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html), macOS uses libproc and Windows reads process times and working sets. Windows uses `A` for active processes, since scheduling states belong to individual threads. Only the process name is sent, up to 64 bytes. Non-printable bytes and spaces become underscores. A row is skipped if its process disappears or cannot be read. Numeric counters are bounded to 2^53 − 1 for compatibility with the shell collector.

A `TPK` copies a contiguous run of identical `TPR` rows from the previous complete snapshot in **wire order**, before any sorting. Offsets start at zero. Lengths must be positive, in order, within the previous snapshot and non-overlapping. Expand each run in place. Rows omitted from the new list are gone. Use the complete reconstructed result as the next baseline. A `g` between process requests has no effect on that baseline.

For example, after a three-row snapshot, `TPK 1 2` reuses its second and third rows. If no other rows follow, the first process has disappeared. Compute CPU after expansion by matching both PID and start tick. One fully utilized logical CPU is 100%. A reused PID needs a fresh baseline.

`TPE truncated` marks a valid partial list when more than 16,384 processes were readable. `TPE error` indicates that process counters were unavailable and can appear on its own. Discard incomplete or invalid snapshots and request a full list on the next poll. The console keeps host metrics independent of process decoding.

## Console negotiation

The first remote command is `manytop --collector --hardware`. If an older collector rejects the flag with a usage message, the dashboard retries `manytop --collector`. Both commands work with POSIX shells, Windows Command Prompt and PowerShell. The dashboard sends `g` and accepts a valid `TT1` record as the first host sample. Native sessions need no launcher prefix. The parser accepts both LF and CRLF endings.

If that command is missing or incompatible, the console can reconnect using a fixed POSIX launcher. The launcher checks candidates on `PATH` and in `$HOME/.local/bin`, plus `/opt/homebrew/bin` and `/usr/local/bin` on macOS. It runs `--collector --protocol` with stdin disconnected to preserve the first request. The launcher announces `RF1 native` or `RF1 shell` and stays on that connection. The Linux shell probe supports `g` and `p` and stops at EOF. Use `--backend native` to require the native protocol and `--backend shell` to force the Linux probe.

The Linux x86-64 distribution starts its own local collector through `/proc/self/exe`. Other native builds run that same collector on a local worker thread. Neither path uses SSH, a local shell or a `PATH` lookup for local native sampling.
