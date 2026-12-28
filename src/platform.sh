# Shared by the build toolchain check and the SSH launcher.
rf_cpu_compatible() {
    [ -r /proc/cpuinfo ] || return 1
    while IFS= read -r line; do
        case "$line" in
            flags*)
                for flag in lm cx16 lahf_lm popcnt pni ssse3 sse4_1 sse4_2 \
                            avx avx2 bmi1 bmi2 f16c fma abm movbe xsave; do
                    case " $line " in *" $flag "*) ;; *) return 1 ;; esac
                done
                return 0 ;;
        esac
    done < /proc/cpuinfo
    return 1
}
