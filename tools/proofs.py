"""Inventory production contracts and check them with the pinned Rattle toolchain."""
import argparse
import difflib
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
PROOFS = ROOT / "proofs"
INVENTORY = PROOFS / "coverage.txt"
# Pure libraries use one explicit totality annotation and one multiline
# postcondition per function. Fail closed if a new declaration needs support.
FUNCTION = re.compile(r"(?m)^[ \t]*(?:pub )?fn\s+(\w+)\b")
DEFINITION = re.compile(
    r'(?m)^[ \t]*(?:pub )?(?:unsafe )?(?:extern "C" )?fn\s+\w+'
)
CONTRACT = re.compile(
    r"(?ms)^#\[total\]\n(?:pub )?fn (\w+)\([^{}]*?\n    ensures \{(.+?)^    \}\n\{"
)


def inventory(root):
    modules = {}
    manifest = {}
    for source in sorted((root / "src").glob("*.rt")):
        code = source.read_text(encoding="utf-8")
        # Track the denominator too. The four native test modules live at
        # the end of their files, and extern blocks only declare OS imports.
        production = re.sub(r'(?ms)^unsafe extern "C" \{.*?^\}', "", code)
        production = re.sub(r'(?ms)^#\[cfg\(test\)\]\nmod \w+ \{.*?^\}', "", production)
        count = len(DEFINITION.findall(production))
        manifest[f"src/{source.name}"] = str(count)
        if "#[total]" not in code:
            continue
        name = source.stem
        contracts = list(CONTRACT.finditer(code))
        names = [c[1] for c in contracts]
        if (not names or len(names) != count or names != FUNCTION.findall(code) or len(set(names)) != len(names)
                or len(names) != code.count("#[total]")):
            raise SystemExit(f"{source}: every function in a proof library needs #[total] and ensures")
        modules[name] = names
        for match in contracts:
            # Protect the specification independently of executable changes.
            header = " ".join(match[0].split())
            manifest[f"{name}::{match[1]}"] = hashlib.sha256(header.encode()).hexdigest()
    for spec in sorted((root / "proofs").glob("*/specs/**/*.antt")):
        module = spec.relative_to(root / "proofs").parts[0]
        if module not in modules:
            raise SystemExit(f"Unattached specification: {spec}")
        manifest[spec.relative_to(root).as_posix()] = hashlib.sha256(spec.read_bytes()).hexdigest()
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
    missing = {row.split()[0] for row in old.splitlines() if "::" in row}
    missing.difference_update(row.split()[0] for row in current.splitlines())
    if missing:
        raise SystemExit("Lost proof coverage: " + ", ".join(sorted(missing)))


def stage(package, name):
    package.mkdir(parents=True, exist_ok=True)
    # Discard stale extra proof inputs while retaining Bazel's dependency cache.
    for directory in ("src", "specs", "proofs"):
        dest = package / directory
        if dest.exists():
            shutil.rmtree(dest)
    (package / "src").mkdir()
    shutil.copyfile(ROOT / "src" / f"{name}.rt", package / "src/lib.rt")
    (package / "proofs").mkdir()
    shutil.copyfile(PROOFS / "Lib.antt", package / "proofs/Lib.antt")
    for section in ("specs", "proofs"):
        extra = PROOFS / name / section
        if extra.is_dir():
            shutil.copytree(extra, package / section, dirs_exist_ok=True)
    (package / "BUILD.bazel").write_text(
        'load("@rattle//bazel:rules.bzl", "rattle_library")\n'
        f'rattle_library(name="{package.name}")\n'
    )


def verify(base, modules):
    work = base / "proof"
    work.mkdir(parents=True, exist_ok=True)
    (work / "MODULE.bazel").write_text('bazel_dep(name="rattle")\n')
    targets = []
    for name in modules:
        package = work / f"manytop_{name}"
        stage(package, name)
        targets.append(f"//{package.name}:{package.name}")
    subprocess.run([base / "bazel", "--batch", f"--output_user_root={base / 'bzl'}",
                    "build", "--jobs=2", f"--override_module=rattle={base / 'upstream/rattle'}",
                    *targets], cwd=work, check=True)
    for name in modules:
        package = f"manytop_{name}"
        if (ROOT / "src" / f"{name}.rt").read_bytes() != (work / package / "src/lib.rt").read_bytes():
            raise SystemExit(f"{name} changed during verification")
        for suffix in ("theorem", "typing"):
            result = work / "bazel-bin" / package / f"{package}.{suffix}"
            if not result.is_file() or not result.stat().st_size:
                raise SystemExit(f"Missing {result}")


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
    label = "Rattle verified" if args.verify else "Inventory only (no proof run):"
    count = sum(int(row.split()[1]) for row in current.splitlines() if row.startswith("src/"))
    print(f"{label} {sum(map(len, modules.values()))} of {count} Rattle function definitions "
          f"across {len(modules)} proof libraries.")


if __name__ == "__main__":
    main()
