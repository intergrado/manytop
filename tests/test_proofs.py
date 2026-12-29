"""Exercise the inventory gate separately from the actual Rattle theorem check."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import proofs
from proof_plan import PORTS, application, stage

EXAMPLE = """#[total]
pub fn example(value: u64) -> u64
    ensures {
        result ≡ value
    }
{
    value
}
"""


class Inventory(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        (self.root / "src").mkdir()
        self.path = self.root / "src/example.rt"
        self.path.write_text(EXAMPLE, encoding="utf-8")
        self.before = proofs.inventory(self.root)[1]

    def test_removed_annotation_or_postcondition_fails(self):
        for text in [EXAMPLE.replace("#[total]", ""), EXAMPLE.replace("ensures", "requires"),
                     EXAMPLE + "fn uncovered() {}\n"]:
            self.path.write_text(text, encoding="utf-8")
            with self.assertRaises(SystemExit):
                proofs.inventory(self.root)

    def test_changed_contract_requires_review(self):
        self.path.write_text(EXAMPLE.replace("result ≡ value", "value ≡ value"), encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "Review contract"):
            proofs.compare(self.before, proofs.inventory(self.root)[1])

    def test_changed_body_must_go_through_the_prover(self):
        # The inventory is intentionally independent of the executable body.
        self.path.write_text(EXAMPLE.replace("    value\n", "    0\n"), encoding="utf-8")
        proofs.compare(self.before, proofs.inventory(self.root)[1])

    def test_changed_specification_requires_review(self):
        spec = self.root / "proofs/example/specs/Lib.antt"
        spec.parent.mkdir(parents=True)
        spec.write_text("abbrev pub limit = 10\n", encoding="utf-8")
        previous = proofs.inventory(self.root)[1]
        spec.write_text("abbrev pub limit = 20\n", encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "Review contract"):
            proofs.compare(previous, proofs.inventory(self.root)[1])

    def test_rerecording_does_not_hide_loss_against_base(self):
        with patch.object(proofs.subprocess, "check_output", side_effect=[b"entry", self.before]):
            with self.assertRaisesRegex(SystemExit, "Lost proof coverage: example::example"):
                proofs.check_base("a" * 40, "other::example digest\n")

    def test_safety_cannot_replace_a_stronger_proof(self):
        with patch.object(proofs.subprocess, "check_output", side_effect=[b"entry", self.before]):
            with self.assertRaisesRegex(SystemExit, "Lost proof coverage"):
                proofs.check_base("a" * 40, "safety/example::example 1\n")

    def test_duplicate_methods_are_counted(self):
        with patch.object(proofs.subprocess, "check_output",
                          side_effect=[b"entry", "safety/m::new 2\n"]):
            with self.assertRaisesRegex(SystemExit, "Lost proof coverage"):
                proofs.check_base("a" * 40, "safety/m::new 1\n")

    def test_boundaries_are_pinned_and_never_credited(self):
        directory = self.root / "proofs/boundaries"
        directory.mkdir(parents=True)
        contract = directory / "adapter.rt"
        contract.write_text("unsafe extern \"Rattle\" { pub safe fn sample() -> u64; }\n")
        _, initial = proofs.inventory(self.root)
        self.assertEqual(proofs.summary(initial), (1, 0, 1))
        contract.write_text("unsafe extern \"Rattle\" { pub safe fn sample() -> u32; }\n")
        with self.assertRaisesRegex(SystemExit, "Review contract"):
            proofs.compare(initial, proofs.inventory(self.root)[1])

    def test_staged_programs_use_production_bodies(self):
        libs, _ = proofs.inventory(proofs.ROOT)
        work = self.root / "work"
        for system in PORTS:
            root, actual, boundaries = application(proofs.ROOT, set(libs), system)
            self.assertFalse(actual & boundaries)
            self.assertFalse(actual & set(libs))
            inputs = stage(proofs.ROOT, work, system, set(libs))
            for source, target in inputs:
                self.assertEqual(source.read_bytes(), target.read_bytes())
            package = work / f"manytop_{system}"
            self.assertNotIn("unproved", (package / "BUILD.bazel").read_text())
            if system == "linux":
                source = (proofs.ROOT / "src/main.rt").read_text()
                self.assertEqual(root.split("fn main()")[1], source.split("fn main()")[1])
            self.assertEqual((package / "src/lib.rt").read_text(), root)

    def test_production_inventory(self):
        _, current = proofs.inventory(proofs.ROOT)
        proofs.compare(proofs.INVENTORY.read_text(encoding="utf-8"), current)


if __name__ == "__main__":
    unittest.main()
