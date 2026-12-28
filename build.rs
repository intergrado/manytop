//! Use the same application modules for the Rattle image, its baseline CPU
//! path and the native ports. Only compiler-specific annotations are removed.
//! The proof inputs and all executable statements stay in their .rt files.
use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;

const MODULES: &[&str] = &[
    "app", "canvas", "cli", "completion", "delta", "demo", "feed", "input", "keys", "layout", "metrics", "plot",
    "process", "rates", "table", "tile", "ui",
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
    let out = PathBuf::from(output);
    fs::create_dir_all(&out)?;
    let mut modules = String::new();
    for name in MODULES {
        let path = format!("src/{name}.rt");
        if standalone.is_none() {
            println!("cargo:rerun-if-changed={path}");
        }
        let target = out.join(format!("{name}.rs"));
        fs::write(&target, portable(&fs::read_to_string(path)?)?)?;
        modules.push_str(&format!("#[path = {target:?}]\nmod {name};\n"));
    }
    if standalone.is_some() {
        for name in [
            "collector",
            "host_stats",
            "portable",
            "process_stats",
            "stdio",
            "scripts",
        ] {
            fs::copy(format!("src/{name}.rs"), out.join(format!("{name}.rs")))?;
        }
    } else {
        println!("cargo:rerun-if-changed=build.rs");
        fs::write(out.join("modules.rs"), modules)?;
    }
    Ok(())
}
