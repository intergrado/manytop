//! Use the same application modules for the Rattle image, its baseline CPU
//! path and the native ports. Adapt the annotations, library names and target ABI only.
//! The proof inputs and all executable statements stay in their .rt files.
use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;

const MODULES: &[&str] = &[
    "app",
    "canvas",
    "cli",
    "collector",
    "completion",
    "cpu",
    "controls",
    "interaction",
    "platform_rules",
    "stream",
    "display_math",
    "drawing",
    "options",
    "proc_rules",
    "sampling",
    "schedule",
    "wire",
    "delta",
    "demo",
    "fan_labels",
    "feed",
    "input",
    "keys",
    "layout",
    "metrics",
    "plot",
    "process",
    "rates",
    "records",
    "sensors",
    "devices",
    "table",
    "tile",
    "ui",
];

fn portable(input: &str) -> io::Result<String> {
    let mut result = String::new();
    let mut contract_indent = None;
    for line in input.lines() {
        let body = line.trim_start();
        let indent = line.len() - body.len();
        if let Some(depth) = contract_indent {
            if indent == depth && body == "}" {
                contract_indent = None;
            }
        } else if body.starts_with("requires {") && body.ends_with("};") {
            // A foreign declaration remains unsafe on the portable path.
            result.push_str(";\n");
        } else if body == "ensures {" {
            contract_indent = Some(indent);
        } else if !matches!(body, "#[unconfined]" | "#[total]" | "#[derive(Drop)]") {
            if let Some(traits) = line.strip_prefix("#[derive(Drop, ") {
                result.push_str("#[derive(");
                result.push_str(traits);
            } else if line.contains("-> impl ") && line.contains(" + Drop") {
                // Rattle requires an explicit bound to discard an opaque iterator.
                result.push_str(&line.replace(" + Drop", ""));
            } else {
                result.push_str(line);
            }
            result.push('\n');
        }
    }
    if contract_indent.is_some() {
        return Err(io::Error::other("unterminated Rattle ensures block"));
    }
    Ok(result)
}

fn main() -> io::Result<()> {
    // When run by tools/build, prepare a source tree for the static library
    // linked into the Linux x86-64 Rattle executable. Cargo sets OUT_DIR.
    let standalone = env::args_os().nth(1);
    let output = standalone
        .clone()
        .or_else(|| env::var_os("OUT_DIR"))
        .ok_or_else(|| io::Error::other("expected an output directory"))?;
    let out = PathBuf::from(output).canonicalize()?;
    fs::create_dir_all(&out)?;
    let mut modules = String::new();
    // The Rattle-linked static library always targets Linux. Cargo may be
    // cross-compiling, so choose the sampler for the target, not the builder.
    let system = if standalone.is_some() {
        String::from("linux")
    } else {
        env::var("CARGO_CFG_TARGET_OS").map_err(io::Error::other)?
    };
    let mut names = MODULES.to_vec();
    names.push("stdio");
    if system == "linux" {
        names.extend([
            "host_stats",
            "process_stats",
            "linux_cpu",
            "fan_boards",
            "linux_sensors",
        ]);
    } else if system == "macos" {
        names.extend([
            "sampler",
            "macos",
            "macos_api",
            "macos_frequency",
            "mac_sensors",
        ]);
    } else if system == "windows" {
        names.extend([
            "sampler",
            "windows",
            "windows_api",
            "win_sensors",
            "win_fans",
            "win_input",
            "win_console_api",
            "win_kernel_api",
            "win_event_api",
        ]);
        for lib in ["ntdll", "powrprof", "advapi32", "pdh", "kernel32", "gdi32"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    if standalone.is_none() {
        names.extend(["counters", "runtime", "tls"]);
        if system != "windows" {
            names.extend(["unix_terminal", "unix_calls"]);
        }
    } else {
        names.extend(["os", "portable_buffers"]);
        modules.push_str("use portable_buffers as buffers;\n");
        modules.push_str("use linux_cpu as platform;\n");
    }
    for name in names {
        let path = format!("src/{name}.rt");
        if standalone.is_none() {
            println!("cargo:rerun-if-changed={path}");
        }
        let target = out.join(format!("{name}.rs"));
        let mut source = portable(&fs::read_to_string(path)?)?;
        // Rattle has only the C ABI. Win32 uses stdcall on 32-bit x86,
        // including callbacks and function pointers resolved at run time.
        if matches!(name, "windows_api" | "win_kernel_api" | "win_sensors") {
            source = source.replace(r#"extern "C""#, r#"extern "system""#);
        }
        if matches!(name, "linux_cpu" | "macos" | "tls") {
            source = source.replace(" + Unconditional + Drop", "");
        }
        // Rattle distinguishes NaN-permitting IEEE arithmetic. In Rust
        // f64 already includes NaN and "as" provides the saturating cast.
        if name == "windows" {
            source = source
                .replace("use core::num::{MaybeNan, casts::FloatCast};", "")
                .replace("MaybeNan<f64>", "f64")
                .replace("MaybeNan::new", "")
                .replace("nominal.0.cast()", "nominal.0 as f64")
                .replace("(mhz + 0.5).cast()", "(mhz + 0.5) as u64");
        }
        // Rattle uses these loop labels as proof names. They have no
        // corresponding break or continue on the portable path.
        if name == "delta" {
            source = source
                .replace("'seek: while", "while")
                .replace("'compare: loop", "loop");
        }
        if name == "win_input" {
            source = source.replace("'emit: while", "while");
        }
        if name == "runtime" {
            source = source
                .replace("std::lang::rust::sync::mpsc", "std::sync::mpsc")
                .replace(
                    " + Unconditional + Send + Drop + 'static",
                    " + Send + 'static",
                )
                .replace(" + Send + Drop + 'static", " + Send + 'static");
        }
        fs::write(&target, source)?;
        if name == "counters" && system == "linux" {
            modules.push_str("#[cfg(test)]\n");
        }
        // Platform conversions are proved together, but a given build
        // only calls the functions that apply to its target.
        let visibility = if matches!(
            name,
            "sampling"
                | "proc_rules"
                | "wire"
                | "rates"
                | "interaction"
                | "platform_rules"
                | "stream"
        ) {
            "pub "
        } else {
            ""
        };
        modules.push_str(&format!("#[path = {target:?}]\n{visibility}mod {name};\n"));
    }
    if standalone.is_some() {
        fs::copy("src/nvidia_fans.py", out.join("nvidia_fans.py"))?;
        for name in ["portable", "scripts", "linux_nvidia"] {
            fs::copy(format!("src/{name}.rs"), out.join(format!("{name}.rs")))?;
        }
    } else {
        println!("cargo:rerun-if-changed=build.rs");
    }
    fs::write(out.join("modules.rs"), modules)?;
    Ok(())
}
