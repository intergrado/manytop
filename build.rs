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
    "display_math",
    "proc_rules",
    "sampling",
    "schedule",
    "wire",
    "delta",
    "demo",
    "feed",
    "input",
    "keys",
    "layout",
    "metrics",
    "plot",
    "process",
    "rates",
    "records",
    "table",
    "tile",
    "ui",
];

fn portable(input: &str) -> io::Result<String> {
    let mut result = String::new();
    let mut in_proof = false;
    for line in input.lines() {
        if in_proof {
            if line == "    }" {
                in_proof = false;
            }
        } else if line == "    ensures {" {
            in_proof = true;
        } else if !matches!(line, "#[unconfined]" | "#[total]" | "#[derive(Drop)]") {
            if let Some(traits) = line.strip_prefix("#[derive(Drop, ") {
                result.push_str("#[derive(");
                result.push_str(traits);
            } else if let Some(signature) = line.strip_suffix(" + Drop {")
                && signature.contains("-> impl ")
            {
                // Rattle requires an explicit bound to discard an opaque iterator.
                result.push_str(signature);
                result.push_str(" {");
            } else {
                result.push_str(line);
            }
            result.push('\n');
        }
    }
    if in_proof {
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
        names.extend(["host_stats", "process_stats", "linux_cpu"]);
    } else if system == "macos" {
        names.extend(["sampler", "macos", "macos_api", "macos_frequency"]);
    } else if system == "windows" {
        names.extend([
            "sampler",
            "windows",
            "windows_api",
            "win_input",
            "win_console_api",
        ]);
        for lib in ["ntdll", "powrprof", "advapi32", "pdh", "kernel32"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    if standalone.is_none() {
        names.extend(["counters", "runtime"]);
        if system != "windows" {
            names.push("unix_terminal");
        }
    } else {
        names.push("os");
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
        if matches!(name, "windows_api" | "win_console_api") {
            source = source.replace(r#"extern "C""#, r#"extern "system""#);
        }
        if name == "runtime" {
            source = source
                .replace("std::lang::rust::sync::mpsc", "std::sync::mpsc")
                .replace(" + Send + Drop + 'static", " + Send + 'static");
        }
        fs::write(&target, source)?;
        if name == "counters" && system == "linux" {
            modules.push_str("#[cfg(test)]\n");
        }
        // Platform conversions are proved together, but a given build
        // only calls the functions that apply to its target.
        let visibility = if matches!(name, "sampling" | "proc_rules" | "wire" | "rates") {
            "pub "
        } else {
            ""
        };
        modules.push_str(&format!("#[path = {target:?}]\n{visibility}mod {name};\n"));
    }
    if standalone.is_some() {
        for name in ["portable", "scripts"] {
            fs::copy(format!("src/{name}.rs"), out.join(format!("{name}.rs")))?;
        }
    } else {
        println!("cargo:rerun-if-changed=build.rs");
    }
    fs::write(out.join("modules.rs"), modules)?;
    Ok(())
}
