# Rackfinch collector protocol 1

Run `rackfinch --collector` on the monitored host. Keep its stdin open for the duration of a session. The collector reads only on request, writes complete records to stdout and sends diagnostics to stderr. There is no background polling, configuration file, listening socket or need for elevated privileges.

## Requests

Commands are single ASCII characters terminated by LF or CRLF. They are processed in order. A last command before EOF can omit the line ending. Empty lines have no effect. Unknown commands or extra characters produce an error and end the session.

| Command | Response |
| --- | --- |
| `g` | One `TT1` line of host counters. Does not enumerate processes. |
| `p` | A full process snapshot. Replaces the process baseline. |
| `d` | A snapshot with references to unchanged runs of rows. A request without a baseline returns a full snapshot. |
| `x` | Release the process baseline. No output. |
| `q` | Exit. Closing stdin also ends the session. |

A plain session starts silently when piped. `rackfinch --collector --protocol` prints `rackfinch/1` and exits. `rackfinch --collector --once` is equivalent to sending one `g` and ending the session.

## Host records

```text
TT1 total idle memory_kib available_kib cpu_count [core_total core_idle]...
```

Fields are space-separated unsigned decimal counters. Total ticks include user, nice, system, idle, I/O wait, IRQ, soft IRQ and steal. Inactive ticks include idle and I/O wait. Each CPU pair follows the same convention. The aggregate includes all CPUs. Individual pairs follow the first 128 online CPUs in the order reported by the kernel.

Compute host utilization across two compatible readings by dividing the change in active ticks by the change in total ticks. Discard the baseline if CPU count changes, counters decrease, total time stalls or the inactive delta exceeds the total delta. Memory usage is total minus available. The [Linux procfs guide](https://docs.kernel.org/filesystems/proc.html) describes the underlying counters.

## Process records

```text
TP1 uptime_centiseconds ticks_per_second bytes_per_page
TPR pid start_ticks cpu_ticks resident_pages threads state name
TPK offset length
TPE
```

A snapshot starts with one `TP1` header and ends with `TPE`. Between them, the collector can emit any number of rows up to 16,384 after expansion. A full snapshot contains only `TPR` rows. The collector gets the tick frequency and page size from [sysconf](https://man7.org/linux/man-pages/man3/sysconf.3.html). The time reference is [host uptime](https://man7.org/linux/man-pages/man5/proc_uptime.5.html).

Each `TPR` uses the process's own user plus system ticks from [proc_pid_stat](https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html), with no children added. The command field is the kernel name, up to 64 bytes. Non-printable bytes and spaces become underscores. A row is skipped if its process disappears or cannot be read. Numeric counters are bounded to 2^53 − 1 for compatibility with the shell collector.

A `TPK` copies a contiguous run of identical `TPR` rows from the previous complete snapshot in **wire order**, before any sorting. Offsets start at zero. Lengths must be positive, in order, within the previous snapshot and non-overlapping. Expand each run in place. Rows omitted from the new list are gone. Use the complete reconstructed result as the next baseline. A `g` between process requests has no effect on that baseline.

For example, after a three-row snapshot, `TPK 1 2` reuses its second and third rows. If no other rows follow, the first process has disappeared. Compute CPU after expansion by matching both PID and start tick. One fully utilized logical CPU is 100%. A reused PID needs a fresh baseline.

`TPE truncated` marks a valid partial list when more than 16,384 processes were readable. `TPE error` indicates that process counters were unavailable and can appear on its own. Discard incomplete or invalid snapshots and request a full list on the next poll. The console keeps host metrics independent of process decoding.

## Console negotiation

Over SSH the console sends a fixed, embedded shell command. It checks for baseline x86-64 and calls a candidate's `--collector --protocol` with stdin disconnected. A matching reply and a successful exit select the same binary in `--collector` mode. The launcher emits one `RF1 native` or `RF1 shell` line identifying the selected collector. Direct collector sessions have no such prefix. The shell fallback handles `g` and `p` requests and stops at EOF.

On x86-64-v3 hosts, Rackfinch runs the Rattle build. On older x86-64 hosts, a startup dispatcher selects a baseline build before running any v3 instructions. Both builds live in one statically linked executable, support the dashboard and collector, and return `rackfinch/1` for the protocol check. If the installed executable cannot load or declines the check, auto mode uses the shell probe.

The local console invokes its own executable through `/proc/self/exe`. No SSH, shell, or PATH lookup is needed for local native sampling.
