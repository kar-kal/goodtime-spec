import os
from pathlib import Path
import sys
import unittest

TOOLS_DIR = Path(__file__).resolve().parents[1]
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import check_skill  # noqa: E402


SKILL_PATH = TOOLS_DIR.parent / "skills" / "goodtime-spec" / "SKILL.md"


class SkillContractTests(unittest.TestCase):
    def test_repo_skill_passes_with_live_binary_if_set(self):
        text = SKILL_PATH.read_text(encoding="utf-8")
        errors = check_skill.validate_skill_text(
            text, gts_binary=os.environ.get("GTS_BINARY")
        )
        self.assertEqual(errors, [])

    def test_missing_preflight_fails_closed(self):
        text = SKILL_PATH.read_text(encoding="utf-8").replace("gts --version", "echo ok")
        errors = check_skill.validate_skill_text(text)
        self.assertTrue(any("preflight" in e for e in errors), errors)

    def test_unknown_gts_command_fails_when_binary_checked(self):
        gts_binary = os.environ.get("GTS_BINARY")
        if not gts_binary:
            self.skipTest("GTS_BINARY not set")
        text = SKILL_PATH.read_text(encoding="utf-8") + "\n- `gts nonexistent-subcmd`\n"
        errors = check_skill.validate_skill_text(text, gts_binary=gts_binary)
        self.assertTrue(
            any("nonexistent-subcmd" in e for e in errors),
            errors,
        )


if __name__ == "__main__":
    unittest.main()
