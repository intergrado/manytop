#!/bin/sh
set -eu

# Run from the repository root with rootless Podman and the amd64 images
# at the end of this script already pulled.
if [ "$#" -ne 2 ]; then
    printf 'Usage: %s OUTPUT_DIR VERSION\n' "$0" >&2
    exit 2
fi

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

output_dir=$(cd -- "$1" && pwd -P)
version=$2
rpm=rackfinch-$version-1.x86_64.rpm
deb=rackfinch_${version}-1_amd64.deb
arch=rackfinch-$version-1-x86_64.pkg.tar.zst
portable=rackfinch-$version-linux-x86_64.tar.gz

for path in ./rackfinch ./LICENSE "$output_dir/$rpm" "$output_dir/$deb" "$output_dir/$arch" "$output_dir/$portable"; do
    [ -f "$path" ] || fail "Missing file: $path"
done

[ "$(podman info --format '{{.Host.Security.Rootless}}')" = true ] || fail 'Rootless Podman is required.'
binary_hash=$(sha256sum < ./rackfinch)
license_hash=$(sha256sum < ./LICENSE)

container_id=
clean_up() {
    if [ -n "$container_id" ]; then
        podman rm --force --volumes "$container_id" >/dev/null
        container_id=
    fi
}
trap clean_up EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

verify_packages=$(cat <<'CONTAINER'
manager=$1
archive=$2
version=$3
binary_hash=$4
license_hash=$5
binary=/usr/bin/rackfinch
license=/usr/share/licenses/rackfinch/LICENSE

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

case "$manager" in
    dnf)
        dnf -y --disable-repo='*' --setopt=install_weak_deps=False install "$archive"
        installed=$(rpm -q --qf '%{VERSION}-%{RELEASE}' rackfinch)
        ;;
    apt)
        apt-get -y --no-install-recommends install "$archive"
        installed=$(dpkg-query -W -f='${Version}' rackfinch)
        ;;
    pacman)
        pacman --noconfirm -U "$archive"
        installed=$(pacman -Q rackfinch)
        installed=${installed#rackfinch }
        ;;
    tar)
        cd /tmp
        tar -xzf "$archive"
        dir=/tmp/rackfinch-$version-linux-x86_64
        binary=$dir/rackfinch
        license=$dir/LICENSE
        test -s "$dir/THIRD-PARTY-NOTICES.txt"
        test -s "$dir/RUST-STDLIB-NOTICES.html"
        ;;
esac
if [ "$manager" != tar ]; then
    [ "$installed" = "$version-1" ] || fail "Unexpected installed package version: $installed"
    test -s /usr/share/licenses/rackfinch/THIRD-PARTY-NOTICES.txt
    test -s /usr/share/licenses/rackfinch/RUST-STDLIB-NOTICES.html
fi

printf '%s  %s\n' "$binary_hash" "$binary" "$license_hash" "$license" | sha256sum -c
reported=$("$binary" --version)
[ "$reported" = "rackfinch $version" ] || fail "Unexpected executable version: $reported"
protocol=$("$binary" --collector --protocol)
[ "$protocol" = rackfinch/1 ] || fail "Unexpected collector protocol: $protocol"
sample=$("$binary" --collector --once)
case "$sample" in
    'TT1 '*) ;;
    *) fail "Unexpected collector sample: $sample" ;;
esac
demo=$("$binary" --demo --once)
printf '%s\n' "$demo" | grep -Fxq 'DEMO' || fail "Unexpected demo output: $demo"
report=$("$binary" --backend native --local --once)
case "$report" in
    'local  CPU '*native\)) ;;
    *) fail "Local sampling failed: $report" ;;
esac

case "$manager" in
    dnf) dnf -y --disable-repo='*' remove rackfinch ;;
    apt) apt-get -y purge rackfinch ;;
    pacman) pacman --noconfirm -R rackfinch ;;
    tar) exit 0 ;;
esac
[ ! -e "$binary" ] && [ ! -e "$license" ] || fail 'Package removal left the executable or license behind.'
CONTAINER
)

test_image() {
    image=$1
    manager=$2
    archive=$3
    printf '\nTesting %s in %s\n' "$archive" "$image"
    container_id=$(podman create --pull=never --platform=linux/amd64 --network=none --http-proxy=false \
        --entrypoint /bin/sh "$image" -ec "$verify_packages" sh "$manager" "/tmp/$archive" \
        "$version" "${binary_hash%% *}" "${license_hash%% *}")
    podman cp "$output_dir/$archive" "$container_id:/tmp/$archive"
    podman start --attach "$container_id" </dev/null
    clean_up
}

test_image docker.io/library/fedora:latest dnf "$rpm"
test_image docker.io/library/debian:stable-slim apt "$deb"
test_image docker.io/library/ubuntu:22.04 apt "$deb"
test_image docker.io/library/ubuntu:26.04 apt "$deb"
test_image docker.io/library/archlinux:latest pacman "$arch"
test_image docker.io/library/alpine:latest tar "$portable"

printf '\nPackage install, smoke and removal tests passed.\n'
