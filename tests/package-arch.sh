#!/usr/bin/env bash
# Verify all three packages on any Linux build host. No installation or
# execution of the target binary is required, even for cross-built packages.
set -euo pipefail
export LC_ALL=C

if [[ $# != 4 || ! ${3:-} =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    printf 'Usage: %s STAGING_DIR OUTPUT_DIR VERSION ARCH\n' "$0" >&2
    exit 2
fi

stage=$(realpath -e -- "$1")
dist=$(realpath -e -- "$2")
version=$3
target=$4

fail() { printf '%s\n' "$*" >&2; exit 1; }

case "$target" in
    x86_64)  rpm_cpu=x86_64;  deb_cpu=amd64; pkg_cpu=x86_64;  machine=X86-64 ;;
    aarch64) rpm_cpu=aarch64; deb_cpu=arm64; pkg_cpu=aarch64; machine=AArch64 ;;
    i686)    rpm_cpu=i686;    deb_cpu=i386;  pkg_cpu=i686;    machine='Intel 80386' ;;
    armv7hf) rpm_cpu=armv7hl; deb_cpu=armhf; pkg_cpu=armv7h;  machine=ARM ;;
    *) fail "Unknown architecture: $target" ;;
esac
header=$(readelf --file-header "$stage/usr/bin/manytop")
grep -Eq "^  Machine: +.*$machine$" <<< "$header" || fail "Staged executable does not target $target"
if [[ $target == armv7hf && $header != *'hard-float ABI'* ]]; then
    fail 'Expected ARM hard-float ABI'
fi

rpm="$dist/manytop-$version-1.$rpm_cpu.rpm"
deb="$dist/manytop_${version}-1_$deb_cpu.deb"
pkg="$dist/manytop-$version-1-$pkg_cpu.pkg.tar.zst"

metadata=$(rpm -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH} %{LICENSE}' "$rpm")
[[ $metadata == "manytop-$version-1.$rpm_cpu MIT" ]] || fail "Incorrect RPM metadata: $metadata"
control=$(ar p "$deb" control.tar.xz | tar -xJO -f - ./control)
for field in "Package: manytop" "Version: $version-1" "Architecture: $deb_cpu"; do
    grep -Fxq "$field" <<< "$control" || fail "Missing DEB field: $field"
done
info=$(tar -xOf "$pkg" .PKGINFO)
for field in "pkgname = manytop" "pkgver = $version-1" "arch = $pkg_cpu" "license = MIT"; do
    grep -Fxq "$field" <<< "$info" || fail "Missing Arch field: $field"
done

# Cache the decompressed archives for repeated reads. Only the exact files
# listed here are read and all archive data is written to stdout.
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
rpm2cpio "$rpm" > "$scratch/rpm.cpio"
ar p "$deb" data.tar.xz | xz -dc > "$scratch/deb.tar"
zstd -qd -c "$pkg" > "$scratch/arch.tar"
for path in usr/bin/manytop usr/share/licenses/manytop/{LICENSE,THIRD-PARTY-NOTICES.txt,RUST-STDLIB-NOTICES.html} \
    usr/share/{bash-completion/completions/manytop,zsh/site-functions/_manytop,fish/vendor_completions.d/manytop.fish} \
    usr/share/doc/manytop/{README.md,docs/collector.md,docs/preview.png,docs/details.png}; do
    expected=$(sha256sum < "$stage/$path")
    rpm_hash=$(cpio -i --quiet --to-stdout "./$path" < "$scratch/rpm.cpio" | sha256sum)
    deb_path=${path/zsh\/site-functions/zsh\/vendor-completions}
    deb_hash=$(tar -xOf "$scratch/deb.tar" "./$deb_path" | sha256sum)
    pkg_hash=$(tar -xOf "$scratch/arch.tar" "$path" | sha256sum)
    [[ $expected == "$rpm_hash" ]] || fail "RPM payload mismatch: $path"
    [[ $expected == "$deb_hash" ]] || fail "DEB payload mismatch: $path"
    [[ $expected == "$pkg_hash" ]] || fail "Arch payload mismatch: $path"
done
printf '%s package metadata and staged file hashes verified (RPM, DEB, Arch).\n' "$target"
