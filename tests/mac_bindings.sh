#!/usr/bin/env bash
# The Linux compiler can emit code for Darwin imports, but cannot link the
# system frameworks. Native builds use libc's target-specific record layouts.
set -euo pipefail
cd "$(dirname "$0")/.."
project=$PWD
source tools/rattle-source
compiler=$(realpath "${RATTLE:-$dest/rattle}")
mkdir -p "$base"
scratch=$(mktemp -d "$base/mac-bindings.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
for module in sensors mac_sensors platform_rules stream proc_rules sampling schedule wire sampler counters records rates process metrics cpu stdio unix_calls unix_terminal macos macos_api macos_frequency; do
    ln -s "$project/src/$module.rt" "$scratch/$module.rt"
done
ln -s "$project/tests/fixtures/macos_native.rt" "$scratch/macos_native.rt"
ln -s "$project/tests/fixtures/unix_api.rt" "$scratch/unix_api.rt"
cd "$scratch"
ln -s "$project/tests/fixtures/mac_bindings.rt" main.rt
std=$project/build/std
opts=(--library-crates core,os,access,global,alloc,heap,std --threads "${JOBS:-6}" --crate-name macbindings)
"$compiler" bodies "${opts[@]}" --tests --interface "$std/core.rti" --codegen-interface "$std/core.rtc" \
    --interface "$std/std.rti" --codegen-interface "$std/std.rtc" main.rt --output mac.rtb
"$compiler" object "${opts[@]}" mac.rtb "$std"/{core,os,access,global,alloc,heap,std}.rtg --output mac.rts
"$compiler" imports --crate-name macbindings --output imports.o \
    "$std"/{core,os,access,global,alloc,heap,std}.rts mac.rts
nm -u imports.o > imports.txt
for symbol in IOConnectCallStructMethod IOServiceGetMatchingServices IORegistryEntrySearchCFProperty mach_host_self host_processor_info host_statistics64 vm_deallocate mach_port_deallocate \
              sysctlbyname mach_timebase_info mach_absolute_time proc_listallpids proc_pidinfo \
              IORegistryEntryFromPath CFRelease dlsym tcgetattr tcsetattr poll gethostname; do
    grep -qw "$symbol" imports.txt || { echo "Missing Darwin import: $symbol" >&2; exit 1; }
done
printf 'Rattle macOS sampler bindings compiled with Darwin imports\n'
