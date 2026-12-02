from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
TENANT = ROOT / "deploy" / "tenant"


class TenantIsolationTests(unittest.TestCase):
    def test_compose_declares_separate_tenants_and_network_boundaries(self):
        text = (TENANT / "compose.yaml").read_text()
        self.assertIn("tenant-a:", text)
        self.assertIn("tenant-b:", text)
        self.assertEqual(text.count("read_only: true"), 2)
        self.assertEqual(text.count("no-new-privileges:true"), 2)
        self.assertEqual(text.count("cap_drop:"), 2)
        self.assertEqual(text.count("- ALL"), 2)
        self.assertEqual(text.count("internal: true"), 2)
        self.assertIn("TENANT_A_DATA", text)
        self.assertIn("TENANT_B_DATA", text)
        self.assertNotIn("TENANT_A_DATA", text.split("tenant-b:", 1)[1])
        self.assertNotIn("TENANT_B_DATA", text.split("tenant-b:", 1)[0])
        self.assertIn("GTS_TENANT=tenant-a", text)
        self.assertIn("GTS_TENANT=tenant-b", text)

    def test_image_runs_as_non_root_and_isolated_workdir(self):
        text = (TENANT / "Dockerfile").read_text()
        self.assertRegex(text, r"(?m)^USER\s+10001:10001$")
        self.assertIn("WORKDIR /data/tenant", text)
        self.assertNotRegex(text, r"(?m)^USER\s+root$")

    def test_apple_container_path_is_isolated(self):
        text = (TENANT / "check_apple.sh").read_text()
        self.assertIn("--read-only", text)
        self.assertIn("tenant-a-net", text)
        self.assertIn("tenant-b-net", text)
        self.assertIn("test ! -e /data/tenant-b", text)
        self.assertIn("test ! -e /data/tenant-a", text)
        self.assertIn("test ! -w /usr/local/bin", text)
        self.assertIn("gethostbyname('tenant-b')", text)
        self.assertIn("gethostbyname('tenant-a')", text)
        dockerfile = (TENANT / "Dockerfile.apple").read_text()
        self.assertRegex(dockerfile, r"(?m)^USER\s+10001:10001$")

    def test_cross_tenant_and_read_only_checks_are_present(self):
        text = (TENANT / "check.sh").read_text()
        for pattern in (
            "test ! -e /data/tenant-b",
            "test ! -e /data/tenant-a",
            "test ! -e /host-tenants",
            "! touch /read-only-probe",
            "! getent hosts tenant-b",
            "! getent hosts tenant-a",
        ):
            self.assertIn(pattern, text)


if __name__ == "__main__":
    unittest.main()
