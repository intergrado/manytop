# ManyTop proof coverage

Rattle checks **385 of 439 named production functions (87.7%)**. There are two different kinds of evidence.

| Guarantee | Functions | Share |
| --- | ---: | ---: |
| Totality and explicit postconditions | 184 | 41.9% |
| Additional functions checked for safety | 201 | 45.8% |
| Outside the current proof | 54 | 12.3% |

The totality checks show that the modeled computation terminates, cannot panic and meets its written postcondition. Some postconditions specify an exact result, others bound a value or describe a state change. A safety proof checks the language's safety obligations, including ordinary arithmetic, indexing and call preconditions. It can allow a panic, nontermination, I/O or a wrong result. The application proofs assume the declared contracts at the platform boundary.

The counts cover function definitions and methods under `src/*.rt` across all supported platforms. A function used on multiple systems counts once. The inventory excludes foreign declarations, generated functions and test modules. The percentage measures functions, not lines, paths or features. The previous release tracked only total contracts, so its comparable figure was 102 of 369.

## Reproduce the checks

On an x86-64-v3 Linux build host with the [build prerequisites](../packaging/README.md), run the following from the repository root.

```sh
tools/fetch-rattle
make proof-inventory
make proof
```

The inventory checks the manifest only. The proof command builds the theorem and typing artifacts for all targets, including their standard library dependencies. The first run downloads pinned sources and Bazel, and takes substantially longer than a cached run. Reserve at least 16 GiB of RAM and 16 GiB of free disk for the toolchain and cache. Use `PROOF_JOBS=1 make proof` to serialize the heavy build steps on smaller machines.

## What is proved

The standalone libraries contain 166 total functions. The other 18 total functions are checked alongside the surrounding application. Examples include the input decoder, tile geometry, CPU and memory point selection, and polling interval updates.

| Library | Functions | Examples |
| --- | ---: | --- |
| [controls](../src/controls.rt) | 6 | Request framing, coordinates and bounded input writes |
| [display_math](../src/display_math.rt) | 33 | Clipping, navigation, grid placement, time interpolation, Braille dots and scaling |
| [drawing](../src/drawing.rt) | 5 | Viewport bounds, process pagination, demo wave and CPU share calculations |
| [interaction](../src/interaction.rt) | 14 | Mouse reports, escape sequences, click selection, keyboard actions and back navigation |
| [options](../src/options.rt) | 7 | Local host recognition, DNS root dots, output and collector choices |
| [platform_rules](../src/platform_rules.rt) | 20 | Native record parsing, counter conversion, frequency validation, model cleanup and memory rounding |
| [proc_rules](../src/proc_rules.rt) | 19 | PID reuse, process usage, exact row identity and delta bounds |
| [rates](../src/rates.rt) | 4 | Counter sums, rounded utilization and process copy ranges |
| [sampling](../src/sampling.rt) | 16 | Integer conversions of platform time, CPU, memory and frequency counters |
| [schedule](../src/schedule.rt) | 9 | Deadlines, backoff, timeout and refresh bounds |
| [stream](../src/stream.rt) | 18 | Collector mode, host records, process snapshots and feed transitions using other proved libraries |
| [wire](../src/wire.rt) | 15 | Decimal interpretation, SSH syntax, ASCII policy, reply classification and exact buffer transfers |

Four additional library checks cover how these functions are used.

- **Linux** checks the Rattle entry point, dashboard, SSH and sampling code together with the actual POSIX import declarations.
- **Windows** checks the shared application, portable runtime, Win32 counter consumers and console logic. The console proof checks buffer lengths, flags and handle guards at nine Kernel32 calls.
- **macOS** checks the shared application, portable runtime, counter consumers, process records and frequency calculations with typed Darwin imports.
- **Unix terminal** checks the portable terminal policy, notifications, suspend and restore logic using a Linux model of terminal fields and constants.

The [build plan](../tools/proof_plan.py) stages production modules directly, replaces inline module declarations with references to the corresponding proved libraries, and selects the target adapters. The portable builds have Rust entry points. The checks use [typed interfaces](boundaries/) in place of unavailable platform operations. Their results are unconstrained apart from the declared types and contracts. These interfaces are outside the coverage count. The Linux proof includes its entry-point body. No application module is listed as unproved in a proof target.

## What remains outside

| Source | Functions | Boundary |
| --- | ---: | --- |
| [windows_api.rt](../src/windows_api.rt) | 17 | Registry, processor groups, performance queries and process handles |
| [macos_api.rt](../src/macos_api.rt) and [macos_frequency.rt](../src/macos_frequency.rt) | 18 | Mach allocations, libproc, CoreFoundation ownership and dynamic IOReport calls |
| [unix_calls.rt](../src/unix_calls.rt) | 9 | Raw descriptors, terminal structures, clocks and signals |
| [portable_buffers.rt](../src/portable_buffers.rt) | 4 | Baseline compiler's pointer and length adapters |
| [win_event_api.rt](../src/win_event_api.rt) | 4 | Creating, borrowing, signaling and closing the Windows event |
| [tls.rt](../src/tls.rt) | 2 | Thread-local session storage and timer |

These are library-level proofs under Rattle's model. They do not prove OS behavior, SSH transport, resource availability, thread scheduling, raw ABI layouts, or the native Rust and C portions. They do not establish that the portable compiler translation preserves every property. The shipped executable still links with `--unproved` and has no end-to-end verdict. See the [upstream threat model](https://github.com/anthropics/rattle/blob/main/rattle/docs/THREAT_MODEL_DETAILS.md).

## Changing a proof

1. Keep total contracts in a pure module where practical. Add a `#[total]` annotation and a substantive multiline `ensures` block per function. For a module with both kinds of contract, register it in `MIXED` in [the checker](../tools/proofs.py). Never assume a property of a platform return value just to close a proof.
2. Place specifications and invariants under `proofs/<module>/specs/` and `proofs/<module>/proofs/`. See the [decimal parser](wire/specs/Lib.antt) and its [loop invariants](wire/proofs/Invariants.antt). The default proof tactic is in [Lib.antt](Lib.antt). Declare dependencies in the build plan.
3. Review `make proof-inventory`. For intentional changes run `python3 -B tools/proofs.py --record` and inspect the [manifest diff](coverage.txt). This records contract digests, imported interfaces and source counts. It does not prove any code.
4. Run `make proof` and `make test`. [CI](../.github/workflows/proofs.yml) checks against the base commit and rejects lost functions or a downgrade from totality to safety. A deliberate rename needs an explicit migration. Contract digests make specification changes visible in review. Reviewers must still assess their strength.
