#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
project=$PWD
source tools/rattle-source
compiler=$(realpath "${RATTLE:-$dest/rattle}")
mkdir -p "$base"
scratch=$(mktemp -d "$base/runtime.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT

crates=()
for crate in core os access global alloc heap std; do
    crates+=("$crate=$project/build/std/$crate.rti")
done
for module in tls platform_rules stream schedule controls proc_rules sampling wire runtime collector cpu delta host_stats process_stats linux_cpu rates records stdio; do
    ln -s "$project/src/$module.rt" "$scratch/$module.rt"
done
/bin/cp -f "$project/tests/runtime.rt" "$scratch/main.rt"
cd "$scratch"
"$compiler" build --threads "${JOBS:-6}" --unproved --crate-name runtime_test \
    --output runtime_test --library-crates core,os,access,global,alloc,heap,std \
    "${crates[@]}" runtime_test=main.rt,core,std

./runtime_test
echo 'Rattle runtime tests passed'
