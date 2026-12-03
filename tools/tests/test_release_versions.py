from pathlib import Path
import json
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]


class VersionConsistencyTests(unittest.TestCase):
    def test_adapter_version_matches_the_workspace(self):
        workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())
        version = workspace["workspace"]["package"]["version"]
        adapter = json.loads((ROOT / "adapters/opencode/package.json").read_text())
        self.assertEqual(adapter["version"], version)

    def test_skill_declares_its_contract_version(self):
        text = (ROOT / "skills/goodtime-spec/SKILL.md").read_text()
        self.assertIn("version: 1.0", text)


if __name__ == "__main__":
    unittest.main()
