# Build and test a release

Start at the repository root on x86-64-v3 Linux. Follow [Build from source](../README.md#build-from-source) first. Use an ordinary user account. Neither the build nor the package tests require root.

## Test the application

| Command | Requirements and coverage |
| --- | --- |
| `make test` | Python 3, Bash, POSIX shell utilities and awk. Runs sampling fixtures, a mock SSH command and real pseudoterminal tests. |
| `make test-ssh` | OpenSSH client and server binaries. Starts an isolated server on loopback with temporary keys, opens four sessions and interrupts one to check recovery. |
| `make test-portable` | Python 3 and `qemu-x86_64`. Runs the release executable with an emulated Westmere CPU, including the interactive dashboard, local sampling and incremental collector protocol. |
| `make benchmark` | The same tools as `make test-ssh`. Compares shell sampling, full native snapshots and incremental snapshots over loopback SSH. Rendering is excluded. |

`make proof` is optional. It downloads the pinned Bazel version and upstream proof sources into the local cache. Allow several minutes and several GiB for the first run. Rattle checks the two host percentage functions and the bounds for copying unchanged rows in [rates.rt](../src/rates.rt). The application links with `--unproved`. The remaining code, including timing, the POSIX adapter and SSH handling, is covered by tests. See [Rattle's limitations](https://github.com/anthropics/rattle/blob/main/rattle/README.md#limitations).

## Make the packages

`make package` creates the portable archive and its checksum in `dist/`. To build the RPM, DEB and Arch packages too, install `rpmbuild` and rootless Podman. The builder uses the host's `dpkg-deb` when available, otherwise it runs the Ubuntu image below. The Arch image provides `makepkg` and its tools.

```sh
podman pull docker.io/library/ubuntu:22.04
podman build --tag localhost/rackfinch-arch:latest \
  --file packaging/arch/Containerfile packaging/arch
make release
(cd dist && sha256sum --check SHA256SUMS)
```

One build produces a static executable containing both CPU paths. The release step rejects a dynamic loader or shared-library dependency, checks that the archive contains a byte-for-byte copy, then packages the same staged executable for each distribution. Stripping or rewriting the linked runtime image can break it.

The distribution packages install these files.

| Location | Contents |
| --- | --- |
| `/usr/bin/rackfinch` | Dashboard and collector |
| `/usr/share/doc/rackfinch/` | README, protocol reference and demo screenshots |
| `/usr/share/licenses/rackfinch/` | MIT license, third-party notices and Rust standard library notices |

The build writes four archives and `SHA256SUMS` to `dist/`. The packages are unsigned. The RPM and DEB recommend the SSH client. The Arch package lists it as optional.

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

This rebuilds the release, installs via DNF, APT and pacman, and extracts the portable archive on Alpine. Each test checks the installed binary and license hashes, bundled notices, version, local CPU and memory report, demo and collector protocol. Package tests also remove Rackfinch and check that its executable and license are gone. Run `tests/packages.sh dist 0.5.0` to test the existing artifacts without rebuilding.

## Build settings

- `make install` defaults to `PREFIX=$HOME/.local`. Set `PREFIX` to change the destination, or `DESTDIR` to stage a filesystem tree.
- `make toolchain` verifies the pinned downloads and [independently reproduced compiler hash](https://github.com/anthropics/rattle/issues/13). Set `RATTLE` and `RATTLE_LIB` to select a local compiler and its `rattle/library` directory. The matching `LICENSE` and `NOTICE` must sit beside `library`. Run `make clean` after changing toolchains.
- The Rust standard library notices come from the matching `rust-docs` component. Set `RUST_STD_NOTICES` to its `COPYRIGHT-library.html` if installed outside the Rust sysroot.
- `SOURCE_DATE_EPOCH` defaults to the current commit's timestamp in seconds, or 1 outside Git. To repeat a package build, reuse the same input files, timestamp and tool versions. Select local builder images through `RACKFINCH_ARCH_IMAGE` and `RACKFINCH_DEB_IMAGE`. The Arch container uses a fixed working directory for its build metadata.
