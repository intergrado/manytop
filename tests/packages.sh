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
rpm=manytop-$version-1.x86_64.rpm
deb=manytop_${version}-1_amd64.deb
arch=manytop-$version-1-x86_64.pkg.tar.zst
portable=manytop-$version-linux-x86_64.tar.gz

for path in ./manytop ./LICENSE "$output_dir/$rpm" "$output_dir/$deb" "$output_dir/$arch" "$output_dir/$portable"; do
    [ -f "$path" ] || fail "Missing file: $path"
done

[ "$(podman info --format '{{.Host.Security.Rootless}}')" = true ] || fail 'Rootless Podman is required.'
binary_hash=$(sha256sum < ./manytop)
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
binary=/usr/bin/manytop
license=/usr/share/licenses/manytop/LICENSE

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

check_completion() {
    [ -s "$2" ] || fail "Missing $1 completion: $2"
    "$binary" --completions "$1" > /tmp/generated-completion
    [ "$(sha256sum < "$2")" = "$(sha256sum < /tmp/generated-completion)" ] ||
        fail "Installed $1 completion differs from the executable"
}

case "$manager" in
    dnf)
        dnf -y --disable-repo='*' --setopt=install_weak_deps=False install "$archive"
        installed=$(rpm -q --qf '%{VERSION}-%{RELEASE}' manytop)
        ;;
    apt)
        apt-get -y --no-install-recommends install "$archive"
        installed=$(dpkg-query -W -f='${Version}' manytop)
        ;;
    pacman)
        pacman --noconfirm -U "$archive"
        installed=$(pacman -Q manytop)
        installed=${installed#manytop }
        ;;
    tar)
        cd /tmp
        tar -xzf "$archive"
        dir=/tmp/manytop-$version-linux-x86_64
        binary=$dir/manytop
        license=$dir/LICENSE
        test -s "$dir/THIRD-PARTY-NOTICES.txt"
        test -s "$dir/RUST-STDLIB-NOTICES.html"
        ;;
esac
if [ "$manager" = tar ]; then
    check_completion bash "$dir/completions/manytop.bash"
    check_completion zsh "$dir/completions/_manytop"
    check_completion fish "$dir/completions/manytop.fish"
    check_completion powershell "$dir/completions/manytop.ps1"
    check_completion nushell "$dir/completions/manytop.nu"
    check_completion elvish "$dir/completions/manytop.elv"
else
    [ "$installed" = "$version-1" ] || fail "Unexpected installed package version: $installed"
    test -s /usr/share/licenses/manytop/THIRD-PARTY-NOTICES.txt
    test -s /usr/share/licenses/manytop/RUST-STDLIB-NOTICES.html
    bash_file=/usr/share/bash-completion/completions/manytop
    fish_file=/usr/share/fish/vendor_completions.d/manytop.fish
    zsh_file=/usr/share/zsh/site-functions/_manytop
    if [ "$manager" = apt ]; then zsh_file=/usr/share/zsh/vendor-completions/_manytop; fi
    check_completion bash "$bash_file"
    check_completion zsh "$zsh_file"
    check_completion fish "$fish_file"
fi

printf '%s  %s\n' "$binary_hash" "$binary" "$license_hash" "$license" | sha256sum -c
reported=$("$binary" --version)
[ "$reported" = "manytop $version" ] || fail "Unexpected executable version: $reported"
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
    dnf) dnf -y --disable-repo='*' remove manytop ;;
    apt) apt-get -y purge manytop ;;
    pacman) pacman --noconfirm -R manytop ;;
    tar) exit 0 ;;
esac
[ ! -e "$binary" ] && [ ! -e "$license" ] || fail 'Package removal left the executable or license behind.'
for script in "$bash_file" "$zsh_file" "$fish_file"; do
    [ ! -e "$script" ] || fail "Package removal left $script behind"
done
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
