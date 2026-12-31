"""Inventory production contracts and check them with the pinned Rattle toolchain."""
import argparse
import difflib
import hashlib
import os
from pathlib import Path
import re
import subprocess

from proof_plan import PORTS, application, stage

ROOT = Path(__file__).resolve().parents[1]
PROOFS = ROOT / "proofs"
INVENTORY = PROOFS / "coverage.txt"
# Pure libraries use one explicit totality annotation and one multiline
# postcondition per function. Fail closed if a new declaration needs support.
# Functions with contracts in these modules are verified in the context
# of the application. Standalone libraries must instead be entirely total.
MIXED = {
    "app", "canvas", "cli", "collector", "completion", "counters", "cpu", "delta",
    "demo", "devices", "fan_boards", "fan_labels", "feed", "host_stats", "input", "keys", "layout", "linux_cpu",
    "linux_sensors", "macos", "metrics", "os", "plot", "process", "process_stats", "records",
    "runtime", "sampler", "sensors", "table", "tile", "ui", "unix_terminal", "win_console_api", "win_fans", "win_input",
    "windows",
}
DEFINITION = re.compile(
    r'(?m)^[ \t]*(?:pub )?(?:unsafe )?(?:extern "C" )?fn\s+(\w+)'
)
CONTRACT = re.compile(
    r"(?ms)^(?P<i> *)#\[total\]\n(?P=i)(?:pub )?fn (?P<name>\w+)(?:<[^>{}]*>)?\([^{}]*?\n"
    r"(?P=i)    ensures \{(.+?)^(?P=i)    \}\n(?P=i)\{"
)


def production_source(code):
    # Exclude foreign declarations and tests, including methods.
    code = re.sub(r'(?ms)^unsafe extern "C" \{.*?^\}', "", code)
    return re.sub(r'(?ms)^#\[cfg\(test\)\]\nmod \w+ \{.*?^\}', "", code)


def safety_modules(root, libraries):
    covered = set()
    if (root / "src/main.rt").exists():
        for system in PORTS:
            _, actual, _ = application(root, set(libraries), system)
            covered.update(actual)
        covered.add("main")
    return covered


def inventory(root):
    modules = {}
    manifest = {}
    attached = {}
    for source in sorted((root / "src").glob("*.rt")):
        code = source.read_text(encoding="utf-8")
        production = production_source(code)
        declared = DEFINITION.findall(production)
        manifest[f"src/{source.name}"] = str(len(declared))
        if "#[total]" not in production:
            continue
        name = source.stem
        contracts = list(CONTRACT.finditer(production))
        names = [c["name"] for c in contracts]
        if (len(names) != production.count("#[total]")
                or (name not in MIXED and names != declared)):
            raise SystemExit(f"{source}: expected an explicit ensures clause on every total function")
        if name in MIXED:
            attached[name] = names
        else:
            modules[name] = names
        for match in contracts:
            # Protect the specification independently of executable changes.
            header = " ".join(match[0].split())
            fn = match["name"]
            # Use an owner for homonyms (e.g. Reader::new and List::new).
            # Retain the established keys for existing contracts.
            if declared.count(fn) > 1:
                owners = re.findall(r"(?m)^impl (\w+)", production[:match.start()])
                if not owners:
                    raise SystemExit(f"Cannot disambiguate {name}::{fn}")
                fn = f"{owners[-1]}.{fn}"
            key = f"{name}::{fn}"
            if key in manifest:
                raise SystemExit(f"Duplicate proof identity: {key}")
            manifest[key] = hashlib.sha256(header.encode()).hexdigest()
    for spec in sorted((root / "proofs").glob("*/specs/**/*.antt")):
        module = spec.relative_to(root / "proofs").parts[0]
        if module not in modules:
            raise SystemExit(f"Unattached specification: {spec}")
        manifest[spec.relative_to(root).as_posix()] = hashlib.sha256(spec.read_bytes()).hexdigest()
    for spec in sorted((root / "proofs/app").rglob("*.antt")):
        manifest[spec.relative_to(root).as_posix()] = hashlib.sha256(spec.read_bytes()).hexdigest()
    # Keep safety coverage separate from the stronger total contracts.
    # Pin the import interfaces because a stronger assumption could hide
    # a consumer bug without changing the production function.
    for boundary in sorted((root / "proofs/boundaries").glob("*.rt")):
        manifest[boundary.relative_to(root).as_posix()] = hashlib.sha256(boundary.read_bytes()).hexdigest()
    covered = safety_modules(root, modules)
    if not attached.keys() <= covered:
        raise SystemExit("A module with inline contracts has no proof target")
    for name in sorted(covered):
        source = (root / f"src/{name}.rt").read_text(encoding="utf-8")
        functions = DEFINITION.findall(production_source(source))
        for stronger in attached.get(name, []):
            functions.remove(stronger)
        for fn in functions:
            key = f"safety/{name}::{fn}"
            manifest[key] = str(int(manifest.get(key, 0)) + 1)
        # Group all clauses in the module, so adding a second contract
        # can never hide a change to an earlier one.
        clauses = re.findall(r"(?ms)^ *ensures \{.*?^ *\}\n *\{|^ *requires \{[^\n]*?\};", production_source(source))
        if clauses:
            manifest[f"postcondition/{name}"] = hashlib.sha256("\n".join(clauses).encode()).hexdigest()
    for module in ("buffers", "os", "win_kernel_api", "linux_nvidia_api"):
        path = root / f"src/{module}.rt"
        if path.exists():
            imports = re.findall(r'(?ms)^unsafe extern "C" \{.*?^\}', path.read_text())
            manifest[f"imports/{module}"] = hashlib.sha256("\n".join(imports).encode()).hexdigest()
    if not modules:
        raise SystemExit("No proof libraries found")
    return modules, "".join(f"{key} {manifest[key]}\n" for key in sorted(manifest))


def compare(expected, actual):
    if actual != expected:
        delta = difflib.unified_diff(expected.splitlines(), actual.splitlines(),
                                     "recorded", "source", lineterm="")
        raise SystemExit("\n".join(delta) + "\nReview contract changes before running tools/proofs.py --record.")


def check_base(base, current):
    if not base or not base.strip("0"):
        return
    if not re.fullmatch("[0-9a-f]{40}", base):
        raise SystemExit("Invalid base commit")
    # The first rollout has no manifest. Fail if history itself is missing.
    if not subprocess.check_output(["git", "ls-tree", base, "--", "proofs/coverage.txt"], cwd=ROOT):
        return
    old = subprocess.check_output(["git", "show", f"{base}:proofs/coverage.txt"], cwd=ROOT, text=True)
    # In 0.13 only Reader::new had a total proof in process.rt.
    # Require that same method after disambiguating it from List::new.
    before = dict(row.split() for row in old.splitlines())
    after = dict(row.split() for row in current.splitlines())
    if "process::new" in before:
        before["process::Reader.new"] = before.pop("process::new")
    missing = {k for k in before if "::" in k and not k.startswith("safety/") and k not in after}

    def total_count(entries, label):
        module, fn = label.split("::")
        return sum(key.startswith(module + "::") and key.rsplit("::", 1)[1].split(".")[-1] == fn
                   for key in entries)

    for key, value in before.items():
        if key.startswith("safety/"):
            label = key.removeprefix("safety/")
            # Credit only *new* upgrades. Previously total methods cannot
            # mask the removal of another method sharing their name.
            promoted = total_count(after, label) - total_count(before, label)
            if int(after.get(key, 0)) + promoted < int(value):
                missing.add(key)
    if missing:
        raise SystemExit("Lost proof coverage: " + ", ".join(sorted(missing)))


def verify(base, modules):
    work = base / "proof"
    work.mkdir(parents=True, exist_ok=True)
    (work / "MODULE.bazel").write_text('bazel_dep(name="rattle")\n')
    names = [*modules, *PORTS]
    inputs = []
    for name in names:
        inputs.extend(stage(ROOT, work, name, set(modules)))
    jobs = os.environ.get("PROOF_JOBS", "2")
    subprocess.run([base / "bazel", "--batch", f"--output_user_root={base / 'bzl'}",
                    "build", f"--jobs={jobs}", f"--override_module=rattle={base / 'upstream/rattle'}",
                    *(f"//manytop_{name}" for name in names)], cwd=work, check=True)
    for source, target in inputs:
        if source.read_bytes() != target.read_bytes():
            raise SystemExit(f"{source} changed during verification")
    for name in names:
        package = f"manytop_{name}"
        for suffix in ("theorem", "typing"):
            result = work / "bazel-bin" / package / f"{package}.{suffix}"
            if not result.is_file() or not result.stat().st_size:
                raise SystemExit(f"Missing {result}")


def summary(current):
    manifest = dict(row.split() for row in current.splitlines())
    total = sum("::" in key and not key.startswith("safety/") for key in manifest)
    safety = sum(int(n) for key, n in manifest.items() if key.startswith("safety/"))
    count = sum(int(n) for key, n in manifest.items() if key.startswith("src/"))
    if total + safety > count:
        raise SystemExit("Overlapping proof classes")
    return total, safety, count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--verify", type=Path, help="check theorems using this toolchain cache")
    action.add_argument("--record", action="store_true", help="record reviewed contract signatures")
    args = parser.parse_args()
    modules, current = inventory(ROOT)
    if args.record:
        INVENTORY.write_text(current, encoding="utf-8")
    compare(INVENTORY.read_text(encoding="utf-8"), current)
    check_base(os.environ.get("PROOF_BASE"), current)
    if args.verify:
        verify(args.verify.resolve(), modules)
    for name, functions in modules.items():
        print(f"  {len(functions):3}  src/{name}.rt")
    standalone = sum(map(len, modules.values()))
    total, safety, count = summary(current)
    print("Rattle verification passed" if args.verify else "Inventory only (no proof run)")
    print(f"Total contracts with postconditions: {total} ({standalone} in pure libraries, "
          f"{total - standalone} in the application)")
    print(f"Additional safety contracts: {safety}")
    print(f"Combined: {total + safety}/{count} named functions ({100 * (total + safety) / count:.1f}%)")
    print("Safety includes typed external assumptions. It permits panics and nontermination.")


if __name__ == "__main__":
    main()
