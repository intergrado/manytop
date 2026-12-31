#!/usr/bin/env bash
# Check the production FFI as well as the deterministic host-stats fixture.
# Stop before linking, since Rattle's Linux linker cannot load Windows DLLs.
set -euo pipefail
cd "$(dirname "$0")/.."
source tools/rattle-source
compiler=${RATTLE:-$dest/rattle}
mkdir -p "$base"
scratch=$(mktemp -d "$base/win-api.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
for module in sensors win_fans win_sensors interaction platform_rules stream proc_rules sampling schedule wire sampler windows windows_api win_input win_console_api win_event_api win_kernel_api counters records rates process metrics cpu; do
    ln -s "$PWD/src/$module.rt" "$scratch/$module.rt"
done
/bin/cp -f tests/fixtures/win_api.rt "$scratch/main.rt"
opts=(--threads "${JOBS:-6}" --crate-name win_api --library-crates core,os,access,global,alloc,heap,std)
"$compiler" bodies "${opts[@]}" --tests \
    --interface build/std/core.rti --codegen-interface build/std/core.rtc \
    --interface build/std/std.rti --codegen-interface build/std/std.rtc \
    --output "$scratch/api.rtb" "$scratch/main.rt"
"$compiler" object "${opts[@]}" "$scratch/api.rtb" \
    build/std/{core,os,access,global,alloc,heap,std}.rtg --output "$scratch/api.rts"
"$compiler" imports --crate-name win_api --output "$scratch/imports.o" \
    build/std/{core,os,access,global,alloc,heap,std}.rts "$scratch/api.rts"
nm -u "$scratch/imports.o" | awk '{print $NF}' > "$scratch/imports"
for symbol in D3DKMTCloseAdapter D3DKMTOpenAdapterFromLuid D3DKMTQueryAdapterInfo PdhGetFormattedCounterArrayW GetModuleHandleA GetProcAddress NtQuerySystemInformation GlobalMemoryStatusEx \
    GetActiveProcessorGroupCount GetActiveProcessorCount GetTickCount64 RegGetValueW \
    CallNtPowerInformation PdhOpenQueryW PdhAddEnglishCounterW PdhCollectQueryData \
    PdhGetFormattedCounterValue PdhCloseQuery CreateToolhelp32Snapshot Process32FirstW \
    Process32NextW GetLastError OpenProcess GetProcessTimes K32GetProcessMemoryInfo \
    GetExitCodeProcess CloseHandle GetComputerNameExW GetLocalTime GetStdHandle \
    GetConsoleScreenBufferInfo GetConsoleMode SetConsoleMode ReadConsoleInputW \
    CreateEventW SetEvent WaitForMultipleObjects; do
    grep -Fxq "$symbol" "$scratch/imports" || {
        echo "Missing Win32 import: $symbol" >&2
        exit 1
    }
done
echo 'Rattle Windows collector and console imports verified'
