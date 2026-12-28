# Shared by the build toolchain check and the SSH launcher.
rf_cpu_has() {
    [ -r /proc/cpuinfo ] || return 1
    while IFS= read -r line; do
        case "$line" in
            flags*)
                for flag do
                    case " $line " in *" $flag "*) ;; *) return 1 ;; esac
                done
                return 0 ;;
        esac
    done < /proc/cpuinfo
    return 1
}

# Only the build-time Rattle compiler requires v3. Both modes in the
# installed executable select a compatible implementation at startup.
rf_cpu_compatible() {
    rf_cpu_has lm cx16 lahf_lm popcnt pni ssse3 sse4_1 sse4_2 \
        avx avx2 bmi1 bmi2 f16c fma abm movbe xsave
}

rf_collector_compatible() {
    case "$(uname -sm 2>/dev/null)" in
        'Linux x86_64') rf_cpu_has lm sse2 ;;
        'Linux i686') rf_cpu_has sse2 ;;
        'Linux aarch64'|'Linux arm64'|'Linux armv7l'|'Linux armv8l') return 0 ;;
        'Darwin arm64'|'Darwin x86_64') return 0 ;;
        *) return 1 ;;
    esac
}
