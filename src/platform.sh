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

# The compiler and console require v3. Collector negotiation only needs
# baseline x86-64, as the binary chooses its own compatible implementation.
rf_cpu_compatible() {
    rf_cpu_has lm cx16 lahf_lm popcnt pni ssse3 sse4_1 sse4_2 \
        avx avx2 bmi1 bmi2 f16c fma abm movbe xsave
}

rf_collector_compatible() {
    rf_cpu_has lm sse2
}
