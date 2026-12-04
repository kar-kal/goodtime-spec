from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]


def parse_steps(text: str) -> list[dict[str, str]]:
    marker = "    steps:\n"
    if marker not in text:
        raise AssertionError("workflow has no steps block")
    body = "\n" + text.split(marker, 1)[1]
    steps = []
    for block in body.split("\n      - "):
        if not block.strip():
            continue
        step = {}
        for line in block.splitlines():
            match = re.match(r"\s*([A-Za-z0-9_-]+):\s*(.*)$", line)
            if match and match.group(2):
                step.setdefault(match.group(1), match.group(2).strip().strip('"'))
        steps.append(step)
    return steps


class ReleaseWorkflowTests(unittest.TestCase):
    def test_workflow_is_manual_verify_then_package_upload_only(self):
        text = (ROOT / ".github/workflows/release.yml").read_text()
        triggers = text.split("on:", 1)[1].split("permissions:", 1)[0]
        self.assertEqual(
            [line.strip() for line in triggers.splitlines() if line.strip()],
            ["workflow_dispatch:"],
        )
        permissions = text.split("permissions:", 1)[1].split("jobs:", 1)[0]
        self.assertEqual(
            [line.strip() for line in permissions.splitlines() if line.strip()],
            ["contents: read", "id-token: write"],
        )
        self.assertIn(
            "os: [ubuntu-latest, macos-latest, windows-latest]",
            text,
        )
        self.assertIn("runs-on: ${{ matrix.os }}", text)
        self.assertEqual(text.count("actions/upload-artifact"), 1)

        steps = parse_steps(text)
        self.assertEqual(len(steps), 15)
        actions = [step.get("uses") for step in steps if step.get("uses")]
        self.assertEqual(
            actions,
            [
                "actions/checkout@v4",
                "dtolnay/rust-toolchain@stable",
                "Swatinem/rust-cache@v2",
                "actions/setup-python@v5",
                "actions/setup-node@v4",
                "sigstore/cosign-installer@v3",
                "actions/upload-artifact@v4",
            ],
        )
        self.assertEqual(
            [step.get("name") for step in steps if step.get("name")],
            [
                "Require main",
                "Verify",
                "Build release candidate",
                "Install smoke",
                "Remote install smoke",
                "PowerShell install smoke",
                "Install cosign",
                "Sign release artifacts keyless",
                "Verify keyless signatures",
                "Upload release candidate",
            ],
        )
        self.assertIn("release must run from refs/heads/main", text)
        self.assertIn("${{ github.ref }}", text)
        by_name = {step.get("name"): step for step in steps if step.get("name")}
        verify = by_name["Verify"]
        build = by_name["Build release candidate"]
        sign = by_name["Sign release artifacts keyless"]
        verify_signatures = by_name["Verify keyless signatures"]
        upload = by_name["Upload release candidate"]
        self.assertEqual(verify.get("run"), "./tools/verify.sh")
        self.assertEqual(verify.get("shell"), "bash")
        self.assertEqual(
            build.get("run"),
            "python3 tools/release.py --output dist/release --full && cp install.sh install.ps1 dist/release/",
        )
        self.assertEqual(build.get("shell"), "bash")
        self.assertIn("tools/sigstore_release.py sign", sign.get("run", ""))
        self.assertIn("tools/sigstore_release.py verify", text)
        self.assertEqual(upload.get("uses"), "actions/upload-artifact@v4")
        self.assertEqual(upload.get("path"), "dist/release/**/*")
        self.assertEqual(upload.get("if-no-files-found"), "error")
        remote = by_name["Remote install smoke"]
        powershell = by_name["PowerShell install smoke"]
        self.assertEqual(remote.get("shell"), "bash")
        self.assertEqual(powershell.get("shell"), "powershell")
        self.assertIn("GTS_BASE_URL", text)
        self.assertIn("gts-remote-prefix", text)
        self.assertIn("Invoke-Expression", text)

        normalized = re.sub(r"\s+", " ", text.lower())
        for forbidden in (
            "push:",
            "pull_request:",
            "contents: write",
            "gh release",
            "release-action",
            "cargo publish",
            "npm publish",
            "git push",
            "deploy",
        ):
            self.assertNotIn(forbidden, normalized)


if __name__ == "__main__":
    unittest.main()
