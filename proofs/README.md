# ManyTop proof coverage

Run `tools/fetch-rattle` once on an x86-64-v3 Linux machine, then run `make proof` from the repository root. The check needs Bash, Python 3, Git, curl, tar and the build tools described in the [build guide](../packaging/README.md). The first run downloads the pinned Bazel and Rattle sources and builds the proof dependencies. Allow several minutes and several GiB of local cache space.

## What is checked

The compiler checks seven independent libraries. Each uses the production `.rt` file as its entire source. Every function in these libraries has a `#[total]` contract and an explicit `ensures` clause. The checker verifies termination, freedom from panics and the specified result for the modeled inputs. No application-specific axioms or caller preconditions are needed.

| Production source | Functions | Examples of guarantees |
| --- | ---: | --- |
| [rates](../src/rates.rt) | 4 | Counter sums fit the wire format, percentage rounding is exact, delta copy ranges fit the previous snapshot and remaining capacity. |
| [wire](../src/wire.rt) | 15 | Decimal interpretation, bounds before narrowing, all six required TT1 header fields, SSH destination syntax, reply classification and exact byte transfers. |
| [proc_rules](../src/proc_rules.rt) | 19 | A recycled PID cannot inherit CPU usage. Copy decisions require identical row text. Invalid batches cannot produce a commit decision. |
| [sampling](../src/sampling.rt) | 16 | Integer frequency, time and memory conversions, valid core layouts and counter ranges for Linux, macOS and Windows. |
| [schedule](../src/schedule.rt) | 9 | Deadline saturation, refresh bounds, exponential retry limits, initial process sampling and timeout choices. |
| [controls](../src/controls.rt) | 6 | Single-command framing, coordinate conversion, bounded writes into the input buffer and escape timeout decisions. |
| [display_math](../src/display_math.rt) | 33 | Grid placement, clipping, navigation, chart interpolation, Braille dots, colors and utilization meters. |

The decimal, printable-text and destination loops have [mathematical definitions](wire/specs/Lib.antt) and [loop invariants](wire/proofs/Invariants.antt). The [process proof](proc_rules/proofs/Lib.antt) connects the text comparison to byte equality. The other obligations use Rattle's checked default tactic.

## Scope and limits

The inventory counts named function definitions under `src/*.rt` across all supported platforms, including methods and private helpers. It excludes foreign declarations and test modules. This is a source count. It gives the same weight to a small conversion and a large event loop.

The theorem applies to each library in isolation. For example, the header proof starts with six byte slices. It does not prove that the caller split a complete SSH stream correctly. Likewise, a proven sort key does not verify the sorting implementation or the table refresh logic. Memory allocation, OS and SSH behavior, FFI, thread interleavings, parts of floating-point sampling and the full renderer remain outside this check. The executable links with `--unproved`. Neither the linked application nor the Rust-compiled portable targets have an end-to-end theorem. Keep running the [integration tests](../packaging/README.md).

## Changing a proof

1. Keep a pure production module independent of platform and I/O dependencies. Write a totality annotation and a substantive postcondition on each function. Use the same multi-line contract format as [rates.rt](../src/rates.rt). Make sure the application and its tests use that source.
2. Add any custom AnTT specifications and proofs under `proofs/<module>/specs/` and `proofs/<module>/proofs/`. The generated crate name is `manytop_<module>`. The default [Lib.antt](Lib.antt) is used unless the module supplies its own.
3. Run `make proof-inventory`. Review changes to the contracts, mathematical definitions and function count. To record intentional changes, run `python3 -B tools/proofs.py --record` and inspect the [manifest](coverage.txt) diff. This command records signatures only.
4. Run `make proof` and `make test`. The proof job checks that Rattle produced nonempty theorem and typing artifacts for each byte-identical production file. A changed implementation must still satisfy its contract even if the manifest did not change.

[CI](../.github/workflows/proofs.yml) checks the manifest, compares proved function names with the base commit and runs the prover. Removing a protected name fails even after regenerating the manifest. A deliberate rename needs an explicit migration of the comparison. Contract digests make specification changes visible in review. Reviewers must still assess whether a changed specification is strong enough.
