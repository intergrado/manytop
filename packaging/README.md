# Build and test a release

Start at the repository root. [Build from source](../README.md#build-from-source) describes the native Cargo build for Windows, Linux and macOS. Use an ordinary user account.

## Choosing a compiler

The [upstream Rattle compiler](https://github.com/anthropics/rattle/blob/main/rattle/README.md) targets Linux. Its [code generator assumes x86-64-v3](https://github.com/anthropics/rattle/blob/main/rattle/compiler/backend/codegen/optimizing/passes/README.md). Compiling on a newer machine alone will not make that code run on a pre-AVX2 CPU.

| Target | ManyTop build path |
| --- | --- |
| Linux x86-64 | Run `make` on a v3 host. The baseline dispatcher checks CPU features before entering Rattle. Both implementations use the same `src/os.rt` declarations. |
| Older x86-64 Linux | Use that same package, or run `cargo build --release --locked` locally for just the portable path. Avoid `target-cpu=native` when distributing to older CPUs. |
| Windows, macOS, Linux ARM and 32-bit Linux | Build with Cargo on the target or use the [native workflow](../.github/workflows/native.yml) and the distribution steps below. |

For compiler experiments, [Rattle MPE](https://github.com/punnerud/rattle-mpe) provides `rattle-mac hello.rt -o hello` on Apple silicon. [Qubitpage's Windows fork](https://github.com/qubitpage/rattle-windows) documents `.\build examples\hello.rt` in its Windows kit or `./build.sh examples/hello.rt` from x86-64 Linux. Its Windows target requires AVX2. These commands build the forks' examples. ManyTop releases use the pinned toolchain and the portable build above. Neither fork covers the full set of supported machines.

## Build the x86-64 Linux distribution

The distribution includes the Rattle runtime plus a baseline x86-64 build in one static executable. Use an x86-64-v3 Linux build host with Bash, GNU Make, GCC, GNU binutils, coreutils, curl, tar and Rust with the 2024 edition.

```sh
rustup target add x86_64-unknown-linux-musl
rustup component add rust-docs
make toolchain
make
./manytop --demo
make install
```

`make toolchain` fetches the [pinned Rattle compiler](https://github.com/Abreto/rattle-prebuilt/releases/tag/build-3237c1496), its upstream library and musl 1.2.6. It verifies checksums and builds the C runtime in `$XDG_CACHE_HOME/manytop` (normally `~/.cache/manytop`). Only the builder needs x86-64-v3.

## Test the application

On any native target run `cargo test --locked`, then `cargo build --release --locked` and `python3 -B tests/native.py target/release/manytop`. In Windows use `python -B tests/native.py target/release/manytop.exe`. The test measures CPU time against a controlled workload, starts local and simulated SSH sessions, and drives keyboard and mouse controls inside a private terminal. The Windows test creates an isolated console. On Linux or macOS, `make test-native` runs all three commands.

The following additional targets apply to the x86-64 Linux distribution.

| Command | Requirements and coverage |
| --- | --- |
| `make test` | Python 3, Bash, POSIX shell utilities and awk. Compiles all three samplers with Rattle, then runs sampling fixtures, a mock SSH command and real pseudoterminal tests. |
| `make test-ssh` | OpenSSH client and server binaries. Starts an isolated server on loopback with temporary keys, opens four sessions and interrupts one to check recovery. |
| `make test-portable` | Python 3 and `qemu-x86_64`. Runs the release executable with an emulated Westmere CPU, including the interactive dashboard, local sampling and incremental collector protocol. |
| `make benchmark` | The same tools as `make test-ssh`. Compares shell sampling, full native snapshots and incremental snapshots over loopback SSH. Rendering is excluded. |

The Rattle tests run deterministic sampler and console fixtures and exercise the threaded runtime with a live local collector. They also generate objects for the production macOS and Windows modules and check the imported symbols. Linux cannot run those OS calls. Native tests exercise the real system libraries, compare process CPU time with a controlled workload and verify console controls.

Run `make proof-inventory` for the fast manifest check and `make proof` for formal verification. The first verification downloads the pinned Bazel version and Rattle sources into the local cache. Allow time to build Rattle’s standard library and reserve 16 GiB of disk for the toolchain and cache. [Proof coverage](../proofs/README.md) describes the twelve contract libraries and four application checks, the properties checked and the unverified parts of the application. The executable links with `--unproved`. See [Rattle's limitations](https://github.com/anthropics/rattle/blob/main/rattle/README.md#limitations).

## Make the x86-64 Linux packages

`make package` creates the portable archive and its checksum in `dist/`. To build the RPM, DEB and Arch packages too, install `rpmbuild` and rootless Podman. The builder uses the host's `dpkg-deb` when available, otherwise it runs the Ubuntu image below. The Arch image provides `makepkg` and its tools.

```sh
podman pull docker.io/library/ubuntu:22.04
podman build --tag localhost/manytop-arch:latest \
  --file packaging/arch/Containerfile packaging/arch
make release
(cd dist && sha256sum --check SHA256SUMS)
```

One build produces a static executable containing both CPU paths. The release step rejects a dynamic loader or shared-library dependency, checks that the archive contains a byte-for-byte copy, then packages the same staged executable for each distribution. Stripping or rewriting the linked runtime image can break it.

The distribution packages install these files.

| Location | Contents |
| --- | --- |
| `/usr/bin/manytop` | Dashboard and collector |
| `/usr/share/doc/manytop/` | README, protocol reference and demo screenshots |
| `/usr/share/licenses/manytop/` | MIT license, third-party notices and Rust standard library notices |
| `/usr/share/bash-completion/completions/manytop` | Bash completion for bash-completion |
| `/usr/share/zsh/site-functions/_manytop` | Zsh completion on Fedora and Arch |
| `/usr/share/zsh/vendor-completions/_manytop` | Zsh completion on Debian and Ubuntu |
| `/usr/share/fish/vendor_completions.d/manytop.fish` | Fish completion |

Every portable archive includes a `completions/` directory with Bash, Zsh, Fish, PowerShell, Nushell and Elvish scripts. The executable can print each script, for example `manytop --completions powershell`.

The build writes four archives and `SHA256SUMS` to `dist/`. The packages are unsigned. The RPM and DEB recommend the SSH client. The Arch package lists it as optional.

Run `python3 -B tests/shell_completions.py ./manytop` to exercise Bash, Zsh and Fish. Run `python3 -B tests/other_shells.py ./manytop` with `pwsh`, `nu` (0.118+) and `elvish` on the path, or select individual shells with `--shell powershell`, `--shell nushell` or `--shell elvish`. These checks use private shell sessions and temporary SSH aliases.

## Test package installation

Pull the following images once. The test containers run offline and are removed after the checks.

```sh
podman pull docker.io/library/fedora:latest
podman pull docker.io/library/debian:stable-slim
podman pull docker.io/library/ubuntu:22.04
podman pull docker.io/library/ubuntu:26.04
podman pull docker.io/library/archlinux:latest
podman pull docker.io/library/alpine:latest
make test-packages
```

This rebuilds the release, installs via DNF, APT and pacman, and extracts the portable archive on Alpine. Each test checks the installed binary and license hashes, bundled notices, version, local CPU and memory report, demo and collector protocol. It also compares each installed completion script with the executable's output. Package tests then remove ManyTop and check that the executable, license and scripts are gone. Run `tests/packages.sh dist 0.14.0` to test the existing artifacts without rebuilding.

## Build the complete release

Run the [native build](https://github.com/intergrado/manytop/actions/workflows/native.yml) manually at the release commit. Its GitHub token is read-only. This job compiles three Windows console executables with the static MSVC runtime, a static Linux ARM64 executable and a universal Mach-O executable. It tests the latter on both Intel and Apple Silicon Macs. Windows i686 runs under the x86 compatibility layer on 64-bit Windows. The Mac signature is ad hoc. The build neither notarizes files nor publishes a release.

```sh
gh workflow run native.yml --ref main
gh run list --workflow native.yml --limit 3
```

Choose the run ID for the commit being packaged. Check all jobs passed. From the same checkout on the Linux packaging host, use a fresh directory for those artifacts. Match the Rust compiler and standard library notices to the toolchain pinned in the workflow.

```sh
RUN_ID=123456789   # Replace with the successful run ID
gh run download "$RUN_ID" --dir "build/native-$RUN_ID"
rustup target add i686-unknown-linux-musl armv7-unknown-linux-musleabihf
make release-all NATIVE_DIR="build/native-$RUN_ID"
(cd dist && sha256sum --check SHA256SUMS)
```

The builder uses Cargo and the Rust toolchain's linker to cross-compile both 32-bit Linux ports. It checks each Windows PE CPU and console subsystem, both Mach-O slices, and each static Linux ELF architecture. The source and release toolchain should use Python 3.10 or later. Package validation requires `ar`, `rpm2cpio`, `cpio`, `xz` and `zstd` as well as the x86-64 packaging tools. The output manifest lists 20 archives. Use those exact names and `SHA256SUMS` for a release.

| Platform | Output |
| --- | --- |
| Linux x86-64, ARM64, i686, ARMv7 hard-float | One static binary per CPU, each in RPM, DEB, Arch and tar.gz formats |
| Windows x64, ARM64, x86 | One ZIP per CPU |
| macOS Intel and Apple Silicon | One universal tar.gz |

`tests/package-arch.sh STAGE dist VERSION ARCH` checks the package metadata and SHA-256 of every staged file in all three Linux formats. Use `build/stage` for x86-64 and `build/stage-ARCH` for `aarch64`, `i686` and `armv7hf`. For an execution check on another Linux CPU, pass a user-mode emulator to the same runtime tests.

```sh
python3 -B tests/native.py build/stage-aarch64/usr/bin/manytop --runner qemu-aarch64
python3 -B tests/native.py build/stage-i686/usr/bin/manytop --runner qemu-i386
python3 -B tests/native.py build/stage-armv7hf/usr/bin/manytop --runner qemu-arm
```

## Build settings

- `make install` defaults to `PREFIX=$HOME/.local` and `DATADIR=$(PREFIX)/share`. Set `PREFIX` to change the destination, or `DESTDIR` to stage a filesystem tree. Completions use `DATADIR` with the Bash, Zsh `site-functions` and Fish paths above. For a user install, include `$HOME/.local/share/zsh/site-functions` in Zsh's `fpath` before `compinit`.
- `make toolchain` verifies the pinned downloads and [independently reproduced compiler hash](https://github.com/anthropics/rattle/issues/13). Set `RATTLE` and `RATTLE_LIB` to select a local compiler and its `rattle/library` directory. The matching `LICENSE` and `NOTICE` must sit beside `library`. Run `make clean` after changing toolchains.
- The Rust standard library notices come from the matching `rust-docs` component. Set `RUST_STD_NOTICES` to its `COPYRIGHT-library.html` if installed outside the Rust sysroot.
- `SOURCE_DATE_EPOCH` defaults to the current commit's timestamp in seconds, or 1 outside Git. To repeat a package build, reuse the same input files, timestamp and tool versions. Select local builder images through `MANYTOP_ARCH_IMAGE` and `MANYTOP_DEB_IMAGE`. The Arch container uses a fixed working directory for its build metadata.
