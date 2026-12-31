#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
project=$PWD
source tools/rattle-source
compiler=$(realpath "${RATTLE:-$dest/rattle}")
mkdir -p "$base"
scratch=$(mktemp -d "$base/host-stats.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT

crates=()
for crate in core os access global alloc heap std; do
    crates+=("$crate=$project/build/std/$crate.rti")
done
for module in sensors canvas plot table input layout drawing options win_event_api win_console_api interaction platform_rules stream controls display_math proc_rules sampling schedule wire host_stats cpu linux_cpu metrics process rates records delta counters macos windows win_input; do
    ln -s "$project/src/$module.rt" "$scratch/$module.rt"
done
# Compile both non-Linux samplers as plain Rattle, substituting only their
# operating-system bindings. Native runs exercise the real bindings too.
ln -s "$project/tests/fixtures/win_console_api.rt" "$scratch/win_kernel_api.rt"
for api in macos_api windows_api; do
    ln -s "$project/tests/fixtures/$api.rt" "$scratch/$api.rt"
done
for module in proc_rules sampling display_math protocol interaction platform_rules stream upgrade_display upgrade_os upgrade_stream; do
    ln -s "$project/tests/fixtures/$module.rt" "$scratch/${module}_checks.rt"
done
ln -s "$project/tests/fixtures/win_input.rt" "$scratch/win_input_checks.rt"
ln -s "$project/tests/delta_checks.rt" "$scratch/delta_checks.rt"
ln -s "$project/tests/fixtures/linux_cpu.rt" "$scratch/linux_cpu_checks.rt"
/bin/cp -f "$project/tests/host_stats.rt" "$scratch/main.rt"
cd "$scratch"
"$compiler" build --threads "${JOBS:-6}" --unproved --crate-name host_stats_test \
    --output host_stats_test --library-crates core,os,access,global,alloc,heap,std \
    "${crates[@]}" host_stats_test=main.rt,core,std

native=$(./host_stats_test)
probe=$(printf 'g\n' | sh "$project/src/probe.sh")
# Memory size and CPU count are stable across reads. Ticks and free memory change.
[[ $(awk '{ print $4, $6, NF }' <<< "$native") == $(awk '{ print $4, $6, NF }' <<< "${probe%% CPU *}") ]]
printf 'Rattle Linux, macOS and Windows sampler and process delta tests passed\n'
