"""Assemble proof crates using production modules, explicit imports and typed OS boundaries."""
import json
from pathlib import Path
import re
import shutil

# Contracts in these modules call other verified libraries. Their crate roots
# provide just the same module names as the application.
DEPENDS = {"stream": ("wire", "proc_rules", "rates", "schedule")}

# Application crates check the ordinary contracts of the consumers as well as
# the stronger total functions called from them. OS adapters stay outside.
PORTS = {
    "linux": ({"buffers", "os", "host_stats", "process_stats", "linux_cpu", "fan_boards", "linux_sensors", "linux_nvidia_api"}, set()),
    "unix": ({"unix_terminal", "stdio"}, {"unix_api"}),
    "macos": ({"macos", "sampler", "counters", "runtime", "stdio"},
              {"sensor_api", "macos_api", "driver", "terminal", "tls"}),
    "windows": ({"windows", "sampler", "counters", "runtime", "stdio", "win_input", "win_console_api", "win_kernel_api", "win_fans"},
                {"sensor_api", "windows_api", "driver", "win_event_api", "tls"}),
}


def application(root, libraries, system):
    """Return the root text plus the exact module sets supplied at proof time."""
    if system == "unix":
        return ("mod unix_api;\nuse crate::unix_api as unix_calls;\n"
                "mod unix_terminal;\nmod stdio;\n", *PORTS[system])
    text = (root / "src/main.rt").read_text(encoding="utf-8")
    imports = set(re.findall(r"^mod (\w+);$", text, flags=re.M))
    if not libraries <= imports:
        raise SystemExit(f"Proof library disconnected from main.rt: {libraries - imports}")
    # Reuse the checked interfaces instead of proving private copies. Preserve
    # every executable line in the entry point, including its feature inputs.
    for name in sorted(libraries):
        alias = f"manytop_{name}::{name}" if name in DEPENDS else f"manytop_{name} as {name}"
        text = text.replace(f"mod {name};", f"use {alias};")
    linux = PORTS["linux"][0]
    modules, boundaries = PORTS[system]
    if system != "linux":
        # The portable executable has a Rust entry point. Model its selection
        # of terminal, OS, host and process adapters at the module boundary.
        text = text.split("#[unconfined]\nfn main()", 1)[0]
        text = text.replace("mod stdio { pub use std::io::{read, write_all}; }", "")
        for name in linux:
            text = text.replace(f"\nmod {name};", "")
        text = text.replace("use crate::linux_cpu as platform;", "")
        text = text.replace("use crate::linux_sensors as sensor_api;", "")
        text = text.replace("use crate::linux_nvidia_api as linux_nvidia;", "")
        text += "".join(f"mod {name};\n" for name in sorted(modules | boundaries))
        text += f"use {system} as platform;\nuse sampler::{{host_stats, process_stats}};\nuse runtime as os;\n"
        if system == "windows":
            text += "use win_input as terminal;\n"
    actual = (imports - libraries - linux) | modules
    if set(re.findall(r"^mod (\w+);$", text, flags=re.M)) != actual | boundaries:
        raise SystemExit(f"Module selection changed in {system} proof")
    return text, actual, boundaries


def embedded(root):
    # Match the command substitutions in tools/build (trailing LFs removed).
    files = ("platform", "select", "processes", "probe")
    env = {"PROBE": "".join((root / f"src/{name}.sh").read_text() for name in files).rstrip("\n")}
    scripts = {"BASH": "manytop.bash", "ZSH": "_manytop", "FISH": "manytop.fish",
               "POWERSHELL": "manytop.ps1", "NUSHELL": "manytop.nu", "ELVISH": "manytop.elv"}
    for shell, filename in scripts.items():
        env[f"{shell}_SCRIPT"] = (root / "completions" / filename).read_text().rstrip("\n")
    return env


def application_proofs(proofs, package, system):
    """Combine the AnTT contributions for this application target.

    AnTT accepts one file per module, with imports before definitions.
    Keep the handwritten bodies intact. Only the crate import paths of
    cross-platform proofs differ across the three application builds.
    """
    app = proofs / "app"
    parts = []
    for area in sorted(app.iterdir()):
        if system != "unix":
            parts.append(area)
        parts.append(area / system)
    for section, filename in (("specs", "Lib.antt"), ("proofs", "Lib.antt"),
                              ("proofs", "Invariants.antt")):
        files = [part / section / filename for part in parts]
        if section == "proofs" and filename == "Lib.antt":
            files.insert(0, proofs / "Lib.antt")
        header, imports, bodies = {}, {}, []
        for path in files:
            if not path.exists():
                continue
            lines = []
            for line in path.read_text(encoding="utf-8").splitlines():
                if line == "from RattleGenerated.Prelude use ThisTarget" or line.startswith("mod "):
                    header[line] = None
                elif line.startswith(("from ", "pub from ")):
                    origin, names = line.split(" use ", 1)
                    origin = origin.replace("Rattle.manytop_linux.", f"Rattle.manytop_{system}.")
                    imports.setdefault(origin, {}).update(dict.fromkeys(names.split(", ")))
                else:
                    lines.append(line)
            body = "\n".join(lines).strip()
            if body:
                bodies.append(body)
        if not imports and not bodies:
            continue
        dest = package / section / filename
        dest.parent.mkdir(parents=True, exist_ok=True)
        prelude = [*header, *(f"{origin} use {', '.join(names)}" for origin, names in imports.items())]
        dest.write_text("\n\n".join(["\n".join(prelude), *bodies]) + "\n", encoding="utf-8")


def stage(root, work, name, libraries):
    """Stage in a clean package, retaining only Bazel's external cache."""
    package = work / f"manytop_{name}"
    if package.exists():
        shutil.rmtree(package)
    proofs = root / "proofs"
    src = package / "src"
    src.mkdir(parents=True)
    (package / "proofs").mkdir()
    shutil.copyfile(proofs / "Lib.antt", package / "proofs/Lib.antt")
    inputs = []
    deps = []
    attrs = ""
    if name in PORTS:
        application_proofs(proofs, package, name)
        main, sources, boundaries = application(root, libraries, name)
        (src / "lib.rt").write_text(main)
        for module in sorted(sources):
            inputs.append((root / f"src/{module}.rt", src / f"{module}.rt"))
        for module in sorted(boundaries):
            inputs.append((proofs / f"boundaries/{module}.rt", src / f"{module}.rt"))
        deps = ["@rattle//library/std"]
        if name != "unix":
            deps += [f"//manytop_{n}" for n in sorted(libraries)]
        attrs = ", crate_env=" + json.dumps(embedded(root), ensure_ascii=False)
        if name in ("windows", "unix"):
            attrs += ", const_eval=True"
    else:
        for section in ("specs", "proofs"):
            extra = proofs / name / section
            if extra.is_dir():
                shutil.copytree(extra, package / section, dirs_exist_ok=True)
        if name in DEPENDS:
            deps = [f"//manytop_{n}" for n in DEPENDS[name]]
            aliases = "".join(f"pub use manytop_{n} as {n};\n" for n in DEPENDS[name])
            (src / "lib.rt").write_text(aliases + f"pub mod {name};\n")
        filename = f"{name}.rt" if name in DEPENDS else "lib.rt"
        inputs.append((root / f"src/{name}.rt", src / filename))
    for source, target in inputs:
        shutil.copyfile(source, target)
    (package / "BUILD.bazel").write_text(
        'load("@rattle//bazel:rules.bzl", "rattle_library")\n'
        f'rattle_library(name="{package.name}", deps={json.dumps(deps)}{attrs})\n'
    )
    return inputs
