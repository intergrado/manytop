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
ln -s "$project/src/host_stats.rs" "$scratch/host_stats.rs"
for module in metrics process rates delta; do
    ln -s "$project/src/$module.rt" "$scratch/$module.rt"
done
ln -s "$project/tests/delta_checks.rt" "$scratch/delta_checks.rt"
/bin/cp -f "$project/tests/host_stats.rt" "$scratch/main.rt"
cd "$scratch"
"$compiler" build --threads "${JOBS:-6}" --unproved --crate-name host_stats_test \
    --output host_stats_test --library-crates core,os,access,global,alloc,heap,std \
    "${crates[@]}" host_stats_test=main.rt,core,std

native=$(./host_stats_test)
probe=$(printf 'g\n' | sh "$project/src/probe.sh")
# Memory size and CPU count are stable across reads. Ticks and free memory change.
[[ $(awk '{ print $4, $6, NF }' <<< "$native") == $(awk '{ print $4, $6, NF }' <<< "$probe") ]]
printf 'Native host sampler and process delta tests passed\n'
